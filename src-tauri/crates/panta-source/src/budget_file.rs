#[cfg(target_os = "linux")]
pub(crate) mod linux;

use crate::AccessError;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;

pub(crate) fn path(profile: &Path) -> PathBuf {
    profile
        .join("swiss-listing-access")
        .join("request-budget.sqlite3")
}

#[cfg(unix)]
fn identity(path: &Path, directory: bool, private: bool) -> Result<[u8; 16], AccessError> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if (directory && !m.is_dir())
        || (!directory && (!m.is_file() || m.nlink() != 1))
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & if private { 0o077 } else { 0o022 } != 0
    {
        return Err(UNAVAILABLE);
    }
    let mut id = [0; 16];
    id[..8].copy_from_slice(&m.dev().to_be_bytes());
    id[8..].copy_from_slice(&m.ino().to_be_bytes());
    Ok(id)
}

#[cfg(windows)]
fn identity(path: &Path, directory: bool, _: bool) -> Result<[u8; 16], AccessError> {
    windows_object(path, directory, true, None).map(|(_, identity)| identity)
}

#[cfg(windows)]
fn windows_object(
    path: &Path,
    directory: bool,
    share_delete: bool,
    access: Option<u32>,
) -> Result<(fs::File, [u8; 16]), AccessError> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let share =
        FILE_SHARE_READ | FILE_SHARE_WRITE | if share_delete { FILE_SHARE_DELETE } else { 0 };
    let mut options = fs::OpenOptions::new();
    match access {
        Some(access) => options.access_mode(access),
        None => options.read(true),
    };
    let file = options
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    let identity = windows_handle_identity(file.as_raw_handle(), directory)?;
    Ok((file, identity))
}

#[cfg(windows)]
fn windows_review_directory(
    path: &Path,
    share_delete: bool,
) -> Result<(fs::File, [u8; 16]), AccessError> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, FILE_TRAVERSE};

    // Attribute access alone does not participate in the delete share check.
    // Traversal adds participating access without requiring directory listing.
    windows_object(
        path,
        true,
        share_delete,
        Some(FILE_READ_ATTRIBUTES | FILE_TRAVERSE),
    )
}

#[cfg(windows)]
fn windows_handle_identity(
    handle: std::os::windows::io::RawHandle,
    directory: bool,
) -> Result<[u8; 16], AccessError> {
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_TYPE_DISK, GetFileInformationByHandle, GetFileType,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The local handle pins the inspected filesystem object until both calls finish.
    let ok = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK && GetFileInformationByHandle(handle, &mut info) != 0
    };
    if !ok
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
        || (info.nFileIndexHigh == 0 && info.nFileIndexLow == 0)
    {
        return Err(UNAVAILABLE);
    }
    let mut id = [0; 16];
    id[4..8].copy_from_slice(&info.dwVolumeSerialNumber.to_be_bytes());
    id[8..12].copy_from_slice(&info.nFileIndexHigh.to_be_bytes());
    id[12..].copy_from_slice(&info.nFileIndexLow.to_be_bytes());
    Ok(id)
}

#[cfg(windows)]
pub(crate) mod windows;

#[cfg(windows)]
pub(crate) struct WindowsReviewRoot {
    canonical: PathBuf,
    ancestry: Vec<WindowsReviewAncestor>,
}

#[cfg(windows)]
struct WindowsReviewAncestor {
    identity: [u8; 16],
    _witness: fs::File,
}

#[cfg(windows)]
pub(crate) struct WindowsReviewGuard {
    pub(crate) path: PathBuf,
    _ancestry: Vec<fs::File>,
}

#[cfg(windows)]
impl WindowsReviewRoot {
    pub(crate) fn pin(profile: &Path) -> Result<Self, AccessError> {
        let (_profile, original) = windows_object(profile, true, true, None)?;
        // Resolve inherited junctions once and witness every physical ancestor.
        let canonical = fs::canonicalize(profile).map_err(|_| UNAVAILABLE)?;
        let mut guards = Vec::new();
        let mut ancestry = Vec::new();
        for part in Self::canonical_ancestry(&canonical) {
            let (guard, current) = windows_review_directory(part, false)?;
            let (_witness, identity) = windows_review_directory(part, true)?;
            if identity != current {
                return Err(UNAVAILABLE);
            }
            guards.push(guard);
            ancestry.push(WindowsReviewAncestor { identity, _witness });
        }
        if ancestry.last().map(|ancestor| ancestor.identity) != Some(original)
            || fs::canonicalize(profile).map_err(|_| UNAVAILABLE)? != canonical
            || profile_identity(profile)? != original
        {
            return Err(UNAVAILABLE);
        }
        Ok(Self {
            canonical,
            ancestry,
        })
    }

    fn canonical_ancestry(path: &Path) -> Vec<&Path> {
        let mut ancestry: Vec<_> = path.ancestors().filter(|part| part.has_root()).collect();
        ancestry.reverse();
        ancestry
    }

    pub(crate) fn guard(&self, profile: &Path) -> Result<WindowsReviewGuard, AccessError> {
        if fs::canonicalize(profile).map_err(|_| UNAVAILABLE)? != self.canonical {
            return Err(UNAVAILABLE);
        }
        let ancestry = Self::canonical_ancestry(&self.canonical)
            .into_iter()
            .zip(&self.ancestry)
            .map(|(part, ancestor)| {
                let (held, current) = windows_review_directory(part, false)?;
                if current != ancestor.identity {
                    return Err(UNAVAILABLE);
                }
                Ok(held)
            })
            .collect::<Result<_, _>>()?;
        let original = self.ancestry.last().ok_or(UNAVAILABLE)?.identity;
        if fs::canonicalize(profile).map_err(|_| UNAVAILABLE)? != self.canonical
            || profile_identity(profile)? != original
        {
            return Err(UNAVAILABLE);
        }
        Ok(WindowsReviewGuard {
            path: self.canonical.clone(),
            _ancestry: ancestry,
        })
    }
}

#[cfg(windows)]
impl WindowsReviewGuard {
    pub(crate) fn prepare_history(&self) -> Result<(fs::File, fs::File, bool), AccessError> {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };

        let profile = self._ancestry.last().ok_or(UNAVAILABLE)?;
        let Some(directory) = windows_directory_create::create_provider_directory(profile)? else {
            return self
                .hold_history()
                .map(|(directory, leaf)| (directory, leaf, false));
        };
        let provider = self.path.join("swiss-listing-access");
        if identity(&provider, true, true)?
            != windows_handle_identity(directory.as_raw_handle(), true)?
        {
            return Err(UNAVAILABLE);
        }
        let leaf = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path(&self.path))
            .map_err(|_| UNAVAILABLE)?;
        windows_handle_identity(leaf.as_raw_handle(), false)?;
        Ok((directory, leaf, true))
    }

    pub(crate) fn hold_history(&self) -> Result<(fs::File, fs::File), AccessError> {
        let (directory, _) =
            windows_review_directory(&self.path.join("swiss-listing-access"), false)?;
        let (ledger, _) = windows_object(&path(&self.path), false, false, None)?;
        Ok((directory, ledger))
    }

    pub(crate) fn verify_open(
        &self,
        db: &rusqlite::Connection,
        ledger: &fs::File,
    ) -> Result<(), AccessError> {
        use rusqlite::ffi;
        use std::os::windows::io::{AsRawHandle, RawHandle};

        let mut actual: RawHandle = std::ptr::null_mut();
        let result = unsafe {
            ffi::sqlite3_file_control(
                db.handle(),
                c"main".as_ptr(),
                ffi::SQLITE_FCNTL_WIN32_GET_HANDLE,
                std::ptr::from_mut(&mut actual).cast(),
            )
        };
        if result != ffi::SQLITE_OK || actual.is_null() || db.is_readonly(rusqlite::MAIN_DB)? {
            return Err(UNAVAILABLE);
        }
        let actual = windows_handle_identity(actual, false)?;
        if actual != windows_handle_identity(ledger.as_raw_handle(), false)?
            || actual != identity(&path(&self.path), false, true)?
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

#[cfg(windows)]
mod windows_directory_create {
    use super::{AccessError, UNAVAILABLE, fs};
    use std::{
        ffi::c_void,
        os::windows::io::{AsRawHandle, FromRawHandle},
    };
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_NORMAL, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FILE_TRAVERSE,
        },
    };

    // The Native API returns the created directory's own handle. Win32's
    // CreateDirectoryW returns only a status and would require a second lookup.
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        buffer: *mut u16,
    }

    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root_directory: HANDLE,
        object_name: *mut UnicodeString,
        attributes: u32,
        security_descriptor: *mut c_void,
        security_quality_of_service: *mut c_void,
    }

    #[repr(C)]
    struct IoStatusBlock {
        // The native first field is a union of NTSTATUS and a pointer.
        status_or_pointer: usize,
        information: usize,
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtCreateFile(
            handle: *mut HANDLE,
            desired_access: u32,
            object_attributes: *mut ObjectAttributes,
            io_status: *mut IoStatusBlock,
            allocation_size: *mut i64,
            file_attributes: u32,
            share_access: u32,
            create_disposition: u32,
            create_options: u32,
            ea_buffer: *mut c_void,
            ea_length: u32,
        ) -> i32;
    }

    const STATUS_SUCCESS: i32 = 0;
    const STATUS_OBJECT_NAME_COLLISION: i32 = 0xc000_0035_u32 as i32;
    const OBJ_CASE_INSENSITIVE: u32 = 0x40;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const FILE_CREATE: u32 = 2;
    const FILE_CREATED: usize = 2;
    const FILE_DIRECTORY_FILE: u32 = 0x1;
    const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;
    const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    pub(super) fn create_provider_directory(
        profile: &fs::File,
    ) -> Result<Option<fs::File>, AccessError> {
        let mut encoded: Vec<_> = "swiss-listing-access".encode_utf16().collect();
        let bytes =
            u16::try_from(std::mem::size_of_val(encoded.as_slice())).map_err(|_| UNAVAILABLE)?;
        let mut name = UnicodeString {
            length: bytes,
            maximum_length: bytes,
            buffer: encoded.as_mut_ptr(),
        };
        let mut attributes = ObjectAttributes {
            length: std::mem::size_of::<ObjectAttributes>() as u32,
            root_directory: profile.as_raw_handle(),
            object_name: &mut name,
            attributes: OBJ_CASE_INSENSITIVE,
            security_descriptor: std::ptr::null_mut(),
            security_quality_of_service: std::ptr::null_mut(),
        };
        let mut result = IoStatusBlock {
            status_or_pointer: 0,
            information: 0,
        };
        let mut handle = std::ptr::null_mut();
        // All pointers refer to live local values during the synchronous call.
        // The fixed single component is relative to the held profile handle.
        let status = unsafe {
            NtCreateFile(
                &mut handle,
                FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                &mut attributes,
                &mut result,
                std::ptr::null_mut(),
                FILE_ATTRIBUTE_NORMAL,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                FILE_CREATE,
                FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
                0,
            )
        };
        let opened = (!handle.is_null() && handle != INVALID_HANDLE_VALUE)
            .then(|| unsafe { fs::File::from_raw_handle(handle) });
        match (status, result.information, opened) {
            (STATUS_SUCCESS, FILE_CREATED, Some(directory)) => Ok(Some(directory)),
            (STATUS_OBJECT_NAME_COLLISION, _, None) => Ok(None),
            _ => Err(UNAVAILABLE),
        }
    }
}

/// On Windows the guard pins the actual app-local ancestry and joins SQLite's live
/// handles. Unix retains the budget's existing owner, permission and identity checks.
pub(crate) struct OperationCustody {
    #[cfg(windows)]
    private: Option<windows::Custody>,
}
impl OperationCustody {
    pub(crate) fn begin(
        db: &rusqlite::Connection,
        profile: &Path,
        retained: bool,
        fresh: bool,
    ) -> Result<Self, AccessError> {
        #[cfg(windows)]
        {
            let raw = unsafe { db.handle() };
            let private = if retained || !windows::ordinary_version(raw, fresh)? {
                let guard = windows::Custody::inspect(profile)?;
                guard.verify(raw, false)?;
                Some(guard)
            } else {
                None
            };
            Ok(Self { private })
        }
        #[cfg(unix)]
        {
            let _ = (db, profile, retained, fresh);
            Ok(Self {})
        }
    }
    pub(crate) fn require_private(&self) -> Result<(), AccessError> {
        #[cfg(windows)]
        if self.private.is_none() {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
    pub(crate) fn verify(
        &self,
        db: &rusqlite::Connection,
        written: bool,
    ) -> Result<(), AccessError> {
        #[cfg(windows)]
        if let Some(guard) = &self.private {
            guard.verify(unsafe { db.handle() }, written)?;
        }
        #[cfg(unix)]
        let _ = (db, written);
        Ok(())
    }
}

/// Retained budget mutations require the qualified platform custody.
#[cfg(any(not(windows), test))]
pub(crate) fn require_retention_custody() -> Result<(), AccessError> {
    if cfg!(target_os = "linux") {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

/// No supported target can bind DELETE-mode journal finalization through commit.
#[cfg(not(target_os = "linux"))]
pub(crate) fn require_guarded_journal_writer() -> Result<(), AccessError> {
    Err(UNAVAILABLE)
}

pub(crate) fn profile_identity(profile: &Path) -> Result<[u8; 16], AccessError> {
    identity(profile, true, false)
}

/// Absence is established only by a missing provider directory under the real profile.
/// A surviving directory with a missing ledger cannot establish a fresh budget.
pub(crate) fn binding(profile: &Path) -> Result<Option<[u8; 32]>, AccessError> {
    let root = identity(profile, true, false)?;
    let directory = profile.join("swiss-listing-access");
    if let Err(e) = fs::symlink_metadata(&directory) {
        return if e.kind() == ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(UNAVAILABLE)
        };
    }
    let dir = identity(&directory, true, true)?;
    let file = identity(&path(profile), false, true)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let side = directory.join(format!("request-budget.sqlite3{suffix}"));
        match fs::symlink_metadata(&side) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(_) if suffix == "-journal" => {
                identity(&side, false, true)?;
            }
            _ => return Err(UNAVAILABLE),
        }
    }
    Ok(Some(
        Sha256::new()
            .chain_update(root)
            .chain_update(dir)
            .chain_update(file)
            .finalize()
            .into(),
    ))
}

#[cfg(all(test, windows))]
mod windows_ordinary_tests {
    use super::*;
    use crate::budget::Budget;

    #[test]
    fn windows_first_creation_holds_the_published_directory_and_an_existing_name_cannot_recreate_it()
     {
        use std::os::windows::io::AsRawHandle;

        let profile = tempfile::tempdir().unwrap();
        let root = WindowsReviewRoot::pin(profile.path()).unwrap();
        let guard = root.guard(profile.path()).unwrap();
        let (directory, leaf, created) = guard.prepare_history().unwrap();
        let provider = profile.path().join("swiss-listing-access");
        let moved = profile.path().join("moved-provider");
        assert!(created);
        assert_eq!(
            windows_handle_identity(directory.as_raw_handle(), true).unwrap(),
            identity(&provider, true, true).unwrap()
        );
        assert_eq!(fs::read_dir(profile.path()).unwrap().count(), 1);
        assert!(fs::rename(&provider, &moved).is_err());

        let (_, _, created_again) = guard.prepare_history().unwrap();
        assert!(!created_again);
        assert_eq!(fs::read_dir(&provider).unwrap().count(), 1);
        drop(leaf);
        drop(directory);
        drop(guard);
        fs::rename(&provider, &moved).unwrap();
        fs::create_dir(&provider).unwrap();
        let guard = root.guard(profile.path()).unwrap();
        assert!(matches!(
            guard.prepare_history(),
            Err(AccessError::LocalStateUnavailable)
        ));
        assert_eq!(fs::read_dir(provider).unwrap().count(), 0);
    }

    #[test]
    fn windows_operation_excludes_renames_until_its_ancestor_profile_and_history_guards_close() {
        let fixture = tempfile::tempdir().unwrap();
        let ancestor = fixture.path().join("ancestor");
        let profile = ancestor.join("profile");
        let provider = profile.join("swiss-listing-access");
        let moved_provider = profile.join("moved-provider");
        let parked_profile = fixture.path().join("parked-profile");
        let moved_empty_ancestor = fixture.path().join("moved-empty-ancestor");
        let moved_full_ancestor = fixture.path().join("moved-ancestor-with-profile");
        fs::create_dir_all(&profile).unwrap();
        drop(Budget::open(&profile).unwrap());
        let witness = WindowsReviewRoot::pin(&profile).unwrap();
        let operation = witness.guard(&profile).unwrap();
        let history = operation.hold_history().unwrap();
        let original_ancestor = profile_identity(&ancestor).unwrap();
        let original = binding(&profile).unwrap().unwrap();

        assert!(fs::rename(&ancestor, &moved_empty_ancestor).is_err());
        assert!(fs::rename(&profile, &parked_profile).is_err());
        assert!(fs::rename(&provider, &moved_provider).is_err());
        for (path, target) in [
            (&ancestor, &moved_empty_ancestor),
            (&profile, &parked_profile),
            (&provider, &moved_provider),
        ] {
            assert!(path.is_dir());
            assert!(!target.exists());
        }
        assert_eq!(binding(&profile).unwrap(), Some(original));
        drop(history);
        drop(operation);

        fs::rename(&provider, &moved_provider).unwrap();
        assert!(!provider.exists());
        fs::rename(&moved_provider, &provider).unwrap();
        fs::rename(&profile, &parked_profile).unwrap();
        assert!(!profile.exists());
        assert_eq!(binding(&parked_profile).unwrap(), Some(original));
        fs::rename(&ancestor, &moved_empty_ancestor).unwrap();
        assert!(!ancestor.exists());
        fs::rename(&moved_empty_ancestor, &ancestor).unwrap();
        fs::rename(&parked_profile, &profile).unwrap();
        assert_eq!(profile_identity(&ancestor).unwrap(), original_ancestor);
        assert_eq!(binding(&profile).unwrap(), Some(original));
        let operation = witness.guard(&profile).unwrap();
        drop(operation);
        drop(witness);

        fs::rename(&ancestor, &moved_full_ancestor).unwrap();
        assert!(!ancestor.exists());
        assert_eq!(
            binding(&moved_full_ancestor.join("profile")).unwrap(),
            Some(original)
        );
        fs::rename(&moved_full_ancestor, &ancestor).unwrap();
        assert_eq!(profile_identity(&ancestor).unwrap(), original_ancestor);
        assert_eq!(binding(&profile).unwrap(), Some(original));
    }
}
