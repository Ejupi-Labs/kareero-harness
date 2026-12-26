//! Physical custody of one Linux provider history. SQLite and the caller own
//! transaction policy and consent. The filesystem witness can only refuse.
use super::{
    AccessError, DIRECTORY, Identity, JOURNAL, LEDGER, ReviewRoot, UNAVAILABLE, checked, child,
};
use private_sqlite::{PreparedPair, PreparedPairCustody, PreparedPairUse, PrivateStore};
use rustix::{
    fd::{AsFd, AsRawFd, OwnedFd},
    fs::{
        AtFlags, Dir, FileType, Mode, OFlags, Stat, StatxFlags, fstat, fsync,
        inotify::{self, CreateFlags, ReadFlags, Reader, WatchFlags},
        open, openat, statx,
    },
    io::{Errno, pread},
};
use sha2::{Digest, Sha256};
use std::{
    ffi::{CStr, CString},
    fs::{File, TryLockError},
    mem::MaybeUninit,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAIN: &CStr = c"request-budget-v3.sqlite3";
const PERSIST: &CStr = c"request-budget-v3.sqlite3-journal";
const PATH_FLAGS: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const WATCH: WatchFlags = WatchFlags::ONLYDIR
    .union(WatchFlags::ATTRIB)
    .union(WatchFlags::CREATE)
    .union(WatchFlags::DELETE)
    .union(WatchFlags::MOVED_FROM)
    .union(WatchFlags::MOVED_TO)
    .union(WatchFlags::MOVE_SELF)
    .union(WatchFlags::DELETE_SELF);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HistoryLayout {
    Missing,
    Ordinary,
    Protected,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Contents {
    Protected,
    Ordinary,
    Fresh,
    LentEmpty,
    WriterStarted,
}

struct HistoryWatch {
    queue: OwnedFd,
    names: Vec<(i32, CString)>,
    directory: Option<i32>,
    disputed: bool,
    contents: Contents,
}

impl HistoryWatch {
    fn new(profile: &Path, root: &ReviewRoot) -> Result<Self, AccessError> {
        let queue =
            inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).map_err(|_| UNAVAILABLE)?;
        let mut witness = Self {
            queue,
            names: Vec::new(),
            directory: None,
            disputed: false,
            contents: Contents::Protected,
        };
        let names = profile
            .components()
            .skip(1)
            .map(|part| part.as_os_str().as_bytes())
            .chain(std::iter::once(DIRECTORY.to_bytes()));
        for (fd, name) in root.ancestry.iter().zip(names) {
            let watch = witness.watch(fd, WATCH)?;
            let name = CString::new(name).map_err(|_| UNAVAILABLE)?;
            witness.names.push((watch, name));
        }
        if witness.names.len() != root.ancestry.len() {
            return Err(UNAVAILABLE);
        }
        verify_ancestry(root, profile)?;
        witness.quiet()?;
        Ok(witness)
    }

    fn watch(&self, directory: &OwnedFd, flags: WatchFlags) -> Result<i32, AccessError> {
        let wd = inotify::add_watch(
            &self.queue,
            format!("/proc/self/fd/{}", directory.as_raw_fd()),
            flags,
        )
        .map_err(|_| UNAVAILABLE)?;
        if self.names.iter().any(|(watch, _)| *watch == wd) || Some(wd) == self.directory {
            return Err(UNAVAILABLE);
        }
        Ok(wd)
    }

    fn watch_directory(&mut self, directory: &OwnedFd, fresh: bool) -> Result<(), AccessError> {
        if self.directory.is_some() {
            return Err(UNAVAILABLE);
        }
        let flags = if fresh {
            WATCH | WatchFlags::MODIFY
        } else {
            WATCH
        };
        self.directory = Some(self.watch(directory, flags)?);
        if fresh {
            self.contents = Contents::Fresh;
        }
        Ok(())
    }

    fn ordinary_activity(&self, name: &CStr) -> bool {
        self.contents == Contents::Ordinary
            && name != LEDGER
            && name != MAIN
            && name != PERSIST
            && name != c"request-budget.sqlite3-wal"
            && name != c"request-budget.sqlite3-shm"
    }

    fn check(
        &mut self,
        mut expected: impl FnMut(i32, Option<&CStr>, ReadFlags, u32) -> bool,
    ) -> Result<(), AccessError> {
        if self.disputed {
            return Err(UNAVAILABLE);
        }
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = Reader::new(&self.queue, &mut buffer);
        for _ in 0..1024 {
            match reader.next() {
                Err(Errno::AGAIN) => return Ok(()),
                Err(Errno::INTR) => continue,
                Err(_) => break,
                Ok(event) => {
                    let wd = event.wd();
                    let name = event.file_name();
                    if expected(wd, name, event.events(), event.cookie())
                        || (self.directory == Some(wd)
                            && name.is_some_and(|name| {
                                self.ordinary_activity(name)
                                    || (self.contents == Contents::WriterStarted
                                        && (name == MAIN || name == PERSIST)
                                        && event.events() == ReadFlags::MODIFY)
                            }))
                    {
                        continue;
                    }
                    // Every event inside the provider matters. Elsewhere only
                    // the relevant path component is observed. Watch loss,
                    // parent movement and queue overflow always fail closed.
                    if !self.names.iter().any(|(watch, component)| {
                        *watch == wd && name.is_some_and(|name| name != component.as_c_str())
                    }) {
                        break;
                    }
                }
            }
        }
        self.disputed = true;
        Err(UNAVAILABLE)
    }

    fn quiet(&mut self) -> Result<(), AccessError> {
        self.check(|_, _, _, _| false)
    }

    fn published(&mut self, cookie: u32) -> Result<(), AccessError> {
        let (profile, _) = self.names.last().ok_or(UNAVAILABLE)?;
        let profile = *profile;
        let directory = self.directory.ok_or(UNAVAILABLE)?;
        let mut destination = false;
        let mut moved = false;
        self.check(|wd, name, flags, event_cookie| {
            if wd == profile
                && name == Some(DIRECTORY)
                && !destination
                && flags == (ReadFlags::MOVED_TO | ReadFlags::ISDIR)
                && event_cookie == cookie
            {
                destination = true;
                return true;
            }
            if wd == directory
                && name.is_none()
                && !moved
                && flags.difference(ReadFlags::ISDIR) == ReadFlags::MOVE_SELF
                && event_cookie == 0
            {
                moved = true;
                return true;
            }
            false
        })?;
        if destination && moved {
            return Ok(());
        }
        self.disputed = true;
        Err(UNAVAILABLE)
    }

    fn created(&mut self, entry: &CStr) -> Result<(), AccessError> {
        let directory = self.directory.ok_or(UNAVAILABLE)?;
        let mut seen = false;
        self.check(|wd, name, flags, cookie| {
            if wd == directory
                && name == Some(entry)
                && !seen
                && flags == ReadFlags::CREATE
                && cookie == 0
            {
                seen = true;
                return true;
            }
            false
        })?;
        if seen {
            return Ok(());
        }
        self.disputed = true;
        Err(UNAVAILABLE)
    }
}

fn fd_stat(fd: &impl AsFd) -> Result<Stat, AccessError> {
    fstat(fd).map_err(|_| UNAVAILABLE)
}

fn original(fd: &impl AsFd, kind: FileType) -> Result<Identity, AccessError> {
    checked(fd_stat(fd)?, kind, true)
}

fn named(dir: &OwnedFd, entry: &CStr, kind: FileType) -> Result<Identity, AccessError> {
    checked(child(dir, entry)?.ok_or(UNAVAILABLE)?, kind, true)
}

fn mount_at(fd: &impl AsFd, entry: &CStr, flags: AtFlags) -> Result<u64, AccessError> {
    let identity = statx(fd, entry, flags, StatxFlags::MNT_ID).map_err(|_| UNAVAILABLE)?;
    if identity.stx_mask & StatxFlags::MNT_ID.bits() == 0 {
        return Err(UNAVAILABLE);
    }
    Ok(identity.stx_mnt_id)
}

fn mount(fd: &impl AsFd) -> Result<u64, AccessError> {
    mount_at(fd, c"", AtFlags::EMPTY_PATH)
}

fn same_mount(dir: &OwnedFd, entry: &CStr, fd: &OwnedFd) -> Result<bool, AccessError> {
    let expected = mount(dir)?;
    Ok(mount(fd)? == expected && mount_at(dir, entry, AtFlags::SYMLINK_NOFOLLOW)? == expected)
}

fn verify_ancestry(root: &ReviewRoot, profile: &Path) -> Result<(), AccessError> {
    root.verify_ancestry(profile, |original, current| {
        Ok(mount(original)? == mount(current)?)
    })
}

// The held identity uses O_PATH. Reusing its flags would leave the new
// descriptor unable to enumerate entries. Start a fresh walk on the same inode.
fn readable_directory(directory: &OwnedFd) -> Result<OwnedFd, AccessError> {
    openat(
        directory,
        c".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| UNAVAILABLE)
}

// Each caller opens its own description of the pinned directory. No lock
// file, duplicated descriptor, or SQLite timeout participates in ordering.
pub(crate) struct ProviderDirectoryGuard {
    file: File,
    exclusive: bool,
}

impl ProviderDirectoryGuard {
    fn acquire(root: &OwnedFd, directory: &OwnedFd, exclusive: bool) -> Result<Self, AccessError> {
        let deadline = Instant::now() + Duration::from_millis(500);
        let file = File::from(readable_directory(directory)?);
        let guard = Self { file, exclusive };
        guard.require(root, directory, exclusive)?;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(UNAVAILABLE)?;
            let locked = if exclusive {
                guard.file.try_lock()
            } else {
                guard.file.try_lock_shared()
            };
            match locked {
                Ok(()) => {
                    guard.require(root, directory, exclusive)?;
                    if Instant::now() >= deadline {
                        return Err(UNAVAILABLE);
                    }
                    return Ok(guard);
                }
                Err(TryLockError::WouldBlock) => {
                    #[cfg(test)]
                    crate::retained_search::retained_dispatch_tests::ordered_settlement_waiting();
                    thread::sleep(remaining.min(Duration::from_millis(5)))
                }
                Err(_) => return Err(UNAVAILABLE),
            }
        }
    }

    fn require(
        &self,
        root: &OwnedFd,
        directory: &OwnedFd,
        exclusive: bool,
    ) -> Result<(), AccessError> {
        if (exclusive && !self.exclusive)
            || original(&self.file, FileType::Directory)? != directory_current(root, directory)?
            || mount(&self.file)? != mount(directory)?
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}

fn exactly(dir: &OwnedFd, names: &[&CStr]) -> Result<(), AccessError> {
    let readable = readable_directory(dir)?;
    if original(dir, FileType::Directory)? != original(&readable, FileType::Directory)?
        || mount(dir)? != mount(&readable)?
    {
        return Err(UNAVAILABLE);
    }
    let mut matched = 0;
    for entry in Dir::new(readable).map_err(|_| UNAVAILABLE)? {
        let entry = entry.map_err(|_| UNAVAILABLE)?;
        if entry.file_name() == c"." || entry.file_name() == c".." {
            continue;
        }
        if !names.contains(&entry.file_name()) || matched == names.len() {
            return Err(UNAVAILABLE);
        }
        matched += 1;
    }
    if matched != names.len() {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

fn same_file(dir: &OwnedFd, entry: &CStr, fd: &OwnedFd) -> Result<Identity, AccessError> {
    let identity = original(fd, FileType::RegularFile)?;
    if !same_mount(dir, entry, fd)? || named(dir, entry, FileType::RegularFile)? != identity {
        return Err(UNAVAILABLE);
    }
    Ok(identity)
}

fn open_path(directory: &OwnedFd, entry: &CStr) -> Result<OwnedFd, AccessError> {
    openat(directory, entry, PATH_FLAGS, Mode::empty()).map_err(|_| UNAVAILABLE)
}

fn directory_current(root: &OwnedFd, directory: &OwnedFd) -> Result<Identity, AccessError> {
    let identity = original(directory, FileType::Directory)?;
    if !same_mount(root, DIRECTORY, directory)?
        || named(root, DIRECTORY, FileType::Directory)? != identity
    {
        return Err(UNAVAILABLE);
    }
    Ok(identity)
}

fn inactive(journal: &OwnedFd) -> Result<bool, AccessError> {
    let mut header = [0; 28];
    let length = pread(journal, &mut header[..], 0).map_err(|_| UNAVAILABLE)?;
    Ok(length == header.len() && header == [0; 28])
}

struct PairFiles {
    directory: OwnedFd,
    main: OwnedFd,
    journal: OwnedFd,
}

impl PairFiles {
    fn open(root: &OwnedFd, directory: OwnedFd) -> Result<Self, AccessError> {
        exactly(&directory, &[MAIN, PERSIST])?;
        let pair = Self {
            main: open_path(&directory, MAIN)?,
            journal: open_path(&directory, PERSIST)?,
            directory,
        };
        pair.identities(root)?;
        Ok(pair)
    }

    fn identities(&self, root: &OwnedFd) -> Result<[Identity; 3], AccessError> {
        let directory = directory_current(root, &self.directory)?;
        let main = same_file(&self.directory, MAIN, &self.main)?;
        let journal = same_file(&self.directory, PERSIST, &self.journal)?;
        if main == journal {
            return Err(UNAVAILABLE);
        }
        Ok([directory, main, journal])
    }

    fn journal(&self, writable: bool) -> Result<OwnedFd, AccessError> {
        let flags = if writable {
            OFlags::RDWR
        } else {
            OFlags::RDONLY
        };
        // Open the held inode rather than reopening the journal by name.
        // No readable main descriptor is obtained here or during observation.
        let fd = open(
            format!("/proc/self/fd/{}", self.journal.as_raw_fd()),
            flags | OFlags::CLOEXEC | OFlags::NOATIME,
            Mode::empty(),
        )
        .map_err(|_| UNAVAILABLE)?;
        if original(&fd, FileType::RegularFile)? != original(&self.journal, FileType::RegularFile)?
        {
            return Err(UNAVAILABLE);
        }
        Ok(fd)
    }

    fn initialized(&self, journal: &OwnedFd) -> Result<bool, AccessError> {
        Ok(fd_stat(&self.main)?.st_size >= 100 && inactive(journal)?)
    }
}

enum Observation {
    Missing,
    Ordinary,
    Protected(PairFiles),
}

impl Observation {
    fn layout(&self) -> HistoryLayout {
        match self {
            Self::Missing => HistoryLayout::Missing,
            Self::Ordinary => HistoryLayout::Ordinary,
            Self::Protected(_) => HistoryLayout::Protected,
        }
    }
}

struct ObservedHistory {
    names: HistoryWatch,
    observation: Observation,
}

impl ObservedHistory {
    fn new(profile: &Path, root: &ReviewRoot) -> Result<Self, AccessError> {
        Self::observe(profile, root, None, false).map(|(observed, _)| observed)
    }

    fn observe(
        profile: &Path,
        root: &ReviewRoot,
        held: Option<&ProviderDirectoryGuard>,
        exclusive: bool,
    ) -> Result<(Self, Option<ProviderDirectoryGuard>), AccessError> {
        let mut names = HistoryWatch::new(profile, root)?;
        let original = root.root()?;
        let mut acquired = None;
        let observation = if child(original, DIRECTORY)?.is_some() {
            let directory = openat(
                original,
                DIRECTORY,
                PATH_FLAGS | OFlags::DIRECTORY,
                Mode::empty(),
            )
            .map_err(|_| UNAVAILABLE)?;
            names.watch_directory(&directory, false)?;
            if is_ordinary(original, &directory)? {
                names.contents = Contents::Ordinary;
                Observation::Ordinary
            } else {
                if let Some(guard) = held {
                    guard.require(original, &directory, exclusive)?;
                } else {
                    acquired = Some(ProviderDirectoryGuard::acquire(
                        original, &directory, exclusive,
                    )?);
                }
                verify_ancestry(root, profile)?;
                names.quiet()?;
                let pair = PairFiles::open(original, directory)?;
                if !pair.initialized(&pair.journal(false)?)? {
                    return Err(UNAVAILABLE);
                }
                Observation::Protected(pair)
            }
        } else {
            Observation::Missing
        };
        verify_ancestry(root, profile)?;
        names.quiet()?;
        Ok((Self { names, observation }, acquired))
    }
}

pub(super) fn require_ordinary_names(directory: &OwnedFd) -> Result<(), AccessError> {
    if child(directory, MAIN)?.is_some() || child(directory, PERSIST)?.is_some() {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub(super) fn is_ordinary(root: &OwnedFd, dir: &OwnedFd) -> Result<bool, AccessError> {
    if child(dir, LEDGER)?.is_none() {
        return Ok(false);
    }
    // Ordinary history keeps its established namespace and auxiliary rules.
    require_ordinary_names(dir)?;
    if original(dir, FileType::Directory)? != named(root, DIRECTORY, FileType::Directory)?
        || child(dir, c"request-budget.sqlite3-wal")?.is_some()
        || child(dir, c"request-budget.sqlite3-shm")?.is_some()
    {
        return Err(UNAVAILABLE);
    }
    named(dir, LEDGER, FileType::RegularFile)?;
    if let Some(stat) = child(dir, JOURNAL)? {
        checked(stat, FileType::RegularFile, true)?;
    }
    Ok(true)
}

pub(super) struct ReviewWitness(Mutex<Option<ObservedHistory>>);

impl ReviewRoot {
    pub(crate) fn pin_protected_review(
        profile: &Path,
    ) -> Result<(Self, HistoryLayout), AccessError> {
        let mut root = Self::pin(profile)?;
        let observed = ObservedHistory::new(profile, &root)?;
        let layout = observed.observation.layout();
        root.protected_review = Some(ReviewWitness(Mutex::new(Some(observed))));
        Ok((root, layout))
    }
}

pub(crate) fn layout(profile: &Path) -> Result<HistoryLayout, AccessError> {
    let root = ReviewRoot::pin(profile)?;
    let parent = root.root()?;
    if child(parent, DIRECTORY)?.is_none() {
        root.verify(profile)?;
        if child(parent, DIRECTORY)?.is_none() {
            return Ok(HistoryLayout::Missing);
        }
        return Err(UNAVAILABLE);
    }
    let directory = openat(
        parent,
        DIRECTORY,
        PATH_FLAGS | OFlags::DIRECTORY,
        Mode::empty(),
    )
    .map_err(|_| UNAVAILABLE)?;
    if is_ordinary(parent, &directory)? {
        // Compatibility recognition does not require the protected watch or
        // mount identity interface. The operation must rejoin this layout.
        root.verify(profile)?;
        require_ordinary_names(&directory)?;
        return Ok(HistoryLayout::Ordinary);
    }
    let observed = ObservedHistory::new(profile, &root)?;
    if let Observation::Protected(ref files) = observed.observation
        && original(&files.directory, FileType::Directory)?
            == original(&directory, FileType::Directory)?
    {
        return Ok(HistoryLayout::Protected);
    }
    Err(UNAVAILABLE)
}

impl ReviewWitness {
    fn consume_absence(&self) -> Result<HistoryWatch, AccessError> {
        let mut witness = self.0.lock().map_err(|_| UNAVAILABLE)?;
        match witness.take().ok_or(UNAVAILABLE)? {
            ObservedHistory {
                names,
                observation: Observation::Missing,
            } => Ok(names),
            _ => Err(UNAVAILABLE),
        }
    }

    fn verify_pair(&self, root: &OwnedFd, identity: [Identity; 3]) -> Result<(), AccessError> {
        let mut witness = self.0.lock().map_err(|_| UNAVAILABLE)?;
        let original = witness.as_mut().ok_or(UNAVAILABLE)?;
        original.names.quiet()?;
        if let Observation::Protected(ref files) = original.observation
            && files.identities(root)? == identity
        {
            return original.names.quiet();
        }
        Err(UNAVAILABLE)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CreationStep {
    ReadyToPublish,
    Published,
    MainCreated,
    MainSynced,
    JournalCreated,
    JournalSynced,
    DirectorySynced,
    ProfileSynced,
}

pub(crate) struct ProtectedHistory {
    profile: PathBuf,
    root: Arc<ReviewRoot>,
    names: Mutex<HistoryWatch>,
    files: PairFiles,
    journal: OwnedFd,
    passive_journal: Option<OwnedFd>,
    binding: [u8; 32],
}

impl ProtectedHistory {
    pub(crate) fn create(profile: &Path, root: Arc<ReviewRoot>) -> Result<Self, AccessError> {
        Self::create_checked(profile, root, |_| Ok(()))
    }

    fn create_checked(
        profile: &Path,
        root: Arc<ReviewRoot>,
        mut checkpoint: impl FnMut(CreationStep) -> Result<(), AccessError>,
    ) -> Result<Self, AccessError> {
        let mut names = root
            .protected_review
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .consume_absence()?;
        let parent = root.root()?;
        let still_missing = |names: &mut HistoryWatch| {
            names.quiet()?;
            verify_ancestry(&root, profile)?;
            if child(parent, DIRECTORY)?.is_some() {
                return Err(UNAVAILABLE);
            }
            names.quiet()
        };
        still_missing(&mut names)?;
        root.verify_descriptor_path()?;
        let (directory, cookie) = root
            .publish_directory(
                profile,
                |_, _| (),
                |_| (),
                |stage| {
                    if mount(parent)? != mount(stage)? {
                        return Err(UNAVAILABLE);
                    }
                    names.watch_directory(stage, true)?;
                    exactly(stage, &[])?;
                    checkpoint(CreationStep::ReadyToPublish)?;
                    still_missing(&mut names)
                },
            )?
            .ok_or(UNAVAILABLE)?;
        names.published(cookie)?;
        checkpoint(CreationStep::Published)?;
        directory_current(parent, &directory)?;
        names.quiet()?;
        let create = |entry| {
            openat(
                &directory,
                entry,
                OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|_| UNAVAILABLE)
        };
        let new_main = create(MAIN)?;
        checkpoint(CreationStep::MainCreated)?;
        names.created(MAIN)?;
        let main_id = same_file(&directory, MAIN, &new_main)?;
        fsync(&new_main).map_err(|_| UNAVAILABLE)?;
        checkpoint(CreationStep::MainSynced)?;
        names.quiet()?;
        verify_ancestry(&root, profile)?;
        directory_current(parent, &directory)?;
        let new_journal = create(PERSIST)?;
        checkpoint(CreationStep::JournalCreated)?;
        names.created(PERSIST)?;
        let journal_id = same_file(&directory, PERSIST, &new_journal)?;
        fsync(&new_journal).map_err(|_| UNAVAILABLE)?;
        checkpoint(CreationStep::JournalSynced)?;

        let files = PairFiles::open(parent, directory)?;
        let [_, main, journal] = files.identities(parent)?;
        if main != main_id
            || journal != journal_id
            || fd_stat(&new_main)?.st_size != 0
            || fd_stat(&new_journal)?.st_size != 0
        {
            return Err(UNAVAILABLE);
        }
        names.quiet()?;
        Self::sync_directory(&files.directory)?;
        checkpoint(CreationStep::DirectorySynced)?;
        Self::sync_directory(parent)?;
        checkpoint(CreationStep::ProfileSynced)?;
        // Drop the creation descriptor before SQLite can acquire Unix locks.
        drop(new_main);
        let journal = files.journal(true)?;
        Self::new(profile, root, names, files, journal, true)
    }

    fn sync_directory(directory: &OwnedFd) -> Result<(), AccessError> {
        fsync(readable_directory(directory)?).map_err(|_| UNAVAILABLE)
    }

    #[cfg(test)]
    pub(crate) fn open(
        profile: &Path,
        root: Arc<ReviewRoot>,
        writable: bool,
    ) -> Result<Self, AccessError> {
        Self::open_ordered(profile, root, writable).map(|(history, _)| history)
    }

    pub(crate) fn open_ordered(
        profile: &Path,
        root: Arc<ReviewRoot>,
        writable: bool,
    ) -> Result<(Self, ProviderDirectoryGuard), AccessError> {
        let (observed, guard) = ObservedHistory::observe(profile, &root, None, writable)?;
        let guard = guard.ok_or(UNAVAILABLE)?;
        let history = Self::finish_open(profile, root, observed, writable)?;
        Ok((history, guard))
    }

    fn finish_open(
        profile: &Path,
        root: Arc<ReviewRoot>,
        observed: ObservedHistory,
        writable: bool,
    ) -> Result<Self, AccessError> {
        let ObservedHistory {
            names,
            observation: Observation::Protected(files),
        } = observed
        else {
            return Err(UNAVAILABLE);
        };
        if let Some(witness) = &root.protected_review {
            witness.verify_pair(root.root()?, files.identities(root.root()?)?)?;
        }
        let journal = files.journal(writable)?;
        if !files.initialized(&journal)? {
            return Err(UNAVAILABLE);
        }
        Self::new(profile, root, names, files, journal, writable)
    }

    pub(crate) fn order(&self, exclusive: bool) -> Result<ProviderDirectoryGuard, AccessError> {
        let guard =
            ProviderDirectoryGuard::acquire(self.root.root()?, &self.files.directory, exclusive)?;
        self.verify()?;
        Ok(guard)
    }

    pub(crate) fn reopen_writable(
        &self,
        guard: &ProviderDirectoryGuard,
    ) -> Result<Self, AccessError> {
        guard.require(self.root.root()?, &self.files.directory, true)?;
        self.verify()?;
        let (observed, _) = ObservedHistory::observe(&self.profile, &self.root, Some(guard), true)?;
        let current = Self::finish_open(&self.profile, Arc::clone(&self.root), observed, true)?;
        if current.binding() != self.binding() {
            return Err(UNAVAILABLE);
        }
        self.verify()?;
        Ok(current)
    }

    fn new(
        profile: &Path,
        root: Arc<ReviewRoot>,
        names: HistoryWatch,
        files: PairFiles,
        journal: OwnedFd,
        writable: bool,
    ) -> Result<Self, AccessError> {
        let passive_journal = writable.then(|| files.journal(false)).transpose()?;
        let mut digest = Sha256::new();
        digest.update(b"kareero-panta-protected-history-v3\0");
        for ancestor in &root.ancestry {
            let stat = fd_stat(ancestor)?;
            digest.update(stat.st_dev.to_be_bytes());
            digest.update(stat.st_ino.to_be_bytes());
        }
        for Identity(device, inode) in files.identities(root.root()?)? {
            digest.update(device.to_be_bytes());
            digest.update(inode.to_be_bytes());
        }
        let history = Self {
            profile: profile.components().collect(),
            root,
            names: Mutex::new(names),
            files,
            journal,
            passive_journal,
            binding: digest.finalize().into(),
        };
        history.verify()?;
        Ok(history)
    }

    pub(crate) fn binding(&self) -> [u8; 32] {
        self.binding
    }

    pub(crate) fn verify(&self) -> Result<(), AccessError> {
        let mut names = self.names.lock().map_err(|_| UNAVAILABLE)?;
        self.verify_witness(&mut names)
    }

    pub(crate) fn verify_profile(&self, profile: &Path) -> Result<(), AccessError> {
        if profile.components().ne(self.profile.components()) {
            return Err(UNAVAILABLE);
        }
        self.verify()
    }

    fn verify_witness(&self, names: &mut HistoryWatch) -> Result<(), AccessError> {
        let current = (|| {
            names.quiet()?;
            verify_ancestry(&self.root, &self.profile)?;
            self.files.identities(self.root.root()?)?;
            names.quiet()
        })();
        if current.is_err() {
            names.disputed = true;
        }
        current
    }

    fn still_empty(&self) -> Result<bool, AccessError> {
        Ok(fd_stat(&self.files.main)?.st_size == 0 && fd_stat(&self.journal)?.st_size == 0)
    }

    pub(crate) fn write_pair<'a>(
        &'a self,
        guard: &'a ProviderDirectoryGuard,
    ) -> Result<PreparedPair<'a>, AccessError> {
        guard.require(self.root.root()?, &self.files.directory, true)?;
        self.pair()
    }

    fn pair(&self) -> Result<PreparedPair<'_>, AccessError> {
        let mut names = self.names.lock().map_err(|_| UNAVAILABLE)?;
        self.verify_witness(&mut names)?;
        match names.contents {
            Contents::Fresh if self.still_empty()? => names.contents = Contents::LentEmpty,
            Contents::Protected | Contents::WriterStarted
                if self.files.initialized(&self.journal)? => {}
            _ => return Err(UNAVAILABLE),
        }
        self.verify_witness(&mut names)?;
        self.loan(&self.journal)
    }

    pub(crate) fn read_pair<'a>(
        &'a self,
        guard: &'a ProviderDirectoryGuard,
    ) -> Result<PreparedPair<'a>, AccessError> {
        guard.require(self.root.root()?, &self.files.directory, false)?;
        let journal = self.passive_journal.as_ref().unwrap_or(&self.journal);
        self.verify()?;
        if !self.files.initialized(journal)? {
            return Err(UNAVAILABLE);
        }
        self.verify()?;
        self.loan(journal)
    }

    fn loan<'a>(&'a self, journal: &'a OwnedFd) -> Result<PreparedPair<'a>, AccessError> {
        Ok(PreparedPair {
            main: PrivateStore {
                root_path: &self.profile,
                root: self.root.root()?.as_fd(),
                directory_name: DIRECTORY.to_str().map_err(|_| UNAVAILABLE)?,
                directory: self.files.directory.as_fd(),
                leaf_name: MAIN.to_str().map_err(|_| UNAVAILABLE)?,
                leaf: self.files.main.as_fd(),
            },
            journal: journal.as_fd(),
        })
    }
}

impl PreparedPairCustody for ProtectedHistory {
    fn owns_empty_panta_history(&self) -> bool {
        let Ok(mut names) = self.names.lock() else {
            return false;
        };
        names.contents == Contents::LentEmpty
            && self.verify_witness(&mut names).is_ok()
            && self.still_empty() == Ok(true)
    }

    fn originals_current(&self, _: PreparedPairUse) -> bool {
        // The journal is deliberately hot inside the writer. The prepared
        // adapter checks inactivity before opening and after durable close.
        self.verify().is_ok()
    }

    fn admit_content_writes(&self) -> bool {
        let Ok(mut names) = self.names.lock() else {
            return false;
        };
        if self.verify_witness(&mut names).is_err() {
            return false;
        }
        match names.contents {
            Contents::LentEmpty if self.still_empty() == Ok(true) => {
                // SQLite now holds both exact pager descriptors and its
                // exclusive lock. Future content events are its transaction
                // evidence. Namespace or attribute changes still dispute it.
                names.contents = Contents::WriterStarted;
                true
            }
            Contents::Protected | Contents::WriterStarted => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
