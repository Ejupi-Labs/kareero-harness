use super::*;
use crate::{RetainedSearches, ReviewedBrief};
use private_sqlite::{PreparedPairResult, initialize_panta_history, read_panta_history};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt, symlink},
};
use tempfile::{TempDir, tempdir};

const PROVIDER: &str = "swiss-listing-access";
const LEDGER_NAME: &str = "request-budget.sqlite3";
const MAIN_NAME: &str = "request-budget-v3.sqlite3";
const JOURNAL_NAME: &str = "request-budget-v3.sqlite3-journal";

fn directory(path: &Path) {
    DirBuilder::new().mode(0o700).create(path).unwrap();
}

fn private_file(path: &Path, bytes: &[u8]) {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

fn review(profile: &Path, expected: HistoryLayout) -> Arc<ReviewRoot> {
    let (root, observed) = ReviewRoot::pin_protected_review(profile).unwrap();
    assert_eq!(observed, expected);
    Arc::new(root)
}

fn cold(profile: &Path, writable: bool) -> Result<ProtectedHistory, AccessError> {
    ProtectedHistory::open(profile, Arc::new(ReviewRoot::pin(profile)?), writable)
}

fn named_pair(profile: &Path) -> PathBuf {
    let provider = profile.join(PROVIDER);
    directory(&provider);
    // Size and inactive header identify the physical candidate only.
    // These are intentionally not a recognized SQLite database.
    private_file(&provider.join(MAIN_NAME), &[7; 100]);
    private_file(&provider.join(JOURNAL_NAME), &[0; 28]);
    provider
}

fn contains_only_pair(provider: &Path) {
    let mut names: Vec<_> = fs::read_dir(provider)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, [MAIN_NAME, JOURNAL_NAME]);
}

#[test]
fn original_directory_can_be_walked_from_the_start_on_every_identity_check() {
    let dir = tempdir().unwrap();
    let provider = dir.path().join(PROVIDER);
    directory(&provider);
    let held = open(&provider, PATH_FLAGS | OFlags::DIRECTORY, Mode::empty()).unwrap();
    exactly(&held, &[]).unwrap();
    private_file(&provider.join(MAIN_NAME), &[7; 100]);
    private_file(&provider.join(JOURNAL_NAME), &[0; 28]);
    for _ in 0..2 {
        exactly(&held, &[MAIN, PERSIST]).unwrap();
        assert_eq!(exactly(&held, &[]), Err(UNAVAILABLE));
    }

    // Reading must stay on the original even if the old pathname is reused.
    let moved = dir.path().join("original");
    fs::rename(&provider, &moved).unwrap();
    directory(&provider);
    exactly(&held, &[MAIN, PERSIST]).unwrap();
    private_file(&moved.join("unexpected"), b"additional member");
    assert_eq!(exactly(&held, &[MAIN, PERSIST]), Err(UNAVAILABLE));
}

#[test]
fn layout_is_metadata_only_and_keeps_the_ordinary_auxiliary_rules() {
    let dir = tempdir().unwrap();
    let profile = dir.path();
    assert_eq!(layout(profile), Ok(HistoryLayout::Missing));
    assert_eq!(fs::read_dir(profile).unwrap().count(), 0);
    let provider = profile.join(PROVIDER);
    directory(&provider);
    assert_eq!(layout(profile), Err(UNAVAILABLE));
    let legacy = provider.join(LEDGER_NAME);
    private_file(&legacy, b"ordinary physical marker");
    let journal = provider.join("request-budget.sqlite3-journal");
    private_file(&journal, b"ordinary rollback data");
    let extra = provider.join("ordinary diagnostic");
    private_file(&extra, b"untouched");
    assert_eq!(layout(profile), Ok(HistoryLayout::Ordinary));
    assert_eq!(fs::read(&journal).unwrap(), b"ordinary rollback data");
    assert_eq!(fs::read(&extra).unwrap(), b"untouched");

    for name in [
        "request-budget.sqlite3-shm",
        "request-budget.sqlite3-wal",
        MAIN_NAME,
        JOURNAL_NAME,
    ] {
        let competing = provider.join(name);
        private_file(&competing, b"competing entry");
        assert_eq!(layout(profile), Err(UNAVAILABLE), "{name}");
        assert_eq!(fs::read(&legacy).unwrap(), b"ordinary physical marker");
        assert_eq!(fs::read(&competing).unwrap(), b"competing entry");
        fs::remove_file(competing).unwrap();
    }
}

#[test]
fn protected_layout_requires_both_exact_private_members() {
    let root = tempdir().unwrap();
    let profile = root.path();
    let provider = named_pair(profile);
    assert_eq!(layout(profile), Ok(HistoryLayout::Protected));
    let main = provider.join(MAIN_NAME);
    let journal = provider.join(JOURNAL_NAME);

    for name in [LEDGER_NAME, "unexpected", "request-budget-v3.sqlite3-wal"] {
        let extra = provider.join(name);
        private_file(&extra, b"untouched");
        assert_eq!(layout(profile), Err(UNAVAILABLE), "{name}");
        assert!(matches!(cold(profile, false), Err(UNAVAILABLE)));
        fs::remove_file(extra).unwrap();
    }
    for entry in [&main, &journal] {
        let original = profile.join("parked");
        fs::rename(entry, &original).unwrap();
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        symlink(&original, entry).unwrap();
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        fs::remove_file(entry).unwrap();
        fs::hard_link(&original, entry).unwrap();
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        fs::remove_file(entry).unwrap();
        directory(entry);
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        fs::remove_dir(entry).unwrap();
        fs::rename(original, entry).unwrap();

        fs::set_permissions(entry, fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        fs::set_permissions(entry, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(layout(profile), Ok(HistoryLayout::Protected));
    }
}

#[test]
fn a_truncated_empty_or_hot_existing_pair_cannot_authorize_recovery() {
    let root = tempdir().unwrap();
    let profile = root.path();
    let provider = named_pair(profile);
    let journal = provider.join(JOURNAL_NAME);
    for header in [
        Vec::new(),
        vec![0; 27],
        [
            vec![0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7],
            vec![0; 20],
        ]
        .concat(),
    ] {
        fs::write(&journal, &header).unwrap();
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        assert!(matches!(cold(profile, false), Err(UNAVAILABLE)));
        assert!(matches!(cold(profile, true), Err(UNAVAILABLE)));
        assert_eq!(fs::read(&journal).unwrap(), header);
        assert_eq!(fs::read(provider.join(MAIN_NAME)).unwrap(), [7; 100]);
    }
    fs::write(&journal, [0; 28]).unwrap();
    fs::write(provider.join(MAIN_NAME), []).unwrap();
    assert_eq!(layout(profile), Err(UNAVAILABLE));
    assert!(matches!(cold(profile, true), Err(UNAVAILABLE)));
    contains_only_pair(&provider);
}

#[test]
fn a_missing_review_expires_when_a_provider_appears_even_if_it_disappears() {
    let root = tempdir().unwrap();
    let profile = root.path();
    let absent = review(profile, HistoryLayout::Missing);
    let provider = profile.join(PROVIDER);
    directory(&provider);
    private_file(&provider.join(LEDGER_NAME), b"previous use");
    let retired = profile.join("previous-provider");
    fs::rename(&provider, &retired).unwrap();
    assert_eq!(layout(profile), Ok(HistoryLayout::Missing));
    assert!(matches!(
        ProtectedHistory::create(profile, absent),
        Err(UNAVAILABLE)
    ));
    assert!(!provider.exists());
    assert_eq!(
        fs::read(retired.join(LEDGER_NAME)).unwrap(),
        b"previous use"
    );
}

#[test]
fn simultaneous_absence_reviews_have_only_one_creator_and_no_passive_loan() {
    let root = tempdir().unwrap();
    let profile = root.path();
    let winner = review(profile, HistoryLayout::Missing);
    let loser = review(profile, HistoryLayout::Missing);
    let already = Arc::new(ReviewRoot::pin(profile).unwrap());
    assert!(matches!(
        ProtectedHistory::create(profile, already),
        Err(UNAVAILABLE)
    ));
    let owned = ProtectedHistory::create(profile, Arc::clone(&winner)).unwrap();
    let provider = profile.join(PROVIDER);
    contains_only_pair(&provider);
    assert!(matches!(
        ProtectedHistory::create(profile, loser),
        Err(UNAVAILABLE)
    ));
    assert!(matches!(
        ProtectedHistory::create(profile, winner),
        Err(UNAVAILABLE)
    ));
    assert!(matches!(cold(profile, false), Err(UNAVAILABLE)));
    assert!(matches!(cold(profile, true), Err(UNAVAILABLE)));
    assert!(owned.pair().is_ok());
    assert!(matches!(owned.pair(), Err(UNAVAILABLE)));
    assert_eq!(fs::read(provider.join(MAIN_NAME)).unwrap(), b"");
    assert_eq!(fs::read(provider.join(JOURNAL_NAME)).unwrap(), b"");
    contains_only_pair(&provider);
}

#[test]
fn a_competing_directory_before_publication_never_acquires_protected_leaves() {
    for transient in [false, true] {
        let root = tempdir().unwrap();
        let profile = root.path();
        let absent = review(profile, HistoryLayout::Missing);
        let provider = profile.join(PROVIDER);
        let retired = profile.join("ordinary-original");
        let result = ProtectedHistory::create_checked(profile, absent, |step| {
            if step == CreationStep::ReadyToPublish {
                directory(&provider);
                private_file(&provider.join(LEDGER_NAME), b"ordinary original");
                if transient {
                    fs::rename(&provider, &retired).unwrap();
                }
            }
            Ok(())
        });
        assert!(matches!(result, Err(UNAVAILABLE)));
        let original = if transient { &retired } else { &provider };
        assert_eq!(
            fs::read(original.join(LEDGER_NAME)).unwrap(),
            b"ordinary original"
        );
        assert_eq!(fs::read_dir(original).unwrap().count(), 1);
        assert_eq!(provider.exists(), !transient);
    }
}

#[test]
fn interrupted_creation_preserves_the_original_and_never_reissues_a_fresh_pair() {
    use CreationStep::*;
    for (cut, members) in [
        (ReadyToPublish, 0),
        (Published, 0),
        (MainCreated, 1),
        (MainSynced, 1),
        (JournalCreated, 2),
        (JournalSynced, 2),
        (DirectorySynced, 2),
        (ProfileSynced, 2),
    ] {
        let root = tempdir().unwrap();
        let profile = root.path();
        let absent = review(profile, HistoryLayout::Missing);
        let result = ProtectedHistory::create_checked(profile, Arc::clone(&absent), |step| {
            if step == cut {
                Err(UNAVAILABLE)
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(UNAVAILABLE)), "{cut:?}");
        assert!(matches!(
            ProtectedHistory::create(profile, absent),
            Err(UNAVAILABLE)
        ));
        let provider = profile.join(PROVIDER);
        if cut == ReadyToPublish {
            assert_eq!(layout(profile), Ok(HistoryLayout::Missing));
            assert!(!provider.exists());
            continue;
        }
        assert_eq!(fs::read_dir(&provider).unwrap().count(), members);
        assert_eq!(layout(profile), Err(UNAVAILABLE));
        assert!(matches!(
            ReviewRoot::pin_protected_review(profile),
            Err(UNAVAILABLE)
        ));
        assert!(matches!(cold(profile, false), Err(UNAVAILABLE)));
        assert!(matches!(cold(profile, true), Err(UNAVAILABLE)));
        assert_eq!(fs::read_dir(&provider).unwrap().count(), members);
    }
}

#[test]
fn a_fresh_member_replaced_with_identical_bytes_is_never_admitted() {
    for (name, cut) in [
        (MAIN_NAME, CreationStep::MainCreated),
        (JOURNAL_NAME, CreationStep::JournalCreated),
    ] {
        let root = tempdir().unwrap();
        let profile = root.path();
        let provider = profile.join(PROVIDER);
        let proposed = provider.join(name);
        let original = profile.join("original-file");
        let absent = review(profile, HistoryLayout::Missing);
        let result = ProtectedHistory::create_checked(profile, absent, |step| {
            if step == cut {
                fs::rename(&proposed, &original).unwrap();
                private_file(&proposed, b"");
            }
            Ok(())
        });
        assert!(matches!(result, Err(UNAVAILABLE)));
        assert_eq!(fs::read(&proposed).unwrap(), fs::read(&original).unwrap());
        if cut == CreationStep::MainCreated {
            assert!(!provider.join(JOURNAL_NAME).exists());
        }
        assert_eq!(layout(profile), Err(UNAVAILABLE));
    }
}

#[test]
fn a_transient_write_or_competing_member_disputes_the_empty_pair() {
    for content_only in [true, false] {
        let root = tempdir().unwrap();
        let profile = root.path();
        let provider = profile.join(PROVIDER);
        let history =
            ProtectedHistory::create(profile, review(profile, HistoryLayout::Missing)).unwrap();
        let pair = history.pair().unwrap();
        if content_only {
            let main = provider.join(MAIN_NAME);
            fs::write(&main, b"interrupted foreign contents").unwrap();
            fs::write(main, []).unwrap();
        } else {
            let temporary = provider.join("temporary member");
            private_file(&temporary, b"interrupted foreign member");
            fs::remove_file(temporary).unwrap();
        }
        assert_eq!(history.verify(), Err(UNAVAILABLE));
        assert!(!history.admit_content_writes());
        assert_eq!(
            initialize_panta_history(
                pair,
                &history,
                &history.binding(),
                &uuid::Uuid::new_v4(),
                |_| { panic!("disputed history cannot reach SQLite rows") }
            ),
            PreparedPairResult::<()>::CheckOriginal,
        );
        contains_only_pair(&provider);
        assert_eq!(fs::read(provider.join(MAIN_NAME)).unwrap(), b"");
        assert_eq!(fs::read(provider.join(JOURNAL_NAME)).unwrap(), b"");
    }
}

#[test]
fn a_passive_open_does_not_inherit_the_witness_of_an_old_review() {
    let root = tempdir().unwrap();
    let profile = root.path();
    let provider = named_pair(profile);
    let earlier = review(profile, HistoryLayout::Protected);
    let reader = cold(profile, false).unwrap();
    let file = provider.join(MAIN_NAME);
    let parked = profile.join("old-main");
    fs::rename(&file, &parked).unwrap();
    private_file(&file, &fs::read(&parked).unwrap());
    assert_eq!(reader.verify(), Err(UNAVAILABLE));
    assert!(matches!(
        ProtectedHistory::open(profile, Arc::clone(&earlier), false),
        Err(UNAVAILABLE)
    ));
    assert_ne!(cold(profile, false).unwrap().binding(), reader.binding());
    fs::remove_file(&file).unwrap();
    fs::rename(parked, file).unwrap();
    assert_eq!(reader.verify(), Err(UNAVAILABLE));
    assert!(matches!(
        ProtectedHistory::open(profile, earlier, false),
        Err(UNAVAILABLE)
    ));
}

#[test]
fn moving_an_ancestor_away_and_back_disputes_the_live_review_and_reader() {
    let enclosing = tempdir().unwrap();
    let ancestor = enclosing.path().join("ancestor");
    directory(&ancestor);
    let profile = ancestor.join("profile");
    directory(&profile);
    named_pair(&profile);
    let earlier = review(&profile, HistoryLayout::Protected);
    let reader = cold(&profile, false).unwrap();
    let moved = enclosing.path().join("parked-ancestor");
    fs::rename(&ancestor, &moved).unwrap();
    symlink(&moved, &ancestor).unwrap();
    assert_eq!(layout(&profile), Err(UNAVAILABLE));
    fs::remove_file(&ancestor).unwrap();
    fs::rename(moved, &ancestor).unwrap();
    assert_eq!(reader.verify(), Err(UNAVAILABLE));
    assert!(matches!(
        ProtectedHistory::open(&profile, earlier, false),
        Err(UNAVAILABLE)
    ));
    assert_eq!(cold(&profile, false).unwrap().binding(), reader.binding());
}

fn initialized() -> (TempDir, ProtectedHistory, uuid::Uuid) {
    let temp = tempdir().unwrap();
    let profile = temp.path();
    let goal = uuid::Uuid::new_v4();
    let mut retained = RetainedSearches::new(profile);
    let charged = retained
        .with_current_goal(
            goal,
            |_, _| Ok(()),
            |current| {
                let reviewed = current
                    .review_start(
                        ReviewedBrief::new("research", None, None, false).unwrap(),
                        true,
                        1,
                    )?
                    .unwrap();
                current.reserve_start(reviewed.consent, 1)
            },
        )
        .unwrap();
    let history = cold(profile, true).unwrap();
    (temp, history, charged.consent)
}

#[test]
fn a_real_prepared_commit_leaves_the_original_inactive_journal_for_read_only_reopen() {
    let (root, writer, consent) = initialized();
    let profile = root.path();
    let provider = profile.join(PROVIDER);
    let original = writer.binding();
    writer.verify().unwrap();
    drop(writer);
    contains_only_pair(&provider);
    let journal = provider.join(JOURNAL_NAME);
    let legacy = provider.join(LEDGER_NAME);
    let before = fs::read(&journal).unwrap();
    assert!(before.len() >= 28 && before[..28] == [0; 28]);
    assert_eq!(layout(profile), Ok(HistoryLayout::Protected));
    let watched = review(profile, HistoryLayout::Protected);
    let reader = ProtectedHistory::open(profile, Arc::clone(&watched), false).unwrap();
    let pair = reader.pair().unwrap();
    assert_eq!(
        rustix::fs::fcntl_getfl(pair.journal).unwrap() & OFlags::ACCMODE,
        OFlags::RDONLY
    );
    let value = read_panta_history(pair, &reader, &original, |rows| {
        Ok(rows.query_row(
            "SELECT count(*) FROM attempts WHERE consent=?1 AND state='in_flight'",
            [consent.to_string()],
            |row| row.get::<_, i64>(0),
        )?)
    })
    .unwrap();
    assert_eq!(value, 1);
    assert_eq!(reader.binding(), original);
    assert_eq!(fs::read(journal).unwrap(), before);
    assert!(!legacy.exists());
    let again = ProtectedHistory::open(profile, watched, true).unwrap();
    assert_eq!(again.binding(), original);
    assert_eq!(
        rustix::fs::fcntl_getfl(again.pair().unwrap().journal).unwrap() & OFlags::ACCMODE,
        OFlags::RDWR
    );
}

#[test]
fn the_anchored_ordinary_open_refuses_a_later_mixed_directory() {
    use crate::budget::Budget;

    let root = tempdir().unwrap();
    let profile = root.path();
    drop(Budget::open(profile).unwrap());
    let provider = profile.join(PROVIDER);
    let ordinary = provider.join(LEDGER_NAME);
    let before = fs::read(&ordinary).unwrap();
    let pinned = ReviewRoot::pin(profile).unwrap();

    let competing = provider.join(JOURNAL_NAME);
    let opened = Budget::open_review_after_leaf(profile, || private_file(&competing, b"foreign"));
    assert!(matches!(opened, Err(UNAVAILABLE)));
    assert_eq!(pinned.verify_ordinary_layout(profile), Err(UNAVAILABLE));
    assert_eq!(fs::read(&ordinary).unwrap(), before);
    assert_eq!(fs::read(&competing).unwrap(), b"foreign");
    assert!(!provider.join(MAIN_NAME).exists());
    fs::remove_file(competing).unwrap();

    pinned.verify_ordinary_layout(profile).unwrap();
    drop(Budget::open_review_after_leaf(profile, || ()).unwrap());
    assert_eq!(fs::read(ordinary).unwrap(), before);
}

#[test]
fn cold_binding_detects_the_same_profile_under_a_different_parent() {
    let root = tempdir().unwrap();
    let parent = root.path().join("original-parent");
    directory(&parent);
    let profile = parent.join("profile");
    directory(&profile);
    named_pair(&profile);
    let old = cold(&profile, false).unwrap();
    let original_files = old.files.identities(old.root.root().unwrap()).unwrap();

    let parked = root.path().join("parked-profile");
    fs::rename(&profile, &parked).unwrap();
    fs::rename(&parent, root.path().join("former-parent")).unwrap();
    directory(&parent);
    fs::rename(parked, &profile).unwrap();

    let new = cold(&profile, false).unwrap();
    assert!(new.files.identities(new.root.root().unwrap()).unwrap() == original_files);
    assert_ne!(new.binding(), old.binding());
    assert_eq!(old.verify(), Err(UNAVAILABLE));
}

#[test]
fn independent_process_observes_provider_directory_order_before_opening_a_pair() {
    const PROFILE: &str = "KAREERO_TEST_ORDERED_HISTORY_PROFILE";
    const MODE: &str = "KAREERO_TEST_ORDERED_HISTORY_MODE";
    if let Some(profile) = std::env::var_os(PROFILE) {
        let profile = Path::new(&profile);
        match std::env::var(MODE).unwrap().as_str() {
            "exclusive" => {
                assert!(matches!(layout(profile), Err(UNAVAILABLE)));
                assert!(matches!(cold(profile, false), Err(UNAVAILABLE)));
                assert!(matches!(
                    crate::PantaAccess::for_review(profile),
                    Err(UNAVAILABLE)
                ));
            }
            "shared" => {
                assert_eq!(layout(profile), Ok(HistoryLayout::Protected));
                assert!(cold(profile, false).is_ok());
                assert!(crate::PantaAccess::for_review(profile).is_ok());
                assert!(matches!(cold(profile, true), Err(UNAVAILABLE)));
                assert!(matches!(
                    crate::PantaAccess::open(profile),
                    Err(UNAVAILABLE)
                ));
            }
            _ => panic!("unexpected directory ordering test mode"),
        }
        println!("original provider directory ordering observed");
        return;
    }

    let dir = tempdir().unwrap();
    let profile = dir.path();
    let mut searches = RetainedSearches::new(profile);
    searches
        .with_current_goal(
            uuid::Uuid::new_v4(),
            |_, _| Ok(()),
            |current| {
                let brief = ReviewedBrief::new("synthetic research", None, None, false).unwrap();
                let reviewed = current.review_start(brief, true, 100_000)?.unwrap();
                current.reserve_start(reviewed.consent, 100_000)?;
                Ok(())
            },
        )
        .unwrap();
    let provider = profile.join(PROVIDER);
    for mode in ["exclusive", "shared"] {
        let original = fs::File::open(&provider).unwrap();
        if mode == "exclusive" {
            original.try_lock().unwrap();
        } else {
            original.try_lock_shared().unwrap();
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "budget_file::linux::protected::tests::independent_process_observes_provider_directory_order_before_opening_a_pair",
                "--nocapture",
            ])
            .env(PROFILE, dir.path())
            .env(MODE, mode)
            .output()
            .unwrap();
        assert!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .contains("original provider directory ordering observed"),
            "{mode}: {output:?}"
        );
        drop(original);
        assert!(cold(dir.path(), true).is_ok());
        contains_only_pair(&provider);
    }
}
