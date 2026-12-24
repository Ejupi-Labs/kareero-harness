use super::*;
use std::fs;

#[test]
fn original_history_and_the_controlled_profile_never_adopt_one_another() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = Store::new(root);
    let goal = uuid::Uuid::new_v4().to_string();
    let path = root.join(LEGACY_DATABASE);
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
    assert!(!path.exists());

    initialize(root).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(initialize(root).is_err());
    read(root, |db| {
        assert_eq!(load(db, &goal)?.revision, 0);
        assert!(super::super::verified_application_history_version(db).is_err());
        Ok(())
    })
    .unwrap();
    assert!(original.read(&goal).is_err());
    assert!(original.open(true).is_err());
    assert!(
        original
            .write_history::<()>(|_| panic!("ordinary History took an application-only file"))
            .is_err()
    );
    assert!(
        original
            .apply::<()>(
                Request {
                    id: &uuid::Uuid::new_v4().to_string(),
                    goal: &goal,
                    revision: 0
                },
                "ordinary",
                &(),
                |_, _| panic!("ordinary command reached a protected session")
            )
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let ordinary_dir = tempfile::tempdir().unwrap();
    let ordinary = ordinary_dir.path();
    Store::new(ordinary).open(true).unwrap().unwrap();
    for version in 1..=3 {
        if version > 1 {
            Store::new(ordinary)
                .write_history(|tx| {
                    if version == 3 {
                        super::super::ensure_mandates(tx)?;
                    }
                    Ok(())
                })
                .unwrap();
        }
        let before = fs::read(ordinary.join(LEGACY_DATABASE)).unwrap();
        assert!(initialize(ordinary).is_err());
        assert!(read(ordinary, |_| Ok(())).is_err());
        assert!(write(ordinary, |_, _| Ok(())).is_err());
        assert_eq!(fs::read(ordinary.join(LEGACY_DATABASE)).unwrap(), before);
        assert_eq!(Store::new(ordinary).read(&goal).unwrap().revision, 0);
    }
}

#[test]
fn a_replaced_file_or_a_version_number_with_incomplete_tables_cannot_claim() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    initialize(root).unwrap();
    let path = root.join(LEGACY_DATABASE);
    let displaced = root.join("original-history");
    fs::rename(&path, &displaced).unwrap();
    fs::copy(&displaced, &path).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::rename(displaced, &path).unwrap();
    write(root, |tx, current| {
        current()?;
        tx.execute("DROP TABLE application_preventions", [])?;
        tx.commit()?;
        Ok(())
    })
    .unwrap();
    assert!(read(root, |_| Ok(())).is_err());
    assert!(write(root, |_, _| Ok(())).is_err());
}

#[test]
fn the_final_original_file_check_and_commit_share_the_writer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    initialize(root).unwrap();
    let path = root.join(LEGACY_DATABASE);
    let before = fs::read(&path).unwrap();
    let goal = uuid::Uuid::new_v4().to_string();
    write(root, |tx, current| {
        let mut session = Session::empty(&goal);
        persist(&tx, &mut session)?;
        current()?;
        let mut other = open_private_database(&path, false).unwrap().unwrap();
        other.busy_timeout(std::time::Duration::ZERO)?;
        assert!(
            other
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .is_err()
        );
        current()?;
        // Simulate an interrupted approval before commit.
        drop(tx);
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(read(root, |db| load(db, &goal)).unwrap().revision, 0);
}
