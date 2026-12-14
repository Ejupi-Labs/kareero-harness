//! Private custody for the ordinary, unimpersonated Windows user and the bundled Win32 VFS.
use crate::AccessError;
use rusqlite::ffi;
use std::{
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    mem::{offset_of, size_of},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::{NonNull, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INSUFFICIENT_BUFFER, ERROR_NO_TOKEN, GENERIC_ALL, GetLastError, HANDLE, LocalFree,
    },
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
        GetSecurityDescriptorDacl, GetTokenInformation, INHERIT_ONLY_ACE, INHERITED_ACE,
        IsValidAcl, IsValidSecurityDescriptor, IsValidSid, OBJECT_INHERIT_ACE,
        OWNER_SECURITY_INFORMATION, PSID, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation,
        TokenUser,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType, READ_CONTROL,
    },
    System::{
        SystemServices::ACCESS_ALLOWED_ACE_TYPE,
        Threading::{GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken},
    },
};
const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;

struct LocalDescriptor(*mut std::ffi::c_void);
impl Drop for LocalDescriptor {
    fn drop(&mut self) {
        unsafe {
            LocalFree(self.0);
        }
    }
}

struct User(Vec<usize>);
impl User {
    fn current() -> Result<Self, AccessError> {
        let mut token = null_mut();
        // Impersonation must never substitute another account at this storage boundary.
        unsafe {
            if OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) != 0 {
                drop(OwnedHandle::from_raw_handle(token));
                return Err(UNAVAILABLE);
            }
            if GetLastError() != ERROR_NO_TOKEN
                || OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0
            {
                return Err(UNAVAILABLE);
            }
        }
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut used = 0;
        let mut elevation = TOKEN_ELEVATION::default();
        unsafe {
            if GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut used,
            ) == 0
                || elevation.TokenIsElevated != 0
            {
                return Err(UNAVAILABLE);
            }
            if GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut used) != 0
                || GetLastError() != ERROR_INSUFFICIENT_BUFFER
                || !(size_of::<TOKEN_USER>()..=4096).contains(&(used as usize))
            {
                return Err(UNAVAILABLE);
            }
        }
        let mut user = Self(vec![0usize; (used as usize).div_ceil(size_of::<usize>())]);
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                user.0.as_mut_ptr().cast(),
                used,
                &mut used,
            )
        } == 0
            || unsafe { IsValidSid(user.sid()) } == 0
        {
            return Err(UNAVAILABLE);
        }
        Ok(user)
    }
    fn sid(&self) -> PSID {
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

// Only simple owner allow ACEs are supported. Rejecting every other trustee, ACE kind
// and propagation mode avoids guessing effective rights from a partial descriptor.
fn owner_only(handle: HANDLE, user: &User, directory: bool) -> Result<(), AccessError> {
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    let result = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if result != 0 || descriptor.is_null() {
        return Err(UNAVAILABLE);
    }
    let descriptor = LocalDescriptor(descriptor);
    let mut present = 0;
    let mut defaulted = 0;
    let mut acl: *mut ACL = null_mut();
    unsafe {
        if IsValidSecurityDescriptor(descriptor.0) == 0
            || owner.is_null()
            || IsValidSid(owner) == 0
            || EqualSid(owner, user.sid()) == 0
            || GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
            || IsValidAcl(acl) == 0
            || (*acl).AceCount == 0
            || (*acl).AceCount > 64
        {
            return Err(UNAVAILABLE);
        }
    }
    let mut direct = false;
    let mut children = false;
    for i in 0..unsafe { (*acl).AceCount } {
        let mut raw = null_mut();
        if unsafe { GetAce(acl, i.into(), &mut raw) } == 0 || raw.is_null() {
            return Err(UNAVAILABLE);
        }
        // IsValidAcl bounds the ACE within the descriptor. Check the SID inside
        // this ACE before passing it to SID APIs that expect a valid object.
        let header = unsafe { raw.cast::<ACE_HEADER>().read_unaligned() };
        let offset = offset_of!(ACCESS_ALLOWED_ACE, SidStart);
        if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE
            || usize::from(header.AceSize) < offset + 8
        {
            return Err(UNAVAILABLE);
        }
        let sid = unsafe { raw.cast::<u8>().add(offset) };
        let sid_len = 8 + 4 * usize::from(unsafe { *sid.add(1) });
        let flags = u32::from(header.AceFlags);
        let supported =
            INHERITED_ACE | INHERIT_ONLY_ACE | OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
        if offset + sid_len != usize::from(header.AceSize)
            || flags & !supported != 0
            || unsafe { IsValidSid(sid.cast()) } == 0
            || unsafe { EqualSid(sid.cast(), user.sid()) } == 0
        {
            return Err(UNAVAILABLE);
        }
        let mask = unsafe {
            raw.cast::<u8>()
                .add(offset_of!(ACCESS_ALLOWED_ACE, Mask))
                .cast::<u32>()
                .read_unaligned()
        };
        let full = mask & FILE_ALL_ACCESS == FILE_ALL_ACCESS || mask & GENERIC_ALL != 0;
        direct |= full && flags & INHERIT_ONLY_ACE == 0;
        children |= full
            && flags & (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE)
                == OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
    }
    if !direct || (directory && !children) {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity(u32, u32, u32);
fn identity(handle: HANDLE, dir: bool) -> Result<Identity, AccessError> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if handle.is_null()
        || unsafe { GetFileType(handle) } != FILE_TYPE_DISK
        || unsafe { GetFileInformationByHandle(handle, &mut info) } == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != dir
        || (!dir && info.nNumberOfLinks != 1)
        || (info.nFileIndexLow == 0 && info.nFileIndexHigh == 0)
    {
        return Err(UNAVAILABLE);
    }
    Ok(Identity(
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

struct Object {
    file: File,
    id: Identity,
}
impl Object {
    fn pin(path: &Path, dir: bool, owner: Option<&User>) -> Result<Self, AccessError> {
        let access = FILE_READ_ATTRIBUTES | if owner.is_some() { READ_CONTROL } else { 0 };
        let file = OpenOptions::new()
            .access_mode(access)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| UNAVAILABLE)?;
        let id = identity(file.as_raw_handle(), dir)?;
        if let Some(user) = owner {
            owner_only(file.as_raw_handle(), user, dir)?;
        }
        Ok(Self { file, id })
    }
    fn verify(&self, user: &User, dir: bool) -> Result<(), AccessError> {
        if self.id != identity(self.file.as_raw_handle(), dir)? {
            return Err(UNAVAILABLE);
        }
        owner_only(self.file.as_raw_handle(), user, dir)
    }
}
fn exists(path: &Path) -> Result<bool, AccessError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        _ => Err(UNAVAILABLE),
    }
}

pub(crate) struct Custody {
    _ancestors: Vec<Object>,
    parent: Object,
    profile: Object,
    directory: Option<Object>,
    ledger: Option<Object>,
    journal: PathBuf,
}
impl Custody {
    pub(crate) fn inspect(profile: &Path) -> Result<Self, AccessError> {
        let user = User::current()?;
        let mut components = profile.components();
        if !matches!(components.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
            || !matches!(components.next(), Some(Component::RootDir))
            || !components.all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(UNAVAILABLE);
        }
        let parent = profile.parent().ok_or(UNAVAILABLE)?;
        // Pin every ancestor in path order without delete sharing. The immediate
        // parent additionally attests owner-only child creation and replacement.
        let mut chain: Vec<_> = parent.ancestors().collect();
        chain.reverse();
        chain.pop();
        let ancestors = chain
            .iter()
            .map(|p| Object::pin(p, true, None))
            .collect::<Result<_, _>>()?;
        let parent = Object::pin(parent, true, Some(&user))?;
        let root = Object::pin(profile, true, Some(&user))?;
        let dir = profile.join("swiss-listing-access");
        let ledger = super::path(profile);
        let journal = dir.join("request-budget.sqlite3-journal");
        let (directory, ledger) = if exists(&dir)? {
            let directory = Object::pin(&dir, true, Some(&user))?;
            if exists(&dir.join("request-budget.sqlite3-wal"))?
                || exists(&dir.join("request-budget.sqlite3-shm"))?
            {
                return Err(UNAVAILABLE);
            }
            (
                Some(directory),
                Some(Object::pin(&ledger, false, Some(&user))?),
            )
        } else {
            (None, None)
        };
        Ok(Self {
            _ancestors: ancestors,
            parent,
            profile: root,
            directory,
            ledger,
            journal,
        })
    }
    pub(crate) fn verify(
        &self,
        db: *mut ffi::sqlite3,
        require_journal: bool,
    ) -> Result<(), AccessError> {
        let user = User::current()?;
        self.parent.verify(&user, true)?;
        self.profile.verify(&user, true)?;
        self.directory
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .verify(&user, true)?;
        let ledger = self.ledger.as_ref().ok_or(UNAVAILABLE)?;
        ledger.verify(&user, false)?;
        let main = main_handle(db)?;
        if identity(main, false)? != ledger.id {
            return Err(UNAVAILABLE);
        }
        owner_only(main, &user, false)?;
        let journal = journal_handle(db)?;
        match (exists(&self.journal)?, journal) {
            (true, Some(handle)) => {
                let witness = Object::pin(&self.journal, false, Some(&user))?;
                if identity(handle, false)? != witness.id {
                    return Err(UNAVAILABLE);
                }
                owner_only(handle, &user, false)
            }
            (false, None) if !require_journal => Ok(()),
            _ => Err(UNAVAILABLE),
        }
    }
}

fn main_handle(db: *mut ffi::sqlite3) -> Result<HANDLE, AccessError> {
    let mut h: HANDLE = null_mut();
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db,
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_WIN32_GET_HANDLE,
            (&mut h as *mut HANDLE).cast(),
        )
    };
    if rc != ffi::SQLITE_OK || h.is_null() {
        Err(UNAVAILABLE)
    } else {
        Ok(h)
    }
}
fn journal_handle(db: *mut ffi::sqlite3) -> Result<Option<HANDLE>, AccessError> {
    let mut file: *mut ffi::sqlite3_file = null_mut();
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db,
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_JOURNAL_POINTER,
            (&mut file as *mut *mut ffi::sqlite3_file).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(UNAVAILABLE);
    }
    let Some(file) = NonNull::new(file) else {
        return Ok(None);
    };
    let methods = unsafe { file.as_ref().pMethods };
    let Some(methods) = (unsafe { methods.as_ref() }) else {
        return Ok(None);
    };
    let control = methods.xFileControl.ok_or(UNAVAILABLE)?;
    let mut h: HANDLE = null_mut();
    let rc = unsafe {
        control(
            file.as_ptr(),
            ffi::SQLITE_FCNTL_WIN32_GET_HANDLE,
            (&mut h as *mut HANDLE).cast(),
        )
    };
    if rc != ffi::SQLITE_OK || h.is_null() {
        Err(UNAVAILABLE)
    } else {
        Ok(Some(h))
    }
}

/// Classify the actual main VFS file before any writable SQL may cause recovery.
/// Only the deliberately fresh empty file and recognized ordinary v1 can use the
/// existing unretained route without a positive private-custody check.
pub(crate) fn ordinary_version(db: *mut ffi::sqlite3, fresh: bool) -> Result<bool, AccessError> {
    let mut ptr: *mut ffi::sqlite3_file = null_mut();
    let rc = unsafe {
        ffi::sqlite3_file_control(
            db,
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_FILE_POINTER,
            (&mut ptr as *mut *mut ffi::sqlite3_file).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(UNAVAILABLE);
    }
    let f = NonNull::new(ptr).ok_or(UNAVAILABLE)?;
    let methods = unsafe { f.as_ref().pMethods.as_ref() }.ok_or(UNAVAILABLE)?;
    let mut n = 0;
    if unsafe { methods.xFileSize.ok_or(UNAVAILABLE)?(ptr, &mut n) } != ffi::SQLITE_OK {
        return Err(UNAVAILABLE);
    }
    if n == 0 && fresh {
        return Ok(true);
    }
    let mut h = [0u8; 100];
    if n < 100
        || unsafe { methods.xRead.ok_or(UNAVAILABLE)?(ptr, h.as_mut_ptr().cast(), 100, 0) }
            != ffi::SQLITE_OK
        || &h[..16] != b"SQLite format 3\0"
        || h[18..20] != [1, 1]
        || h[68..72] != 0x4b504e54u32.to_be_bytes()
    {
        return Err(UNAVAILABLE);
    }
    match h[60..64] {
        [0, 0, 0, 1] => Ok(true),
        [0, 0, 0, 2] => Ok(false),
        _ => Err(UNAVAILABLE),
    }
}

fn wide(path: &Path) -> Result<Vec<u16>, AccessError> {
    use std::os::windows::ffi::OsStrExt;
    let mut name: Vec<_> = path.as_os_str().encode_wide().collect();
    if name.contains(&0) {
        return Err(UNAVAILABLE);
    }
    name.push(0);
    Ok(name)
}
fn descriptor(user: &User, directory: bool) -> Result<LocalDescriptor, AccessError> {
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    let mut sid = null_mut();
    if unsafe { ConvertSidToStringSidW(user.sid(), &mut sid) } == 0 {
        return Err(UNAVAILABLE);
    }
    let _string = LocalDescriptor(sid.cast());
    let length = (0..192)
        .find(|i| unsafe { *sid.add(*i) == 0 })
        .ok_or(UNAVAILABLE)?;
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(sid, length) })
        .map_err(|_| UNAVAILABLE)?;
    let flags = if directory { "OICI" } else { "" };
    let sddl: Vec<u16> = format!("O:{sid}D:P(A;{flags};FA;;;{sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(UNAVAILABLE);
    }
    Ok(LocalDescriptor(descriptor))
}

fn create_private(path: &Path, user: &User, directory: bool) -> Result<(), AccessError> {
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Security::SECURITY_ATTRIBUTES,
        Storage::FileSystem::{CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL},
    };
    let descriptor = descriptor(user, directory)?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    let name = wide(path)?;
    if directory {
        if unsafe { CreateDirectoryW(name.as_ptr(), &attributes) } == 0 {
            return Err(UNAVAILABLE);
        }
    } else {
        let file = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        if file == INVALID_HANDLE_VALUE {
            return Err(UNAVAILABLE);
        }
        let file = unsafe { OwnedHandle::from_raw_handle(file) };
        owner_only(file.as_raw_handle(), user, false)?;
    }
    Ok(())
}
impl Custody {
    /// Stage an explicitly protected, empty marker and ledger. A failed stage
    /// cannot look like established provider history. Never replace a racing winner.
    pub(crate) fn initialize(&self, profile: &Path) -> Result<bool, AccessError> {
        if self.ledger.is_some() {
            return Ok(false);
        }
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let user = User::current()?;
        self.parent.verify(&user, true)?;
        self.profile.verify(&user, true)?;
        let staged = profile.join(format!(
            ".new-swiss-listing-access-{}",
            uuid::Uuid::new_v4()
        ));
        let staged_file = staged.join("request-budget.sqlite3");
        create_private(&staged, &user, true)?;
        let result = (|| {
            {
                let _directory = Object::pin(&staged, true, Some(&user))?;
                create_private(&staged_file, &user, false)?;
                let _file = Object::pin(&staged_file, false, Some(&user))?;
            }
            let source = wide(&staged)?;
            let target = wide(&profile.join("swiss-listing-access"))?;
            if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } == 0 {
                return Err(UNAVAILABLE);
            }
            Ok(true)
        })();
        if result.is_err() {
            let _ = fs::remove_file(staged_file);
            let _ = fs::remove_dir(staged);
        }
        result
    }
}
