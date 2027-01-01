//! Explicit creation of missing storage by an already confirmed applicant.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::writing_store::{
    MissingStorage, missing_storage,
};

/// An applicant confirmed without the first-use writing preparation.
fn confirmed_without_storage() -> (PathBuf, PathBuf, EnrollmentReceipt) {
    let (location, config) = fixture();
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window(&owner, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = owner.confirm_named(&config, &location, proposal.review_id)
    else {
        panic!("existing enrollment is independently verified");
    };
    StorePaths::original(&config, &location).absent();
    eprintln!("STORE_WRITING_FIXTURE_ENTERED");
    (location, config, receipt)
}

fn statement(config: &Path, location: &Path) -> Option<MissingStorage> {
    let owner = ApplicantSetupReviews::default();
    let visit = owner
        .enter_writing_visit(owner.writing_document().unwrap())
        .unwrap();
    let mut found = None;
    drop(
        owner.use_protected_writing(config, location, visit, WritingAccess::Read, |held| {
            found = missing_storage(held).ok();
            Ok(())
        }),
    );
    found
}

fn set_up(config: &Path, location: &Path) -> (bool, StoreResult) {
    Candidate::new(config, location).run(WritingAccess::Write, Request::SetUp)
}

/// Opening and describing the storage leave every byte where it was.
fn assert_not_set_up(config: &Path, location: &Path) {
    let before = snapshot(config, location);
    assert_passively_unavailable(&Candidate::new(config, location));
    assert_eq!(statement(config, location), Some(MissingStorage::NotSetUp));
    assert_eq!(snapshot(config, location), before);
}

fn assert_sets_up(config: &Path, location: &Path, receipt: &EnrollmentReceipt) {
    assert_eq!(set_up(config, location), (true, StoreResult::Empty));
    StorePaths::original(config, location).assert_settled(receipt);
    let settled = snapshot(config, location);
    assert_eq!(
        Candidate::new(config, location).open(),
        (true, StoreResult::Empty)
    );
    // A repeated request opens the same store.
    assert_eq!(set_up(config, location), (true, StoreResult::Empty));
    assert_eq!(snapshot(config, location), settled);
}

fn assert_refused(config: &Path, location: &Path) {
    let before = snapshot(config, location);
    assert_eq!(statement(config, location), Some(MissingStorage::Refused));
    assert_eq!(set_up(config, location), (true, StoreResult::Unavailable));
    assert_eq!(snapshot(config, location), before);
}

fn remove_storage(paths: &StorePaths) {
    for file in [&paths.record, &paths.history()] {
        if file.exists() {
            fs::remove_file(file).unwrap();
        }
    }
    if paths.namespace.exists() {
        fs::remove_dir_all(&paths.namespace).unwrap();
    }
}

fn truncate(path: &Path, length: usize) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(length as u64)
        .unwrap();
}

fn interrupt_setup(config: &Path, location: &Path, point: StorePoint) {
    let mut reached = false;
    let result =
        Candidate::new(config, location).run_with(WritingAccess::Write, Request::SetUp, |at| {
            if at == point {
                reached = true;
                return Err(Unconfirmed);
            }
            Ok(())
        });
    assert!(reached);
    assert_eq!(result, (true, StoreResult::Unavailable));
}

fn first_line(paths: &StorePaths) -> usize {
    fs::read(&paths.record)
        .unwrap()
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap()
        + 1
}

#[test]
#[ignore = "needs an isolated account"]
fn applicant_confirmed_without_storage_sets_it_up_once() {
    let (location, config, receipt) = confirmed_without_storage();
    assert_not_set_up(&config, &location);
    let before = snapshot(&config, &location);
    // Read custody can describe the absence but cannot create anything.
    assert_eq!(
        Candidate::new(&config, &location).run(WritingAccess::Read, Request::SetUp),
        (true, StoreResult::Unavailable)
    );
    assert_eq!(snapshot(&config, &location), before);
    assert_sets_up(&config, &location, &receipt);
    unchanged_outside_store(
        &before,
        &config,
        &location,
        &StorePaths::original(&config, &location),
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn setup_retries_after_each_of_its_own_interruptions() {
    let (location, config, receipt) = confirmed_without_storage();
    let paths = StorePaths::original(&config, &location);
    for point in [
        StorePoint::ReservationDurable,
        StorePoint::PairDurable,
        StorePoint::GenesisClosed,
    ] {
        interrupt_setup(&config, &location, point);
        assert_not_set_up(&config, &location);
        assert_sets_up(&config, &location, &receipt);
        remove_storage(&paths);
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn setup_finishes_cut_short_and_partly_removed_leftovers() {
    let (location, config, receipt) = confirmed_without_storage();
    let paths = StorePaths::original(&config, &location);

    // The reservation itself was cut short.
    for length in [0, 40] {
        interrupt_setup(&config, &location, StorePoint::ReservationDurable);
        truncate(&paths.record, length);
        assert_not_set_up(&config, &location);
        assert_sets_up(&config, &location, &receipt);
        remove_storage(&paths);
    }

    // The first history entry was cut short.
    interrupt_setup(&config, &location, StorePoint::GenesisClosed);
    truncate(&paths.history(), 50);
    assert_not_set_up(&config, &location);
    assert_sets_up(&config, &location, &receipt);
    remove_storage(&paths);

    // The completion line was cut short.
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    truncate(&paths.record, first_line(&paths) + 10);
    assert_not_set_up(&config, &location);
    assert_sets_up(&config, &location, &receipt);
    remove_storage(&paths);

    // The first database transaction never finished: its journal still
    // restores an empty database, and no history entry exists.
    interrupt_setup(&config, &location, StorePoint::PairDurable);
    fs::write(&paths.main, [7; 4096]).unwrap();
    let mut journal = vec![0; 512];
    journal[..8].copy_from_slice(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
    fs::write(&paths.journal, &journal).unwrap();
    assert_not_set_up(&config, &location);
    // A journal of a later transaction is not proof that nothing was saved.
    journal[19] = 3;
    fs::write(&paths.journal, &journal).unwrap();
    assert_refused(&config, &location);
    journal[19] = 0;
    fs::write(&paths.journal, &journal).unwrap();
    assert_sets_up(&config, &location, &receipt);
    remove_storage(&paths);

    // Removing leftovers was itself interrupted at each of its steps.
    interrupt_setup(&config, &location, StorePoint::GenesisClosed);
    truncate(&paths.main, 0);
    assert_not_set_up(&config, &location);
    fs::remove_file(paths.history()).unwrap();
    assert_not_set_up(&config, &location);
    fs::remove_file(&paths.journal).unwrap();
    fs::remove_file(&paths.main).unwrap();
    assert_not_set_up(&config, &location);
    fs::remove_dir(&paths.namespace).unwrap();
    assert_not_set_up(&config, &location);
    assert_sets_up(&config, &location, &receipt);
}

#[test]
#[ignore = "needs an isolated account"]
fn setup_finishes_an_interrupted_first_enrollment_preparation() {
    let (location, config) = fixture();
    run_interrupted_writer(StorePoint::PairDurable, &config, &location);
    let receipt = original_record(&config).0;
    assert_not_set_up(&config, &location);
    assert_sets_up(&config, &location, &receipt);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_second_setup_during_creation_changes_nothing() {
    let (location, config, receipt) = confirmed_without_storage();
    let mut competed = 0;
    let first =
        Candidate::new(&config, &location).run_with(WritingAccess::Write, Request::SetUp, |at| {
            if at != StorePoint::ReadOriginalClosed {
                competed += 1;
                let before = snapshot(&config, &location);
                assert_eq!(
                    set_up(&config, &location),
                    (false, StoreResult::Unavailable)
                );
                assert_eq!(snapshot(&config, &location), before);
            }
            Ok(())
        });
    assert_eq!(competed, 3);
    assert_eq!(first, (true, StoreResult::Empty));
    assert_sets_up(&config, &location, &receipt);
}

#[test]
#[ignore = "needs an isolated account"]
fn setup_refuses_storage_that_is_not_this_applicants_unfinished_creation() {
    let (location, config, receipt) = confirmed_without_storage();
    let paths = StorePaths::original(&config, &location);
    interrupt_setup(&config, &location, StorePoint::GenesisClosed);
    let reserved = fs::read_to_string(&paths.record).unwrap();

    // Another applicant, a newer version and unreadable content.
    let other = reserved.replace(
        &receipt.applicant_id.to_string(),
        &Uuid::new_v4().to_string(),
    );
    let newer = reserved.replacen("\"version\":2", "\"version\":3", 1);
    for record in [other, newer, "unreadable\n".to_owned()] {
        assert_ne!(record, reserved);
        fs::write(&paths.record, record).unwrap();
        assert_refused(&config, &location);
    }
    fs::write(&paths.record, &reserved).unwrap();

    // Linked files.
    for path in [&paths.record, &paths.main, &paths.journal, &paths.history()] {
        let alias = path.with_extension("synthetic-alias");
        fs::hard_link(path, &alias).unwrap();
        assert_refused(&config, &location);
        fs::remove_file(alias).unwrap();
    }

    // Unexpected content in the storage directory, database and history.
    let extra = paths.namespace.join("synthetic-extra");
    private_file(&extra, b"synthetic");
    assert_refused(&config, &location);
    fs::remove_file(extra).unwrap();
    let database = fs::read(&paths.main).unwrap();
    fs::write(&paths.main, b"synthetic unreadable database").unwrap();
    assert_refused(&config, &location);
    fs::write(&paths.main, &database).unwrap();
    let history = fs::read(paths.history()).unwrap();
    fs::write(paths.history(), [history.as_slice(), &history].concat()).unwrap();
    assert_refused(&config, &location);
    fs::write(paths.history(), &history).unwrap();

    // A directory or history without the record that created it.
    fs::remove_file(&paths.record).unwrap();
    assert_refused(&config, &location);
    remove_storage(&paths);

    // A completed store that lost a part is never recreated.
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    fs::remove_file(&paths.main).unwrap();
    assert_refused(&config, &location);
}

#[test]
#[ignore = "needs an isolated account"]
fn setup_never_follows_a_linked_storage_name() {
    let (location, config, _) = confirmed_without_storage();
    let paths = StorePaths::original(&config, &location);
    let unrelated = paths.workspace.join("synthetic-unrelated-directory");
    fs::create_dir(&unrelated).unwrap();
    fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o700)).unwrap();
    for name in [&paths.namespace, &paths.record, &paths.history()] {
        std::os::unix::fs::symlink(&unrelated, name).unwrap();
        assert_eq!(statement(&config, &location), Some(MissingStorage::Refused));
        assert_eq!(set_up(&config, &location), (true, StoreResult::Unavailable));
        assert_eq!(fs::read_link(name).unwrap(), unrelated);
        assert_eq!(fs::read_dir(&unrelated).unwrap().count(), 0);
        fs::remove_file(name).unwrap();
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_keeps_the_writing_storage_usable() {
    let (location, config, _) = confirmed_without_storage();
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    let _restarted = crate::recorded_object::renumbered_disk::restart();
    let before = snapshot(&config, &location);
    assert_eq!(
        Candidate::new(&config, &location).open(),
        (true, StoreResult::Empty)
    );
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    assert_eq!(snapshot(&config, &location), before);
    println!("KAREERO_ACCOUNT_CHECK a_renumbered_disk_keeps_the_writing_storage_usable");
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_lets_an_interrupted_setup_finish() {
    let (location, config, _) = confirmed_without_storage();
    let paths = StorePaths::original(&config, &location);
    for point in [
        StorePoint::ReservationDurable,
        StorePoint::PairDurable,
        StorePoint::GenesisClosed,
    ] {
        interrupt_setup(&config, &location, point);
        let restarted = crate::recorded_object::renumbered_disk::restart();
        assert_not_set_up(&config, &location);
        assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
        drop(restarted);
        remove_storage(&paths);
    }

    // The completion line was cut short.
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    truncate(&paths.record, first_line(&paths) + 400);
    let _restarted = crate::recorded_object::renumbered_disk::restart();
    assert_not_set_up(&config, &location);
    assert_eq!(set_up(&config, &location), (true, StoreResult::Empty));
    println!("KAREERO_ACCOUNT_CHECK a_renumbered_disk_lets_an_interrupted_setup_finish");
}
