//! Keep the original objects alive between Review and first admission. O_PATH
//! does not close an independent SQLite data descriptor and release its locks.
use super::{Error, Witness};
use std::path::Path;

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::{
        ffi::CString,
        fs::File,
        io::{ErrorKind, Read},
        mem::size_of,
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
        sync::atomic::{AtomicBool, Ordering},
    };

    const MATERIALS: &str = crate::campaign_materials::FILE;
    const DOCUMENTS: &str = crate::career_documents::FILE;
    type Identity = (u64, u64);
    pub(super) struct Custody {
        directory: File,
        materials: File,
        documents: Option<File>,
        changes: File,
        retired: AtomicBool,
    }

    fn descriptor(raw: i32) -> Result<File, std::io::Error> {
        if raw < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            // The caller transfers the newly returned descriptor exactly once.
            Ok(unsafe { File::from_raw_fd(raw) })
        }
    }

    fn open_leaf(directory: &File, name: &str) -> Result<Option<File>, Error> {
        let name = CString::new(name).map_err(|_| Error::StoreUnavailable)?;
        let flags = libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let result =
            descriptor(unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags) });
        match result {
            Ok(file) => {
                identity(&file, false)?;
                Ok(Some(file))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Error::StoreUnavailable),
        }
    }

    fn identity(file: &File, directory: bool) -> Result<Identity, Error> {
        let meta = file.metadata().map_err(|_| Error::StoreUnavailable)?;
        let valid = if directory {
            meta.is_dir() && meta.mode() & 0o022 == 0
        } else {
            meta.is_file() && meta.nlink() == 1 && meta.mode() & 0o077 == 0
        };
        if !valid || meta.uid() != unsafe { libc::geteuid() } {
            return Err(Error::StoreUnavailable);
        }
        Ok((meta.dev(), meta.ino()))
    }

    fn open_directory(root: &Path) -> Result<File, Error> {
        let path =
            CString::new(root.as_os_str().as_bytes()).map_err(|_| Error::StoreUnavailable)?;
        let flags = libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let directory = descriptor(unsafe { libc::open(path.as_ptr(), flags) })
            .map_err(|_| Error::StoreUnavailable)?;
        identity(&directory, true)?;
        Ok(directory)
    }

    impl Custody {
        pub(super) fn capture(root: &Path) -> Result<Self, Error> {
            let directory = open_directory(root)?;
            let changes =
                descriptor(unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) })
                    .map_err(|_| Error::StoreUnavailable)?;
            let held = CString::new(format!("/proc/self/fd/{}", directory.as_raw_fd()))
                .map_err(|_| Error::StoreUnavailable)?;
            let mask = libc::IN_MOVE_SELF
                | libc::IN_DELETE_SELF
                | libc::IN_ATTRIB
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_ONLYDIR;
            if unsafe { libc::inotify_add_watch(changes.as_raw_fd(), held.as_ptr(), mask) } < 0 {
                return Err(Error::StoreUnavailable);
            }
            let materials = open_leaf(&directory, MATERIALS)?.ok_or(Error::ReviewUnavailable)?;
            let documents = open_leaf(&directory, DOCUMENTS)?;
            let result = Self {
                directory,
                materials,
                documents,
                changes,
                retired: AtomicBool::new(false),
            };
            result.events_unchanged()?;
            Ok(result)
        }

        fn events_unchanged(&self) -> Result<(), Error> {
            if self.retired.load(Ordering::Acquire) {
                return Err(Error::StaleEvidence);
            }
            let mut reader = &self.changes;
            let mut buf = [0u8; 8192];
            // If unrelated directory traffic exceeds this bound, refresh Review.
            for _ in 0..8 {
                let length = match reader.read(&mut buf) {
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Ok(n) if n > 0 => n,
                    _ => break,
                };
                let mut offset = 0;
                while offset < length {
                    let header = size_of::<libc::inotify_event>();
                    if length - offset < header {
                        return self.retire();
                    }
                    // inotify events use native-endian wd, mask, cookie, name length.
                    let mask = u32::from_ne_bytes(buf[offset + 4..offset + 8].try_into().unwrap());
                    let count =
                        u32::from_ne_bytes(buf[offset + 12..offset + 16].try_into().unwrap())
                            as usize;
                    offset += header;
                    if count > length - offset {
                        return self.retire();
                    }
                    let name = buf[offset..offset + count]
                        .split(|byte| *byte == 0)
                        .next()
                        .unwrap_or_default();
                    if mask
                        & (libc::IN_MOVE_SELF
                            | libc::IN_DELETE_SELF
                            | libc::IN_UNMOUNT
                            | libc::IN_IGNORED
                            | libc::IN_Q_OVERFLOW)
                        != 0
                        || name.is_empty()
                        || name == MATERIALS.as_bytes()
                        || name == DOCUMENTS.as_bytes()
                        || self.documents.is_none()
                            && name
                                .strip_prefix(DOCUMENTS.as_bytes())
                                .is_some_and(|suffix| {
                                    matches!(suffix, b"-wal" | b"-shm" | b"-journal")
                                })
                    {
                        return self.retire();
                    }
                    offset += count;
                }
            }
            self.retire()
        }

        fn retire(&self) -> Result<(), Error> {
            self.retired.store(true, Ordering::Release);
            Err(Error::StaleEvidence)
        }

        pub(super) fn verify(
            &self,
            root: &Path,
            materials: Witness,
            documents: Option<Witness>,
        ) -> Result<(), Error> {
            self.events_unchanged()?;
            let profile = identity(&self.directory, true)?;
            let expected = (profile, identity(&self.materials, false)?);
            let existing = self
                .documents
                .as_ref()
                .map(|file| identity(file, false).map(|id| (profile, id)))
                .transpose()?;
            // On Unix, closing another ordinary data descriptor for this
            // SQLite inode can release the process's live transaction locks.
            // Every independent namespace check here uses O_PATH only.
            let directory = open_directory(root)?;
            let named_materials = open_leaf(&directory, MATERIALS)?.ok_or(Error::StaleEvidence)?;
            let named_documents = open_leaf(&directory, DOCUMENTS)?;
            // As the document store answers: a first save which did not finish
            // counts as absent. The file itself is still held and compared.
            let saved = existing.filter(|_| {
                !crate::career_document_db::unfinished_first_save(
                    root,
                    DOCUMENTS,
                    crate::career_document_db::StoreKind::Documents,
                )
            });
            if materials != expected
                || documents != saved
                || identity(&directory, true)? != profile
                || identity(&named_materials, false)? != expected.1
                || named_documents
                    .as_ref()
                    .map(|file| identity(file, false))
                    .transpose()?
                    != existing.map(|owner| owner.1)
            {
                return self.retire();
            }
            if existing.is_none() {
                for suffix in ["-wal", "-shm", "-journal"] {
                    if open_leaf(&directory, &format!("{DOCUMENTS}{suffix}"))?.is_some() {
                        return self.retire();
                    }
                }
            }
            self.events_unchanged()
        }
    }
}

pub(super) struct PhysicalCustody {
    #[cfg(target_os = "linux")]
    inner: platform::Custody,
}
impl PhysicalCustody {
    pub(super) fn capture(root: &Path) -> Result<Self, Error> {
        #[cfg(target_os = "linux")]
        {
            Ok(Self {
                inner: platform::Custody::capture(root)?,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = root;
            Err(Error::ReviewUnavailable)
        }
    }
    pub(super) fn verify(
        &self,
        root: &Path,
        materials: Witness,
        documents: Option<Witness>,
    ) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        {
            self.inner.verify(root, materials, documents)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (root, materials, documents);
            Err(Error::ReviewUnavailable)
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use rusqlite::{Connection, ErrorCode};
    use std::{env, fs, os::unix::fs::OpenOptionsExt, process::Command, time::Duration};

    #[test]
    fn a_stopped_first_document_save_can_be_presented_and_its_file_is_still_watched() {
        for journal in [false, true] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let create = |name: &str| {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(root.join(name))
                    .unwrap()
            };
            let materials = crate::campaign_materials::FILE;
            create(materials);
            create(crate::career_documents::FILE);
            if journal {
                // A journal which SQLite had not synced yet.
                std::io::Write::write_all(
                    &mut create("career-documents.sqlite3-journal"),
                    &[0; 512],
                )
                .unwrap();
            }
            let material = crate::store_file::StoreFile::bind(root, materials, true)
                .unwrap()
                .witness()
                .unwrap();
            let documents = crate::career_documents::DocumentStore::new(root)
                .identity()
                .unwrap();
            assert_eq!(documents, None);
            let custody = PhysicalCustody::capture(root).unwrap();
            custody.verify(root, material, documents).unwrap();
            fs::remove_file(root.join(crate::career_documents::FILE)).unwrap();
            assert!(matches!(
                custody.verify(root, material, documents),
                Err(Error::StaleEvidence)
            ));
        }
    }

    #[test]
    fn rechecking_the_presented_files_preserves_the_original_sqlite_writer_reservation() {
        const ROOT: &str = "KAREERO_PRESENTED_FILE_LOCK_PROFILE";
        const BUSY: &str = "KAREERO_PRESENTED_FILE_EXPECTED_BUSY";
        let materials = crate::campaign_materials::FILE;
        if let Some(root) = env::var_os(ROOT) {
            let db = Connection::open(Path::new(&root).join(materials)).unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            let reservation = db.execute_batch("BEGIN IMMEDIATE");
            if env::var_os(BUSY).is_some() {
                assert_eq!(
                    reservation.unwrap_err().sqlite_error_code(),
                    Some(ErrorCode::DatabaseBusy)
                );
            } else {
                reservation.unwrap();
                db.execute_batch("ROLLBACK").unwrap();
            }
            return;
        }

        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let file = root.join(materials);
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
            .unwrap();
        let db = Connection::open(file).unwrap();
        db.execute_batch("PRAGMA journal_mode=DELETE; CREATE TABLE example(value TEXT)")
            .unwrap();
        let name = concat!(
            module_path!(),
            "::rechecking_the_presented_files_preserves_the_original_sqlite_writer_reservation"
        );
        let (_, name) = name.split_once("::").unwrap();
        let second_writer = |busy| {
            let mut probe = Command::new(env::current_exe().unwrap());
            probe
                .args(["--exact", name, "--nocapture"])
                .env(ROOT, root)
                .env_remove(BUSY);
            if busy {
                probe.env(BUSY, "1");
            }
            let out = probe.output().unwrap();
            assert!(
                out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
                "second writer expected busy={busy}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let material = crate::store_file::StoreFile::bind(root, materials, true)
            .unwrap()
            .witness()
            .unwrap();
        for present in [false, true] {
            if present {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(root.join(crate::career_documents::FILE))
                    .unwrap();
            }
            let documents = crate::career_documents::DocumentStore::new(root)
                .identity()
                .unwrap();
            let custody = PhysicalCustody::capture(root).unwrap();
            db.execute_batch("BEGIN IMMEDIATE").unwrap();
            second_writer(true);
            custody.verify(root, material, documents).unwrap();
            second_writer(true);
            db.execute_batch("COMMIT").unwrap();
            second_writer(false);
        }
    }
}
