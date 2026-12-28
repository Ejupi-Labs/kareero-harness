use super::ordinary::preparation::{MissingNames, planned_directories};
use super::*;

#[test]
fn an_explicit_location_cannot_fall_back_to_a_different_account_folder() {
    let path = Path::new("/account/.config");
    assert!(ordinary::declared_base(path, None).is_ok());
    assert!(ordinary::declared_base(path, Some(path.as_os_str())).is_ok());
    for name in ["relative", "/account/other", "/account/.config/"] {
        assert!(ordinary::declared_base(path, Some(OsStr::new(name))).is_err());
    }
}

#[test]
fn shared_ordinary_parent_plan_names_each_directory_once_in_parent_order() {
    let home = Path::new("/synthetic/account");
    let config = home.join("shared/config/com.ejupilabs.kareero");
    let data = home.join("shared/data");
    assert_eq!(
        planned_directories(home, &config, &data).unwrap(),
        [
            PathBuf::from("shared"),
            PathBuf::from("shared/config"),
            PathBuf::from("shared/config/com.ejupilabs.kareero"),
            PathBuf::from("shared/data"),
        ]
    );
    for (config, data) in [
        (home.join("same"), home.join("same")),
        (
            home.join("data/com.ejupilabs.kareero/config"),
            home.join("data"),
        ),
        (home.join("outside/../config"), home.join("data")),
        (PathBuf::from("/elsewhere/config"), home.join("data")),
    ] {
        assert!(planned_directories(home, &config, &data).is_err());
    }
}

#[test]
fn preflight_names_are_passive_and_remember_transient_competition() {
    let root = tempfile::tempdir().unwrap();
    let directory = File::open(root.path()).unwrap();
    let watcher = MissingNames::data(&directory).unwrap();
    watcher.current().unwrap();
    assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
    let unrelated = root.path().join("applications");
    std::fs::create_dir(&unrelated).unwrap();
    watcher.current().unwrap();
    let pending = root
        .path()
        .join(".kareero-cv-11111111-2222-4333-8444-111111111111.pending");
    std::fs::create_dir(&pending).unwrap();
    std::fs::remove_dir(&pending).unwrap();
    assert!(watcher.current().is_err());
    assert!(watcher.current().is_err());
    assert!(unrelated.is_dir());
}

#[test]
fn both_ordinary_parent_watchers_refuse_a_restored_relevant_name() {
    for (data, leaf) in [
        (true, "com.ejupilabs.kareero"),
        (false, "saved-cv-materials"),
        (false, "saved-cv-inspection-workspace-ownership"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let directory = File::open(root.path()).unwrap();
        let watcher = if data {
            MissingNames::data(&directory)
        } else {
            MissingNames::configuration(&directory)
        }
        .unwrap();
        let name = root.path().join(leaf);
        std::fs::create_dir(&name).unwrap();
        std::fs::remove_dir(&name).unwrap();
        assert!(watcher.current().is_err());
        assert!(watcher.current().is_err());
    }
}

#[test]
fn ordinary_feature_does_not_compile_the_disposable_actor_entry_points() {
    let manifest = include_str!("../../../../../Cargo.toml");
    let publisher = include_str!("ordinary.rs");
    let controlled = include_str!("mod.rs");
    assert!(
        manifest
            .lines()
            .any(|line| line == "cv-inspection-workspace = []")
    );
    for (source, item) in [
        (publisher, "fn disposable_account"),
        (publisher, "pub(super) fn ready_gate"),
        (publisher, "pub(super) fn exercise"),
        (controlled, "struct ProcessBoundary"),
        (controlled, "pub(crate) fn create_for_materials"),
        (controlled, "pub(crate) fn run_materials_creator"),
    ] {
        assert!(source.contains(&format!("#[cfg(test)]\n{item}")), "{item}");
    }
}
