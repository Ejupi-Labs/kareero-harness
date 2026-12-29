use super::*;

#[test]
fn only_the_exact_paired_move_qualifies_as_a_result_arrival() {
    assert!(arrival(libc::IN_MOVED_TO | libc::IN_ISDIR, 9));
    assert!(!arrival(libc::IN_MOVED_TO | libc::IN_ISDIR, 0));
    assert!(!arrival(libc::IN_CREATE | libc::IN_ISDIR, 9));
    assert!(!arrival(libc::IN_MOVED_TO, 9));
    assert!(departure(
        libc::IN_MOVED_FROM | libc::IN_ISDIR,
        9,
        9,
        b"attempt"
    ));
    assert!(!departure(
        libc::IN_MOVED_FROM | libc::IN_ISDIR,
        10,
        9,
        b"attempt"
    ));
    assert!(!departure(
        libc::IN_MOVED_FROM | libc::IN_ISDIR,
        9,
        9,
        b"other"
    ));
    assert!(!departure(
        libc::IN_MOVED_TO | libc::IN_ISDIR,
        9,
        9,
        b"attempt"
    ));
}

#[test]
#[ignore = "Requires the disposable account and physical filesystem handles"]
fn result_move_is_non_replacing_and_never_uses_an_alternate_name() {
    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
    let staging = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let source = File::open(staging.path()).unwrap();
    let target = File::open(destination.path()).unwrap();
    let attempt = staging.path().join("attempt");
    let existing = destination.path().join(RESULT_LEAF.to_str().unwrap());
    std::fs::create_dir(&attempt).unwrap();
    std::fs::create_dir(&existing).unwrap();
    assert!(rename_attempt(&source, &target).is_err());
    assert!(attempt.is_dir() && existing.is_dir());
    std::fs::remove_dir(existing).unwrap();
    std::fs::rename(&attempt, staging.path().join("substitute")).unwrap();
    assert!(rename_attempt(&source, &target).is_err());
}

#[test]
fn a_result_never_replaces_an_existing_destination_even_with_an_empty_directory() {
    let staging = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir_in(staging.path()).unwrap();
    let source = File::open(staging.path()).unwrap();
    let target = File::open(destination.path()).unwrap();
    let attempt = staging.path().join("attempt");
    let existing = destination.path().join(RESULT_LEAF.to_str().unwrap());
    std::fs::create_dir(&attempt).unwrap();
    std::fs::create_dir(&existing).unwrap();
    let before = std::fs::metadata(&existing).unwrap().ino();
    assert!(rename_attempt(&source, &target).is_err());
    assert_eq!(std::fs::metadata(&existing).unwrap().ino(), before);
    assert!(attempt.is_dir());
}
