//! The filesystem boundary for a deliberate copy of already verified Word originals.
use crate::applicant_enrollment_bootstrap::linux::anchor::MaterialsDirectoryCreation;
use ordinary_store::only_owner_writes::{Lookup, only_owner_writes, system_lists};
use std::{
    collections::BTreeSet,
    ffi::{CStr, CString},
    fs::{self, File},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

const CV_NAME: &CStr = c"CV variant.docx";
const LETTER_NAME: &CStr = c"Cover letter.docx";
const DIRECTORIES: i32 = libc::O_DIRECTORY | libc::O_RDONLY;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    Saved,
    Exists,
    Unconfirmed,
    Matches,
    Missing,
    Different,
}

/// Why a chosen folder cannot be used.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Refused {
    /// Another account can write there, or that cannot be ruled out.
    Shared,
    Unverified,
}

fn sys(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn require(condition: bool) -> io::Result<()> {
    condition
        .then_some(())
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn open_at(parent: libc::c_int, name: &CStr, flags: i32) -> io::Result<File> {
    // Both names and modes are fixed or checked path components. The caller owns parent.
    let fd = sys(unsafe {
        libc::openat(
            parent,
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            0o600,
        )
    })?;
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn child(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    open_at(parent.as_raw_fd(), name, flags)
}

fn descriptor_path(file: &File) -> String {
    format!("/proc/self/fd/{}", file.as_raw_fd())
}

fn optional_child(parent: &File, name: &CStr) -> io::Result<Option<File>> {
    match child(parent, name, libc::O_PATH) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Identity {
    device: u64,
    inode: u64,
    mount: u64,
}

impl Identity {
    fn read(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        let mut stat = std::mem::MaybeUninit::<libc::statx>::uninit();
        // AT_EMPTY_PATH asks about this descriptor, including an O_PATH pin.
        sys(unsafe {
            libc::statx(
                file.as_raw_fd(),
                c"".as_ptr(),
                libc::AT_EMPTY_PATH | libc::AT_NO_AUTOMOUNT,
                libc::STATX_MNT_ID,
                stat.as_mut_ptr(),
            )
        })?;
        let stat = unsafe { stat.assume_init() };
        require(stat.stx_mask & libc::STATX_MNT_ID != 0)?;
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            mount: stat.stx_mnt_id,
        })
    }

    fn same_object(self, other: Self) -> bool {
        self.device == other.device && self.inode == other.inode
    }
}

#[derive(Eq, PartialEq)]
struct Stamp {
    identity: Identity,
    mode: u32,
    owner: u32,
    group: u32,
    links: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn read(file: &File) -> io::Result<Self> {
        let m = file.metadata()?;
        Ok(Self {
            identity: Identity::read(file)?,
            mode: m.mode(),
            owner: m.uid(),
            group: m.gid(),
            links: m.nlink(),
            length: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }
}

struct Route {
    path: PathBuf,
    chain: Vec<(File, Identity)>,
}

impl Route {
    fn open(path: &Path) -> io::Result<Self> {
        let mut segments = path.components();
        require(segments.next() == Some(Component::RootDir))?;
        let flags = libc::O_DIRECTORY | libc::O_PATH;
        let root = open_at(libc::AT_FDCWD, c"/", flags)?;
        let identity = Identity::read(&root)?;
        let mut chain = vec![(root, identity)];
        for segment in segments {
            let Component::Normal(segment) = segment else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            let name = CString::new(segment.as_bytes())?;
            let next = child(&chain.last().expect("root directory").0, &name, flags)?;
            let identity = Identity::read(&next)?;
            chain.push((next, identity));
        }
        Ok(Self {
            path: path.into(),
            chain,
        })
    }

    fn leaf(&self) -> &(File, Identity) {
        self.chain.last().expect("root directory")
    }

    fn current(&self) -> io::Result<Self> {
        let fresh = Self::open(&self.path)?;
        require(
            self.chain
                .iter()
                .map(|(_, id)| id)
                .eq(fresh.chain.iter().map(|(_, id)| id)),
        )?;
        Ok(fresh)
    }

    /// Whether another account can write to the chosen folder or to one of the
    /// folders above it, as far as this computer's lists can tell.
    fn shared(&self, lookup: Lookup) -> io::Result<bool> {
        let user = unsafe { libc::geteuid() };
        for (index, (dir, _)) in self.chain.iter().enumerate() {
            let m = dir.metadata()?;
            // A sticky system ancestor such as /tmp cannot have this user's
            // entry renamed by another ordinary user. The chosen leaf itself
            // must also exclude other users' writes through its permissions.
            let sticky_ancestor = index + 1 < self.chain.len() && m.mode() & libc::S_ISVTX != 0;
            let path = descriptor_path(dir);
            if !sticky_ancestor && !only_owner_writes(Path::new(&path), &m, user, lookup) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn trusted_parent(&self, lookup: Lookup) -> io::Result<()> {
        let user = unsafe { libc::geteuid() };
        for (dir, _) in &self.chain {
            let owner = dir.metadata()?.uid();
            require(owner == user || owner == 0)?;
        }
        require(self.leaf().0.metadata()?.uid() == user)?;
        require(!self.shared(lookup)?)
    }
}

fn same_named(parent: &File, name: &CStr, identity: Identity) -> io::Result<()> {
    require(Identity::read(&child(parent, name, libc::O_PATH)?)? == identity)
}

struct ChangeWatch(File);

impl ChangeWatch {
    fn new() -> io::Result<Self> {
        let fd = sys(unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) })?;
        Ok(Self(unsafe { File::from_raw_fd(fd) }))
    }

    fn add(&self, file: &File, mask: u32) -> io::Result<()> {
        let path = CString::new(descriptor_path(file))?;
        sys(unsafe { libc::inotify_add_watch(self.0.as_raw_fd(), path.as_ptr(), mask) })?;
        Ok(())
    }

    fn quiet(&self) -> io::Result<()> {
        let mut events = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // Never drain this queue. A change, watch loss or overflow invalidates
        // the proof even if an object later returns to its former name.
        require(sys(unsafe { libc::poll(&mut events, 1, 0) })? == 0)
    }
}

pub(super) struct Folder {
    workspace: Route,
    chosen: Route,
    parent: File,
    movement: ChangeWatch,
    lookup: Lookup,
}

impl Folder {
    pub(super) fn open(workspace: &Path, chosen: &Path) -> Result<Self, Refused> {
        Self::open_with(workspace, chosen, system_lists)
    }

    fn open_with(workspace: &Path, chosen: &Path, lookup: Lookup) -> Result<Self, Refused> {
        let routes = || io::Result::Ok((Route::open(workspace)?, Route::open(chosen)?));
        let (workspace, chosen) = routes().map_err(|_| Refused::Unverified)?;
        if chosen.shared(lookup).map_err(|_| Refused::Unverified)? {
            return Err(Refused::Shared);
        }
        Self::open_selected(workspace, chosen, lookup).map_err(|_| Refused::Unverified)
    }

    fn open_selected(workspace: Route, chosen: Route, lookup: Lookup) -> io::Result<Self> {
        let parent = child(&chosen.leaf().0, c".", DIRECTORIES)?;
        require(Identity::read(&parent)? == chosen.leaf().1)?;
        let movement = ChangeWatch::new()?;
        for (dir, _) in workspace.chain.iter().chain(&chosen.chain) {
            movement.add(dir, libc::IN_MOVE_SELF | libc::IN_DELETE_SELF)?;
        }
        let folder = Self {
            workspace,
            chosen,
            parent,
            movement,
            lookup,
        };
        folder.current()?;
        Ok(folder)
    }

    fn current(&self) -> io::Result<()> {
        self.movement.quiet()?;
        let workspace = self.workspace.current()?;
        let chosen = self.chosen.current()?;
        let workspace_id = workspace.leaf().1;
        chosen.trusted_parent(self.lookup)?;
        require(
            chosen
                .chain
                .iter()
                .all(|(_, id)| !id.same_object(workspace_id)),
        )?;
        // Another mount of this filesystem can expose an alias to a workspace
        // subtree without placing its root in the chosen path's ancestry.
        require(chosen.chain.iter().all(|(_, id)| {
            id.device != workspace_id.device
                || id.mount == workspace_id.mount
                || workspace.chain.iter().any(|(_, original)| original == id)
        }))?;
        self.movement.quiet()
    }

    pub(super) fn save(
        &self,
        packet: Uuid,
        cv: &[u8],
        letter: Option<&[u8]>,
        mut current: impl FnMut() -> bool,
    ) -> Outcome {
        self.save_copy(packet, cv, letter, &mut current)
            .unwrap_or(Outcome::Unconfirmed)
    }

    fn save_copy(
        &self,
        packet: Uuid,
        cv: &[u8],
        letter: Option<&[u8]>,
        current: &mut impl FnMut() -> bool,
    ) -> io::Result<Outcome> {
        let name = output_name(packet)?;
        require(current())?;
        self.current()?;
        let parent = &self.parent;
        if optional_child(parent, &name)?.is_some() {
            self.current()?;
            return Ok(Outcome::Exists);
        }
        let mut stage = Stage::create(parent, self.chosen.leaf().1)?;
        let outcome = self.publish(&mut stage, &name, cv, letter, current);
        if !matches!(outcome, Ok(Outcome::Saved)) {
            stage.cleanup();
        }
        outcome
    }

    fn publish(
        &self,
        stage: &mut Stage<'_>,
        name: &CStr,
        cv: &[u8],
        letter: Option<&[u8]>,
        current: &mut impl FnMut() -> bool,
    ) -> io::Result<Outcome> {
        for (leaf, bytes) in members(cv, letter) {
            stage.write(leaf, bytes)?;
        }
        stage.directory.sync_all()?;
        let staged = compare(
            &stage.directory,
            stage.identity,
            cv,
            letter,
            Some(&stage.files),
        )?;
        require(staged.matches)?;
        require(current())?;
        self.current()?;
        stage.current()?;
        staged.current(&stage.directory)?;
        self.movement.quiet()?;
        // One rename publishes the complete private directory. No fallback
        // with ordinary rename may replace a competing destination.
        let result = sys(unsafe {
            libc::renameat2(
                stage.parent.as_raw_fd(),
                stage.name.as_ptr(),
                stage.parent.as_raw_fd(),
                name.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        });
        match result {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                self.current()?;
                // A failed remote rename can be ambiguous. Only an unchanged
                // original stage and a positively present output prove that
                // this call met a collision without publishing.
                stage.current()?;
                require(optional_child(stage.parent, name)?.is_some())?;
                self.movement.quiet()?;
                return Ok(Outcome::Exists);
            }
            other => {
                other?;
            }
        }
        stage.parent.sync_all()?;
        require(current())?;
        self.current()?;
        same_named(stage.parent, name, stage.identity)?;
        let published = compare(
            &stage.directory,
            stage.identity,
            cv,
            letter,
            Some(&stage.files),
        )?;
        require(published.matches)?;
        same_named(stage.parent, name, stage.identity)?;
        self.current()?;
        published.current(&stage.directory)?;
        Ok(Outcome::Saved)
    }

    pub(super) fn check(&self, packet: Uuid, cv: &[u8], letter: Option<&[u8]>) -> Outcome {
        self.check_copy(packet, cv, letter)
            .unwrap_or(Outcome::Unconfirmed)
    }

    fn check_copy(&self, packet: Uuid, cv: &[u8], letter: Option<&[u8]>) -> io::Result<Outcome> {
        let name = output_name(packet)?;
        self.current()?;
        let parent = &self.parent;
        let Some(pin) = optional_child(parent, &name)? else {
            self.current()?;
            require(optional_child(parent, &name)?.is_none())?;
            self.current()?;
            return Ok(Outcome::Missing);
        };
        let m = pin.metadata()?;
        require(!m.file_type().is_symlink())?;
        let id = Identity::read(&pin)?;
        require(
            id.mount == self.chosen.leaf().1.mount && !id.same_object(self.workspace.leaf().1),
        )?;
        if !m.is_dir() {
            same_named(parent, &name, id)?;
            self.current()?;
            return Ok(Outcome::Different);
        }
        require(m.mode() & 0o022 == 0 && (m.uid() == unsafe { libc::geteuid() } || m.uid() == 0))?;
        let directory = child(parent, &name, DIRECTORIES)?;
        let checked = compare(&directory, id, cv, letter, None)?;
        same_named(parent, &name, id)?;
        self.current()?;
        checked.current(&directory)?;
        Ok(if checked.matches {
            Outcome::Matches
        } else {
            Outcome::Different
        })
    }
}

// A folder made inside one with the set-group-ID bit carries that bit too,
// which gives nobody any permission.
fn private_directory(mode: u32) -> bool {
    mode & 0o7777 & !libc::S_ISGID == 0o700
}

fn output_name(packet: Uuid) -> io::Result<CString> {
    require(packet.get_version_num() == 4 && packet.get_variant() == uuid::Variant::RFC4122)?;
    Ok(CString::new(format!("Kareero application {packet}"))?)
}

fn members<'a>(
    cv: &'a [u8],
    letter: Option<&'a [u8]>,
) -> impl Iterator<Item = (&'static CStr, &'a [u8])> {
    std::iter::once((CV_NAME, cv)).chain(letter.map(|bytes| (LETTER_NAME, bytes)))
}

fn names(directory: &File, limit: usize) -> io::Result<Option<BTreeSet<Vec<u8>>>> {
    let mut result = BTreeSet::new();
    for entry in fs::read_dir(descriptor_path(directory))? {
        let entry = entry?;
        if result.len() >= limit {
            return Ok(None);
        }
        require(result.insert(entry.file_name().as_bytes().to_vec()))?;
    }
    Ok(Some(result))
}

fn equal_bytes(mut file: &File, expected: &[u8]) -> io::Result<bool> {
    let mut buffer = [0; 8192];
    for chunk in expected.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if buffer[..chunk.len()] != *chunk {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buffer[..1])? == 0)
}

type OpenMembers = Vec<(&'static CStr, File, Identity)>;

struct Contents {
    directory: Stamp,
    files: Vec<(&'static CStr, File, Stamp)>,
    watch: ChangeWatch,
    matches: bool,
}

impl Contents {
    fn current(&self, directory: &File) -> io::Result<()> {
        self.watch.quiet()?;
        for (name, pin, original) in &self.files {
            let named = child(directory, name, libc::O_PATH)?;
            require(Stamp::read(pin)? == *original && Stamp::read(&named)? == *original)?;
        }
        require(Stamp::read(directory)? == self.directory)?;
        self.watch.quiet()
    }
}

fn compare(
    directory: &File,
    id: Identity,
    cv: &[u8],
    letter: Option<&[u8]>,
    installed: Option<&OpenMembers>,
) -> io::Result<Contents> {
    let watch = ChangeWatch::new()?;
    watch.add(
        directory,
        libc::IN_CREATE
            | libc::IN_DELETE
            | libc::IN_MOVED_FROM
            | libc::IN_MOVED_TO
            | libc::IN_MOVE_SELF
            | libc::IN_DELETE_SELF
            | libc::IN_ATTRIB,
    )?;
    let before = Stamp::read(directory)?;
    let user = unsafe { libc::geteuid() };
    require(
        before.identity == id
            && before.mode & 0o022 == 0
            && (before.owner == user || before.owner == 0),
    )?;
    if installed.is_some() {
        require(before.owner == user && private_directory(before.mode))?;
    }
    let expected = members(cv, letter)
        .map(|(name, _)| name.to_bytes().to_vec())
        .collect::<BTreeSet<_>>();
    let mut proof = Contents {
        directory: before,
        files: Vec::new(),
        watch,
        matches: false,
    };
    if names(directory, expected.len())?.as_ref() == Some(&expected) {
        proof.matches = true;
        for (name, bytes) in members(cv, letter) {
            let pin = child(directory, name, libc::O_PATH)?;
            let original = Stamp::read(&pin)?;
            require(
                original.mode & libc::S_IFMT == libc::S_IFREG
                    && original.links == 1
                    && original.identity.mount == id.mount,
            )?;
            if let Some(installed) = installed {
                require(
                    original.owner == user
                        && original.mode & 0o7777 == 0o600
                        && installed.iter().any(|(leaf, _, identity)| {
                            *leaf == name && *identity == original.identity
                        }),
                )?;
            }
            proof.watch.add(
                &pin,
                libc::IN_MODIFY
                    | libc::IN_CLOSE_WRITE
                    | libc::IN_ATTRIB
                    | libc::IN_MOVE_SELF
                    | libc::IN_DELETE_SELF,
            )?;
            if original.length != bytes.len() as u64 {
                proof.matches = false;
            } else {
                // Open only the proved regular inode. A substituted name must
                // not invite a read from a device or another unexpected object.
                let read = File::open(descriptor_path(&pin))?;
                require(Stamp::read(&read)? == original)?;
                proof.matches &= equal_bytes(&read, bytes)?;
            }
            proof.files.push((name, pin, original));
        }
    }
    proof.current(directory)?;
    Ok(proof)
}

struct Stage<'a> {
    parent: &'a File,
    name: CString,
    directory: File,
    identity: Identity,
    creation: MaterialsDirectoryCreation,
    files: OpenMembers,
}

impl<'a> Stage<'a> {
    fn create(parent: &'a File, parent_id: Identity) -> io::Result<Self> {
        let name = CString::new(format!(".kareero-word-copy-{}.pending", Uuid::new_v4()))?;
        let mut creation = MaterialsDirectoryCreation::observe(parent, &name)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        sys(unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) })?;
        let directory = child(parent, &name, DIRECTORIES)?;
        let identity = Identity::read(&directory)?;
        let metadata = directory.metadata()?;
        require(
            identity.mount == parent_id.mount
                && private_directory(metadata.mode())
                && metadata.uid() == unsafe { libc::geteuid() },
        )?;
        creation.confirm().map_err(|_| io::ErrorKind::InvalidData)?;
        require(names(&directory, 0)? == Some(BTreeSet::new()))?;
        Ok(Self {
            parent,
            name,
            directory,
            identity,
            creation,
            files: Vec::new(),
        })
    }

    fn current(&mut self) -> io::Result<()> {
        self.creation
            .confirm()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        same_named(self.parent, &self.name, self.identity)
    }

    fn write(&mut self, name: &'static CStr, bytes: &[u8]) -> io::Result<()> {
        self.current()?;
        let mut writer = child(
            &self.directory,
            name,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        )?;
        let identity = Identity::read(&writer)?;
        self.files.push((name, writer.try_clone()?, identity));
        let stamp = Stamp::read(&writer)?;
        require(
            stamp.mode & (libc::S_IFMT | 0o7777) == libc::S_IFREG | 0o600
                && stamp.links == 1
                && stamp.owner == unsafe { libc::geteuid() }
                && identity.mount == self.identity.mount,
        )?;
        writer.write_all(bytes)?;
        writer.sync_all()?;
        same_named(&self.directory, name, identity)
    }

    fn cleanup(&mut self) {
        let _ = self.remove_owned();
    }

    fn remove_owned(&mut self) -> io::Result<()> {
        self.current()?;
        let owned = self
            .files
            .iter()
            .map(|(name, _, _)| name.to_bytes().to_vec())
            .collect::<BTreeSet<_>>();
        require(names(&self.directory, owned.len())?.as_ref() == Some(&owned))?;
        for &(name, ref pin, identity) in &self.files {
            let m = pin.metadata()?;
            require(m.nlink() == 1 && m.is_file() && m.uid() == unsafe { libc::geteuid() })?;
            same_named(&self.directory, name, identity)?;
        }
        for (name, _, identity) in &self.files {
            self.creation
                .confirm()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            same_named(self.parent, &self.name, self.identity)?;
            same_named(&self.directory, name, *identity)?;
            sys(unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) })?;
        }
        self.current()?;
        require(names(&self.directory, 0)? == Some(BTreeSet::new()))?;
        sys(unsafe {
            libc::unlinkat(
                self.parent.as_raw_fd(),
                self.name.as_ptr(),
                libc::AT_REMOVEDIR,
            )
        })?;
        self.parent.sync_all()
    }
}

#[cfg(test)]
#[path = "word_copy_folder_tests.rs"]
mod tests;
