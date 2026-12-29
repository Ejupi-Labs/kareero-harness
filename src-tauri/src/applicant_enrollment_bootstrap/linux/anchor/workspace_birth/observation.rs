//! Optional observation points for the isolated native test actors only.
//! The observer may delay an operation. It cannot provide an admission,
//! workspace, result or replacement actor.
use super::{Uuid, checked_close};
use std::{
    fs::{self, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    thread,
    time::{Duration, Instant},
};

const DIRECTORY: &str = "/kareero-cv-scope/observation";

pub(crate) fn at_start(scope: Uuid, role: &str) {
    observe(scope, role, "start");
}

pub(crate) fn at_end(scope: Uuid, role: &str) {
    observe(scope, role, "done");
}

fn observe(scope: Uuid, role: &str, phase: &str) {
    let Some(enabled) = std::env::var_os("KAREERO_SAVED_CV_OBSERVE") else {
        return;
    };
    assert_eq!(enabled, "1");
    assert!(
        !role.is_empty()
            && role.len() <= 80
            && role
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-' | b'_'))
    );
    // SAFETY: this reads the effective identity of the current test process.
    let uid = unsafe { libc::geteuid() };
    assert_ne!(uid, 0);
    let directory = Path::new(DIRECTORY);
    let parent = fs::symlink_metadata(directory.parent().unwrap()).unwrap();
    assert!(parent.is_dir() && parent.uid() == 0 && parent.mode() & 0o022 == 0);
    let meta = fs::symlink_metadata(directory).unwrap();
    assert!(meta.is_dir() && meta.uid() == uid && meta.mode() & 0o7777 == 0o700);
    let stem = format!("{}-{phase}", std::process::id());
    let ready = directory.join(format!("{stem}.ready"));
    let reply = directory.join(format!("{stem}.go"));
    assert!(matches!(fs::symlink_metadata(&reply), Err(e) if e.kind() == ErrorKind::NotFound));
    let mut event = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&ready)
        .unwrap();
    event
        .write_all(format!("{role}\n{scope}\n").as_bytes())
        .unwrap();
    event.sync_all().unwrap();
    checked_close(event).unwrap();

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        assert!(
            Instant::now() < deadline,
            "independent observer unavailable"
        );
        match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&reply)
        {
            Ok(mut file) => {
                let meta = file.metadata().unwrap();
                assert!(
                    meta.is_file()
                        && meta.uid() == uid
                        && meta.nlink() == 1
                        && meta.mode() & 0o7777 == 0o600
                        && meta.len() <= 3
                );
                let mut bytes = Vec::new();
                (&mut file).take(4).read_to_end(&mut bytes).unwrap();
                checked_close(file).unwrap();
                if bytes.len() == 3 {
                    assert_eq!(bytes, b"go\n");
                    break;
                }
            }
            Err(error) => assert_eq!(error.kind(), ErrorKind::NotFound),
        }
        thread::sleep(Duration::from_millis(5));
    }
    fs::remove_file(ready).unwrap();
    fs::remove_file(reply).unwrap();
}
