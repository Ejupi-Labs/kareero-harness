use crate::{store_file::StoreFile, vacancies::VacancyError};
use std::{
    ffi::{CStr, CString, OsStr},
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind},
    mem::MaybeUninit,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
    },
    path::Path,
};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Leaf {
    device: u64,
    inode: u64,
    owner: u32,
    mode: u32,
    links: u64,
    size: u64,
}

impl From<Metadata> for Leaf {
    fn from(meta: Metadata) -> Self {
        Self {
            device: meta.dev(),
            inode: meta.ino(),
            owner: meta.uid(),
            mode: meta.mode(),
            links: meta.nlink(),
            size: meta.size(),
        }
    }
}

impl Leaf {
    fn is_private_file(self) -> bool {
        self.owner == effective_user()
            && self.mode & libc::S_IFMT == libc::S_IFREG
            && self.mode & 0o077 == 0
            && self.links == 1
    }
}

fn effective_user() -> u32 {
    // geteuid has no pointer arguments and cannot fail.
    unsafe { libc::geteuid() }
}

#[allow(
    clippy::useless_conversion,
    reason = "Linux stat field widths vary by ABI"
)]
fn inspect(directory: &File, name: &CStr) -> Result<Option<Leaf>, VacancyError> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    // fstatat writes stat on success and never opens or follows the leaf.
    if unsafe {
        libc::fstatat(
            directory.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return match io::Error::last_os_error().kind() {
            ErrorKind::NotFound => Ok(None),
            _ => Err(VacancyError::store()),
        };
    }
    let stat = unsafe { stat.assume_init() };
    Ok(Some(Leaf {
        device: stat.st_dev.into(),
        inode: stat.st_ino.into(),
        owner: stat.st_uid,
        mode: stat.st_mode,
        links: stat.st_nlink.into(),
        size: u64::try_from(stat.st_size).map_err(|_| VacancyError::store())?,
    }))
}

struct Profile<'a> {
    path: &'a Path,
    directory: File,
    original: Leaf,
}

impl<'a> Profile<'a> {
    fn open(path: &'a Path) -> Result<Self, VacancyError> {
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|_| VacancyError::store())?;
        let original = directory
            .metadata()
            .map_err(|_| VacancyError::store())?
            .into();
        let profile = Self {
            path,
            directory,
            original,
        };
        profile.recheck()?;
        Ok(profile)
    }

    fn recheck(&self) -> Result<(), VacancyError> {
        let current: Leaf = fs::symlink_metadata(self.path)
            .map_err(|_| VacancyError::store())?
            .into();
        let held: Leaf = self
            .directory
            .metadata()
            .map_err(|_| VacancyError::store())?
            .into();
        // Contents can change while the original profile directory remains the same.
        let identity = |leaf: Leaf| (leaf.device, leaf.inode, leaf.owner, leaf.mode);
        if current.mode & libc::S_IFMT != libc::S_IFDIR
            || current.mode & 0o022 != 0
            || current.owner != effective_user()
            || identity(current) != identity(self.original)
            || identity(held) != identity(self.original)
        {
            return Err(VacancyError::store());
        }
        Ok(())
    }
}

struct Stage<'a> {
    directory: &'a File,
    name: CString,
    original: Leaf,
    unpublished: bool,
}

impl<'a> Stage<'a> {
    fn create(directory: &'a File) -> Result<Self, VacancyError> {
        let name = CString::new(format!(".destination-init-{}", Uuid::new_v4()))
            .map_err(|_| VacancyError::store())?;
        // The name is private and unpublished. Exclusive creation opens no previous inode.
        const PRIVATE_MODE: libc::mode_t = 0o600;
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                PRIVATE_MODE,
            )
        };
        if fd < 0 {
            return Err(VacancyError::store());
        }
        // openat returned a new descriptor owned only by this temporary File.
        let file = unsafe { File::from_raw_fd(fd) };
        let original: Leaf = file.metadata().map_err(|_| VacancyError::store())?.into();
        let stage = Self {
            directory,
            name,
            original,
            unpublished: true,
        };
        drop(file);
        if !original.is_private_file() || original.mode & 0o7777 != 0o600 || original.size != 0 {
            return Err(VacancyError::store());
        }
        stage.recheck()?;
        Ok(stage)
    }

    fn recheck(&self) -> Result<(), VacancyError> {
        if inspect(self.directory, &self.name)? != Some(self.original) {
            return Err(VacancyError::store());
        }
        Ok(())
    }

    fn discard(&mut self) -> Result<(), VacancyError> {
        self.unpublished = false;
        self.recheck()?;
        // The staged name has just been checked against the originally created leaf.
        if unsafe { libc::unlinkat(self.directory.as_raw_fd(), self.name.as_ptr(), 0) } != 0 {
            return Err(VacancyError::store());
        }
        Ok(())
    }
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if self.unpublished {
            let _ = self.discard();
        }
    }
}

pub(super) fn publish_empty(
    root: &Path,
    leaf: &str,
    required_profile: Option<(u64, u64)>,
) -> Result<StoreFile, VacancyError> {
    if Path::new(leaf).file_name() != Some(OsStr::new(leaf)) {
        return Err(VacancyError::store());
    }
    let profile = Profile::open(root)?;
    // Check the held directory, before an unpublished file can be created.
    if required_profile
        .is_some_and(|expected| expected != (profile.original.device, profile.original.inode))
    {
        return Err(VacancyError::store());
    }
    let name = CString::new(leaf).map_err(|_| VacancyError::store())?;
    let directory = &profile.directory;
    let mut stage = Stage::create(directory)?;
    #[cfg(test)]
    super::creation_tests::before_publish(root, leaf);
    if inspect(directory, &name)?.is_none() {
        for suffix in ["-wal", "-shm", "-journal"] {
            let sidecar =
                CString::new(format!("{leaf}{suffix}")).map_err(|_| VacancyError::store())?;
            if inspect(directory, &sidecar)?.is_some() && inspect(directory, &name)?.is_none() {
                return Err(VacancyError::store());
            }
        }
    }

    profile.recheck()?;
    stage.recheck()?;
    // One syscall publishes the empty inode with a single link, after its raw
    // file descriptor was closed. Both names are in the same held directory.
    let fd = directory.as_raw_fd();
    let result = unsafe {
        libc::renameat2(
            fd,
            stage.name.as_ptr(),
            fd,
            name.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    let expected = if result == 0 {
        stage.unpublished = false;
        Some(stage.original)
    } else if io::Error::last_os_error().kind() == ErrorKind::AlreadyExists {
        stage.discard()?;
        None
    } else {
        return Err(VacancyError::store());
    };
    profile.recheck()?;
    let winner = inspect(directory, &name)?
        .filter(|file| file.is_private_file())
        .ok_or_else(VacancyError::store)?;
    if expected.is_some_and(|expected| expected != winner) {
        return Err(VacancyError::store());
    }
    let binding = StoreFile::bind(root, leaf, true).map_err(|_| VacancyError::store())?;
    let original = (
        (profile.original.device, profile.original.inode),
        (winner.device, winner.inode),
    );
    if binding.witness().map_err(|_| VacancyError::store())? != original
        || inspect(directory, &name)? != Some(winner)
    {
        return Err(VacancyError::store());
    }
    profile.recheck()?;
    #[cfg(test)]
    if expected.is_some() {
        super::creation_tests::visible(root, leaf);
    }
    Ok(binding)
}
