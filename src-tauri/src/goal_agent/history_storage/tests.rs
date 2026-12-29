use super::*;

#[test]
fn a_recovery_control_never_turns_a_missing_legacy_main_into_empty_history() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let active = LegacyHistoryAdmission::acquire(root).unwrap().unwrap();
    assert!(!active.existing_legacy_main().unwrap());
    fs::create_dir(root.join(RECOVERY_CONTROL)).unwrap();
    assert!(active.check().is_err());
    assert!(LegacyHistoryAdmission::acquire(root).is_err());
    assert!(!root.join(LEGACY_DATABASE).exists());
}

#[test]
fn any_original_recovery_sidecar_withholds_legacy_before_open() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let active = LegacyHistoryAdmission::acquire(root).unwrap().unwrap();
    fs::write(root.join(LEGACY_DATABASE), b"legacy test bytes").unwrap();
    assert!(active.existing_legacy_main().unwrap());
    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = root.join(format!("{LEGACY_DATABASE}{suffix}"));
        fs::write(&sidecar, b"unproved original").unwrap();
        assert!(active.existing_legacy_main().is_err());
        assert_eq!(fs::read(&sidecar).unwrap(), b"unproved original");
        fs::remove_file(sidecar).unwrap();
    }
}

#[cfg(target_os = "linux")]
#[test]
fn an_upgraded_reader_holds_the_profile_against_exclusive_recovery_until_release() {
    use crate::lock_release::wait_for_lock_release;

    let parent = tempfile::tempdir().unwrap();
    let profile = parent.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let active = LegacyHistoryAdmission::acquire(&profile).unwrap().unwrap();
    let other_reader = LegacyHistoryAdmission::acquire(&profile).unwrap().unwrap();
    let exclusive = fs::File::open(&profile).unwrap();
    assert!(matches!(
        exclusive.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    drop(active);
    assert!(matches!(
        exclusive.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    drop(other_reader);
    wait_for_lock_release(&profile);
    exclusive.try_lock().unwrap();
    assert!(LegacyHistoryAdmission::acquire(&profile).is_err());
    drop(exclusive);
    wait_for_lock_release(&profile);
    assert!(LegacyHistoryAdmission::acquire(&profile).unwrap().is_some());
}

#[cfg(target_os = "linux")]
#[test]
fn replacing_the_named_profile_disputes_an_existing_admission() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("profile");
    fs::create_dir(&root).unwrap();
    let admission = LegacyHistoryAdmission::acquire(&root).unwrap().unwrap();
    fs::rename(&root, parent.path().join("original")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(admission.check().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_replacement_profile_cannot_hide_a_recovery_control_from_the_held_directory() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("profile");
    fs::create_dir(&root).unwrap();
    let admission = LegacyHistoryAdmission::acquire(&root).unwrap().unwrap();
    let moved = parent.path().join("original");
    fs::rename(&root, &moved).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(
        moved.join(RECOVERY_CONTROL),
        b"unresolved original recovery",
    )
    .unwrap();
    assert!(!root.join(RECOVERY_CONTROL).exists());
    assert!(admission.require_absent(RECOVERY_CONTROL).is_err());
}
