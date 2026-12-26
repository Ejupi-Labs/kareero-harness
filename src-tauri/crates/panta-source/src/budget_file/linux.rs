//! Borrow only SQLite's already-open descriptors. Opening and closing a second
//! readable database file can release the connection's POSIX advisory locks.
use crate::AccessError;
use rusqlite::{Connection, OpenFlags, ffi};
#[cfg(test)]
use rustix::fd::BorrowedFd;
use rustix::{
    fd::{AsFd, AsRawFd, OwnedFd},
    fs::{
        AtFlags, CWD, FileType, Mode, OFlags, RenameFlags, Stat, fstat,
        inotify::{self, CreateFlags, ReadFlags, Reader, WatchFlags},
        mkdirat, open, openat, renameat_with, statat,
    },
    io::Errno,
};
#[cfg(test)]
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::ptr::null_mut;
use std::{
    ffi::{CStr, CString, c_void},
    mem::MaybeUninit,
    path::{Component, Path, PathBuf},
    ptr::NonNull,
};

const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;
const DIRECTORY: &CStr = c"swiss-listing-access";
const LEDGER: &CStr = c"request-budget.sqlite3";
const JOURNAL: &CStr = c"request-budget.sqlite3-journal";
#[cfg(test)]
const SOURCE: &CStr =
    c"2026-10-16 14:45:20 555e07ef33f69a0957d24d8e555b702464a131d6f1607f4c3c1e4551e8e6ca76";

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity(u64, u64);
impl From<private_sqlite::PrivateStoreUnavailable> for AccessError {
    fn from(_: private_sqlite::PrivateStoreUnavailable) -> Self {
        UNAVAILABLE
    }
}

fn checked(stat: Stat, kind: FileType, private: bool) -> Result<Identity, AccessError> {
    if stat.st_uid != rustix::process::geteuid().as_raw()
        || FileType::from_raw_mode(stat.st_mode) != kind
        || stat.st_mode & if private { 0o077 } else { 0o022 } != 0
        || (kind == FileType::RegularFile && stat.st_nlink != 1)
    {
        return Err(UNAVAILABLE);
    }
    Ok(Identity(stat.st_dev, stat.st_ino))
}
fn child(dir: &OwnedFd, name: &CStr) -> Result<Option<Stat>, AccessError> {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(stat)),
        Err(Errno::NOENT) => Ok(None),
        Err(_) => Err(UNAVAILABLE),
    }
}

struct CreationWatch {
    events: OwnedFd,
    watch: i32,
}

impl CreationWatch {
    fn new(profile: &OwnedFd) -> Result<Self, AccessError> {
        let events =
            inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).map_err(|_| UNAVAILABLE)?;
        let watch = inotify::add_watch(
            &events,
            format!("/proc/self/fd/{}", profile.as_raw_fd()),
            WatchFlags::ONLYDIR
                | WatchFlags::CREATE
                | WatchFlags::DELETE
                | WatchFlags::MOVED_FROM
                | WatchFlags::MOVED_TO
                | WatchFlags::MOVE_SELF
                | WatchFlags::DELETE_SELF,
        )
        .map_err(|_| UNAVAILABLE)?;
        Ok(Self { events, watch })
    }

    fn drain(
        &self,
        mut observe: impl FnMut(&CStr, ReadFlags, u32) -> Result<(), AccessError>,
    ) -> Result<(), AccessError> {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = Reader::new(&self.events, &mut buffer);
        for _ in 0..1024 {
            match reader.next() {
                Err(Errno::AGAIN) => return Ok(()),
                Err(Errno::INTR) => continue,
                Err(_) => return Err(UNAVAILABLE),
                Ok(event) if event.wd() == self.watch => {
                    // Overflow, watch loss, unmount and parent movement do not name a child.
                    let name = event.file_name().ok_or(UNAVAILABLE)?;
                    observe(name, event.events(), event.cookie())?;
                }
                Ok(_) => return Err(UNAVAILABLE),
            }
        }
        Err(UNAVAILABLE)
    }

    fn verify_created(&self, stage: &CStr) -> Result<(), AccessError> {
        let mut seen = false;
        self.drain(|name, events, cookie| {
            if name == stage {
                if seen || events != (ReadFlags::CREATE | ReadFlags::ISDIR) || cookie != 0 {
                    return Err(UNAVAILABLE);
                }
                seen = true;
            }
            Ok(())
        })?;
        if !seen {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    fn verify_publication(
        &self,
        stage: &CStr,
        published: bool,
    ) -> Result<Option<u32>, AccessError> {
        let mut moved_from = None;
        let mut moved_to = false;
        self.drain(|name, events, cookie| {
            if name == stage {
                if !published
                    || moved_from.is_some()
                    || cookie == 0
                    || events != (ReadFlags::MOVED_FROM | ReadFlags::ISDIR)
                {
                    return Err(UNAVAILABLE);
                }
                moved_from = Some(cookie);
            } else if name == DIRECTORY && moved_from.is_some() {
                if moved_to
                    || moved_from != Some(cookie)
                    || events != (ReadFlags::MOVED_TO | ReadFlags::ISDIR)
                {
                    return Err(UNAVAILABLE);
                }
                moved_to = true;
            }
            Ok(())
        })?;
        if published != moved_to {
            return Err(UNAVAILABLE);
        }
        Ok(moved_from)
    }
}

mod protected;
pub(crate) use protected::{HistoryLayout, ProtectedHistory, ProviderDirectoryGuard, layout};

pub(crate) struct ReviewRoot {
    ancestry: Vec<OwnedFd>,
    identity: Identity,
    protected_review: Option<protected::ReviewWitness>,
}

impl ReviewRoot {
    pub(crate) fn pin(profile: &Path) -> Result<Self, AccessError> {
        let ancestry = Self::open_ancestry(profile)?;
        let root = ancestry.last().ok_or(UNAVAILABLE)?;
        let identity = checked(
            fstat(root).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            false,
        )?;
        let held = Self {
            ancestry,
            identity,
            protected_review: None,
        };
        held.verify(profile)?;
        Ok(held)
    }

    fn open_ancestry(profile: &Path) -> Result<Vec<OwnedFd>, AccessError> {
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut parts = profile.components();
        if parts.next() != Some(Component::RootDir) {
            return Err(UNAVAILABLE);
        }
        let mut ancestry = vec![open("/", flags, Mode::empty()).map_err(|_| UNAVAILABLE)?];
        for component in parts {
            let Component::Normal(name) = component else {
                return Err(UNAVAILABLE);
            };
            let held = ancestry.last().ok_or(UNAVAILABLE)?;
            ancestry.push(openat(held, name, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?);
        }
        Ok(ancestry)
    }

    fn root(&self) -> Result<&OwnedFd, AccessError> {
        self.ancestry.last().ok_or(UNAVAILABLE)
    }

    pub(crate) fn verify(&self, profile: &Path) -> Result<(), AccessError> {
        self.verify_ancestry(profile, |_, _| Ok(true))
    }

    fn verify_ancestry(
        &self,
        profile: &Path,
        same_mount: impl Fn(&OwnedFd, &OwnedFd) -> Result<bool, AccessError>,
    ) -> Result<(), AccessError> {
        let named = Self::open_ancestry(profile)?;
        if named.len() != self.ancestry.len() {
            return Err(UNAVAILABLE);
        }
        for (original, current) in self.ancestry.iter().zip(&named) {
            let original_identity = fstat(original).map_err(|_| UNAVAILABLE)?;
            let current_identity = fstat(current).map_err(|_| UNAVAILABLE)?;
            if (original_identity.st_dev, original_identity.st_ino)
                != (current_identity.st_dev, current_identity.st_ino)
                || !same_mount(original, current)?
            {
                return Err(UNAVAILABLE);
            }
        }
        let root = fstat(named.last().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
        if checked(root, FileType::Directory, false)? != self.identity {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    pub(crate) fn verify_ordinary_layout(&self, profile: &Path) -> Result<(), AccessError> {
        self.verify(profile)?;
        let root = self.root()?;
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let held = openat(root, DIRECTORY, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?;
        if !protected::is_ordinary(root, &held)? {
            return Err(UNAVAILABLE);
        }
        self.verify(profile)
    }

    fn verify_descriptor_path(&self) -> Result<(), AccessError> {
        let descriptor_path = format!("/proc/self/fd/{}", self.root()?.as_raw_fd());
        let rooted =
            statat(CWD, descriptor_path.as_str(), AtFlags::empty()).map_err(|_| UNAVAILABLE)?;
        if checked(rooted, FileType::Directory, false)? != self.identity {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    fn open_directory(
        &self,
        profile: &Path,
        create: bool,
        after_creation: impl FnOnce(&CStr, &OwnedFd),
        after_stage: impl FnOnce(&CStr),
    ) -> Result<(OwnedFd, bool), AccessError> {
        let root = self.root()?;
        if create
            && child(root, DIRECTORY)?.is_none()
            && let Some((directory, _)) =
                self.publish_directory(profile, after_creation, after_stage, |_| Ok(()))?
        {
            return Ok((directory, true));
        }
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let directory = openat(root, DIRECTORY, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?;
        Ok((directory, false))
    }

    fn publish_directory(
        &self,
        profile: &Path,
        after_creation: impl FnOnce(&CStr, &OwnedFd),
        after_stage: impl FnOnce(&CStr),
        before_publication: impl FnOnce(&OwnedFd) -> Result<(), AccessError>,
    ) -> Result<Option<(OwnedFd, u32)>, AccessError> {
        let root = self.root()?;
        let stage = CString::new(format!(
            ".new-swiss-listing-access-{}",
            uuid::Uuid::new_v4().simple()
        ))
        .map_err(|_| UNAVAILABLE)?;
        let creation = CreationWatch::new(root)?;
        mkdirat(root, stage.as_c_str(), Mode::RUSR | Mode::WUSR | Mode::XUSR)
            .map_err(|_| UNAVAILABLE)?;
        after_creation(&stage, &creation.events);
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let held = openat(root, stage.as_c_str(), flags, Mode::empty()).map_err(|_| UNAVAILABLE)?;
        creation.verify_created(&stage)?;
        let actual = checked(
            fstat(&held).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            true,
        )?;
        let require_name = |name| {
            let named = child(root, name)?.ok_or(UNAVAILABLE)?;
            if checked(named, FileType::Directory, true)? != actual {
                return Err(UNAVAILABLE);
            }
            Ok(())
        };
        after_stage(&stage);
        require_name(stage.as_c_str())?;
        self.verify(profile)?;
        before_publication(&held)?;
        match renameat_with(
            root,
            stage.as_c_str(),
            root,
            DIRECTORY,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => {
                let cookie = creation
                    .verify_publication(&stage, true)?
                    .ok_or(UNAVAILABLE)?;
                require_name(DIRECTORY)?;
                Ok(Some((held, cookie)))
            }
            Err(Errno::EXIST) => {
                // A losing stage has no ledger. Leave its private marker in
                // place because unlink does not bind the entry to the held fd.
                creation.verify_publication(&stage, false)?;
                require_name(stage.as_c_str())?;
                Ok(None)
            }
            Err(_) => Err(UNAVAILABLE),
        }
    }

    pub(crate) fn open(
        &self,
        profile: &Path,
        expected: Option<[u8; 32]>,
        before_use: impl FnOnce(),
        after_creation: impl FnOnce(&CStr, &OwnedFd),
        after_stage: impl FnOnce(&CStr),
        after_leaf: impl FnOnce(),
    ) -> Result<OrdinaryOpening, AccessError> {
        let prior = super::binding(profile)?;
        if expected.is_some() && prior != expected {
            return Err(UNAVAILABLE);
        }
        self.verify(profile)?;
        before_use();
        self.verify(profile)?;
        self.verify_descriptor_path()?;

        let (directory, fresh) =
            self.open_directory(profile, prior.is_none(), after_creation, after_stage)?;
        protected::require_ordinary_names(&directory)?;
        let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let provider = checked(
            fstat(&directory).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            true,
        )?;
        let created = if fresh {
            Some(
                openat(
                    &directory,
                    LEDGER,
                    OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC,
                    Mode::RUSR | Mode::WUSR,
                )
                .map_err(|_| UNAVAILABLE)?,
            )
        } else {
            None
        };
        let leaf = openat(&directory, LEDGER, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?;
        let file = checked(
            fstat(&leaf).map_err(|_| UNAVAILABLE)?,
            FileType::RegularFile,
            true,
        )?;
        if let Some(created) = created
            && checked(
                fstat(&created).map_err(|_| UNAVAILABLE)?,
                FileType::RegularFile,
                true,
            )? != file
        {
            return Err(UNAVAILABLE);
        }

        let mut digest = Sha256::new();
        for Identity(device, inode) in [self.identity, provider, file] {
            digest.update(device.to_be_bytes());
            digest.update(inode.to_be_bytes());
        }
        let binding = digest.finalize().into();
        if prior.is_some_and(|prior| prior != binding) || super::binding(profile)? != Some(binding)
        {
            return Err(UNAVAILABLE);
        }
        after_leaf();
        protected::require_ordinary_names(&directory)?;
        let name = format!("kareero-ordinary-budget-{}", uuid::Uuid::new_v4().simple());
        let native_name = CString::new(name.as_str()).map_err(|_| UNAVAILABLE)?;
        let mut raw = std::ptr::null_mut();
        let status = unsafe {
            kareero_sqlite_ordinary_budget_register(
                native_name.as_ptr(),
                directory.as_raw_fd(),
                leaf.as_raw_fd(),
                &mut raw,
            )
        };
        if status != ffi::SQLITE_OK {
            return Err(UNAVAILABLE);
        }
        let custody = OrdinaryBudgetCustody {
            registered: NonNull::new(raw).ok_or(UNAVAILABLE)?,
            directory,
            _leaf: leaf,
        };
        let entry = format!(
            "/proc/self/fd/{}/request-budget.sqlite3",
            custody.directory.as_raw_fd()
        );
        let db = Connection::open_with_flags_and_vfs(
            entry,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_PRIVATE_CACHE,
            name.as_str(),
        )?;
        self.verify_ordinary_layout(profile)?;
        protected::require_ordinary_names(&custody.directory)?;
        if super::binding(profile)? != Some(binding) {
            return Err(UNAVAILABLE);
        }
        Ok(OrdinaryOpening {
            db,
            custody,
            binding,
            fresh,
        })
    }
}

pub(crate) struct OrdinaryOpening {
    pub(crate) db: Connection,
    pub(crate) custody: OrdinaryBudgetCustody,
    pub(crate) binding: [u8; 32],
    pub(crate) fresh: bool,
}

pub(crate) struct OrdinaryBudgetCustody {
    registered: NonNull<c_void>,
    directory: OwnedFd,
    _leaf: OwnedFd,
}

// Used with its single SQLite connection. Moving the registration does not
// move the C allocation or the held descriptors.
unsafe impl Send for OrdinaryBudgetCustody {}

impl Drop for OrdinaryBudgetCustody {
    fn drop(&mut self) {
        unsafe { kareero_sqlite_ordinary_budget_release(self.registered.as_ptr()) }
    }
}

unsafe extern "C" {
    fn kareero_sqlite_ordinary_budget_register(
        name: *const std::ffi::c_char,
        directory: i32,
        leaf: i32,
        out: *mut *mut c_void,
    ) -> i32;
    fn kareero_sqlite_ordinary_budget_release(registration: *mut c_void);
}

#[cfg(test)]
#[derive(Deserialize)]
struct Report {
    h: i32,
    vfs: String,
}
#[cfg(test)]
struct SqliteString(*mut std::ffi::c_char);
#[cfg(test)]
impl Drop for SqliteString {
    fn drop(&mut self) {
        unsafe {
            ffi::sqlite3_free(self.0.cast());
        }
    }
}

/// SQLite 3.54.1's documented FILESTAT control reports the owned fd of the Unix
/// VFS currently serving this object. Another VFS or a build lacking the option
/// supplies no evidence. The fd is borrowed inside this call and never closed.
#[cfg(test)]
fn actual_file(db: &Connection, journal: bool) -> Result<Option<Identity>, AccessError> {
    let sqlite = unsafe { db.handle() };
    if unsafe { CStr::from_ptr(ffi::sqlite3_sourceid()) } != SOURCE {
        return Err(UNAVAILABLE);
    }
    let mut file: *mut ffi::sqlite3_file = null_mut();
    let op = if journal {
        ffi::SQLITE_FCNTL_JOURNAL_POINTER
    } else {
        ffi::SQLITE_FCNTL_FILE_POINTER
    };
    let rc = unsafe {
        ffi::sqlite3_file_control(
            sqlite,
            c"main".as_ptr(),
            op,
            (&mut file as *mut *mut ffi::sqlite3_file).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(UNAVAILABLE);
    }
    let Some(file) = NonNull::new(file) else {
        return if journal { Ok(None) } else { Err(UNAVAILABLE) };
    };
    let methods = unsafe { file.as_ref().pMethods.as_ref() };
    let Some(methods) = methods else {
        return if journal { Ok(None) } else { Err(UNAVAILABLE) };
    };
    let control = methods.xFileControl.ok_or(UNAVAILABLE)?;
    let builder = NonNull::new(unsafe { ffi::sqlite3_str_new(sqlite) }).ok_or(UNAVAILABLE)?;
    let rc = unsafe {
        control(
            file.as_ptr(),
            ffi::SQLITE_FCNTL_FILESTAT,
            builder.as_ptr().cast(),
        )
    };
    let bytes = unsafe { ffi::sqlite3_str_length(builder.as_ptr()) };
    let error = unsafe { ffi::sqlite3_str_errcode(builder.as_ptr()) };
    let payload = SqliteString(unsafe { ffi::sqlite3_str_finish(builder.as_ptr()) });
    if rc != ffi::SQLITE_OK
        || error != ffi::SQLITE_OK
        || !(1..=16_384).contains(&bytes)
        || payload.0.is_null()
    {
        return Err(UNAVAILABLE);
    }
    let raw = unsafe { std::slice::from_raw_parts(payload.0.cast::<u8>(), bytes as usize) };
    let report: Report = serde_json::from_slice(raw).map_err(|_| UNAVAILABLE)?;
    if report.h < 0 || report.vfs != "unix" {
        return Err(UNAVAILABLE);
    }
    let fd = unsafe { BorrowedFd::borrow_raw(report.h) };
    checked(
        fstat(fd).map_err(|_| UNAVAILABLE)?,
        FileType::RegularFile,
        true,
    )
    .map(Some)
}

pub(crate) struct HeldBudget {
    profile: PathBuf,
    root: OwnedFd,
    directory: OwnedFd,
    file: Identity,
    leaf: OwnedFd,
}
impl HeldBudget {
    pub(crate) fn pin(profile: &Path) -> Result<Self, AccessError> {
        let root = Self::open_profile(profile)?;
        Self::from_profile(profile, root)
    }

    fn open_profile(profile: &Path) -> Result<OwnedFd, AccessError> {
        if !profile.is_absolute() {
            return Err(UNAVAILABLE);
        }
        open(
            profile,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| UNAVAILABLE)
    }

    fn from_profile(profile: &Path, root: OwnedFd) -> Result<Self, AccessError> {
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let directory = openat(&root, DIRECTORY, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?;
        let leaf = openat(
            &directory,
            LEDGER,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| UNAVAILABLE)?;
        let file = checked(
            fstat(&leaf).map_err(|_| UNAVAILABLE)?,
            FileType::RegularFile,
            true,
        )?;
        let held = Self {
            profile: profile.to_owned(),
            root,
            directory,
            file,
            leaf,
        };
        held.check_path()?;
        Ok(held)
    }
    pub(crate) fn read_original<T>(
        &self,
        expected: &[u8; 32],
        current: impl FnMut() -> bool,
        read: impl FnOnce(&Connection) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let root = checked(
            fstat(&self.root).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            false,
        )?;
        let directory = checked(
            fstat(&self.directory).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            true,
        )?;
        let mut digest = Sha256::new();
        for Identity(device, inode) in [root, directory, self.file] {
            digest.update(device.to_be_bytes());
            digest.update(inode.to_be_bytes());
        }
        let actual: [u8; 32] = digest.finalize().into();
        if &actual != expected {
            return Err(UNAVAILABLE);
        }
        let store = private_sqlite::PrivateStore {
            root_path: &self.profile,
            root: self.root.as_fd(),
            directory_name: DIRECTORY.to_str().map_err(|_| UNAVAILABLE)?,
            directory: self.directory.as_fd(),
            leaf_name: LEDGER.to_str().map_err(|_| UNAVAILABLE)?,
            leaf: self.leaf.as_fd(),
        };
        private_sqlite::read_snapshot(store, current, read)
    }
    fn check_path(&self) -> Result<(), AccessError> {
        protected::require_ordinary_names(&self.directory)?;
        let directory = FileType::Directory;
        if checked(
            fstat(&self.root).map_err(|_| UNAVAILABLE)?,
            directory,
            false,
        )? != checked(
            statat(CWD, &self.profile, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| UNAVAILABLE)?,
            directory,
            false,
        )? || checked(
            fstat(&self.directory).map_err(|_| UNAVAILABLE)?,
            directory,
            true,
        )? != checked(
            child(&self.root, DIRECTORY)?.ok_or(UNAVAILABLE)?,
            directory,
            true,
        )? || checked(
            child(&self.directory, LEDGER)?.ok_or(UNAVAILABLE)?,
            FileType::RegularFile,
            true,
        )? != self.file
            || child(&self.directory, c"request-budget.sqlite3-wal")?.is_some()
            || child(&self.directory, c"request-budget.sqlite3-shm")?.is_some()
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn verify_read(&self, db: &Connection) -> Result<(), AccessError> {
        self.check_path()?;
        if actual_file(db, false)? != Some(self.file)
            || actual_file(db, true)?.is_some()
            || child(&self.directory, JOURNAL)?.is_some()
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
    #[cfg(test)]
    fn verify_open_journal(&self, db: &Connection) -> Result<(), AccessError> {
        self.check_path()?;
        let named = checked(
            child(&self.directory, JOURNAL)?.ok_or(UNAVAILABLE)?,
            FileType::RegularFile,
            true,
        )?;
        if actual_file(db, false)? != Some(self.file) || actual_file(db, true)? != Some(named) {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budget;
    use rusqlite::TransactionBehavior;
    fn fixture() -> (tempfile::TempDir, Connection, HeldBudget) {
        let dir = tempfile::tempdir().unwrap();
        drop(Budget::open(dir.path()).unwrap());
        let held = HeldBudget::pin(dir.path()).unwrap();
        let db = Connection::open_with_flags(
            super::super::path(dir.path()),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        (dir, db, held)
    }
    #[test]
    #[ignore = "requires the qualified SQLite FILESTAT build"]
    fn qualified_read_binds_sqlites_actual_ledger_and_refuses_another_live_connection() {
        let (_first, a, first) = fixture();
        let (_second, b, second) = fixture();
        first.verify_read(&a).unwrap();
        second.verify_read(&b).unwrap();
        assert_eq!(first.verify_read(&b), Err(UNAVAILABLE));
        assert_eq!(second.verify_read(&a), Err(UNAVAILABLE));
    }
    #[test]
    #[ignore = "requires the qualified SQLite FILESTAT build"]
    fn qualified_journal_observation_joins_the_live_rollback_file_and_holds_passive_read() {
        let (dir, mut db, held) = fixture();
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute("UPDATE provider SET last_clock=7 WHERE singleton=1", [])
            .unwrap();
        assert!(
            dir.path()
                .join("swiss-listing-access/request-budget.sqlite3-journal")
                .is_file()
        );
        assert_eq!(held.verify_read(&tx), Err(UNAVAILABLE));
        held.verify_open_journal(&tx).unwrap();
        tx.rollback().unwrap();
        held.verify_read(&db).unwrap();
    }
    #[test]
    #[ignore = "requires the qualified SQLite FILESTAT build"]
    fn a_read_losing_private_directory_custody_withholds_its_computed_result() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, db, held) = fixture();
        held.verify_read(&db).unwrap();
        let directory = dir.path().join("swiss-listing-access");
        let permissions = std::fs::metadata(&directory).unwrap().permissions();
        let file = super::super::path(dir.path());
        let before = std::fs::read(&file).unwrap();
        let result = crate::budget::snapshot(dir.path(), |db, version| {
            assert_eq!(version, 1);
            let observations: i64 =
                db.query_row("SELECT count(*) FROM attempts", [], |r| r.get(0))?;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o750)).unwrap();
            Ok(observations)
        });
        std::fs::set_permissions(&directory, permissions).unwrap();
        assert_eq!(result, Err(UNAVAILABLE));
        assert_eq!(std::fs::read(file).unwrap(), before);
        held.verify_read(&db).unwrap();
    }
    #[test]
    #[ignore = "requires the default SQLite build without FILESTAT"]
    fn a_build_without_the_actual_file_control_keeps_existing_private_data_untouched() {
        let (dir, db, held) = fixture();
        let file = super::super::path(dir.path());
        let before = std::fs::read(&file).unwrap();
        assert_eq!(held.verify_read(&db), Err(UNAVAILABLE));
        assert_eq!(std::fs::read(file).unwrap(), before);
        assert!(
            std::fs::read_dir(dir.path().join("swiss-listing-access"))
                .unwrap()
                .count()
                == 1
        );
    }
}

#[test]
fn a_refused_goal_never_creates_a_fresh_budget_or_grants_transport() {
    use crate::{RetainedSearches, ReviewedBrief};
    let root = tempfile::tempdir().unwrap();
    let mut searches = RetainedSearches::new(root.path());
    let goal = uuid::Uuid::new_v4();
    let preview = searches
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                current.review_start(
                    ReviewedBrief::new("software engineer", None, None, false).unwrap(),
                    true,
                    1,
                )
            },
        )
        .unwrap()
        .unwrap();
    let charge = searches.with_current_goal(
        goal,
        |_, _| Err::<(), _>(AccessError::NoCurrentReview),
        |current| current.reserve_start(preview.consent, 1),
    );
    assert!(matches!(charge, Err(AccessError::NoCurrentReview)));
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

mod shelf_watch;
pub(crate) use shelf_watch::ShelfWatch;

#[cfg(test)]
mod ordinary_open_tests {
    use super::*;
    use crate::{
        AttemptKind, RetryDelay,
        budget::{Budget, Settlement},
    };
    use std::{fs, os::unix::fs::symlink};
    use uuid::Uuid;

    #[test]
    fn replacing_the_fresh_stage_before_its_first_pin_cannot_initialize_the_substitute() {
        use std::{
            ffi::OsStr,
            os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
        };

        let profile = tempfile::tempdir().unwrap();
        let retired = profile.path().join("original-directory");
        let mut substitute = None;
        let opened = Budget::open_review_after_creation(profile.path(), |name, _| {
            let stage = profile.path().join(OsStr::from_bytes(name.to_bytes()));
            fs::rename(&stage, &retired).unwrap();
            fs::DirBuilder::new().mode(0o700).create(&stage).unwrap();
            fs::write(stage.join("evidence"), b"synthetic replacement").unwrap();
            substitute = Some(stage);
        });
        assert!(matches!(opened, Err(AccessError::LocalStateUnavailable)));
        assert_eq!(fs::read_dir(retired).unwrap().count(), 0);
        let substitute = substitute.unwrap();
        assert_eq!(
            fs::read(substitute.join("evidence")).unwrap(),
            b"synthetic replacement"
        );
        assert_eq!(fs::read_dir(substitute).unwrap().count(), 1);
        assert!(!profile.path().join("swiss-listing-access").exists());
    }

    #[test]
    fn a_fresh_stage_without_its_creation_event_remains_uninitialized() {
        use rustix::fs::inotify::{ReadFlags, Reader};
        use std::{ffi::OsStr, mem::MaybeUninit, os::unix::ffi::OsStrExt};

        let profile = tempfile::tempdir().unwrap();
        let mut witnessed = None;
        let opened = Budget::open_review_after_creation(profile.path(), |name, events| {
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut reader = Reader::new(events, &mut buffer);
            let event = reader.next().unwrap();
            assert_eq!(event.file_name(), Some(name));
            assert_eq!(event.events(), ReadFlags::CREATE | ReadFlags::ISDIR);
            witnessed = Some(profile.path().join(OsStr::from_bytes(name.to_bytes())));
        });
        assert!(matches!(opened, Err(AccessError::LocalStateUnavailable)));
        assert_eq!(fs::read_dir(witnessed.unwrap()).unwrap().count(), 0);
        assert!(!profile.path().join("swiss-listing-access").exists());
    }

    #[test]
    fn exchanging_a_staged_provider_directory_neither_publishes_nor_initializes_the_substitute() {
        use std::{
            ffi::OsStr,
            os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
        };

        let profile = tempfile::tempdir().unwrap();
        let retired = profile.path().join("original-staging-directory");
        let mut replacement = None;
        let opened = Budget::open_review_after_stage(profile.path(), |name| {
            let path = profile.path().join(OsStr::from_bytes(name.to_bytes()));
            fs::rename(&path, &retired).unwrap();
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            fs::write(path.join("synthetic-evidence"), b"evidence").unwrap();
            replacement = Some(path);
        });
        assert!(matches!(opened, Err(AccessError::LocalStateUnavailable)));
        assert!(!profile.path().join("swiss-listing-access").exists());
        assert_eq!(fs::read_dir(retired).unwrap().count(), 0);
        let replacement = replacement.unwrap();
        assert_eq!(
            fs::read(replacement.join("synthetic-evidence")).unwrap(),
            b"evidence"
        );
        assert_eq!(fs::read_dir(replacement).unwrap().count(), 1);
    }

    #[test]
    fn independent_preview_openers_can_register_and_close_at_the_same_time() {
        use std::{sync::Barrier, thread};

        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        drop(Budget::open(first.path()).unwrap());
        drop(Budget::open(second.path()).unwrap());
        let start = Barrier::new(3);
        let stock = unsafe { ffi::sqlite3_vfs_find(std::ptr::null()) };
        thread::scope(|scope| {
            for profile in [first.path(), second.path()] {
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    for _ in 0..8 {
                        drop(Budget::open_review_after_leaf(profile, || ()).unwrap());
                    }
                });
            }
            start.wait();
        });
        assert_eq!(unsafe { ffi::sqlite3_vfs_find(std::ptr::null()) }, stock);
    }

    #[test]
    fn a_changed_regular_ledger_or_symlink_after_pinning_never_opens() {
        for link in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let substitute = tempfile::tempdir().unwrap();
            drop(Budget::open(profile.path()).unwrap());
            drop(Budget::open(substitute.path()).unwrap());
            let leaf = super::super::path(profile.path());
            let other = super::super::path(substitute.path());
            let saved = leaf.with_file_name("original-ledger");
            let before = fs::read(&other).unwrap();
            let opening = Budget::open_review_after_leaf(profile.path(), || {
                fs::rename(&leaf, &saved).unwrap();
                if link {
                    symlink(&other, &leaf).unwrap();
                } else {
                    fs::rename(&other, &leaf).unwrap();
                }
            });
            assert!(matches!(opening, Err(AccessError::LocalStateUnavailable)));
            assert!(saved.is_file());
            assert_eq!(fs::read(&leaf).unwrap(), before);
            if link {
                assert!(leaf.symlink_metadata().unwrap().is_symlink());
                assert_eq!(fs::read(other).unwrap(), before);
            }
            assert_eq!(fs::read_dir(leaf.parent().unwrap()).unwrap().count(), 2);
            fs::remove_file(&leaf).unwrap();
            fs::rename(saved, &leaf).unwrap();
            assert!(Budget::open_review_after_leaf(profile.path(), || ()).is_ok());
        }
    }

    #[test]
    fn reopening_an_ordinary_budget_keeps_the_older_writer_and_default_filesystem() {
        let profile = tempfile::tempdir().unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        let default = unsafe { ffi::sqlite3_vfs_find(std::ptr::null()) };
        assert!(!default.is_null());
        let mut earlier = Budget::open(profile.path()).unwrap();
        let consent = Uuid::new_v4();
        let brief = Uuid::new_v4();
        earlier
            .reserve(consent, brief, &[1; 32], AttemptKind::Initial, 1000)
            .unwrap();
        for _ in 0..3 {
            let mut observed = Budget::open_review_after_leaf(profile.path(), || ()).unwrap();
            assert_eq!(
                observed.reserve(
                    Uuid::new_v4(),
                    Uuid::new_v4(),
                    &[2; 32],
                    AttemptKind::Initial,
                    1001
                ),
                Err(AccessError::UnsettledAttempt)
            );
        }
        let older_writer = Connection::open(super::super::path(profile.path())).unwrap();
        older_writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        let mut observed = Budget::open_review_after_leaf(profile.path(), || ()).unwrap();
        assert_eq!(
            observed.reserve(
                Uuid::new_v4(),
                Uuid::new_v4(),
                &[2; 32],
                AttemptKind::Initial,
                1001
            ),
            Err(AccessError::LocalStateUnavailable)
        );
        drop(observed);
        let mut reopened = Budget::open_review_after_leaf(profile.path(), || ()).unwrap();
        assert_eq!(
            reopened.reserve(
                Uuid::new_v4(),
                Uuid::new_v4(),
                &[2; 32],
                AttemptKind::Initial,
                1002
            ),
            Err(AccessError::LocalStateUnavailable)
        );
        older_writer.execute_batch("ROLLBACK").unwrap();
        earlier
            .settle(
                consent,
                Settlement::Retry {
                    delay: RetryDelay::Seconds(60),
                    provider_wide: true,
                },
                2000,
            )
            .unwrap();
        let mut observed = Budget::open_review_after_leaf(profile.path(), || ()).unwrap();
        assert_eq!(
            observed.reserve(
                Uuid::new_v4(),
                Uuid::new_v4(),
                &[2; 32],
                AttemptKind::Initial,
                61_999
            ),
            Err(AccessError::WaitUntil(62_001))
        );
        let new_consent = Uuid::new_v4();
        reopened
            .reserve(
                new_consent,
                Uuid::new_v4(),
                &[2; 32],
                AttemptKind::Initial,
                62_002,
            )
            .unwrap();
        reopened
            .settle(new_consent, Settlement::Finished, 62_003)
            .unwrap();
        let ordinary = Connection::open(unrelated.path().join("unrelated.sqlite3")).unwrap();
        ordinary
            .execute_batch("CREATE TABLE original(value INTEGER); INSERT INTO original VALUES(1)")
            .unwrap();
        assert_eq!(
            ordinary
                .query_row("SELECT value FROM original", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(unsafe { ffi::sqlite3_vfs_find(std::ptr::null()) }, default);
    }
}
