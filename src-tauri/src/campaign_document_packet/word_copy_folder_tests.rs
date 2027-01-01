use super::{Folder, Outcome, Refused};
use ordinary_store::only_owner_writes::AccountLists;
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const CV: &[u8] = b"synthetic reviewed original Word CV bytes";
const LETTER: &[u8] = b"synthetic reviewed original Word letter bytes";

struct Fixture {
    _root: tempfile::TempDir,
    workspace: PathBuf,
    chosen: PathBuf,
    packet: Uuid,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let workspace = root.path().join("workspace");
        let chosen = root.path().join("chosen");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&chosen).unwrap();
        fs::set_permissions(&chosen, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            _root: root,
            workspace,
            chosen,
            packet: Uuid::new_v4(),
        }
    }

    fn folder(&self) -> Folder {
        Folder::open(&self.workspace, &self.chosen).unwrap()
    }

    fn output(&self) -> PathBuf {
        self.chosen
            .join(format!("Kareero application {}", self.packet))
    }
}

fn names(path: &Path) -> BTreeSet<String> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn different_packets_save_only_exact_members_and_cold_check_has_no_side_effects() {
    let f = Fixture::new();
    let other = Uuid::new_v4();
    let other_cv = b"synthetic CV with a different paragraph";
    {
        let folder = f.folder();
        assert_eq!(folder.check(f.packet, CV, None), Outcome::Missing);
        assert!(names(&f.chosen).is_empty());
        assert_eq!(
            folder.save(f.packet, CV, Some(LETTER), || true),
            Outcome::Saved
        );
        assert_eq!(folder.save(other, other_cv, None, || true), Outcome::Saved);
    }
    let output = f.output();
    let cv = output.join("CV variant.docx");
    let letter = output.join("Cover letter.docx");
    assert_eq!(
        names(&output),
        BTreeSet::from(["CV variant.docx".into(), "Cover letter.docx".into()])
    );
    assert_eq!(fs::read(&cv).unwrap(), CV);
    assert_eq!(fs::read(&letter).unwrap(), LETTER);
    assert_eq!(names(&f.chosen).len(), 2);
    assert_eq!(
        fs::metadata(&output).unwrap().permissions().mode() & 0o777,
        0o700
    );
    for path in [&cv, &letter] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let reopened = f.folder();
    assert_eq!(reopened.check(f.packet, CV, Some(LETTER)), Outcome::Matches);
    assert_eq!(reopened.check(other, other_cv, None), Outcome::Matches);
    assert_eq!(reopened.check(f.packet, CV, None), Outcome::Different);
    assert_eq!(
        reopened.check(f.packet, other_cv, Some(LETTER)),
        Outcome::Different
    );
    fs::write(&letter, b"shortened").unwrap();
    assert_eq!(
        reopened.check(f.packet, CV, Some(LETTER)),
        Outcome::Different
    );
    assert_eq!(fs::read(&letter).unwrap(), b"shortened");
    assert_eq!(names(&f.chosen).len(), 2);
}

#[test]
fn collision_and_links_leave_both_original_objects_untouched() {
    let f = Fixture::new();
    let sentinel = f.workspace.join("original");
    fs::write(&sentinel, b"preserve original").unwrap();
    symlink(&sentinel, f.output()).unwrap();
    let folder = f.folder();
    assert_eq!(folder.save(f.packet, CV, None, || true), Outcome::Exists);
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Unconfirmed);
    assert!(
        fs::symlink_metadata(f.output())
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_file(f.output()).unwrap();
    fs::create_dir(f.output()).unwrap();
    symlink(&sentinel, f.output().join("CV variant.docx")).unwrap();
    assert_eq!(folder.save(f.packet, CV, None, || true), Outcome::Exists);
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Unconfirmed);
    assert_eq!(fs::read(&sentinel).unwrap(), b"preserve original");
    assert_eq!(names(&f.chosen).len(), 1);
}

#[test]
fn chosen_parent_refuses_links_workspace_and_destinations_writable_by_others() {
    let f = Fixture::new();
    let inside = f.workspace.join("inside");
    fs::create_dir(&inside).unwrap();
    let alias = f.chosen.join("alias");
    symlink(&f.workspace, &alias).unwrap();
    for path in [
        &f.workspace,
        &inside,
        &alias,
        &alias.join("inside"),
        &inside.join(".."),
        &PathBuf::from("relative"),
    ] {
        assert!(Folder::open(&f.workspace, path).is_err());
    }
    for mode in [0o777, 0o757, 0o1777] {
        fs::set_permissions(&f.chosen, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            Folder::open(&f.workspace, &f.chosen).err(),
            Some(Refused::Shared)
        );
    }
    fs::set_permissions(&f.chosen, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(Folder::open(&f.workspace, &f.chosen).is_ok());
}

// Invented lists about whoever runs the test, whose folders carry these numbers.
fn own_group(user: u32, _: u32) -> AccountLists {
    let group = unsafe { libc::getegid() };
    AccountLists {
        name_services: Some("passwd: files\ngroup: files\n".into()),
        accounts: Some(format!("mira:x:{user}:{group}::/srv/mira:/bin/sh\n")),
        groups: Some(format!("mira:x:{group}:\n")),
        directory_service_running: false,
        alternate_accounts: None,
        alternate_groups: None,
        user_records: Some(vec![]),
        account_name: Some("mira".into()),
        group: Some(("mira".into(), vec![])),
    }
}

fn another_member(user: u32, group: u32) -> AccountLists {
    AccountLists {
        group: Some(("mira".into(), vec!["noor".into()])),
        ..own_group(user, group)
    }
}

fn unreadable_group_list(user: u32, group: u32) -> AccountLists {
    AccountLists {
        groups: None,
        ..own_group(user, group)
    }
}

#[test]
fn a_private_group_may_write_to_the_chosen_folder_and_its_parent() {
    let f = Fixture::new();
    for path in [f.chosen.parent().unwrap(), &f.chosen] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o775)).unwrap();
    }
    for lookup in [another_member, unreadable_group_list] {
        assert_eq!(
            Folder::open_with(&f.workspace, &f.chosen, lookup).err(),
            Some(Refused::Shared)
        );
        assert!(names(&f.chosen).is_empty());
    }
    let folder = Folder::open_with(&f.workspace, &f.chosen, own_group).unwrap();
    assert_eq!(folder.save(f.packet, CV, None, || true), Outcome::Saved);
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Matches);
    assert_eq!(
        fs::metadata(f.output()).unwrap().permissions().mode() & 0o7777,
        0o700
    );
}

#[test]
fn a_private_chosen_folder_below_a_shared_one_is_refused() {
    let f = Fixture::new();
    let above = f.chosen.parent().unwrap();
    for (mode, lookup) in [
        (0o775, another_member as fn(u32, u32) -> AccountLists),
        (0o777, own_group),
    ] {
        fs::set_permissions(above, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            Folder::open_with(&f.workspace, &f.chosen, lookup).err(),
            Some(Refused::Shared)
        );
        assert!(names(&f.chosen).is_empty());
    }
}

thread_local! {
    static JOINED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The group has another member once the test says that one joined.
fn own_group_until_joined(user: u32, group: u32) -> AccountLists {
    if JOINED.get() {
        another_member(user, group)
    } else {
        own_group(user, group)
    }
}

#[test]
fn a_group_which_gains_a_member_after_the_choice_saves_nothing() {
    let f = Fixture::new();
    fs::set_permissions(&f.chosen, fs::Permissions::from_mode(0o775)).unwrap();
    let folder = Folder::open_with(&f.workspace, &f.chosen, own_group_until_joined).unwrap();
    JOINED.set(true);
    assert_eq!(
        folder.save(f.packet, CV, None, || true),
        Outcome::Unconfirmed
    );
    assert!(names(&f.chosen).is_empty());
    JOINED.set(false);
    // The member joins while the files are staged.
    assert_eq!(
        folder.save(f.packet, CV, None, || {
            JOINED.set(!names(&f.chosen).is_empty());
            true
        }),
        Outcome::Unconfirmed
    );
    assert!(names(&f.chosen).is_empty());
    JOINED.set(false);
    assert_eq!(folder.save(f.packet, CV, None, || true), Outcome::Saved);
}

#[test]
fn source_change_leaves_no_output_and_cleans_only_the_unchanged_owned_stage() {
    let f = Fixture::new();
    let folder = f.folder();
    assert_eq!(
        folder.save(f.packet, CV, Some(LETTER), || false),
        Outcome::Unconfirmed
    );
    assert!(names(&f.chosen).is_empty());

    // Let the first source recheck pass, then interrupt the actual staged work.
    assert_eq!(
        folder.save(f.packet, CV, Some(LETTER), || names(&f.chosen).is_empty()),
        Outcome::Unconfirmed
    );
    assert!(names(&f.chosen).is_empty());

    assert_eq!(
        folder.save(f.packet, CV, None, || {
            if let Some(stage) = names(&f.chosen).first() {
                fs::write(f.chosen.join(stage).join("unexpected"), b"leave alone").unwrap();
                return false;
            }
            true
        }),
        Outcome::Unconfirmed
    );
    assert!(!f.output().exists());
    let remaining = names(&f.chosen);
    let [stage]: [&String; 1] = remaining.iter().collect::<Vec<_>>().try_into().unwrap();
    assert_eq!(
        fs::read(f.chosen.join(stage).join("unexpected")).unwrap(),
        b"leave alone"
    );
}

#[test]
fn a_replaced_stage_and_its_contents_do_not_belong_to_cleanup() {
    let f = Fixture::new();
    let folder = f.folder();
    let displaced = f.chosen.with_file_name("displaced stage");
    assert_eq!(
        folder.save(f.packet, CV, None, || {
            if let Some(stage) = names(&f.chosen).first() {
                let path = f.chosen.join(stage);
                fs::rename(&path, &displaced).unwrap();
                fs::create_dir(&path).unwrap();
                fs::write(path.join("CV variant.docx"), b"replacement content").unwrap();
                return false;
            }
            true
        }),
        Outcome::Unconfirmed
    );
    assert!(!f.output().exists());
    let remaining = names(&f.chosen);
    let stage = remaining.first().unwrap();
    assert_eq!(
        fs::read(f.chosen.join(stage).join("CV variant.docx")).unwrap(),
        b"replacement content"
    );
    assert_eq!(fs::read(displaced.join("CV variant.docx")).unwrap(), CV);
}

#[test]
fn replaced_chosen_parent_and_transient_rename_cannot_restore_an_old_choice() {
    let f = Fixture::new();
    let folder = f.folder();
    let moved = f.chosen.with_file_name("moved");
    fs::rename(&f.chosen, &moved).unwrap();
    fs::create_dir(&f.chosen).unwrap();
    fs::set_permissions(&f.chosen, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        folder.save(f.packet, CV, None, || true),
        Outcome::Unconfirmed
    );
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Unconfirmed);
    assert!(names(&f.chosen).is_empty() && names(&moved).is_empty());
    fs::remove_dir(&f.chosen).unwrap();
    fs::rename(&moved, &f.chosen).unwrap();
    assert_eq!(
        folder.save(f.packet, CV, None, || true),
        Outcome::Unconfirmed
    );
    assert!(names(&f.chosen).is_empty());
}

#[test]
fn after_a_publication_loses_its_source_the_next_check_does_not_repeat_save() {
    let f = Fixture::new();
    let folder = f.folder();
    assert_eq!(
        folder.save(f.packet, CV, Some(LETTER), || !f.output().exists()),
        Outcome::Unconfirmed
    );
    assert_eq!(
        f.folder().check(f.packet, CV, Some(LETTER)),
        Outcome::Matches
    );
    assert_eq!(
        f.folder().save(f.packet, CV, Some(LETTER), || true),
        Outcome::Exists
    );
    assert_eq!(names(&f.chosen).len(), 1);
}

#[test]
fn a_late_collision_leaves_the_other_directory_and_retires_only_the_stage() {
    let f = Fixture::new();
    let folder = f.folder();
    let output = f.output();
    assert_eq!(
        folder.save(f.packet, CV, None, || {
            if !names(&f.chosen).is_empty() && !output.exists() {
                fs::create_dir(&output).unwrap();
                fs::write(output.join("CV variant.docx"), b"already present").unwrap();
            }
            true
        }),
        Outcome::Exists
    );
    assert_eq!(
        fs::read(output.join("CV variant.docx")).unwrap(),
        b"already present"
    );
    assert_eq!(names(&f.chosen).len(), 1);
}

#[test]
fn an_exact_but_substituted_publication_is_uncertain_until_a_new_check() {
    let f = Fixture::new();
    let folder = f.folder();
    let output = f.output();
    let published = f.chosen.with_file_name("first publication");
    assert_eq!(
        folder.save(f.packet, CV, None, || {
            if output.exists() {
                fs::rename(&output, &published).unwrap();
                fs::create_dir(&output).unwrap();
                fs::set_permissions(&output, fs::Permissions::from_mode(0o700)).unwrap();
                let file = output.join("CV variant.docx");
                fs::write(&file, CV).unwrap();
                fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
            }
            true
        }),
        Outcome::Unconfirmed
    );
    assert_eq!(fs::read(published.join("CV variant.docx")).unwrap(), CV);
    assert_eq!(f.folder().check(f.packet, CV, None), Outcome::Matches);
}

#[test]
fn the_destination_leaf_cannot_read_the_active_workspace() {
    let f = Fixture::new();
    fs::rename(&f.workspace, f.output()).unwrap();
    fs::write(f.output().join("CV variant.docx"), CV).unwrap();
    let folder = Folder::open(&f.output(), &f.chosen).unwrap();
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Unconfirmed);
    assert_eq!(fs::read(f.output().join("CV variant.docx")).unwrap(), CV);
}

#[test]
fn a_folder_which_hands_its_group_down_saves_and_checks() {
    let f = Fixture::new();
    fs::set_permissions(&f.chosen, fs::Permissions::from_mode(0o2775)).unwrap();
    let folder = Folder::open_with(&f.workspace, &f.chosen, own_group).unwrap();
    assert_eq!(folder.save(f.packet, CV, None, || true), Outcome::Saved);
    assert_eq!(folder.check(f.packet, CV, None), Outcome::Matches);
    assert_eq!(names(&f.chosen).len(), 1);
}
