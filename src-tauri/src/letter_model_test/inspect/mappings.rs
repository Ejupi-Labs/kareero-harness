//! Match the sealed inputs by kernel identity. The kernel may show identical
//! memfd names for every library, so a basename in maps is never proof.
use super::{MODEL, PROGRAM, Result, Status, install};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, Metadata},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::Path,
};

const SIZE: u64 = 2_497_280_256;
const SEALS: i32 = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Id(u32, u32, u64);

impl Id {
    fn from_stat(info: &Metadata) -> Self {
        Self(libc::major(info.dev()), libc::minor(info.dev()), info.ino())
    }

    fn linked(path: &Path, file: &File, size: u64, pid: u32) -> Result<Self> {
        let fd = file.as_raw_fd();
        let target = format!("/proc/self/fd/{fd}");
        let link = fs::read_link(path).map_err(|_| Status::Isolation)?;
        if fd < 3 || link.as_os_str().as_bytes() != target.as_bytes() {
            return Err(Status::Isolation);
        }
        let info = file.metadata().map_err(|_| Status::Isolation)?;
        // SAFETY: F_GET_SEALS only queries the owned descriptor.
        let seals = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
        if !info.is_file() || info.len() != size || seals != SEALS {
            return Err(Status::Isolation);
        }
        // The link resolves relative to the process opening it. Check the
        // same descriptor slot in the held child as well as our own.
        let id = Self::from_stat(&info);
        let local = fs::metadata(path).map_err(|_| Status::Isolation)?;
        let inherited =
            fs::metadata(format!("/proc/{pid}/fd/{fd}")).map_err(|_| Status::Isolation)?;
        if Self::from_stat(&local) != id || Self::from_stat(&inherited) != id {
            return Err(Status::Isolation);
        }
        Ok(id)
    }
}

#[derive(PartialEq)]
pub(super) struct Inputs {
    program: Id,
    required: HashSet<Id>,
    cpus: HashSet<Id>,
    model: Id,
}

impl Inputs {
    pub(super) fn linked(held: &install::Installation, pid: u32) -> Result<Self> {
        let model = Id::linked(Path::new(MODEL), &held.model, SIZE, pid)?;
        let mut files = HashMap::new();
        let mut runtime = held.runtime.iter();
        for (name, size) in install::members() {
            let (member, descriptor) = runtime.next().ok_or(Status::Isolation)?;
            if *member != name {
                return Err(Status::Isolation);
            }
            let file = Id::linked(&Path::new("/runtime").join(name), descriptor, size, pid)?;
            if file == model || files.values().any(|id| *id == file) {
                return Err(Status::Isolation);
            }
            files.insert(name, file);
        }
        if runtime.next().is_some() {
            return Err(Status::Isolation);
        }
        let program = *files.get("llama-server").ok_or(Status::Isolation)?;
        let mut cpus = HashSet::new();
        let mut required = HashSet::new();
        for (name, id) in files {
            if name.starts_with("libggml-cpu-") {
                cpus.insert(id);
            } else {
                required.insert(id);
            }
        }
        Ok(Self {
            program,
            required,
            cpus,
            model,
        })
    }

    pub(super) fn running(&self, pid: u32) -> Result<()> {
        let exe = fs::metadata(format!("/proc/{pid}/exe")).map_err(|_| Status::Isolation)?;
        if Id::from_stat(&exe) != self.program {
            return Err(Status::Isolation);
        }
        let cmd = super::proc_text(pid, "cmdline", 4096)?;
        let args = cmd.strip_suffix('\0').ok_or(Status::Isolation)?.split('\0');
        if !args.eq(std::iter::once(PROGRAM).chain(super::SERVER_ARGS.iter().copied())) {
            return Err(Status::Isolation);
        }
        Ok(())
    }

    pub(super) fn verify(&self, maps: &str) -> Result<Loaded> {
        let mut missing = self.required.clone();
        let mut backend = None;
        let mut weights = Vec::new();
        for line in maps.lines() {
            let mut fields = line.split_ascii_whitespace();
            let span = fields.next().ok_or(Status::Isolation)?;
            let access = fields.next().ok_or(Status::Isolation)?;
            let offset = hex(fields.next().ok_or(Status::Isolation)?)?;
            let (major, minor) = pair(fields.next().ok_or(Status::Isolation)?, ':')?;
            let inode = fields
                .next()
                .and_then(|s| s.parse().ok())
                .ok_or(Status::Isolation)?;
            let id = Id(
                major.try_into().map_err(|_| Status::Isolation)?,
                minor.try_into().map_err(|_| Status::Isolation)?,
                inode,
            );
            if id == self.model {
                let (start, end) = pair(span, '-')?;
                let length = end.checked_sub(start).ok_or(Status::Isolation)?;
                let limit = offset.checked_add(length).ok_or(Status::Isolation)?;
                if !matches!(access, "r--p" | "r--s")
                    || length == 0
                    || limit > SIZE.next_multiple_of(65536)
                {
                    return Err(Status::Isolation);
                }
                weights.push((offset, limit));
            } else if self.required.contains(&id) || self.cpus.contains(&id) {
                if access == "r-xp" {
                    missing.remove(&id);
                    if self.cpus.contains(&id)
                        && backend.replace(id).is_some_and(|prior| prior != id)
                    {
                        return Err(Status::Isolation);
                    }
                } else if !matches!(access, "r--p" | "rw-p" | "---p") {
                    return Err(Status::Isolation);
                }
            } else if !system_mapping(inode, access, fields.next().unwrap_or("")) {
                return Err(Status::Isolation);
            }
        }
        weights.sort_unstable();
        // The loader releases unused header and tail pages. Count distinct
        // file bytes, not virtual memory or a token mapping of the header.
        let mut previous = 0;
        let mut mapped = 0;
        for &(start, end) in &weights {
            if start < previous || start >= SIZE {
                return Err(Status::Isolation);
            }
            mapped += end.min(SIZE) - start;
            previous = end;
        }
        if !missing.is_empty() || mapped < 2_477_322_240 {
            return Err(Status::Isolation);
        }
        Ok(Loaded {
            backend: backend.ok_or(Status::Isolation)?,
            weights,
        })
    }
}

#[derive(PartialEq)]
pub(super) struct Loaded {
    backend: Id,
    weights: Vec<(u64, u64)>,
}

fn hex(field: &str) -> Result<u64> {
    u64::from_str_radix(field, 16).map_err(|_| Status::Isolation)
}

fn pair(field: &str, separator: char) -> Result<(u64, u64)> {
    let (a, b) = field.split_once(separator).ok_or(Status::Isolation)?;
    Ok((hex(a)?, hex(b)?))
}

fn system_mapping(inode: u64, access: &str, path: &str) -> bool {
    if inode == 0 {
        return !access.contains('x') || path == "[vdso]";
    }
    let name = path.rsplit('/').next().unwrap_or("");
    (path.starts_with("/lib/") || path.starts_with("/usr/lib/") || path.starts_with("/lib64/"))
        && name.contains(".so")
        && !["libggml", "libllama", "libmtmd"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        && !(access.contains('w') && access.contains('x'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::{fd::FromRawFd, unix::fs::symlink};

    fn tiny(seals: i32) -> File {
        // SAFETY: the name is a static C string and both flags are defined by Linux.
        let fd = unsafe {
            libc::memfd_create(
                c"letter-test".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        assert!(fd >= 3);
        // SAFETY: memfd_create gave us sole ownership of a new descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(3).unwrap();
        // SAFETY: the borrowed descriptor is live and seals contains integer flags.
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) }, 0);
        File::open(format!("/proc/self/fd/{fd}")).unwrap()
    }

    #[test]
    fn only_the_original_descriptor_slot_and_exact_private_link_are_accepted() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("member");
        let pid = std::process::id();
        let file = tiny(SEALS);
        let other = tiny(SEALS);
        let duplicate = file.try_clone().unwrap();
        let fd = file.as_raw_fd();
        symlink(format!("/proc/self/fd/{fd}"), &path).unwrap();
        let id = Id::linked(&path, &file, 3, pid).unwrap();
        assert!(id == Id::from_stat(&file.metadata().unwrap()));
        assert!(Id::linked(&path, &other, 3, pid).is_err());
        assert!(Id::linked(&path, &duplicate, 3, pid).is_err());
        assert!(Id::linked(&path, &file, 2, pid).is_err());
        assert!(Id::linked(&path, &file, 3, 0).is_err());
        fs::remove_file(&path).unwrap();
        for target in [
            format!("/proc/self//fd/{fd}"),
            format!("/proc/{pid}/fd/{fd}"),
        ] {
            symlink(target, &path).unwrap();
            assert!(Id::linked(&path, &file, 3, pid).is_err());
            fs::remove_file(&path).unwrap();
        }
        fs::write(&path, b"abc").unwrap();
        assert!(Id::linked(&path, &file, 3, pid).is_err());
    }

    #[test]
    fn even_an_exact_link_cannot_admit_incomplete_seals() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("member");
        let file = tiny(SEALS & !libc::F_SEAL_WRITE);
        symlink(format!("/proc/self/fd/{}", file.as_raw_fd()), &path).unwrap();
        assert!(Id::linked(&path, &file, 3, std::process::id()).is_err());
    }

    #[test]
    fn memfd_names_cannot_substitute_for_immutable_mounts() {
        let inputs = Inputs {
            program: Id(0, 1, 21),
            required: HashSet::from([Id(0, 1, 21), Id(0, 1, 22)]),
            cpus: HashSet::from([Id(0, 1, 23), Id(0, 1, 24)]),
            model: Id(0, 1, 25),
        };
        let maps = format!(
            "1000-2000 r-xp 0 00:01 21 /memfd:letter-test (deleted)\n\
            2000-3000 r-xp 0 00:01 22 /memfd:letter-test (deleted)\n\
            3000-4000 r-xp 0 00:01 23 /memfd:letter-test (deleted)\n\
            4000-5000 r-xp 0 08:02 19 /usr/lib/libc.so.6\n\
            5000-{:x} r--s 0 00:01 25 /memfd:letter-test (deleted)\n",
            0x5000 + 2_477_322_240_u64,
        );
        assert!(inputs.verify(&maps).is_ok());
        for change in [
            maps.replace("00:01 25", "00:02 25"),
            maps.replace("01 22", "01 21"),
            maps.replace("01 23", "01 22"),
            maps.replace("r--s", "rw-s"),
            maps.replace("libc.so.6", "libggml-base.so"),
            maps.replace("5000-", "6000-"),
            format!("{maps}1000-2000 r-xp 0 00:01 24 /memfd:letter-test (deleted)"),
            format!("{maps}1000-2000 r--s 0 00:01 25 /memfd:letter-test (deleted)"),
        ] {
            assert!(inputs.verify(&change).is_err());
        }
    }
}
