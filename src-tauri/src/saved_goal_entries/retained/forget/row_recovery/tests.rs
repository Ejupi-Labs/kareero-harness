use super::*;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

fn fixture() -> (tempfile::TempDir, File, Binding) {
    let root = tempfile::tempdir().unwrap();
    let profile = File::open(root.path()).unwrap();
    let metadata = profile.metadata().unwrap();
    let binding = Binding {
        profile: (metadata.dev(), metadata.ino()),
        goal: Uuid::new_v4(),
        operation: Uuid::new_v4(),
        target: Target::Match("a".repeat(64)),
    };
    (root, profile, binding)
}

#[test]
fn record_publish_is_private_exact_and_available_to_an_independent_open() {
    let (root, profile, binding) = fixture();
    assert!(Recovery::open(&profile, false).unwrap().is_none());
    assert!(!root.path().join(NAME.to_str().unwrap()).exists());
    {
        let guard = Recovery::open(&profile, true).unwrap().unwrap();
        guard.publish(&binding).unwrap();
        assert_eq!(guard.inventory().unwrap(), vec![binding.clone()]);
        assert!(guard.publish(&binding).is_err());
    }
    let file = root
        .path()
        .join(NAME.to_str().unwrap())
        .join(binding.operation.to_string());
    let meta = fs::symlink_metadata(&file).unwrap();
    assert!(meta.is_file());
    assert_eq!(meta.nlink(), 1);
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert!(meta.len() <= 512);
    let reopened = File::open(root.path()).unwrap();
    let read = Recovery::open(&reopened, false).unwrap().unwrap();
    assert_eq!(read.inventory().unwrap(), vec![binding]);
}

#[test]
fn copied_records_corruption_and_replaced_directories_are_disputes() {
    for replace_directory in [false, true] {
        let (root, profile, binding) = fixture();
        let directory = root.path().join(NAME.to_str().unwrap());
        let file = directory.join(binding.operation.to_string());
        Recovery::open(&profile, true)
            .unwrap()
            .unwrap()
            .publish(&binding)
            .unwrap();
        let mut bytes = fs::read(&file).unwrap();
        if replace_directory {
            fs::rename(&directory, root.path().join("old")).unwrap();
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&directory)
                .unwrap();
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&file)
                .unwrap();
        } else {
            bytes[0] ^= 1;
        }
        fs::write(file, bytes).unwrap();
        assert!(
            Recovery::open(&profile, false)
                .and_then(|guard| guard.unwrap().inventory())
                .is_err()
        );
    }
}

#[test]
fn recovery_capacity_never_evicts_an_earlier_choice() {
    let (_root, profile, mut binding) = fixture();
    let guard = Recovery::open(&profile, true).unwrap().unwrap();
    let first = binding.clone();
    for index in 0..MAX_RECORDS {
        binding.operation = if index == 0 {
            first.operation
        } else {
            Uuid::new_v4()
        };
        if index % 2 != 0 {
            binding.target = Target::Source {
                collection: Uuid::new_v4(),
                consent: Uuid::new_v4(),
                row: "b".repeat(64),
                tuple: "c".repeat(64),
            };
        }
        guard.publish(&binding).unwrap();
    }
    binding.operation = Uuid::new_v4();
    assert!(guard.publish(&binding).is_err());
    let original = guard.inventory().unwrap();
    assert_eq!(original.len(), MAX_RECORDS);
    assert!(original.contains(&first));
}

#[test]
fn disputed_publication_cannot_be_retried_or_replaced_after_linking() {
    let (root, profile, binding) = fixture();
    let guard = Recovery::open(&profile, true).unwrap().unwrap();
    assert!(
        guard
            .publish_with_directory_sync(&binding, |_| Err(io::Error::other(
                "fixture sync failure"
            )))
            .is_err()
    );
    let published = root
        .path()
        .join(NAME.to_str().unwrap())
        .join(binding.operation.to_string());
    let original = fs::symlink_metadata(&published).unwrap().ino();
    assert!(guard.publish(&binding).is_err());
    assert_eq!(fs::symlink_metadata(&published).unwrap().ino(), original);
    assert_eq!(
        fs::read_dir(root.path().join(NAME.to_str().unwrap()))
            .unwrap()
            .count(),
        1
    );
}
