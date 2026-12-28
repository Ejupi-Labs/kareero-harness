//! Intake for the fixed local model test. Only immutable copies leave this module.
use super::Status;
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, OsStr},
    fs::{File, Metadata, Permissions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{FileExt, MetadataExt, PermissionsExt},
        },
    },
    path::{Component, Path},
};

mod distribution;
use distribution::FILES;
#[cfg(test)]
mod tests;

pub(super) const ALIASES: &[(&str, &str)] = distribution::LINKS;

pub(super) fn members() -> impl Iterator<Item = (&'static str, u64)> {
    FILES.iter().map(|member| (member.name, member.size))
}

pub(super) struct Installation {
    pub(super) model: File,
    pub(super) runtime: Vec<(&'static str, File)>,
}

struct Member {
    name: &'static str,
    size: u64,
    digest: &'static str,
}

const FOLDER: &str = "letter-models/qwen3-4b";
const RUNTIME: &str = "llama-b12648";
const MODEL: Member = Member {
    name: "Qwen3-4B-Q4_K_M.gguf",
    size: 2_497_280_256,
    digest: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
};
const BLOCK: usize = 256 * 1024;
const SEALS: i32 = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;

fn checkpoint(cancelled: &dyn Fn() -> bool) -> Result<(), Status> {
    if cancelled() {
        Err(Status::Cancelled)
    } else {
        Ok(())
    }
}

fn input_error(error: io::Error) -> Status {
    match error.kind() {
        io::ErrorKind::NotFound => Status::Missing,
        io::ErrorKind::OutOfMemory => Status::Memory,
        _ => Status::Unrecognized,
    }
}

fn copy_error(error: io::Error) -> Status {
    match error.raw_os_error() {
        Some(libc::ENOMEM | libc::ENOSPC) => Status::Memory,
        _ => Status::Isolation,
    }
}

// Inspect the inode without opening a device, waiting on a pipe or following a link.
// The caller supplies one normal path component or a fixed distribution basename.
fn child(parent: &File, name: &OsStr, directory: bool) -> Result<File, Status> {
    let name = CString::new(name.as_bytes()).map_err(|_| Status::Unrecognized)?;
    let flags = libc::O_PATH
        | libc::O_CLOEXEC
        | libc::O_NOFOLLOW
        | if directory { libc::O_DIRECTORY } else { 0 };
    // SAFETY: parent and the nul-terminated single component live through openat.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        return Err(input_error(io::Error::last_os_error()));
    }
    // SAFETY: openat returned a new descriptor, transferred once.
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn folder(app_data: &Path) -> Result<File, Status> {
    if !app_data.is_absolute() || app_data.as_os_str().len() > 4096 {
        return Err(Status::Unrecognized);
    }
    let mut directory = File::open("/").map_err(|_| Status::Isolation)?;
    for item in app_data.join(FOLDER).components() {
        match item {
            Component::RootDir => (),
            Component::Normal(name) => directory = child(&directory, name, true)?,
            _ => return Err(Status::Unrecognized),
        }
    }
    Ok(directory)
}

fn same(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mode() == b.mode()
        && a.nlink() == b.nlink()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
}

// This is the kernel's reference to our still-held file, never a path from the
// installation. Reopening also gives the launcher an independent offset of zero.
fn read_only(held: &File) -> Result<File, Status> {
    let reader = File::open(format!("/proc/self/fd/{}", held.as_raw_fd())).map_err(copy_error)?;
    if !same(
        &held.metadata().map_err(copy_error)?,
        &reader.metadata().map_err(copy_error)?,
    ) {
        return Err(Status::Isolation);
    }
    Ok(reader)
}

struct Source<'a> {
    member: &'a Member,
    original: Metadata,
    file: File,
}

impl<'a> Source<'a> {
    fn open(parent: &File, member: &'a Member) -> Result<Self, Status> {
        let held = child(parent, OsStr::new(member.name), false)?;
        let original = held.metadata().map_err(input_error)?;
        if !original.is_file() || original.nlink() != 1 || original.len() != member.size {
            return Err(Status::Unrecognized);
        }
        let file = read_only(&held)?;
        Ok(Self {
            member,
            original,
            file,
        })
    }

    fn recheck(&self, parent: &File) -> Result<(), Status> {
        let path = child(parent, OsStr::new(self.member.name), false)?;
        if same(&self.original, &path.metadata().map_err(input_error)?)
            && same(&self.original, &self.file.metadata().map_err(input_error)?)
        {
            Ok(())
        } else {
            Err(Status::Unrecognized)
        }
    }

    fn seal(&self, cancelled: &dyn Fn() -> bool) -> Result<File, Status> {
        checkpoint(cancelled)?;
        // SAFETY: the name is a static C string and both flags are defined by Linux.
        let fd = unsafe {
            libc::memfd_create(
                c"letter-test".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(copy_error(io::Error::last_os_error()));
        }
        // SAFETY: the new memfd has one owner until the read-only handoff.
        let mut copy = unsafe { File::from_raw_fd(fd) };
        let mode = if self.member.name == "llama-server" {
            0o500
        } else {
            0o400
        };
        copy.set_permissions(Permissions::from_mode(mode))
            .map_err(copy_error)?;
        let mut buffer = vec![0; BLOCK];
        let mut hash = Sha256::new();
        let mut remaining = self.member.size;
        let mut reader = &self.file;
        while remaining != 0 {
            let block = &mut buffer[..remaining.min(BLOCK as u64) as usize];
            reader.read_exact(block).map_err(input_error)?;
            copy.write_all(block).map_err(copy_error)?;
            remaining -= block.len() as u64;
            hash.update(block);
            checkpoint(cancelled)?;
        }
        if format!("{:x}", hash.finalize()) != self.member.digest {
            return Err(Status::Unrecognized);
        }
        // SAFETY: copy owns fd. Both fcntl operations use integer seal flags only.
        if unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, SEALS) } != 0
            || unsafe { libc::fcntl(fd, libc::F_GET_SEALS) } != SEALS
            || copy.metadata().map_err(copy_error)?.len() != self.member.size
        {
            return Err(Status::Isolation);
        }
        // Verify the sealed backing itself. A source digest alone cannot prove
        // what was in the writable object at the instant it became immutable.
        let sealed = read_only(&copy)?;
        authenticate_member(&sealed, self.member, cancelled)?;
        Ok(sealed)
    }
}

// Check the sealed bytes at the receiving boundary too. File offsets in an
// SCM_RIGHTS transfer can be shared, so the digest uses positional reads.
fn authenticate_member(
    sealed: &File,
    member: &Member,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), Status> {
    let mut buffer = vec![0; BLOCK];
    let mut stored = Sha256::new();
    let mut offset = 0;
    while offset < member.size {
        checkpoint(cancelled)?;
        let length = (member.size - offset).min(BLOCK as u64) as usize;
        sealed
            .read_exact_at(&mut buffer[..length], offset)
            .map_err(copy_error)?;
        stored.update(&buffer[..length]);
        offset += length as u64;
    }
    if format!("{:x}", stored.finalize()) != member.digest {
        return Err(Status::Isolation);
    }
    Ok(())
}

pub(super) fn authenticate(
    files: &Installation,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), Status> {
    if files.runtime.len() != FILES.len() {
        return Err(Status::Isolation);
    }
    for ((name, file), member) in files.runtime.iter().zip(FILES) {
        if *name != member.name {
            return Err(Status::Isolation);
        }
        authenticate_member(file, member, cancelled)?;
    }
    authenticate_member(&files.model, &MODEL, cancelled)
}

struct Sources<'a> {
    folder: (File, Metadata),
    runtime: (File, Metadata),
    model: Source<'a>,
    files: Vec<Source<'a>>,
}

impl<'a> Sources<'a> {
    fn open(
        app_data: &Path,
        expected: &'a Member,
        members: &'a [Member],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, Status> {
        checkpoint(cancelled)?;
        let folder = folder(app_data)?;
        let runtime = child(&folder, OsStr::new(RUNTIME), true)?;
        let original_folder = folder.metadata().map_err(input_error)?;
        let original_runtime = runtime.metadata().map_err(input_error)?;
        let model = Source::open(&folder, expected)?;
        let mut files = Vec::with_capacity(members.len());
        for member in members {
            checkpoint(cancelled)?;
            files.push(Source::open(&runtime, member)?);
        }
        Ok(Self {
            folder: (folder, original_folder),
            runtime: (runtime, original_runtime),
            model,
            files,
        })
    }

    fn recheck(&self, app_data: &Path) -> Result<(), Status> {
        let folder = folder(app_data)?;
        let runtime = child(&folder, OsStr::new(RUNTIME), true)?;
        for ((held, original), current) in [(&self.folder, &folder), (&self.runtime, &runtime)] {
            if !same(original, &held.metadata().map_err(input_error)?)
                || !same(original, &current.metadata().map_err(input_error)?)
            {
                return Err(Status::Unrecognized);
            }
        }
        self.model.recheck(&folder)?;
        for file in &self.files {
            file.recheck(&runtime)?;
        }
        Ok(())
    }
}

fn intake(
    app_data: &Path,
    expected: &Member,
    members: &[Member],
    cancelled: &dyn Fn() -> bool,
) -> Result<Installation, Status> {
    let sources = Sources::open(app_data, expected, members, cancelled)?;
    let mut runtime = Vec::with_capacity(members.len());
    for file in &sources.files {
        runtime.push((file.member.name, file.seal(cancelled)?));
    }
    let model = sources.model.seal(cancelled)?;
    checkpoint(cancelled)?;
    sources
        .recheck(app_data)
        .map_err(|_| Status::Unrecognized)?;
    Ok(Installation { model, runtime })
}

pub(super) fn prepare(
    app_data: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<Installation, Status> {
    intake(app_data, &MODEL, FILES, cancelled)
}
