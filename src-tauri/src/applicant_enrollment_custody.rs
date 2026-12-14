//! Controlled proof for the main file actually used by enrollment SQLite.
//! Keep ordinary enrollment closed until the directory and transaction gates are proved.
//! The bundled engine registers both diagnostics when FILESTAT is enabled.
//! Build this controlled test with LIBSQLITE3_FLAGS set to
//! "-DSQLITE_ENABLE_FILESTAT -DSQLITE_ENABLE_WALSTAT".
use rusqlite::{Connection, ffi};
use serde::Deserialize;
use std::{
    ffi::{CStr, CString},
    mem::MaybeUninit,
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::NonNull,
};

#[derive(Debug)]
struct CustodyUnavailable;

#[derive(Deserialize)]
struct OpenMainFile {
    h: libc::c_int,
    vfs: String,
}

#[derive(Debug, PartialEq, Eq)]
struct ObjectIdentity(u64, u64);

struct HeldEnrollmentPath {
    workspace_path: CString,
    workspace: OwnedFd,
    writing_name: &'static CStr,
    writing: OwnedFd,
    leaf: &'static CStr,
    expected_file: ObjectIdentity,
}

fn stat_from(
    call: impl FnOnce(*mut libc::stat) -> libc::c_int,
) -> Result<libc::stat, CustodyUnavailable> {
    let mut metadata = MaybeUninit::uninit();
    if call(metadata.as_mut_ptr()) != 0 {
        return Err(CustodyUnavailable);
    }
    Ok(unsafe { metadata.assume_init() })
}

fn entry(dir: RawFd, name: &CStr) -> Result<libc::stat, CustodyUnavailable> {
    stat_from(|out| unsafe { libc::fstatat(dir, name.as_ptr(), out, libc::AT_SYMLINK_NOFOLLOW) })
}

fn descriptor(fd: RawFd) -> Result<libc::stat, CustodyUnavailable> {
    stat_from(|out| unsafe { libc::fstat(fd, out) })
}

fn private_identity(
    metadata: libc::stat,
    kind: libc::mode_t,
) -> Result<ObjectIdentity, CustodyUnavailable> {
    let uid = unsafe { libc::geteuid() };
    if uid == 0
        || metadata.st_uid != uid
        || metadata.st_mode & (libc::S_IFMT | 0o077) != kind
        || (kind == libc::S_IFREG && metadata.st_nlink != 1)
    {
        return Err(CustodyUnavailable);
    }
    Ok(ObjectIdentity(metadata.st_dev, metadata.st_ino))
}

fn hold_directory(dir: RawFd, name: &CStr) -> Result<OwnedFd, CustodyUnavailable> {
    let fd = unsafe {
        libc::openat(
            dir,
            name.as_ptr(),
            libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_PATH,
        )
    };
    if fd < 0 {
        return Err(CustodyUnavailable);
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

impl HeldEnrollmentPath {
    fn bind(
        workspace_path: &Path,
        writing_name: &'static CStr,
        leaf: &'static CStr,
    ) -> Result<Self, CustodyUnavailable> {
        let is_child = |name: &CStr| {
            let bytes = name.to_bytes();
            !bytes.is_empty() && bytes != b"." && bytes != b".." && !bytes.contains(&b'/')
        };
        if !workspace_path.is_absolute() || !is_child(writing_name) || !is_child(leaf) {
            return Err(CustodyUnavailable);
        }
        let workspace_path =
            CString::new(workspace_path.as_os_str().as_bytes()).map_err(|_| CustodyUnavailable)?;
        let workspace = hold_directory(libc::AT_FDCWD, &workspace_path)?;
        let writing = hold_directory(workspace.as_raw_fd(), writing_name)?;
        let expected_file = private_identity(entry(writing.as_raw_fd(), leaf)?, libc::S_IFREG)?;
        let held = Self {
            workspace_path,
            workspace,
            writing_name,
            writing,
            leaf,
            expected_file,
        };
        held.verify_paths()?;
        Ok(held)
    }

    fn verify_paths(&self) -> Result<(), CustodyUnavailable> {
        let workspace = self.workspace.as_raw_fd();
        let writing = self.writing.as_raw_fd();
        // Check the held directory relationships and file using metadata only.
        // In particular, do not acquire a readable database descriptor.
        if private_identity(descriptor(workspace)?, libc::S_IFDIR)?
            != private_identity(entry(libc::AT_FDCWD, &self.workspace_path)?, libc::S_IFDIR)?
            || private_identity(descriptor(writing)?, libc::S_IFDIR)?
                != private_identity(entry(workspace, self.writing_name)?, libc::S_IFDIR)?
            || private_identity(entry(writing, self.leaf)?, libc::S_IFREG)? != self.expected_file
        {
            return Err(CustodyUnavailable);
        }
        Ok(())
    }
}

fn check_open_main(
    db: &Connection,
    expected: &HeldEnrollmentPath,
) -> Result<(), CustodyUnavailable> {
    expected.verify_paths()?;
    // FILESTAT describes the live SQLite handle, unlike another open of the
    // pathname. Neither the descriptor nor the diagnostic is retained.
    let handle = unsafe { db.handle() };
    let diagnostic =
        NonNull::new(unsafe { ffi::sqlite3_str_new(handle) }).ok_or(CustodyUnavailable)?;
    let rc = unsafe {
        ffi::sqlite3_file_control(
            handle,
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_FILESTAT,
            diagnostic.as_ptr().cast(),
        )
    };
    let contents = NonNull::new(unsafe { ffi::sqlite3_str_finish(diagnostic.as_ptr()) });
    let opened = contents.and_then(|contents| {
        let parsed = (rc == ffi::SQLITE_OK)
            .then(|| unsafe { CStr::from_ptr(contents.as_ptr()) })
            .and_then(|json| serde_json::from_slice::<OpenMainFile>(json.to_bytes()).ok());
        unsafe { ffi::sqlite3_free(contents.as_ptr().cast()) };
        parsed
    });
    let file = opened.ok_or(CustodyUnavailable)?;
    if file.vfs != "unix" || file.h < 0 {
        return Err(CustodyUnavailable);
    }

    // Borrow the live descriptor within this connection's lifetime. Acquiring
    // and closing a second descriptor could release SQLite's POSIX locks.
    if private_identity(descriptor(file.h)?, libc::S_IFREG)? != expected.expected_file {
        return Err(CustodyUnavailable);
    }
    expected.verify_paths()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::OpenFlags;
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command, time::Duration};

    const LEAF: &str = "enrollment.sqlite3";

    fn setup_workspace() -> (tempfile::TempDir, std::path::PathBuf, HeldEnrollmentPath) {
        let workspace = tempfile::tempdir().unwrap();
        fs::set_permissions(workspace.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let writing = workspace.path().join("writing");
        fs::create_dir(&writing).unwrap();
        fs::set_permissions(&writing, fs::Permissions::from_mode(0o700)).unwrap();
        let path = writing.join(LEAF);
        create_registry(&path);
        let held =
            HeldEnrollmentPath::bind(workspace.path(), c"writing", c"enrollment.sqlite3").unwrap();
        (workspace, path, held)
    }

    fn create_registry(path: &Path) {
        let db = Connection::open(path).unwrap();
        db.execute_batch("CREATE TABLE fixture (value INTEGER); INSERT INTO fixture VALUES (7)")
            .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    fn readonly(path: &Path) -> Connection {
        Connection::open_with_flags_and_vfs(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            "unix",
        )
        .unwrap()
    }

    fn prohibit_opens_on_this_test_thread() {
        use libc::*;
        let statement = |code, k, jt, jf| sock_filter {
            code: code as u16,
            jt,
            jf,
            k,
        };
        let deny = statement(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | EPERM as u32, 0, 0);
        // The filter belongs only to this fixture thread. Positive setup has
        // already opened SQLite and held the workspace and writing directory.
        let mut instructions = vec![statement(BPF_LD | BPF_W | BPF_ABS, 0, 0, 0)];
        for number in [
            SYS_openat,
            SYS_openat2,
            #[cfg(target_arch = "x86_64")]
            SYS_open,
            #[cfg(target_arch = "x86_64")]
            SYS_creat,
        ] {
            instructions.push(statement(BPF_JMP | BPF_JEQ | BPF_K, number as u32, 0, 1));
            instructions.push(deny);
        }
        instructions.push(statement(BPF_RET | BPF_K, SECCOMP_RET_ALLOW, 0, 0));
        let filter = sock_fprog {
            len: u16::try_from(instructions.len()).unwrap(),
            filter: instructions.as_mut_ptr(),
        };
        assert_eq!(unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }, 0);
        assert_eq!(
            unsafe { syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &filter) },
            0
        );
    }

    #[test]
    fn custody_recheck_passes_while_a_new_readable_database_open_is_forbidden() {
        let (_workspace, path, expected) = setup_workspace();
        let worker = std::thread::spawn(move || {
            let db = readonly(&path);
            assert!(fs::File::open(&path).is_ok());
            prohibit_opens_on_this_test_thread();
            let denied = fs::File::open(&path).unwrap_err();
            assert_eq!(denied.raw_os_error(), Some(libc::EPERM));
            check_open_main(&db, &expected).unwrap();
        });
        worker.join().unwrap();
    }

    #[test]
    fn reads_from_the_verified_borrowed_sqlite_main_file() {
        let (_workspace, path, expected) = setup_workspace();
        let before = fs::read(&path).unwrap();
        let db = readonly(&path);
        check_open_main(&db, &expected).unwrap();
        let value: i64 = db
            .query_row("SELECT value FROM fixture", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, 7);
        check_open_main(&db, &expected).unwrap();
        drop(db);
        assert_eq!(fs::read(&path).unwrap(), before);
        for suffix in ["-wal", "-shm", "-journal"] {
            assert!(
                !path
                    .parent()
                    .unwrap()
                    .join(format!("{LEAF}{suffix}"))
                    .exists()
            );
        }
    }

    #[test]
    fn refuses_a_byte_identical_substitute_opened_before_original_path_restoration() {
        let (_workspace, path, expected) = setup_workspace();
        let writing = path.parent().unwrap();
        let original = writing.join("held-original");
        let alternate = writing.join("alternate");
        fs::copy(&path, &alternate).unwrap();
        assert_eq!(fs::read(&path).unwrap(), fs::read(&alternate).unwrap());
        fs::rename(&path, &original).unwrap();
        fs::rename(&alternate, &path).unwrap();
        let substitute_db = readonly(&path);
        fs::rename(&path, &alternate).unwrap();
        fs::rename(&original, &path).unwrap();

        expected.verify_paths().unwrap();
        assert!(check_open_main(&substitute_db, &expected).is_err());
        drop(substitute_db);
        check_open_main(&readonly(&path), &expected).unwrap();
        assert_eq!(fs::read(&path).unwrap(), fs::read(&alternate).unwrap());
    }

    #[test]
    fn detects_workspace_and_writing_directory_replacement_with_the_original_live_file() {
        let (workspace, path, expected) = setup_workspace();
        let db = readonly(&path);
        let writing = path.parent().unwrap();
        let displaced_writing = workspace.path().join("displaced-writing");
        fs::rename(writing, &displaced_writing).unwrap();
        fs::create_dir(writing).unwrap();
        fs::set_permissions(writing, fs::Permissions::from_mode(0o700)).unwrap();
        fs::copy(displaced_writing.join(LEAF), &path).unwrap();
        assert!(check_open_main(&db, &expected).is_err());
        fs::remove_dir_all(writing).unwrap();
        fs::rename(&displaced_writing, writing).unwrap();
        check_open_main(&db, &expected).unwrap();

        let parent = tempfile::tempdir().unwrap();
        let displaced_root = parent.path().join("displaced-workspace");
        fs::rename(workspace.path(), &displaced_root).unwrap();
        fs::create_dir(workspace.path()).unwrap();
        fs::set_permissions(workspace.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(check_open_main(&db, &expected).is_err());
        fs::remove_dir(workspace.path()).unwrap();
        fs::rename(&displaced_root, workspace.path()).unwrap();
        check_open_main(&db, &expected).unwrap();
    }

    #[test]
    fn borrowed_main_custody_preserves_the_reader_lock_across_processes() {
        const CHILD_PATH: &str = "KAREERO_ENROLLMENT_LOCK_TEST_PATH";
        const CHILD_EXPECT: &str = "KAREERO_ENROLLMENT_LOCK_TEST_EXPECT";
        if let Some(path) = std::env::var_os(CHILD_PATH) {
            let db = Connection::open_with_flags_and_vfs(
                path,
                OpenFlags::SQLITE_OPEN_READ_WRITE,
                "unix",
            )
            .unwrap();
            db.busy_timeout(Duration::ZERO).unwrap();
            let result = db.execute_batch("BEGIN EXCLUSIVE; ROLLBACK;");
            if std::env::var(CHILD_EXPECT).as_deref() == Ok("blocked") {
                assert!(
                    matches!(result, Err(rusqlite::Error::SqliteFailure(ref error, _))
                    if error.code == rusqlite::ErrorCode::DatabaseBusy)
                );
            } else {
                assert_eq!(std::env::var(CHILD_EXPECT).as_deref(), Ok("released"));
                result.unwrap();
            }
            return;
        }

        let (_workspace, path, expected) = setup_workspace();
        let db = readonly(&path);
        db.execute_batch("BEGIN; SELECT value FROM fixture;")
            .unwrap();
        let try_exclusive_writer = |status| {
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "applicant_enrollment_custody::tests::borrowed_main_custody_preserves_the_reader_lock_across_processes",
                ])
                .env(CHILD_PATH, &path)
                .env(CHILD_EXPECT, status)
                .output()
                .unwrap();
            let output = String::from_utf8_lossy(&child.stdout);
            assert!(
                child.status.success() && output.contains("1 passed"),
                "{output}"
            );
        };
        try_exclusive_writer("blocked");
        check_open_main(&db, &expected).unwrap();
        try_exclusive_writer("blocked");
        db.execute_batch("ROLLBACK;").unwrap();
        try_exclusive_writer("released");
    }
}
