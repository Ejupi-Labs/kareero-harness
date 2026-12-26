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
    static VISIBLE: RefCell<Option<VisibilityCheck>> = RefCell::new(None);
}

pub(super) fn visible(root: &Path, leaf: &str) {
    if let Some(check) = VISIBLE.take() {
        check(root, leaf);
    }
}

fn descriptors() -> BTreeSet<RawFd> {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
        .collect()
}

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
    create: impl FnOnce(&Path) + Send,
    check_cold: impl FnOnce(&Path),
) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join(leaf);

    std::thread::scope(|scope| {
        let (seen, published) = mpsc::sync_channel(0);
        let (resume, finish) = mpsc::sync_channel(0);
        let creator = scope.spawn(move || {
            VISIBLE.set(Some(Box::new(move |root, published_leaf| {
                assert_eq!(root, dir);
                assert_eq!(published_leaf, leaf);
                seen.send(()).unwrap();
                finish.recv_timeout(Duration::from_secs(5)).unwrap();
            })));
            create(dir);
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
        resume.send(()).unwrap();
        creator.join().unwrap();
        assert_reservation(fd, identity);
        reservation.rollback().unwrap();
    });

    assert_eq!(
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>(),
        [leaf],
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
                    let _ = store.save_retained_match(GOAL, &lead("Original"), at);
                } else {
                    let _ = store.observe(GOAL, &lead("Original"), at, true);
                }
            },
            |dir| {
                let store = VacancyStore::new(dir);
                store
                    .save_retained_match(GOAL, &lead("Original"), at)
                    .unwrap();
                assert!(store.check_retained_match(GOAL, LISTING).unwrap());
            },
        );
        first_creation_preserves_reservation(
            SOURCES,
            move |dir| {
                if retained {
                    let _ = keep(dir, FIRST);
                } else {
                    let _ = pending_source_store::connection(dir, true);
                }
            },
            |dir| {
                keep(dir, FIRST).unwrap();
                assert!(matches!(check(dir, FIRST).unwrap(), Existing::Active(_)));
            },
        );
    }
}
