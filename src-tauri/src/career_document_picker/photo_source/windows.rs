use super::{VacancyError, unavailable};
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, FileBasicInfo,
    FileIdInfo, GetDriveTypeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
    GetFileType,
};

fn safe_component(name: &OsStr) -> bool {
    let wide: Vec<_> = name.encode_wide().collect();
    if wide.is_empty()
        || wide
            .iter()
            .any(|unit| matches!(*unit, 0..=31 | 34 | 42 | 58 | 60 | 62 | 63 | 124))
        || matches!(wide.last().copied(), Some(32 | 46))
    {
        return false;
    }
    // Reserve all DOS device aliases before any filesystem call, including
    // the superscript spellings Windows treats as COM/LPT numbers.
    let text = name.to_string_lossy();
    let stem = text
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "CONIN$" | "CONOUT$" | "PRN" | "AUX" | "NUL" | "CLOCK$"
    ) {
        return false;
    }
    for prefix in ["COM", "LPT"] {
        if stem.strip_prefix(prefix).is_some_and(|number| {
            matches!(
                number,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        }) {
            return false;
        }
    }
    true
}

fn qualified_path(path: &Path) -> bool {
    let mut components = path.components();
    let drive = match components.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
            _ => return false,
        },
        _ => return false,
    };
    if components.next() != Some(Component::RootDir)
        || path.file_name().is_none()
        || !components.all(|part| matches!(part, Component::Normal(name) if safe_component(name)))
    {
        return false;
    }
    // Local fixed, removable, optical or RAM drive. UNC paths, mapped
    // remote drives and Windows device namespaces are outside this chooser.
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Identity {
    volume: u64,
    file: [u8; 16],
}

fn handle_identity(
    file: &File,
    directory: bool,
) -> Result<(Identity, BY_HANDLE_FILE_INFORMATION), VacancyError> {
    let handle = file.as_raw_handle();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut id = FILE_ID_INFO::default();
    let valid = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK
            && GetFileInformationByHandle(handle, &mut info) != 0
            && GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                (&mut id as *mut FILE_ID_INFO).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            ) != 0
    };
    if !valid
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
        || id.FileId.Identifier.iter().all(|byte| *byte == 0)
    {
        return Err(unavailable());
    }
    Ok((
        Identity {
            volume: id.VolumeSerialNumber,
            file: id.FileId.Identifier,
        },
        info,
    ))
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct FileFacts {
    id: Identity,
    size: u64,
    modified: i64,
    changed: i64,
    created: i64,
    attributes: u32,
}

fn facts(file: &File) -> Result<FileFacts, VacancyError> {
    let (id, info) = handle_identity(file, false)?;
    let mut basic = FILE_BASIC_INFO::default();
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&mut basic as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
    } == 0
        || basic.ChangeTime <= 0
        || basic.LastWriteTime <= 0
        || basic.FileAttributes != info.dwFileAttributes
    {
        return Err(unavailable());
    }
    let size = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
    let metadata = file.metadata().map_err(|_| unavailable())?;
    if !metadata.is_file() || metadata.len() != size {
        return Err(unavailable());
    }
    Ok(FileFacts {
        id,
        size,
        modified: basic.LastWriteTime,
        changed: basic.ChangeTime,
        created: basic.CreationTime,
        attributes: basic.FileAttributes,
    })
}

fn attribute_handle(path: &Path, directory: bool) -> Result<File, VacancyError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(unavailable());
    }
    let share = if directory {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    } else {
        FILE_SHARE_READ
    };
    let flags = FILE_FLAG_OPEN_REPARSE_POINT
        | if directory {
            FILE_FLAG_BACKUP_SEMANTICS
        } else {
            0
        };
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(share)
        .custom_flags(flags)
        .open(path)
        .map_err(|_| unavailable())
}

struct DirectoryRoute(Vec<(PathBuf, File, Identity)>);

impl DirectoryRoute {
    fn new(path: &Path) -> Result<Self, VacancyError> {
        let mut directories = Vec::new();
        let mut ancestors = path.ancestors().skip(1).collect::<Vec<_>>();
        if ancestors.len() > 128 {
            return Err(unavailable());
        }
        ancestors.reverse();
        for directory in ancestors {
            if !directory.has_root() {
                continue;
            }
            // These original route handles are opened without delete sharing.
            let handle = attribute_handle(directory, true)?;
            let (identity, _) = handle_identity(&handle, true)?;
            directories.push((directory.to_owned(), handle, identity));
        }
        Ok(Self(directories))
    }

    fn current(&self) -> bool {
        self.0.iter().all(|(path, original, id)| {
            handle_identity(original, true).is_ok_and(|(current, _)| current == *id)
                && attribute_handle(path, true)
                    .and_then(|current| handle_identity(&current, true))
                    .is_ok_and(|(named, _)| named == *id)
        })
    }
}

pub(super) struct BoundSource<'a> {
    path: &'a Path,
    route: DirectoryRoute,
    pin: File,
    file: File,
    original: FileFacts,
}

impl<'a> BoundSource<'a> {
    pub(super) fn open(path: &'a Path) -> Result<Self, VacancyError> {
        if !qualified_path(path) {
            return Err(unavailable());
        }
        let route = DirectoryRoute::new(path)?;
        // Check the original object by attributes before opening its data.
        // The data handle also excludes simultaneous writers and deletes.
        let pin = attribute_handle(path, false)?;
        let original = facts(&pin)?;
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| unavailable())?;
        let result = Self {
            path,
            route,
            pin,
            file,
            original,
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
        self.route.current()
            && facts(&self.pin).ok() == Some(self.original)
            && facts(&self.file).ok() == Some(self.original)
            && attribute_handle(self.path, false)
                .and_then(|current| facts(&current))
                .ok()
                == Some(self.original)
            && self.route.current()
    }
}
