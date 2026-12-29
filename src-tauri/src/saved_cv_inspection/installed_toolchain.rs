//! Passive identification of a candidate-owned installed component set.
//! A selection carries no process or publication authority.
#![allow(
    dead_code,
    reason = "Ordinary renderer admission is deliberately not wired yet"
)]

use super::contract::{sha256, valid_hash};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    ffi::{CStr, CString},
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    },
};

#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
mod fedora;

const MAX_MEMBER: u64 = 64 * 1024 * 1024;
const MAX_INVENTORY: u64 = 128 * 1024 * 1024;
const DIRECTORY: i32 = libc::O_DIRECTORY | libc::O_RDONLY;
const READ_MEMBER: i32 = libc::O_NONBLOCK | libc::O_RDONLY;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) enum Roles {
    Launcher,
    Splash,
    Writer,
    WriterLibrary,
    WriterFilter,
    VclLibrary,
    WriterVersion,
    Sandbox,
    PageInfo,
    PageText,
    PageImage,
    PageFonts,
    PageRuns,
    DecoderLibrary,
    RegularFont,
    BoldFont,
}

impl Roles {
    pub(super) const ALL: [Self; 16] = [
        Self::Launcher,
        Self::Splash,
        Self::Writer,
        Self::WriterLibrary,
        Self::WriterFilter,
        Self::VclLibrary,
        Self::WriterVersion,
        Self::Sandbox,
        Self::PageInfo,
        Self::PageText,
        Self::PageImage,
        Self::PageFonts,
        Self::PageRuns,
        Self::DecoderLibrary,
        Self::RegularFont,
        Self::BoldFont,
    ];

    fn executable(self) -> bool {
        matches!(
            self,
            Self::Launcher
                | Self::Splash
                | Self::Writer
                | Self::Sandbox
                | Self::PageInfo
                | Self::PageText
                | Self::PageImage
                | Self::PageFonts
                | Self::PageRuns
        )
    }
}

/// All fields are fixed candidate data in the installed entry.
#[derive(Clone, Copy, Serialize)]
pub(super) struct Component<'a> {
    pub(super) role: Roles,
    pub(super) package: &'a str,
    pub(super) path: &'a str,
    pub(super) size: u64,
    pub(super) mode: u32,
    pub(super) digest: &'a str,
}

fn unavailable() -> io::Error {
    io::Error::other("installed inspection configuration unavailable")
}

#[derive(PartialEq, Eq)]
struct Identity {
    device: u64,
    inode: u64,
    owner: u32,
    group: u32,
    mode: u32,
}

impl Identity {
    fn from_metadata(metadata: &std::fs::Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            owner: metadata.uid(),
            group: metadata.gid(),
            mode: metadata.mode() & 0o7777,
        }
    }

    fn directory(file: &File, owner: u32) -> io::Result<Self> {
        let metadata = file.metadata()?;
        let identity = Self::from_metadata(&metadata);
        if !metadata.is_dir() || identity.owner != owner || identity.mode & 0o7022 != 0 {
            return Err(unavailable());
        }
        Ok(identity)
    }
}

#[derive(PartialEq, Eq)]
struct FileStamp {
    identity: Identity,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl FileStamp {
    fn read(file: &File, owner: u32, mode: u32, size: u64) -> io::Result<Self> {
        let metadata = file.metadata()?;
        let identity = Identity::from_metadata(&metadata);
        if !metadata.is_file()
            || identity.owner != owner
            || identity.mode != mode
            || metadata.nlink() != 1
            || metadata.len() != size
        {
            return Err(unavailable());
        }
        Ok(Self {
            identity,
            size,
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

fn open_child(parent: &File, name: &CStr, flags: i32) -> io::Result<File> {
    // SAFETY: parent is held, name is NUL terminated, and these flags never create a file.
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat returned a new descriptor owned by this call.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn open_system_root() -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open("/")
}

struct Directory {
    handle: File,
    identity: Identity,
}

struct OpenMember {
    parents: Vec<Directory>,
    handle: File,
    stamp: FileStamp,
}

impl OpenMember {
    fn open(root: &File, owner: u32, path: &str, mode: u32, size: u64) -> io::Result<Self> {
        let mut names = path.split('/').peekable();
        let mut parents: Vec<Directory> = Vec::new();
        loop {
            let name = names.next().ok_or_else(unavailable)?;
            if name.is_empty() || matches!(name, "." | "..") {
                return Err(unavailable());
            }
            let name = CString::new(name).map_err(|_| unavailable())?;
            let parent = parents.last().map_or(root, |directory| &directory.handle);
            if names.peek().is_none() {
                let handle = open_child(parent, &name, READ_MEMBER)?;
                let stamp = FileStamp::read(&handle, owner, mode, size)?;
                return Ok(Self {
                    parents,
                    handle,
                    stamp,
                });
            }
            let handle = open_child(parent, &name, DIRECTORY)?;
            let identity = Identity::directory(&handle, owner)?;
            parents.push(Directory { handle, identity });
        }
    }

    fn attest(&self, owner: u32, mode: u32, size: u64, digest: &str) -> io::Result<()> {
        if FileStamp::read(&self.handle, owner, mode, size)? != self.stamp {
            return Err(unavailable());
        }
        let mut hash = Sha256::new();
        let mut buffer = [0; 32 * 1024];
        let mut offset = 0;
        while offset < size {
            let length = (size - offset).min(buffer.len() as u64) as usize;
            let read = self.handle.read_at(&mut buffer[..length], offset)?;
            if read == 0 {
                return Err(unavailable());
            }
            offset += read as u64;
            hash.update(&buffer[..read]);
        }
        if self.handle.read_at(&mut buffer[..1], size)? != 0
            || FileStamp::read(&self.handle, owner, mode, size)? != self.stamp
            || format!("{:x}", hash.finalize()) != digest
        {
            return Err(unavailable());
        }
        Ok(())
    }

    fn same_names(&self, current: &Self, owner: u32) -> io::Result<()> {
        if current.stamp != self.stamp || current.parents.len() != self.parents.len() {
            return Err(unavailable());
        }
        for (original, current) in self.parents.iter().zip(&current.parents) {
            if current.identity != original.identity
                || Identity::directory(&original.handle, owner)? != original.identity
            {
                return Err(unavailable());
            }
        }
        Ok(())
    }
}

struct HeldMember {
    path: String,
    size: u64,
    mode: u32,
    digest: String,
    original: OpenMember,
}

/// Holds every selected member and its directory chain for a later live comparison.
pub(crate) struct Selection {
    root: File,
    identity: Identity,
    owner: u32,
    system_root: bool,
    configuration: String,
    held: Vec<HeldMember>,
}

impl Selection {
    #[cfg(test)]
    pub(super) fn recognize(
        root: File,
        owner: u32,
        manifest: &[Component<'_>],
        policy: &str,
    ) -> io::Result<Self> {
        Self::hold(root, owner, manifest, policy)
    }

    fn hold(root: File, owner: u32, manifest: &[Component<'_>], policy: &str) -> io::Result<Self> {
        if manifest.len() != Roles::ALL.len() || policy.is_empty() || policy.len() > 8192 {
            return Err(unavailable());
        }
        let identity = Identity::directory(&root, owner)?;
        let mut names = BTreeSet::new();
        let mut objects = BTreeSet::new();
        let mut size = 0;
        let mut held = Vec::with_capacity(manifest.len());
        for (component, role) in manifest.iter().zip(Roles::ALL) {
            size += component.size.min(MAX_MEMBER + 1);
            if component.role != role
                || !names.insert(component.path)
                || !valid_hash(component.digest)
                || component.path.len() > 256
                || component.package.is_empty()
                || component.package.len() > 128
                || !(1..=MAX_MEMBER).contains(&component.size)
                || size > MAX_INVENTORY
                || component.mode & !0o755 != 0
                || component.mode & 0o400 == 0
                || role.executable() && component.mode & 0o111 != 0o111
            {
                return Err(unavailable());
            }
            let original =
                OpenMember::open(&root, owner, component.path, component.mode, component.size)?;
            let object = &original.stamp.identity;
            if !objects.insert((object.device, object.inode)) {
                return Err(unavailable());
            }
            held.push(HeldMember {
                path: component.path.into(),
                size: component.size,
                mode: component.mode,
                digest: component.digest.into(),
                original,
            });
        }
        let configuration = sha256(
            &serde_json::to_vec(&("ordinary-installed-word-page-reader-v1", policy, manifest))
                .map_err(io::Error::other)?,
        );
        let selected = Self {
            root,
            identity,
            owner,
            system_root: false,
            configuration,
            held,
        };
        selected.reverify()?;
        Ok(selected)
    }

    pub(super) fn configuration(&self) -> &str {
        &self.configuration
    }

    pub(crate) fn verified_configuration(&self) -> io::Result<&str> {
        self.reverify()?;
        Ok(self.configuration())
    }

    pub(super) fn reverify(&self) -> io::Result<()> {
        self.verify_root()?;
        for member in &self.held {
            member
                .original
                .attest(self.owner, member.mode, member.size, &member.digest)?;
        }
        // Check the names after the reads, including every held ancestor and each inode.
        for member in &self.held {
            let current = OpenMember::open(
                &self.root,
                self.owner,
                &member.path,
                member.mode,
                member.size,
            )?;
            member.original.same_names(&current, self.owner)?;
        }
        self.verify_root()
    }

    fn verify_root(&self) -> io::Result<()> {
        if Identity::directory(&self.root, self.owner)? != self.identity
            || self.system_root
                && Identity::directory(&open_system_root()?, self.owner)? != self.identity
        {
            return Err(unavailable());
        }
        Ok(())
    }

    #[cfg(target_arch = "aarch64")]
    pub(super) fn worker(&self) -> io::Result<InstalledWorker<'_>> {
        // SAFETY: this reads the effective uid of the current native process.
        if !self.system_root || self.owner != 0 || unsafe { libc::geteuid() } == 0 {
            return Err(unavailable());
        }
        self.reverify()?;
        Ok(InstalledWorker(self))
    }

    #[cfg(all(
        target_arch = "aarch64",
        any(test, feature = "cv-inspection-workspace")
    ))]
    pub(crate) fn installed() -> io::Result<Self> {
        let mut selected = Self::hold(open_system_root()?, 0, &fedora::MANIFEST, fedora::POLICY)?;
        selected.system_root = true;
        selected.verify_root()?;
        Ok(selected)
    }
}

/// Access to the exact objects held by the recognized system selection.
#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy)]
pub(super) struct InstalledWorker<'a>(&'a Selection);

#[cfg(target_arch = "aarch64")]
impl<'a> InstalledWorker<'a> {
    pub(super) fn configuration(self) -> io::Result<&'a str> {
        self.0.verified_configuration()
    }

    pub(super) fn member(self, role: Roles) -> (Component<'static>, &'a File) {
        let index = Roles::ALL
            .iter()
            .position(|candidate| *candidate == role)
            .expect("fixed installed component role");
        (fedora::MANIFEST[index], &self.0.held[index].original.handle)
    }
}

#[cfg(all(test, target_arch = "aarch64"))]
#[test]
fn a_valid_synthetic_selection_cannot_supply_an_installed_worker() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let digest = sha256(b"fixture");
    let names = Roles::ALL
        .iter()
        .enumerate()
        .map(|(index, _)| format!("member-{index}"))
        .collect::<Vec<_>>();
    let manifest = Roles::ALL
        .into_iter()
        .zip(&names)
        .map(|(role, path)| {
            let file = root.path().join(path);
            std::fs::write(&file, b"fixture").unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
            Component {
                role,
                package: "fixture",
                path,
                size: 7,
                mode: 0o755,
                digest: &digest,
            }
        })
        .collect::<Vec<_>>();
    // SAFETY: this reads the effective uid of the current native process.
    let uid = unsafe { libc::geteuid() };
    let selection = Selection::recognize(
        File::open(root.path()).unwrap(),
        uid,
        &manifest,
        "fixture policy",
    )
    .unwrap();
    selection.reverify().unwrap();
    assert!(selection.worker().is_err());
}
