use super::{VacancyError, unavailable};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::NameContinuity;

#[derive(Clone, Copy, Eq, PartialEq)]
struct FileFacts {
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

fn regular(metadata: Metadata) -> Result<FileFacts, VacancyError> {
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(unavailable());
    }
    Ok(FileFacts {
        device: metadata.dev(),
        inode: metadata.ino(),
        mode: metadata.mode(),
        links: metadata.nlink(),
        size: metadata.len(),
        modified: (metadata.mtime(), metadata.mtime_nsec()),
        changed: (metadata.ctime(), metadata.ctime_nsec()),
    })
}

fn named(path: &Path) -> Result<FileFacts, VacancyError> {
    regular(fs::symlink_metadata(path).map_err(|_| unavailable())?)
}

fn opened(file: &File) -> Result<FileFacts, VacancyError> {
    regular(file.metadata().map_err(|_| unavailable())?)
}

pub(super) struct BoundSource<'a> {
    path: &'a Path,
    file: File,
    original: FileFacts,
    #[cfg(target_os = "linux")]
    pin: File,
    #[cfg(target_os = "linux")]
    continuity: NameContinuity,
    #[cfg(not(target_os = "linux"))]
    route: DirectoryRoute,
}

impl<'a> BoundSource<'a> {
    pub(super) fn open(path: &'a Path) -> Result<Self, VacancyError> {
        if path.file_name().is_none()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir))
        {
            return Err(unavailable());
        }
        #[cfg(target_os = "linux")]
        let continuity = NameContinuity::new(path)?;
        #[cfg(not(target_os = "linux"))]
        let route = DirectoryRoute::new(path)?;
        let original = named(path)?;
        #[cfg(target_os = "linux")]
        let (pin, file) = {
            use std::os::fd::AsRawFd;
            // O_PATH acquires a descriptor without opening a device, stream
            // or FIFO for data access if the name changes at this boundary.
            let pin = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(path)
                .map_err(|_| unavailable())?;
            if opened(&pin)? != original {
                return Err(unavailable());
            }
            continuity.watch_original(&pin)?;
            // Reopen the pinned regular object itself, not the selected name.
            let file = File::open(format!("/proc/self/fd/{}", pin.as_raw_fd()))
                .map_err(|_| unavailable())?;
            (pin, file)
        };
        #[cfg(not(target_os = "linux"))]
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|_| unavailable())?;
        let result = Self {
            path,
            file,
            original,
            #[cfg(target_os = "linux")]
            pin,
            #[cfg(target_os = "linux")]
            continuity,
            #[cfg(not(target_os = "linux"))]
            route,
        };
        result.current().then_some(result).ok_or_else(unavailable)
    }

    pub(super) fn len(&self) -> u64 {
        self.original.size
    }

    pub(super) fn file(&self) -> &File {
        &self.file
    }

    pub(super) fn current(&self) -> bool {
        #[cfg(target_os = "linux")]
        let route_current =
            || self.continuity.current() && opened(&self.pin).ok() == Some(self.original);
        #[cfg(not(target_os = "linux"))]
        let route_current = || self.route.current();
        route_current()
            && opened(&self.file).ok() == Some(self.original)
            && named(self.path).ok() == Some(self.original)
            && route_current()
    }
}

#[cfg(not(target_os = "linux"))]
struct DirectoryRoute(Vec<(std::path::PathBuf, u64, u64)>);

#[cfg(not(target_os = "linux"))]
impl DirectoryRoute {
    fn new(path: &Path) -> Result<Self, VacancyError> {
        let mut directories = Vec::new();
        for directory in path.ancestors().skip(1) {
            let metadata = fs::symlink_metadata(directory).map_err(|_| unavailable())?;
            if directories.len() == 128 || !metadata.is_dir() {
                return Err(unavailable());
            }
            directories.push((directory.to_owned(), metadata.dev(), metadata.ino()));
        }
        Ok(Self(directories))
    }

    fn current(&self) -> bool {
        self.0.iter().all(|(path, device, inode)| {
            fs::symlink_metadata(path).is_ok_and(|metadata| {
                metadata.is_dir() && metadata.dev() == *device && metadata.ino() == *inode
            })
        })
    }
}
