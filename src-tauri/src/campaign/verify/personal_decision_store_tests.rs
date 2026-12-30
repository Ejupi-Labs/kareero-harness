//! Disposable native controls for the personal decision publication boundary.
use super::*;
use crate::lock_release::wait_for_lock_release;
use std::{cell::Cell, fs, os::unix::fs::PermissionsExt};

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Payload {
    operation: Uuid,
    request: String,
    finding: String,
}

fn scope() -> Scope {
    Scope {
        applicant: Uuid::new_v4(),
        enrollment: Uuid::new_v4(),
        goal: Uuid::new_v4(),
    }
}

fn payload(operation: Uuid, request: &str) -> Payload {
    Payload {
        operation,
        request: request.into(),
        finding: "Original personal finding".into(),
    }
}

fn validate(
    payload: &Payload,
    operation: Uuid,
    assessed_at: i64,
    _recorded: RootNumbers,
) -> Result<()> {
    if payload.operation != operation || assessed_at != 100 || payload.finding.is_empty() {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn same(first: &Payload, second: &Payload) -> Result<bool> {
    Ok(first.request == second.request)
}

fn current() -> Result<()> {
    Ok(())
}

fn writing_root() -> (tempfile::TempDir, File) {
    let temp = tempfile::tempdir().unwrap();
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let root = File::open(temp.path()).unwrap();
    (temp, root)
}

#[test]
fn personal_decision_exact_replay_and_conflict_preserve_original_bytes() {
    let (temp, root) = writing_root();
    let scope = scope();
    let operation = Uuid::new_v4();
    let leaf = temp.path().join(leaf_name(scope, operation).unwrap());
    let store = Store::new(&root, scope, true, current).unwrap();
    assert_eq!(
        store
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same
            )
            .unwrap(),
        payload(operation, "intent")
    );
    let original = fs::read(&leaf).unwrap();
    let mut repeat = payload(operation, "intent");
    repeat.finding = "Changed current evidence".into();
    assert_eq!(
        store
            .publish(operation, repeat, 100, &validate, same)
            .unwrap(),
        payload(operation, "intent")
    );
    assert_eq!(
        store
            .publish(
                operation,
                payload(operation, "different"),
                100,
                &validate,
                same
            )
            .unwrap_err(),
        Error::RequestConflict
    );
    assert_eq!(fs::read(&leaf).unwrap(), original);
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    drop(store);
    wait_for_lock_release(temp.path());
    let read = Store::new(&root, scope, false, current).unwrap();
    assert_eq!(
        read.check(operation, &validate, |r| Ok(r.request == "intent"))
            .unwrap(),
        Some(payload(operation, "intent"))
    );
    assert_eq!(
        read.check(operation, &validate, |_| Ok(false)).unwrap_err(),
        Error::RequestConflict
    );
}

#[test]
fn personal_decision_history_is_scoped_ordered_and_passive() {
    let (temp, root) = writing_root();
    let owner = scope();
    let other_goal = Scope {
        goal: Uuid::new_v4(),
        ..owner
    };
    let other_applicant = Scope {
        applicant: Uuid::new_v4(),
        ..owner
    };
    let other_enrollment = Scope {
        enrollment: Uuid::new_v4(),
        ..owner
    };
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert!(reader.history(None, &validate).unwrap().rows.is_empty());
    assert!(
        reader
            .check(Uuid::new_v4(), &validate, |_| Ok(true))
            .unwrap()
            .is_none()
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    drop(reader);
    wait_for_lock_release(temp.path());
    let writer = Store::new(&root, owner, true, current).unwrap();
    for n in (1..=21).rev() {
        let operation = Uuid::from_u128(n);
        writer
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same,
            )
            .unwrap();
    }
    drop(writer);
    wait_for_lock_release(temp.path());
    for foreign in [other_goal, other_applicant, other_enrollment] {
        let read = Store::new(&root, foreign, false, current).unwrap();
        assert!(read.history(None, &validate).unwrap().rows.is_empty());
        assert!(
            read.check(Uuid::from_u128(1), &validate, |_| Ok(true))
                .unwrap()
                .is_none()
        );
    }
    let read = Store::new(&root, owner, false, current).unwrap();
    let first = read.history(None, &validate).unwrap();
    assert_eq!(first.rows.len(), 20);
    assert_eq!(first.next, Some(Uuid::from_u128(20)));
    assert!(
        first
            .rows
            .iter()
            .zip(1..=20)
            .all(|(r, n)| r.operation == Uuid::from_u128(n))
    );
    let second = read.history(first.next, &validate).unwrap();
    assert_eq!(second.rows, [payload(Uuid::from_u128(21), "intent")]);
    assert!(second.next.is_none());
    assert!(matches!(
        read.history(Some(Uuid::from_u128(99)), &validate),
        Err(Error::ReviewUnavailable)
    ));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 21);
}

#[test]
fn personal_decision_refuses_replaced_and_linked_objects() {
    let (temp, root) = writing_root();
    let owner = scope();
    let operation = Uuid::new_v4();
    let leaf = temp.path().join(leaf_name(owner, operation).unwrap());
    let replaced = temp.path().join("held-original");
    let writer = Store::new(&root, owner, true, current).unwrap();
    writer
        .publish(
            operation,
            payload(operation, "intent"),
            100,
            &validate,
            same,
        )
        .unwrap();
    drop(writer);
    wait_for_lock_release(temp.path());
    let original = fs::read(&leaf).unwrap();
    fs::rename(&leaf, &replaced).unwrap();
    fs::write(&leaf, original).unwrap();
    fs::set_permissions(&leaf, fs::Permissions::from_mode(0o600)).unwrap();
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert_eq!(
        reader
            .check(operation, &validate, |_| Ok(true))
            .unwrap_err(),
        Error::StoreUnavailable
    );
    fs::remove_file(&leaf).unwrap();
    fs::rename(&replaced, &leaf).unwrap();
    fs::hard_link(&leaf, &replaced).unwrap();
    assert_eq!(
        reader
            .check(operation, &validate, |_| Ok(true))
            .unwrap_err(),
        Error::StoreUnavailable
    );
    fs::remove_file(&replaced).unwrap();
    assert!(
        reader
            .check(operation, &validate, |_| Ok(true))
            .unwrap()
            .is_some()
    );
}

#[test]
fn personal_decision_prepublication_failure_leaves_no_name_and_late_loss_remains_unknown() {
    let (temp, root) = writing_root();
    let owner = scope();
    let operation = Uuid::new_v4();
    let leaf = temp.path().join(leaf_name(owner, operation).unwrap());
    let calls = Cell::new(0);
    let lost_before = || {
        let call = calls.get();
        calls.set(call + 1);
        if call == 0 {
            Ok(())
        } else {
            Err(Error::StaleParent)
        }
    };
    let writer = Store::new(&root, owner, true, lost_before).unwrap();
    assert_eq!(
        writer
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same
            )
            .unwrap_err(),
        Error::StaleParent
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    drop(writer);
    wait_for_lock_release(temp.path());
    let lost_after = || {
        if leaf.exists() {
            Err(Error::StaleParent)
        } else {
            Ok(())
        }
    };
    let writer = Store::new(&root, owner, true, lost_after).unwrap();
    assert_eq!(
        writer
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same
            )
            .unwrap_err(),
        Error::WriteOutcomeUnknown
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    drop(writer);
    wait_for_lock_release(temp.path());
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert_eq!(
        reader.check(operation, &validate, |_| Ok(true)).unwrap(),
        Some(payload(operation, "intent"))
    );
}

#[test]
fn personal_decision_disputed_scope_and_late_passive_loss_do_not_disclose() {
    use std::{env, process::Command};

    const CHILD: &str = "KAREERO_ISOLATED_PERSONAL_RECEIPT_CASE";
    const SELECTOR: &str = concat!(
        "campaign::verify::public_openings::assessment::personal_store::tests::",
        "personal_decision_disputed_scope_and_late_passive_loss_do_not_disclose",
    );
    const COMPLETE: &str = "PERSONAL_RECEIPT_DISPUTED_SCOPE_AND_LATE_LOSS_VERIFIED";

    // A concurrent fork can retain an open file description until exec.
    // Isolate only this handoff so every copy is accounted for in the test.
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                SELECTOR,
                "--test-threads=1",
                "--nocapture",
                "--color=never",
            ])
            .env(CHILD, SELECTOR)
            .output()
            .unwrap();
        let summary = String::from_utf8_lossy(&output.stdout);
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success()
                && summary
                    .lines()
                    .filter(|line| *line == "running 1 test")
                    .count()
                    == 1
                && summary.contains("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")
                && diagnostics.lines().filter(|line| *line == COMPLETE).count() == 1,
            "The isolated receipt assertions did not complete: {diagnostics}"
        );
        return;
    }
    assert_eq!(env::var(CHILD).unwrap(), SELECTOR);
    verify_disputed_receipt_and_late_loss();
    eprintln!("{COMPLETE}");
}

fn verify_disputed_receipt_and_late_loss() {
    let (temp, root) = writing_root();
    let owner = scope();
    let operation = Uuid::from_u128(1);
    let writer = Store::new(&root, owner, true, current).unwrap();
    writer
        .publish(
            operation,
            payload(operation, "intent"),
            100,
            &validate,
            same,
        )
        .unwrap();
    let retained = writer.root.try_clone().unwrap();
    drop(writer);
    assert!(matches!(
        Store::new(&root, owner, false, current),
        Err(Error::StoreUnavailable)
    ));
    drop(retained);
    let other = Uuid::from_u128(2);
    let oversized = temp.path().join(leaf_name(owner, other).unwrap());
    let file = File::create(&oversized).unwrap();
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .unwrap();
    file.set_len(MAX_RECORD_BYTES as u64 + 1).unwrap();
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert!(matches!(
        reader.history(None, &validate),
        Err(Error::StoreUnavailable)
    ));
    drop(reader);
    fs::remove_file(&oversized).unwrap();
    let calls = Cell::new(0);
    let lost = || {
        let call = calls.get();
        calls.set(call + 1);
        if call == 0 {
            Ok(())
        } else {
            Err(Error::StaleParent)
        }
    };
    let reader = Store::new(&root, owner, false, lost).unwrap();
    assert_eq!(
        reader
            .check(operation, &validate, |_| Ok(true))
            .unwrap_err(),
        Error::StaleParent
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[test]
fn personal_decision_sync_failure_before_and_after_publication_keeps_distinct_outcomes() {
    let (temp, root) = writing_root();
    let owner = scope();
    let operation = Uuid::new_v4();
    let writer = Store::new(&root, owner, true, current).unwrap();
    let fail = |_: &File| Err(io::Error::from_raw_os_error(libc::EIO));
    assert_eq!(
        writer
            .publish_with_sync(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same,
                fail
            )
            .unwrap_err(),
        Error::StoreUnavailable
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    let calls = Cell::new(0);
    let fail_directory = |file: &File| {
        let call = calls.get();
        calls.set(call + 1);
        if call == 2 {
            Err(io::Error::from_raw_os_error(libc::EIO))
        } else {
            file.sync_all()
        }
    };
    assert_eq!(
        writer
            .publish_with_sync(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same,
                fail_directory
            )
            .unwrap_err(),
        Error::WriteOutcomeUnknown
    );
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    drop(writer);
    wait_for_lock_release(temp.path());
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert_eq!(
        reader.check(operation, &validate, |_| Ok(true)).unwrap(),
        Some(payload(operation, "intent"))
    );
    assert!(matches!(
        Store::new(&root, owner, true, current),
        Err(Error::StoreUnavailable)
    ));
    drop(reader);
    wait_for_lock_release(temp.path());
    assert!(Store::new(&root, owner, true, current).is_ok());
}

/// The source is still live when the last directory audit begins. It expires
/// while the other receipts and the destination name are being checked.
#[test]
fn personal_decision_requires_a_live_source_after_the_last_scope_scan() {
    let (temp, root) = writing_root();
    let owner = scope();
    let operation = Uuid::new_v4();
    let staged = Cell::new(false);
    let began_scan = Cell::new(false);
    let current = || {
        if staged.get() && began_scan.replace(true) {
            return Err(Error::StaleEvidence);
        }
        Ok(())
    };
    let writer = Store::new(&root, owner, true, current).unwrap();
    let sync = |file: &File| {
        file.sync_all()?;
        staged.set(true);
        Ok(())
    };
    let result = writer.publish_with_sync(
        operation,
        payload(operation, "reviewed"),
        100,
        &validate,
        same,
        sync,
    );
    assert!(began_scan.get());
    assert_eq!(result.unwrap_err(), Error::StaleEvidence);
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

#[test]
fn an_expiring_company_or_board_observation_cannot_publish_the_staged_receipt() {
    use super::super::super::{entry::confirm_qualified_second, positive_age};
    for (company, board) in [(0, 60), (60, 0)] {
        let (temp, locked) = writing_root();
        let original = File::open(temp.path()).unwrap();
        assert_eq!(
            unsafe { libc::flock(locked.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        let operation = Uuid::new_v4();
        let now = Cell::new(86_398);
        let qualified = Cell::new(now.get());
        let writer = with_test_lock(&original, &locked, scope(), || {
            confirm_qualified_second(
                &qualified,
                || now.get(),
                |at| {
                    assert!(positive_age(at, company) && positive_age(at, board));
                    // The other source would still be usable after the last
                    // physical custody check. Both must cover publication.
                    now.set(86_400);
                    Ok(())
                },
            )
            .map_err(|_| Error::StaleEvidence)
        });
        let result = writer.publish_with_sync(
            operation,
            payload(operation, "reviewed"),
            now.get(),
            &|value, id, at, _| {
                assert_eq!(at, 86_398);
                assert_eq!(value.operation, id);
                Ok(())
            },
            same,
            |file| {
                file.sync_all()?;
                now.set(86_399);
                Ok(())
            },
        );
        assert_eq!(now.get(), 86_400);
        assert_ne!(
            positive_age(now.get(), company),
            positive_age(now.get(), board)
        );
        assert_eq!(result.unwrap_err(), Error::StaleEvidence);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }
}

#[test]
fn borrowed_personal_decision_keeps_the_original_lock_for_read_and_publication() {
    let (temp, locked) = writing_root();
    let (_unrelated_directory, unrelated) = writing_root();
    let original = File::open(temp.path()).unwrap();
    assert_eq!(
        unsafe { libc::flock(locked.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(matches!(
        clone_held_directory(&original, &unrelated),
        Err(Error::StoreUnavailable)
    ));
    let scope = scope();
    let operation = Uuid::new_v4();
    let writer = with_test_lock(&original, &locked, scope, current);
    assert!(matches!(
        Store::new(&original, scope, false, current),
        Err(Error::StoreUnavailable)
    ));
    assert!(
        writer
            .check(operation, &validate, |_| Ok(true))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        writer
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same
            )
            .unwrap(),
        payload(operation, "intent")
    );
    assert_eq!(
        writer
            .check(operation, &validate, |_| Ok(false))
            .unwrap_err(),
        Error::RequestConflict
    );
    drop(writer);
    assert!(matches!(
        Store::new(&original, scope, true, current),
        Err(Error::StoreUnavailable)
    ));
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    drop(locked);
    wait_for_lock_release(temp.path());
    let reader = Store::new(&original, scope, false, current).unwrap();
    assert_eq!(
        reader.check(operation, &validate, |_| Ok(true)).unwrap(),
        Some(payload(operation, "intent"))
    );
}

#[test]
fn borrowed_personal_decision_rechecks_physical_custody_immediately_before_publication() {
    let (temp, locked) = writing_root();
    let original = File::open(temp.path()).unwrap();
    assert_eq!(
        unsafe { libc::flock(locked.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    let scope = scope();
    let operation = Uuid::new_v4();
    let staged = Cell::new(false);
    let scanned = Cell::new(false);
    let current = || {
        if staged.get() && scanned.replace(true) {
            fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o750)).unwrap();
        }
        Ok(())
    };
    let writer = with_test_lock(&original, &locked, scope, current);
    let sync = |file: &File| {
        file.sync_all()?;
        staged.set(true);
        Ok(())
    };
    let result = writer.publish_with_sync(
        operation,
        payload(operation, "reviewed"),
        100,
        &validate,
        same,
        sync,
    );
    fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(result.unwrap_err(), Error::StoreUnavailable);
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
}

// Only the enrolled caller's tests can construct the production grant. These
// controls exercise the held file description and store engine under a real lock.
fn with_test_lock<'a, C: Fn() -> Result<()>>(
    original: &'a File,
    held: &'a File,
    scope: Scope,
    current: C,
) -> Store<'a, C> {
    let (root, identity) = clone_held_directory(original, held).unwrap();
    let store = Store {
        original,
        root,
        identity,
        scope,
        exclusive: true,
        current,
    };
    store.rejoin().unwrap();
    store
}

#[test]
fn personal_decision_receipts_stay_usable_after_a_disk_renumbering() {
    let (temp, root) = writing_root();
    let owner = scope();
    let written_numbers = root_numbers(&root.metadata().unwrap());
    let [first, second, third] = [1, 2, 3].map(Uuid::from_u128);
    let leaf = |operation| temp.path().join(leaf_name(owner, operation).unwrap());
    let writer = Store::new(&root, owner, true, current).unwrap();
    writer
        .publish(first, payload(first, "intent"), 100, &validate, same)
        .unwrap();
    // The second save stops after its name exists and before it is durable.
    let calls = Cell::new(0);
    let stop = |file: &File| {
        if calls.replace(calls.get() + 1) == 2 {
            return Err(io::Error::from_raw_os_error(libc::EIO));
        }
        file.sync_all()
    };
    assert_eq!(
        writer
            .publish_with_sync(
                second,
                payload(second, "intent"),
                100,
                &validate,
                same,
                stop
            )
            .unwrap_err(),
        Error::WriteOutcomeUnknown
    );
    drop(writer);
    wait_for_lock_release(temp.path());
    let originals = [first, second].map(|operation| fs::read(leaf(operation)).unwrap());

    let restarted = crate::recorded_object::renumbered_disk::restart();
    let today = root_numbers(&root.metadata().unwrap());
    assert_ne!(today.0, written_numbers.0);
    // Each receipt is verified with the numbers recorded in its own file.
    let recorded = |payload: &Payload, operation: Uuid, at: i64, numbers: RootNumbers| {
        let expected = if operation == third {
            today
        } else {
            written_numbers
        };
        if numbers != expected {
            return Err(Error::StoreUnavailable);
        }
        validate(payload, operation, at, numbers)
    };
    let writer = Store::new(&root, owner, true, current).unwrap();
    assert_eq!(
        writer.check(second, &recorded, |_| Ok(true)).unwrap(),
        Some(payload(second, "intent"))
    );
    assert_eq!(
        writer
            .publish(first, payload(first, "intent"), 100, &recorded, same)
            .unwrap(),
        payload(first, "intent")
    );
    assert_eq!(
        writer
            .publish(first, payload(first, "different"), 100, &recorded, same)
            .unwrap_err(),
        Error::RequestConflict
    );
    writer
        .publish(third, payload(third, "intent"), 100, &recorded, same)
        .unwrap();
    assert_eq!(
        writer.history(None, &recorded).unwrap().rows,
        [first, second, third].map(|operation| payload(operation, "intent"))
    );
    drop(writer);
    wait_for_lock_release(temp.path());
    drop(restarted);
    let reader = Store::new(&root, owner, false, current).unwrap();
    assert_eq!(reader.history(None, &validate).unwrap().rows.len(), 3);
    drop(reader);
    wait_for_lock_release(temp.path());
    assert_eq!(
        [first, second].map(|operation| fs::read(leaf(operation)).unwrap()),
        originals
    );
}

#[test]
fn personal_decision_renumbering_does_not_admit_a_copied_or_foreign_receipt() {
    let (temp, root) = writing_root();
    let owner = scope();
    let other = Scope {
        applicant: Uuid::new_v4(),
        ..owner
    };
    let operation = Uuid::from_u128(1);
    for owner in [owner, other] {
        Store::new(&root, owner, true, current)
            .unwrap()
            .publish(
                operation,
                payload(operation, "intent"),
                100,
                &validate,
                same,
            )
            .unwrap();
        wait_for_lock_release(temp.path());
    }
    let _restarted = crate::recorded_object::renumbered_disk::restart();
    let refused = |root: &File| {
        let reader = Store::new(root, owner, false, current).unwrap();
        assert_eq!(
            reader
                .check(operation, &validate, |_| Ok(true))
                .unwrap_err(),
            Error::StoreUnavailable
        );
        assert!(matches!(
            reader.history(None, &validate),
            Err(Error::StoreUnavailable)
        ));
    };
    let (copy, copied_root) = writing_root();
    for entry in fs::read_dir(temp.path()).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
    }
    refused(&copied_root);

    // The other applicant's original file, moved under this applicant's name.
    let name = |owner| temp.path().join(leaf_name(owner, operation).unwrap());
    fs::rename(name(other), name(owner)).unwrap();
    refused(&root);
}
