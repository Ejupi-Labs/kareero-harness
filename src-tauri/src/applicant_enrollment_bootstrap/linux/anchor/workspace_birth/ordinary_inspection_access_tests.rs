use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn setup_needs_access_to_the_original_workspace_and_each_log_without_test_writes() {
    let dir = tempfile::tempdir().unwrap();
    let location = dir.path().join("workspace");
    std::fs::create_dir(&location).unwrap();
    let workspace = File::open(&location).unwrap();
    let chain = tempfile::tempfile_in(dir.path()).unwrap();
    let terminal = tempfile::tempfile_in(dir.path()).unwrap();
    let change = |file: &File, mode| {
        file.set_permissions(std::fs::Permissions::from_mode(mode))
            .unwrap()
    };
    let ready = || setup_access(&workspace, &chain, &terminal).is_ok();
    let directory = Names::new(&workspace, None).unwrap();
    for (file, allowed, held) in [
        (&workspace, 0o700, 0o500),
        (&workspace, 0o700, 0o600),
        (&chain, 0o600, 0o400),
        (&terminal, 0o600, 0o400),
    ] {
        change(file, allowed);
        assert!(ready());
        change(file, held);
        assert!(!ready());
        assert_eq!(chain.metadata().unwrap().len(), 0);
        assert_eq!(terminal.metadata().unwrap().len(), 0);
        change(file, allowed);
        assert!(ready());
    }
    directory.settled().unwrap();
    assert_eq!(std::fs::read_dir(location).unwrap().count(), 0);
}

#[test]
fn a_new_watcher_cannot_erase_a_child_observed_during_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = File::open(dir.path()).unwrap();
    let watch = || Names::new(&workspace, Some(vec![CHILD.to_bytes().into()])).unwrap();
    let offered = watch();
    offered.settled().unwrap();
    let child = dir.path().join("saved-cv-inspection");
    std::fs::create_dir(&child).unwrap();
    std::fs::remove_dir(&child).unwrap();
    let current = watch();
    current.settled().unwrap();
    absent(&workspace, CHILD).unwrap();
    assert!(offered.settled().is_err());
    assert!(offered.settled().is_err());
}
