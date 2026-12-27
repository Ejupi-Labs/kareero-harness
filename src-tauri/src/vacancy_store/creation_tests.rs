use super::retained_tests::fixture_profile;
use super::*;
use crate::pending_source_store;
use std::{
    cell::RefCell,
    collections::BTreeSet,
    mem::MaybeUninit,
    os::unix::{fs::MetadataExt, io::RawFd},
    sync::mpsc,
};

type VisibilityCheck = Box<dyn FnOnce(&Path, &str)>;
thread_local! {
    static VISIBLE: RefCell<Option<VisibilityCheck>> = const { RefCell::new(None) };
    static BEFORE_PUBLISH: RefCell<Option<VisibilityCheck>> = const { RefCell::new(None) };
}

pub(super) fn before_publish(root: &Path, leaf: &str) {
    if let Some(check) = BEFORE_PUBLISH.take() {
        check(root, leaf);
    }
}

pub(super) fn visible(root: &Path, leaf: &str) {
    if let Some(check) = VISIBLE.take() {
        check(root, leaf);
    }
}

fn descriptors() -> BTreeSet<RawFd> {
    let names: Vec<_> = fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    // read_dir owned a descriptor that must be excluded before SQLite can reuse it.
    names
        .into_iter()
        .filter(|&fd| database_identity(fd).is_some())
        .collect()
}

#[allow(
    clippy::useless_conversion,
    reason = "Linux stat field widths vary by ABI"
)]
fn database_identity(fd: RawFd) -> Option<(u64, u64)> {
    let mut stat = MaybeUninit::<libc::stat>::uninit();
    // fstat does not open or close this descriptor.
    if unsafe { libc::fstat(fd, stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
        return None;
    }
    Some((stat.st_dev.into(), stat.st_ino.into()))
}

fn assert_reservation(fd: RawFd, expected: (u64, u64)) {
    const RESERVED_BYTE: libc::off_t = 0x4000_0001;
    assert_eq!(database_identity(fd), Some(expected));
    // The conflict query sees our process's POSIX lock and takes no lock itself.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    lock.l_start = RESERVED_BYTE;
    lock.l_len = 1;
    assert_eq!(unsafe { libc::fcntl(fd, libc::F_OFD_GETLK, &mut lock) }, 0);
    assert_eq!(database_identity(fd), Some(expected));
    assert_eq!(i32::from(lock.l_type), libc::F_WRLCK);
    assert_eq!(i32::from(lock.l_whence), libc::SEEK_SET);
    assert_eq!(lock.l_start, RESERVED_BYTE);
    assert_eq!(lock.l_len, 1);
    assert_eq!(u32::try_from(lock.l_pid).unwrap(), std::process::id());
}

fn first_creation_preserves_reservation(
    leaf: &'static str,
    create: impl FnOnce(&Path) -> Result<(), VacancyError> + Send,
    check_cold: impl FnOnce(&Path),
) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join(leaf);

    std::thread::scope(|scope| {
        let (seen, published) = mpsc::sync_channel(0);
        let (resume, finish) = mpsc::sync_channel(0);
        let expected_dir = dir.to_owned();
        let creator = scope.spawn(move || {
            VISIBLE.set(Some(Box::new(move |root, published_leaf| {
                assert_eq!(root, expected_dir.as_path());
                assert_eq!(published_leaf, leaf);
                seen.send(()).unwrap();
                finish.recv_timeout(Duration::from_secs(5)).unwrap();
            })));
            create(dir)
        });

        published.recv_timeout(Duration::from_secs(5)).unwrap();
        let file = fs::symlink_metadata(&path).unwrap();
        let identity = (file.dev(), file.ino());
        let before = descriptors();
        let mut peer = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        let fd = descriptors()
            .difference(&before)
            .copied()
            .find(|&fd| database_identity(fd) == Some(identity))
            .expect("the SQLite peer must own its own descriptor");
        let reservation = peer
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        assert_reservation(fd, identity);
        let journal = dir.join(format!("{leaf}-journal"));
        let peer_journal = fs::symlink_metadata(&journal).unwrap();
        resume.send(()).unwrap();
        assert_eq!(
            creator.join().unwrap().unwrap_err().code,
            "store_unavailable"
        );
        assert_reservation(fd, identity);
        let still_held = fs::symlink_metadata(&journal).unwrap();
        assert_eq!(
            (still_held.dev(), still_held.ino(), still_held.len()),
            (peer_journal.dev(), peer_journal.ino(), peer_journal.len()),
        );
        reservation.rollback().unwrap();
    });

    assert_eq!(
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>(),
        [std::ffi::OsString::from(leaf)],
    );
    check_cold(dir);
}

#[test]
fn original_and_retained_first_creators_preserve_the_kernel_reservation() {
    use super::retained_tests::{FIRST, GOAL, LISTING, SOURCES, VACANCIES, check, keep, lead};
    use crate::pending_source_store::Existing;
    let at = OffsetDateTime::UNIX_EPOCH;

    for retained in [false, true] {
        first_creation_preserves_reservation(
            VACANCIES,
            move |dir| {
                let store = VacancyStore::new(dir);
                if retained {
                    store.save_retained_match(
                        fixture_profile(dir).original,
                        GOAL,
                        &lead("Original"),
                        at,
                    )
                } else {
                    store.observe(GOAL, &lead("Original"), at, true).map(|_| ())
                }
            },
            |dir| {
                let store = VacancyStore::new(dir);
                store
                    .save_retained_match(fixture_profile(dir).original, GOAL, &lead("Original"), at)
                    .unwrap();
                assert!(
                    store
                        .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
                        .unwrap()
                );
            },
        );
        first_creation_preserves_reservation(
            SOURCES,
            move |dir| {
                if retained {
                    keep(dir, FIRST)
                } else {
                    pending_source_store::connection(dir, true).map(|_| ())
                }
            },
            |dir| {
                keep(dir, FIRST).unwrap();
                assert!(matches!(check(dir, FIRST).unwrap(), Existing::Active(_)));
            },
        );
    }
}

#[test]
fn competing_creator_keeps_the_winner_and_retires_only_its_own_stage() {
    use super::retained_tests::{GOAL, LISTING, VACANCIES, lead};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let at = OffsetDateTime::UNIX_EPOCH;
    BEFORE_PUBLISH.set(Some(Box::new(move |root, leaf| {
        assert_eq!(leaf, VACANCIES);
        assert!(matches!(fs::symlink_metadata(root.join(leaf)), Err(error) if error.kind() == ErrorKind::NotFound));
        let staging: Vec<_> = fs::read_dir(root).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(staging.len(), 1);
        let stage = fs::symlink_metadata(&staging[0]).unwrap();
        assert_eq!((stage.len(), stage.nlink(), stage.mode() & 0o777), (0, 1, 0o600));
        assert!(descriptors().iter().all(|&fd| database_identity(fd) != Some((stage.dev(), stage.ino()))));

        let root = root.to_owned();
        std::thread::spawn(move || {
            VacancyStore::new(&root).observe(GOAL, &lead("Winner"), at, true).unwrap();
        }).join().unwrap();
    })));

    let store = VacancyStore::new(dir);
    store
        .save_retained_match(fixture_profile(dir).original, GOAL, &lead("Contender"), at)
        .unwrap();
    assert!(
        matches!(fs::read_dir(dir).unwrap().collect::<Result<Vec<_>, _>>().unwrap().as_slice(), [leaf] if leaf.file_name() == std::ffi::OsStr::new(VACANCIES))
    );
    let record = store
        .get(GOAL, &VacancyStore::id(GOAL, LISTING))
        .unwrap()
        .unwrap();
    assert_eq!(record.lead.title, "Winner");
}

#[test]
fn changed_profile_and_linked_collision_do_not_publish_or_delete_another_leaf() {
    use super::retained_tests::{FIRST, SOURCES, keep};
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path();
    let dir = parent.join("current");
    let retired = parent.join("retired");
    fs::create_dir(&dir).unwrap();
    BEFORE_PUBLISH.set(Some(Box::new({
        let retired = retired.clone();
        move |root, _| {
            fs::rename(root, &retired).unwrap();
            fs::create_dir(root).unwrap();
        }
    })));
    assert!(keep(&dir, FIRST).is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&retired).unwrap().count(), 0);

    let unrelated = parent.join("unrelated");
    fs::write(&unrelated, b"sentinel").unwrap();
    BEFORE_PUBLISH.set(Some(Box::new({
        let unrelated = unrelated.clone();
        move |root, leaf| {
            assert_eq!(leaf, SOURCES);
            std::os::unix::fs::symlink(&unrelated, root.join(leaf)).unwrap();
        }
    })));
    assert!(keep(&dir, FIRST).is_err());
    assert_eq!(fs::read_link(dir.join(SOURCES)).unwrap(), unrelated);
    assert_eq!(fs::read(unrelated).unwrap(), b"sentinel");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}
