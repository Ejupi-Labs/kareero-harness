use super::*;

struct OwnedHistory {
    root: TempDir,
    profile: PathBuf,
    directory: File,
    original: File,
}

impl OwnedHistory {
    fn open() -> Self {
        // The current compatibility path owns its profile. Its parent need not
        // satisfy the stronger paired mail-envelope policy.
        let root = tempdir().unwrap();
        let profile = root.path().join("history");
        fs::create_dir(&profile).unwrap();
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o755)).unwrap();
        let path = profile.join(MAIL_HISTORY);
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch(r#"CREATE TABLE fixture (value TEXT NOT NULL); INSERT INTO fixture VALUES ('{"history":[1]}');"#).unwrap();
        drop(writer);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        Self {
            directory: metadata_handle(&profile),
            original: metadata_handle(&path),
            root,
            profile,
        }
    }

    fn main(&self) -> PathBuf {
        self.profile.join(MAIL_HISTORY)
    }

    fn read<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, PrivateStoreUnavailable> {
        read_application_history(
            &self.profile,
            self.directory.as_fd(),
            self.original.as_fd(),
            || true,
            read,
        )
    }
}

#[test]
fn exact_history_keeps_legacy_paths_and_the_needed_read_operations() {
    let history = OwnedHistory::open();
    let before = fs::read(history.main()).unwrap();
    let alternate = history.root.path().join("ancestor");
    std::os::unix::fs::symlink(history.root.path(), &alternate).unwrap();
    let linked_ancestor_profile = alternate.join("history");
    let result: Result<(i64, String, String), PrivateStoreUnavailable> = read_application_history(
        &linked_ancestor_profile,
        history.directory.as_fd(),
        history.original.as_fd(),
        || true,
        |db| {
            assert!(db.prepare("INSERT INTO fixture VALUES ('new')").is_err());
            assert!(db.prepare("ATTACH ':memory:' AS other").is_err());
            Ok(db.query_row(
                "SELECT json_array_length(json_extract(value,'$.history')), json_type(value,'$.history'), lower('READY') FROM fixture",
                [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?)
        },
    );
    assert_eq!(result, Ok((1, "array".to_owned(), "ready".to_owned())));
    assert_eq!(fs::read(history.main()).unwrap(), before);
}

#[test]
fn equal_schema_wrong_main_never_reaches_the_history_reader() {
    let history = OwnedHistory::open();
    let other = history.profile.join("copied.sqlite3");
    fs::copy(history.main(), &other).unwrap();
    let wrong = metadata_handle(&other);
    let result = read_application_history(
        &history.profile,
        history.directory.as_fd(),
        wrong.as_fd(),
        || true,
        |_| panic!("a wrong main must fail before entering the callback"),
    );
    assert_eq!(result, Err::<(), _>(PrivateStoreUnavailable));
}

#[test]
fn moving_and_restoring_the_original_before_release_withholds_the_receipt() {
    let history = OwnedHistory::open();
    let named = history.main();
    let moved = history.profile.join("moved.sqlite3");
    assert_eq!(
        history.read(|db| {
            let result: i64 = db.query_row("SELECT count(*) FROM fixture", [], |row| row.get(0))?;
            fs::rename(&named, &moved).unwrap();
            fs::rename(&moved, &named).unwrap();
            Ok(result)
        }),
        Err(PrivateStoreUnavailable)
    );
}

#[test]
fn inactive_sidecar_is_held_without_opening_a_history_callback() {
    let history = OwnedHistory::open();
    let before = fs::read(history.main()).unwrap();
    let sidecar = history.profile.join("goal-agent.sqlite3-journal");
    fs::write(&sidecar, b"unproved original").unwrap();
    assert_eq!(
        history.read(|_| panic!("no read callback while the journal is disputed")),
        Err::<(), _>(PrivateStoreUnavailable)
    );
    assert_eq!(fs::read(&sidecar).unwrap(), b"unproved original");
    assert_eq!(fs::read(history.main()).unwrap(), before);
}

#[test]
fn original_history_keeps_its_native_read_lock_after_an_unrelated_open_and_close() {
    let history = OwnedHistory::open();
    let child = |expected| {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "tests::separate_writer_reports_its_real_exclusive_lock_result",
            ])
            .env("SCOPED_SQLITE_TEST_DATABASE", history.main())
            .env("SCOPED_SQLITE_TEST_EXPECTATION", expected)
            .output()
            .unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{} {}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    };
    history
        .read(|db| {
            drop(File::open(history.main()).unwrap());
            child("busy");
            assert_eq!(
                db.query_row("SELECT count(*) FROM fixture", [], |row| row
                    .get::<_, i64>(0))?,
                1
            );
            Ok(())
        })
        .unwrap();
    child("available");
}
