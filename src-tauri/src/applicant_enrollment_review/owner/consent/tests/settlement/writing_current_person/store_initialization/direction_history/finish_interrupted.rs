//! A save that stopped is finished only at the applicant's explicit request.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::writing_store::{
    MissingStorage, missing_storage,
};
use crate::recorded_object::renumbered_disk::{self, Renumbered};

const FRAME_BYTES: usize = 146;
const STOPS: [DirectionPoint; 5] = [
    DirectionPoint::IntentStarted,
    DirectionPoint::IntentPairClosed,
    DirectionPoint::IntentDurable,
    DirectionPoint::SuccessorStarted,
    DirectionPoint::SuccessorPairClosed,
];

fn stop_at(fixture: &DirectionFixture, intent: &Intent, stop: DirectionPoint) {
    let mut reached = false;
    let result = fixture
        .candidate()
        .run_with(DirectionRequest::Commit(intent.clone()), |point| {
            if point == stop {
                reached = true;
                return Err(Unconfirmed);
            }
            Ok(())
        });
    assert!(reached);
    assert_eq!(result, (true, DirectionOutcome::Unavailable));
}

fn statement(fixture: &DirectionFixture) -> Option<MissingStorage> {
    let owner = ApplicantSetupReviews::default();
    let visit = owner
        .enter_writing_visit(owner.writing_document().unwrap())
        .unwrap();
    let mut found = None;
    drop(owner.use_protected_writing(
        &fixture.config,
        &fixture.location,
        visit,
        WritingAccess::Read,
        |held| {
            found = missing_storage(held).ok();
            Ok(())
        },
    ));
    found
}

fn finish(fixture: &DirectionFixture) -> (bool, DirectionOutcome) {
    fixture.candidate().run(DirectionRequest::Finish)
}

/// Opening and describing the stopped store leave every byte where it was.
fn assert_interrupted(fixture: &DirectionFixture) {
    fixture.no_change(|| fixture.candidate().open(), DirectionOutcome::Unavailable);
    let before = fixture.snapshot();
    assert_eq!(statement(fixture), Some(MissingStorage::Interrupted));
    assert_eq!(fixture.snapshot(), before);
}

fn assert_refused(fixture: &DirectionFixture) {
    assert_eq!(statement(fixture), Some(MissingStorage::Refused));
    fixture.no_change(|| finish(fixture), DirectionOutcome::Unavailable);
}

/// The finished store accepts a further change and keeps the earlier source.
fn assert_usable(fixture: &DirectionFixture, current: &Revision) {
    let cold = fixture.candidate();
    fixture.no_change(|| cold.open(), DirectionOutcome::Current(current.clone()));
    fixture.no_change(
        || cold.source(current),
        DirectionOutcome::Source(current.clone()),
    );
    let next = Intent::revise(
        Uuid::new_v4(),
        current,
        Content::new(REVISED_WORDING, &["it"]),
    );
    committed(&cold, &next);
    fixture.preserved();
}

/// The first Save stopped at this point, then was finished.
fn finishes_first_save(stop: DirectionPoint) {
    let fixture = DirectionFixture::new();
    let intent = initial_intent(Uuid::new_v4());
    stop_at(&fixture, &intent, stop);
    if stop == DirectionPoint::IntentDurable {
        fixture.no_change(|| fixture.candidate().open(), DirectionOutcome::Empty);
    } else {
        assert_interrupted(&fixture);
    }
    // Read custody cannot finish anything.
    let before = fixture.snapshot();
    let read = fixture.candidate();
    let computation = read.compute(WritingAccess::Read, DirectionRequest::Finish, |_| Ok(()));
    assert_eq!(
        read.release(computation),
        (true, DirectionOutcome::Unavailable)
    );
    assert_eq!(fixture.snapshot(), before);

    let (entered, outcome) = finish(&fixture);
    assert!(entered);
    if stop == DirectionPoint::IntentStarted {
        // The request never reached the database, so it can be made again.
        assert_eq!(outcome, DirectionOutcome::Empty);
        exact_ledger(&fixture.paths, 0, &[], &[]);
        let receipt = committed(&fixture.candidate(), &intent);
        assert_usable(&fixture, &receipt.revision);
        return;
    }
    let DirectionOutcome::Current(current) = outcome else {
        panic!("the confirmed change must be finished, observed {outcome:?}");
    };
    assert_confirmed_revision(
        &current,
        &intent,
        &Content::new(FIRST_WORDING, &["it", "fr-CH"]),
    );
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    fixture.no_change(
        || fixture.candidate().check(intent.operation),
        DirectionOutcome::Settled {
            receipt: Receipt {
                intent: intent.clone(),
                revision: current.clone(),
            },
            current: current.clone(),
        },
    );
    fixture.no_change(
        || finish(&fixture),
        DirectionOutcome::Current(current.clone()),
    );
    assert_usable(&fixture, &current);
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_before_its_request_reaches_storage_is_discarded() {
    finishes_first_save(DirectionPoint::IntentStarted);
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_before_its_request_is_witnessed_is_finished() {
    finishes_first_save(DirectionPoint::IntentPairClosed);
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_between_its_transactions_is_finished() {
    finishes_first_save(DirectionPoint::IntentDurable);
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_before_its_result_reaches_storage_is_finished() {
    finishes_first_save(DirectionPoint::SuccessorStarted);
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_before_its_result_is_witnessed_is_finished() {
    finishes_first_save(DirectionPoint::SuccessorPairClosed);
}

#[test]
#[ignore = "needs an isolated account"]
fn stopped_revision_restores_earlier_sources_and_applies_the_confirmed_change() {
    let fixture = DirectionFixture::new();
    let mut current = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4())).revision;
    let first = current.clone();
    for (index, stop) in STOPS.into_iter().enumerate() {
        let wording = format!("Synthetic revision {index}.");
        let intent = Intent::revise(Uuid::new_v4(), &current, Content::new(wording, &["it"]));
        stop_at(&fixture, &intent, stop);
        let (entered, outcome) = finish(&fixture);
        assert!(entered);
        let DirectionOutcome::Current(next) = outcome else {
            panic!("the stopped revision must leave a readable direction");
        };
        if stop == DirectionPoint::IntentStarted {
            assert_eq!(next, current);
        } else {
            assert_eq!(next.operation, intent.operation);
            current = next;
        }
        fixture.no_change(
            || fixture.candidate().source(&first),
            DirectionOutcome::Source(first.clone()),
        );
    }
    assert_usable(&fixture, &current);
}

#[test]
#[ignore = "needs an isolated account"]
fn finishing_that_stops_again_can_be_repeated() {
    let fixture = DirectionFixture::new();
    let intent = initial_intent(Uuid::new_v4());
    stop_at(&fixture, &intent, DirectionPoint::IntentPairClosed);
    for stop in [
        DirectionPoint::IntentDurable,
        DirectionPoint::SuccessorStarted,
        DirectionPoint::SuccessorPairClosed,
    ] {
        let mut reached = false;
        let result = fixture
            .candidate()
            .run_with(DirectionRequest::Finish, |point| {
                if point == stop {
                    reached = true;
                    return Err(Unconfirmed);
                }
                Ok(())
            });
        assert!(reached);
        assert_eq!(result, (true, DirectionOutcome::Unavailable));
    }
    let (_, outcome) = finish(&fixture);
    let DirectionOutcome::Current(current) = outcome else {
        panic!("a repeated finish must settle the original change");
    };
    assert_eq!(current.operation, intent.operation);
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    assert_usable(&fixture, &current);
}

fn set_history_length(fixture: &DirectionFixture, length: usize) {
    fs::OpenOptions::new()
        .write(true)
        .open(fixture.paths.history())
        .unwrap()
        .set_len(length as u64)
        .unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn history_entry_cut_short_by_a_failed_write_is_finished() {
    let fixture = DirectionFixture::new();
    // Part of the first start entry, with the database untouched.
    let intent = initial_intent(Uuid::new_v4());
    stop_at(&fixture, &intent, DirectionPoint::IntentStarted);
    set_history_length(&fixture, FRAME_BYTES + 50);
    assert_interrupted(&fixture);
    assert_eq!(finish(&fixture), (true, DirectionOutcome::Empty));

    // Part of the last closing entry, with the result already in the database.
    let receipt = committed(&fixture.candidate(), &intent);
    let written = fs::read(fixture.paths.history()).unwrap().len();
    set_history_length(&fixture, written - 1);
    assert_interrupted(&fixture);
    assert_eq!(
        finish(&fixture),
        (true, DirectionOutcome::Current(receipt.revision.clone()))
    );
    assert_eq!(fs::read(fixture.paths.history()).unwrap().len(), written);

    // Trailing bytes that no next entry could start with are not repaired.
    let history = fs::read(fixture.paths.history()).unwrap();
    fs::write(
        fixture.paths.history(),
        [history.as_slice(), b"synthetic"].concat(),
    )
    .unwrap();
    assert_refused(&fixture);
    fs::write(fixture.paths.history(), history).unwrap();
    assert_usable(&fixture, &receipt.revision);
}

/// Leave the pair as a process leaves it when it stops inside a transaction:
/// changed database pages and the journal that restores them.
fn stop_inside_a_transaction(fixture: &DirectionFixture) {
    let db = Connection::open(&fixture.paths.main).unwrap();
    db.execute_batch(
        "PRAGMA journal_mode=PERSIST; PRAGMA synchronous=FULL; PRAGMA cache_size=1; BEGIN",
    )
    .unwrap();
    for number in 0..64_u128 {
        db.execute(
            "INSERT INTO writing_direction_operations VALUES (?1, zeroblob(8000), zeroblob(32))",
            [Uuid::from_u128(0x5000 + number).as_bytes().as_slice()],
        )
        .unwrap();
    }
    let images = [&fixture.paths.main, &fixture.paths.journal]
        .map(|path| (path.clone(), fs::read(path).unwrap()));
    db.execute_batch("ROLLBACK").unwrap();
    db.close().unwrap();
    for (path, bytes) in images {
        fs::write(path, bytes).unwrap();
    }
}

fn stop_before_the_journal_is_synced(fixture: &DirectionFixture) {
    let database = fs::read(&fixture.paths.main).unwrap();
    let db = Connection::open(&fixture.paths.main).unwrap();
    db.execute_batch("PRAGMA journal_mode=PERSIST; PRAGMA synchronous=FULL; BEGIN")
        .unwrap();
    db.execute(
        "INSERT INTO writing_direction_operations VALUES (?1, zeroblob(8), zeroblob(32))",
        [Uuid::from_u128(0x6000).as_bytes().as_slice()],
    )
    .unwrap();
    let journal = fs::read(&fixture.paths.journal).unwrap();
    assert_eq!(fs::read(&fixture.paths.main).unwrap(), database);
    assert_eq!(journal[..8], [0; 8]);
    assert_ne!(journal[..28], [0; 28]);
    db.execute_batch("ROLLBACK").unwrap();
    db.close().unwrap();
    fs::write(&fixture.paths.journal, journal).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn save_stopped_inside_a_transaction_is_restored_and_finished() {
    let fixture = DirectionFixture::new();
    let mut current = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4())).revision;
    for stop in [
        DirectionPoint::IntentStarted,
        DirectionPoint::SuccessorStarted,
    ] {
        let intent = Intent::revise(
            Uuid::new_v4(),
            &current,
            Content::new(REVISED_WORDING, &["it"]),
        );
        stop_at(&fixture, &intent, stop);
        stop_inside_a_transaction(&fixture);
        assert_interrupted(&fixture);
        let (entered, outcome) = finish(&fixture);
        assert!(entered);
        let DirectionOutcome::Current(next) = outcome else {
            panic!("the unfinished transaction must be restored, observed {outcome:?}");
        };
        if stop == DirectionPoint::SuccessorStarted {
            assert_eq!(next.operation, intent.operation);
        } else {
            assert_eq!(next, current);
        }
        current = next;
        fixture.preserved();
    }
    // A transaction stopped before its journal was synced changed no database
    // page. SQLite does not call that journal hot, and the store still holds it.
    for stop in [
        DirectionPoint::IntentStarted,
        DirectionPoint::SuccessorStarted,
    ] {
        let intent = Intent::revise(
            Uuid::new_v4(),
            &current,
            Content::new(REVISED_WORDING, &["it"]),
        );
        stop_at(&fixture, &intent, stop);
        stop_before_the_journal_is_synced(&fixture);
        assert_interrupted(&fixture);
        let (entered, outcome) = finish(&fixture);
        assert!(entered);
        let DirectionOutcome::Current(next) = outcome else {
            panic!("an unsynced journal must be cleared, observed {outcome:?}");
        };
        if stop == DirectionPoint::SuccessorStarted {
            assert_eq!(next.operation, intent.operation);
        } else {
            assert_eq!(next, current);
        }
        current = next;
        fixture.preserved();
    }
    // A transaction outside a started save is not one of Kareero's.
    stop_inside_a_transaction(&fixture);
    assert_refused(&fixture);
}

/// SQLite would delete the journal of an emptied database, and rolling back one
/// which records no pages would empty the database. Finishing leaves both.
#[test]
#[ignore = "needs an isolated account"]
fn finishing_keeps_a_journal_beside_an_emptied_database() {
    let fixture = DirectionFixture::new();
    let current = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4())).revision;
    let intent = Intent::revise(
        Uuid::new_v4(),
        &current,
        Content::new(REVISED_WORDING, &["it"]),
    );
    stop_at(&fixture, &intent, DirectionPoint::SuccessorStarted);
    stop_inside_a_transaction(&fixture);
    let pair = [&fixture.paths.main, &fixture.paths.journal].map(|path| fs::read(path).unwrap());

    fs::write(&fixture.paths.main, []).unwrap();
    assert_refused(&fixture);
    assert!(
        fs::read(&fixture.paths.journal).unwrap() == pair[1],
        "the recorded journal changed"
    );

    let mut no_pages = pair[1].clone();
    no_pages[16..20].fill(0);
    fs::write(&fixture.paths.main, &pair[0]).unwrap();
    fs::write(&fixture.paths.journal, &no_pages).unwrap();
    assert_refused(&fixture);

    // The journal as the stop left it is still finished.
    fs::write(&fixture.paths.journal, &pair[1]).unwrap();
    assert!(matches!(
        finish(&fixture),
        (true, DirectionOutcome::Current(_))
    ));
}

#[test]
#[ignore = "needs an isolated account"]
fn finishing_refuses_a_database_that_the_history_does_not_describe() {
    let fixture = DirectionFixture::new();
    let genesis = [&fixture.paths.main, &fixture.paths.journal].map(|path| fs::read(path).unwrap());
    let first = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4()));
    let intent = Intent::withdraw(Uuid::new_v4(), &first.revision);
    stop_at(&fixture, &intent, DirectionPoint::SuccessorStarted);
    for (path, bytes) in [&fixture.paths.main, &fixture.paths.journal]
        .into_iter()
        .zip(genesis)
    {
        fs::write(path, bytes).unwrap();
    }
    assert_refused(&fixture);
}

/// A later start of the computer, on which the disk has another device number.
fn renumber(fixture: &mut DirectionFixture) -> Renumbered {
    let renumbered = renumbered_disk::restart();
    repin(fixture);
    renumbered
}

/// The preservation checks compare the objects as this start numbers them.
fn repin(fixture: &mut DirectionFixture) {
    fixture.pair = [
        witness(&fixture.paths.record, false),
        witness(&fixture.paths.namespace, true),
        witness(&fixture.paths.main, false),
        witness(&fixture.paths.journal, false),
        witness(&fixture.paths.history(), false),
    ];
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_keeps_saved_directions_readable_changeable_and_withdrawable() {
    let mut fixture = DirectionFixture::new();
    let first = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4()));
    let restarted = renumber(&mut fixture);
    let cold = fixture.candidate();
    fixture.no_change(
        || cold.open(),
        DirectionOutcome::Current(first.revision.clone()),
    );
    fixture.no_change(
        || cold.source(&first.revision),
        DirectionOutcome::Source(first.revision.clone()),
    );
    fixture.no_change(
        || cold.check(first.intent.operation),
        settled(&first, &first.revision),
    );
    let second = committed(
        &cold,
        &Intent::revise(
            Uuid::new_v4(),
            &first.revision,
            Content::new(REVISED_WORDING, &["it"]),
        ),
    );
    let withdrawn = committed(&cold, &Intent::withdraw(Uuid::new_v4(), &second.revision));
    fixture.preserved();

    // What was written since the restart is read after the next one.
    drop(restarted);
    repin(&mut fixture);
    let cold = fixture.candidate();
    fixture.no_change(
        || cold.open(),
        DirectionOutcome::Current(withdrawn.revision.clone()),
    );
    fixture.no_change(
        || cold.check(second.intent.operation),
        settled(&second, &withdrawn.revision),
    );
    println!(
        "KAREERO_ACCOUNT_CHECK a_renumbered_disk_keeps_saved_directions_readable_changeable_and_withdrawable"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_lets_a_stopped_save_finish() {
    let mut fixture = DirectionFixture::new();
    let mut current = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4())).revision;
    for stop in STOPS {
        let intent = Intent::revise(
            Uuid::new_v4(),
            &current,
            Content::new(REVISED_WORDING, &["it"]),
        );
        stop_at(&fixture, &intent, stop);
        let restarted = renumber(&mut fixture);
        if stop != DirectionPoint::IntentDurable {
            assert_eq!(statement(&fixture), Some(MissingStorage::Interrupted));
        }
        let (_, outcome) = finish(&fixture);
        let DirectionOutcome::Current(next) = outcome else {
            panic!("the save stopped before the restart must finish, observed {outcome:?}");
        };
        if stop != DirectionPoint::IntentStarted {
            assert_eq!(next.operation, intent.operation);
        }
        current = next;
        fixture.preserved();
        drop(restarted);
        repin(&mut fixture);
    }

    // Part of an entry, and a transaction which its journal must restore.
    for inside_a_transaction in [false, true] {
        let intent = Intent::revise(
            Uuid::new_v4(),
            &current,
            Content::new(REVISED_WORDING, &["it"]),
        );
        if inside_a_transaction {
            stop_at(&fixture, &intent, DirectionPoint::SuccessorStarted);
            stop_inside_a_transaction(&fixture);
        } else {
            committed(&fixture.candidate(), &intent);
            let written = fs::read(fixture.paths.history()).unwrap().len();
            set_history_length(&fixture, written - 1);
        }
        let restarted = renumber(&mut fixture);
        assert_eq!(statement(&fixture), Some(MissingStorage::Interrupted));
        let (_, outcome) = finish(&fixture);
        let DirectionOutcome::Current(next) = outcome else {
            panic!("the stopped store must finish, observed {outcome:?}");
        };
        assert_eq!(next.operation, intent.operation);
        current = next;
        fixture.preserved();
        drop(restarted);
        repin(&mut fixture);
    }
    fixture.no_change(
        || fixture.candidate().open(),
        DirectionOutcome::Current(current.clone()),
    );
    println!("KAREERO_ACCOUNT_CHECK a_renumbered_disk_lets_a_stopped_save_finish");
}

fn assert_held(fixture: &DirectionFixture) {
    let before = fixture.snapshot();
    let (_, outcome) = fixture.candidate().open();
    assert_eq!(outcome, DirectionOutcome::Unavailable);
    let (_, outcome) = finish(fixture);
    assert_eq!(outcome, DirectionOutcome::Unavailable);
    assert_eq!(fixture.snapshot(), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_does_not_admit_copied_storage() {
    let mut fixture = DirectionFixture::new();
    let current = committed(&fixture.candidate(), &initial_intent(Uuid::new_v4())).revision;
    let _restarted = renumber(&mut fixture);
    let case = fixture
        .config
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    let held = case.join("held-original");

    // A copy of the database folder, then of each record beside the enrollment.
    fs::rename(&fixture.paths.namespace, &held).unwrap();
    fs::create_dir(&fixture.paths.namespace).unwrap();
    fs::set_permissions(&fixture.paths.namespace, fs::Permissions::from_mode(0o700)).unwrap();
    for name in [MAIN, JOURNAL] {
        fs::copy(held.join(name), fixture.paths.namespace.join(name)).unwrap();
    }
    assert_held(&fixture);
    fs::remove_dir_all(&fixture.paths.namespace).unwrap();
    fs::rename(&held, &fixture.paths.namespace).unwrap();
    for record in [fixture.paths.record.clone(), fixture.paths.history()] {
        fs::rename(&record, &held).unwrap();
        fs::copy(&held, &record).unwrap();
        assert_held(&fixture);
        fs::remove_file(&record).unwrap();
        fs::rename(&held, &record).unwrap();
    }
    assert_eq!(
        fixture.candidate().open(),
        (true, DirectionOutcome::Current(current))
    );
    println!("KAREERO_ACCOUNT_CHECK a_renumbered_disk_does_not_admit_copied_storage");
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_does_not_admit_another_applicants_storage() {
    let fixture = DirectionFixture::new();
    committed(&fixture.candidate(), &initial_intent(Uuid::new_v4()));
    let case = fixture
        .config
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned();
    // Keep the first applicant's original files and enroll another applicant.
    let parked = |name: &str| case.join(format!("first-applicant-{name}"));
    let enrollment = fixture.paths.record.parent().unwrap().to_owned();
    let workspace = fixture.paths.workspace.clone();
    fs::rename(&enrollment, parked("enrollment")).unwrap();
    fs::rename(&workspace, parked("workspace")).unwrap();
    let (receipt, permit) = fresh_original_at(&fixture.location, &fixture.config);
    let paths = StorePaths::original(&fixture.config, &fixture.location);
    require_created(
        &Candidate::authorized(&fixture.config, &fixture.location, permit),
        &paths,
        &receipt,
    );
    let _restarted = renumbered_disk::restart();
    let other = DirectionCandidate::new(&fixture.config, &fixture.location);
    assert_eq!(other.open(), (true, DirectionOutcome::Empty));

    // The first applicant's own objects, moved to this applicant's names.
    let first_namespace = parked("workspace").join(NAMESPACE);
    let first_enrollment = parked("enrollment");
    for (first, name) in [
        (first_enrollment.join(OWNER_RECORD), paths.record.clone()),
        (first_enrollment.join(HISTORY_RECORD), paths.history()),
        (first_namespace, paths.namespace.clone()),
    ] {
        let kept = parked("displaced");
        fs::rename(&name, &kept).unwrap();
        fs::rename(&first, &name).unwrap();
        let before = snapshot(&fixture.config, &fixture.location);
        assert_eq!(other.open().1, DirectionOutcome::Unavailable);
        assert_eq!(
            other.run(DirectionRequest::Finish).1,
            DirectionOutcome::Unavailable
        );
        assert_eq!(snapshot(&fixture.config, &fixture.location), before);
        fs::rename(&name, &first).unwrap();
        fs::rename(&kept, &name).unwrap();
    }
    assert_eq!(other.open(), (true, DirectionOutcome::Empty));
    println!("KAREERO_ACCOUNT_CHECK a_renumbered_disk_does_not_admit_another_applicants_storage");
}
