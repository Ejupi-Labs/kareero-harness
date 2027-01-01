//! Cold discovery, original-pair rollback and independently durable writing effects.
use super::*;
use std::io::Write;

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Reopened {
    current: Option<Revision>,
    previous: Vec<Revision>,
    pending: Option<Intent>,
    recent_change: Option<Intent>,
}

// The native release supplies the single verified snapshot. The fixture
// translates its private types without reading storage or guessing history.
fn reopen(candidate: &DirectionCandidate<'_>) -> (bool, Option<Reopened>) {
    let (entered, observed) = candidate.release_observation(candidate.compute(
        WritingAccess::Read,
        DirectionRequest::Open,
        |_| Ok(()),
    ));
    (
        entered,
        observed.map(|observation| {
            assert_eq!(observation.outcome, WritingStoreState::Open);
            assert_eq!(observation.applicant_label, "Synthetic applicant");
            let snapshot = observation.snapshot;
            Reopened {
                current: snapshot.current.map(observed_revision),
                previous: snapshot
                    .previous
                    .into_iter()
                    .map(observed_revision)
                    .collect(),
                pending: snapshot.pending.map(observed_intent),
                recent_change: snapshot.recent_change.map(observed_intent),
            }
        }),
    )
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Discovery {
    snapshot: Option<Reopened>,
    checked: Option<DirectionOutcome>,
    sources: Vec<DirectionOutcome>,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Refusal {
    opened: Option<Reopened>,
    checked: Vec<DirectionOutcome>,
}

fn fixture() -> DirectionFixture {
    let fixture = DirectionFixture::new();
    eprintln!("WRITING_REOPEN_FIXTURE_ENTERED");
    fixture
}

fn child_command(name: &str) -> (String, Command) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::{name}");
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            selector.as_str(),
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env_remove("KAREERO_DIRECTION_HISTORY_EXPECTED")
        .env_remove("KAREERO_DIRECTION_HISTORY_CUT")
        .env_remove("KAREERO_WRITING_REOPEN_KNOWN_OPERATIONS")
        .env_remove("KAREERO_WRITING_REOPEN_CUT");
    (selector, child)
}

fn cold_report<T: serde::de::DeserializeOwned>(
    fixture: &DirectionFixture,
    name: &str,
    marker: &str,
    operations: Option<&[Uuid]>,
) -> T {
    let before = fixture.snapshot();
    let (selector, mut child) = child_command(name);
    if let Some(operations) = operations {
        child.env(
            "KAREERO_WRITING_REOPEN_KNOWN_OPERATIONS",
            serde_json::to_string(operations).unwrap(),
        );
    }
    let output = child.output().unwrap();
    let trace = String::from_utf8_lossy(&output.stderr);
    eprintln!("WRITING_REOPEN_COLD_CHILD {name} trace={trace}");
    assert!(output.status.success(), "cold child failed: {trace}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(selector.as_str()) && stdout.contains("1 passed"));
    let records = trace
        .lines()
        .filter_map(|line| line.strip_prefix(marker))
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 1, "one actual fresh-child report required");
    assert_eq!(fixture.snapshot(), before);
    serde_json::from_str(records[0]).unwrap()
}

fn discover(fixture: &DirectionFixture) -> Discovery {
    cold_report(
        fixture,
        "discover_direction_in_child",
        "WRITING_REOPEN_DISCOVERY ",
        None,
    )
}

fn assert_cold_refusal(fixture: &DirectionFixture, operations: &[Uuid]) {
    let observed: Refusal = cold_report(
        fixture,
        "read_disputed_direction_in_child",
        "WRITING_REOPEN_REFUSAL ",
        Some(operations),
    );
    assert_eq!(
        observed,
        Refusal {
            opened: None,
            checked: vec![DirectionOutcome::Unavailable; operations.len()],
        }
    );
}

#[test]
#[ignore = "started by the cold autonomous discovery cases"]
fn discover_direction_in_child() {
    for key in [
        "KAREERO_DIRECTION_HISTORY_EXPECTED",
        "KAREERO_DIRECTION_HISTORY_CUT",
        "KAREERO_WRITING_REOPEN_KNOWN_OPERATIONS",
        "KAREERO_WRITING_REOPEN_CUT",
    ] {
        assert!(std::env::var_os(key).is_none());
    }
    let (location, config) = isolated_application_paths();
    let before = snapshot(&config, &location);
    let candidate = DirectionCandidate::new(&config, &location);
    let (entered, opened) = reopen(&candidate);
    assert!(entered);
    // The operation and source IDs come exclusively from the native reply;
    // this process does not inspect the database or receive expected IDs.
    let mut checked = None;
    let mut sources = Vec::new();
    if let Some(recovered) = &opened {
        if let Some(change) = recovered
            .pending
            .as_ref()
            .or(recovered.recent_change.as_ref())
        {
            let (entered, first) = candidate.check(change.operation);
            assert!(entered);
            assert_eq!(candidate.check(change.operation), (true, first.clone()));
            assert_eq!(
                candidate.run(DirectionRequest::CheckIntent(change.clone())),
                (true, first.clone())
            );
            let mut changed = change.clone();
            changed.expected_base = changed.expected_base.checked_add(1).unwrap();
            assert_eq!(
                candidate.run(DirectionRequest::CheckIntent(changed)),
                (true, DirectionOutcome::Unavailable)
            );
            if recovered.pending.is_some() {
                assert_eq!(candidate.commit(change), (true, first.clone()));
            }
            checked = Some(first);
        }
        for revision in recovered.current.iter().chain(&recovered.previous) {
            let (entered, source) = candidate.source(revision);
            assert!(entered);
            sources.push(source);
        }
    }
    assert_eq!(snapshot(&config, &location), before);
    let discovery = Discovery {
        snapshot: opened,
        checked,
        sources,
    };
    eprintln!(
        "WRITING_REOPEN_DISCOVERY {}",
        serde_json::to_string(&discovery).unwrap()
    );
}

#[test]
#[ignore = "started after independent rollback or interruption"]
fn read_disputed_direction_in_child() {
    let operations: Vec<Uuid> =
        serde_json::from_str(&std::env::var("KAREERO_WRITING_REOPEN_KNOWN_OPERATIONS").unwrap())
            .unwrap();
    let (location, config) = isolated_application_paths();
    let before = snapshot(&config, &location);
    let candidate = DirectionCandidate::new(&config, &location);
    let (entered, opened) = reopen(&candidate);
    assert!(entered);
    let checked = operations
        .into_iter()
        .map(|operation| {
            let (entered, outcome) = candidate.check(operation);
            assert!(entered);
            outcome
        })
        .collect();
    assert_eq!(snapshot(&config, &location), before);
    eprintln!(
        "WRITING_REOPEN_REFUSAL {}",
        serde_json::to_string(&Refusal { opened, checked }).unwrap()
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn first_pending_is_discovered_without_an_operation_identifier() {
    let fixture = fixture();
    assert_eq!(
        discover(&fixture),
        Discovery {
            snapshot: Some(Reopened {
                current: None,
                previous: Vec::new(),
                pending: None,
                recent_change: None,
            }),
            checked: None,
            sources: Vec::new(),
        }
    );
    interrupt_writer(&fixture, DirectionPoint::IntentDurable);
    let intent = initial_intent(INTERRUPTED_OPERATION);
    exact_ledger(&fixture.paths, 0, &[], &[intent.operation]);
    assert_eq!(
        discover(&fixture),
        Discovery {
            snapshot: Some(Reopened {
                current: None,
                previous: Vec::new(),
                pending: Some(intent.clone()),
                recent_change: None,
            }),
            checked: Some(DirectionOutcome::Pending {
                intent,
                current: None,
            }),
            sources: Vec::new(),
        }
    );
    exact_ledger(&fixture.paths, 0, &[], &[INTERRUPTED_OPERATION]);
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn settled_lost_reply_is_discovered_and_checked_without_an_operation_identifier() {
    let fixture = fixture();
    interrupt_writer(&fixture, DirectionPoint::SuccessorClosed);
    let intent = initial_intent(CLOSED_OPERATION);
    exact_ledger(&fixture.paths, 1, &[1], &[intent.operation]);
    let observed = discover(&fixture);
    let Some(DirectionOutcome::Settled { receipt, current }) = observed.checked.as_ref() else {
        panic!("missing original receipt for the discovered closed change: {observed:?}");
    };
    assert_eq!(receipt.intent, intent);
    assert_eq!(&receipt.revision, current);
    assert_confirmed_revision(
        current,
        &intent,
        &Content::new(FIRST_WORDING, &["it", "fr-CH"]),
    );
    assert_eq!(
        observed.snapshot,
        Some(Reopened {
            current: Some(current.clone()),
            previous: Vec::new(),
            pending: None,
            recent_change: Some(intent),
        })
    );
    assert_eq!(
        observed.sources,
        vec![DirectionOutcome::Source(current.clone())]
    );
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn a_witnessed_pending_intent_blocks_a_second_mutation() {
    let fixture = fixture();
    interrupt_writer(&fixture, DirectionPoint::IntentDurable);
    let pending = initial_intent(INTERRUPTED_OPERATION);
    let other = Intent::save(Uuid::new_v4(), 0, Content::new(REVISED_WORDING, &["it"]));
    let candidate = fixture.candidate();
    let expected = DirectionOutcome::Pending {
        intent: pending.clone(),
        current: None,
    };
    fixture.no_change(|| candidate.check(pending.operation), expected.clone());
    fixture.no_change(|| candidate.commit(&pending), expected.clone());
    fixture.no_change(|| candidate.commit(&other), DirectionOutcome::Unavailable);
    fixture.no_change(|| candidate.check(pending.operation), expected);
    exact_ledger(&fixture.paths, 0, &[], &[pending.operation]);
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawn_source_and_add_keep_distinct_history_on_cold_discovery() {
    let fixture = fixture();
    let candidate = fixture.candidate();
    // Operation order deliberately differs from UUID sort order.
    let first = committed(&candidate, &initial_intent(Uuid::from_u128(0xff00)));
    let withdrawn = committed(
        &candidate,
        &Intent::withdraw(Uuid::from_u128(0xaa00), &first.revision),
    );
    let after_withdraw = discover(&fixture);
    let add = committed(
        &candidate,
        &Intent::save(
            Uuid::from_u128(0x1100),
            withdrawn.revision.revision,
            Content::new(REVISED_WORDING, &["fr-CH"]),
        ),
    );
    assert_ne!(add.revision.direction, first.revision.direction);
    assert_eq!((add.revision.revision, add.revision.predecessor), (3, 2));
    let after_add = discover(&fixture);
    let current_conflict = initial_intent(Uuid::from_u128(0x0100));
    assert_eq!(
        candidate.commit(&current_conflict),
        (
            true,
            DirectionOutcome::Conflict {
                intent: current_conflict.clone(),
                current: Some(add.revision.clone()),
            },
        )
    );
    let after_conflict = discover(&fixture);
    fixture.no_change(
        || candidate.check(first.intent.operation),
        settled(&first, &add.revision),
    );
    fixture.no_change(
        || candidate.source(&first.revision),
        DirectionOutcome::Source(first.revision.clone()),
    );
    assert_eq!(
        after_withdraw,
        Discovery {
            snapshot: Some(Reopened {
                current: Some(withdrawn.revision.clone()),
                previous: vec![first.revision.clone()],
                pending: None,
                recent_change: Some(withdrawn.intent.clone()),
            }),
            checked: Some(settled(&withdrawn, &withdrawn.revision)),
            sources: vec![
                DirectionOutcome::Source(withdrawn.revision.clone()),
                DirectionOutcome::Source(first.revision.clone()),
            ],
        }
    );
    assert_eq!(
        after_add,
        Discovery {
            snapshot: Some(Reopened {
                current: Some(add.revision.clone()),
                previous: vec![withdrawn.revision.clone(), first.revision.clone()],
                pending: None,
                recent_change: Some(add.intent.clone()),
            }),
            checked: Some(settled(&add, &add.revision)),
            sources: vec![
                DirectionOutcome::Source(add.revision.clone()),
                DirectionOutcome::Source(withdrawn.revision.clone()),
                DirectionOutcome::Source(first.revision.clone()),
            ],
        }
    );
    assert_eq!(
        after_conflict,
        Discovery {
            snapshot: Some(Reopened {
                current: Some(add.revision.clone()),
                previous: vec![withdrawn.revision.clone(), first.revision.clone()],
                pending: None,
                recent_change: Some(current_conflict.clone()),
            }),
            checked: Some(DirectionOutcome::Conflict {
                intent: current_conflict,
                current: Some(add.revision.clone()),
            }),
            sources: vec![
                DirectionOutcome::Source(add.revision),
                DirectionOutcome::Source(withdrawn.revision),
                DirectionOutcome::Source(first.revision),
            ],
        }
    );
    fixture.preserved();
}

fn closed_pair(paths: &StorePaths) -> [(ObjectWitness, Vec<u8>); 2] {
    [&paths.main, &paths.journal].map(|path| (witness(path, false), fs::read(path).unwrap()))
}

fn overwrite_original(path: &Path, contents: &[u8]) {
    let original = witness(path, false);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .unwrap();
    file.write_all(contents).unwrap();
    file.sync_all().unwrap();
    drop(file);
    assert_eq!(witness(path, false), original);
}

fn restore_pair(paths: &StorePaths, earlier: &[(ObjectWitness, Vec<u8>); 2]) {
    let writer = independent_lock(&paths.root, libc::LOCK_EX).unwrap();
    for (path, (identity, contents)) in [&paths.main, &paths.journal].into_iter().zip(earlier) {
        assert_eq!(&witness(path, false), identity);
        overwrite_original(path, contents);
    }
    File::open(&paths.namespace).unwrap().sync_all().unwrap();
    drop(writer);
    assert_eq!(&closed_pair(paths), earlier);
}

fn history_image(paths: &StorePaths) -> Option<(ObjectWitness, Vec<u8>)> {
    let path = paths.history();
    path.exists()
        .then(|| (witness(&path, false), fs::read(&path).unwrap()))
}

#[test]
#[ignore = "needs an isolated account"]
fn same_original_pair_rollback_cannot_restore_an_earlier_active_direction() {
    let fixture = fixture();
    let candidate = fixture.candidate();
    let first = committed(&candidate, &initial_intent(Uuid::new_v4()));
    let earlier = closed_pair(&fixture.paths);
    let withdrawn = committed(
        &candidate,
        &Intent::withdraw(Uuid::new_v4(), &first.revision),
    );
    let observed = discover(&fixture);
    assert_eq!(
        observed.snapshot.unwrap().current,
        Some(withdrawn.revision.clone()),
        "cold read must positively establish the withdrawn head before rollback"
    );
    exact_ledger(
        &fixture.paths,
        2,
        &[1, 2],
        &[first.intent.operation, withdrawn.intent.operation],
    );
    let history = history_image(&fixture.paths);
    assert_ne!(closed_pair(&fixture.paths), earlier);
    restore_pair(&fixture.paths, &earlier);
    exact_ledger(&fixture.paths, 1, &[1], &[first.intent.operation]);
    assert_cold_refusal(
        &fixture,
        &[first.intent.operation, withdrawn.intent.operation],
    );
    assert_eq!(history_image(&fixture.paths), history);
    assert!(
        history.is_some(),
        "latest effect requires a separate durable witness"
    );
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn original_pair_rollback_cannot_erase_pending_intent_with_unchanged_head() {
    let fixture = fixture();
    let genesis = closed_pair(&fixture.paths);
    interrupt_writer(&fixture, DirectionPoint::IntentDurable);
    let candidate = fixture.candidate();
    let intent = initial_intent(INTERRUPTED_OPERATION);
    fixture.no_change(
        || candidate.check(intent.operation),
        DirectionOutcome::Pending {
            intent: intent.clone(),
            current: None,
        },
    );
    let history = history_image(&fixture.paths);
    assert_ne!(closed_pair(&fixture.paths), genesis);
    restore_pair(&fixture.paths, &genesis);
    // The pair is an authentic earlier genesis on the same objects. Its head
    // is still zero, so a witness of the head alone cannot catch this loss.
    exact_ledger(&fixture.paths, 0, &[], &[]);
    assert_cold_refusal(&fixture, &[intent.operation]);
    assert_eq!(history_image(&fixture.paths), history);
    assert!(
        history.is_some(),
        "pending intent requires a separate durable witness"
    );
    fixture.preserved();
}

#[test]
#[ignore = "needs an isolated account"]
fn missing_corrupt_or_displaced_history_witness_never_confers_authority() {
    let fixture = fixture();
    let candidate = fixture.candidate();
    let first = committed(&candidate, &initial_intent(Uuid::new_v4()));
    let current = DirectionOutcome::Current(first.revision.clone());
    fixture.no_change(|| candidate.open(), current.clone());
    let history = fixture.paths.history();
    // The original implementation has no fixed witness. Still exercise a
    // protected Open in that state so the missing-authority case is behavioral.
    let Some((identity, contents)) = history_image(&fixture.paths) else {
        fixture.no_change(|| candidate.open(), DirectionOutcome::Unavailable);
        panic!("a positive initialization must bind the original history witness");
    };
    assert!(!contents.is_empty());
    assert_eq!(
        fixture.paths.owner_state()["history"],
        to_value(&identity).unwrap()
    );
    let displaced = history.with_extension("synthetic-displaced-history");
    fs::rename(&history, &displaced).unwrap();
    assert_cold_refusal(&fixture, &[first.intent.operation]);
    fs::copy(&displaced, &history).unwrap();
    assert_ne!(witness(&history, false), identity);
    assert_cold_refusal(&fixture, &[first.intent.operation]);
    fs::remove_file(&history).unwrap();
    fs::rename(&displaced, &history).unwrap();
    fixture.no_change(|| candidate.open(), current.clone());

    overwrite_original(&history, b"synthetic incomplete witness\n");
    assert_cold_refusal(&fixture, &[first.intent.operation]);
    overwrite_original(&history, &contents);
    fixture.no_change(|| candidate.open(), current.clone());

    let move_and_restore = || {
        fs::rename(&history, &displaced).unwrap();
        fs::rename(&displaced, &history).unwrap();
    };
    let before = fixture.snapshot();
    let mut reached = false;
    let during_read = candidate.run_with(DirectionRequest::Open, |point| {
        if point == DirectionPoint::ReadClosed {
            assert!(!reached);
            reached = true;
            move_and_restore();
        }
        Ok(())
    });
    assert_eq!(
        (reached, during_read),
        (true, (true, DirectionOutcome::Unavailable))
    );
    fixture.no_change(|| candidate.open(), current.clone());
    let pending = candidate.compute(WritingAccess::Read, DirectionRequest::Open, |_| Ok(()));
    assert!(pending.entered);
    move_and_restore();
    assert_eq!(
        candidate.release(pending),
        (true, DirectionOutcome::Unavailable)
    );
    assert_eq!(fixture.snapshot(), before);
    fixture.no_change(|| candidate.open(), current);
    assert_eq!(history_image(&fixture.paths), Some((identity, contents)));
}

fn cut(label: &str) -> (DirectionPoint, i32, u64, bool) {
    match label {
        "intent-started" => (DirectionPoint::IntentStarted, 111, 0, false),
        "intent-pair-closed" => (DirectionPoint::IntentPairClosed, 112, 0, true),
        "successor-started" => (DirectionPoint::SuccessorStarted, 113, 0, true),
        "successor-pair-closed" => (DirectionPoint::SuccessorPairClosed, 114, 1, true),
        _ => panic!("unknown synthetic effect cut"),
    }
}

fn assert_cut_ledger(paths: &StorePaths, head: u64, reserved: bool, operation: Uuid) {
    let revisions = if head == 0 { &[][..] } else { &[1][..] };
    let operation = [operation];
    let operations = if reserved { &operation[..] } else { &[][..] };
    exact_ledger(paths, head, revisions, operations);
}

fn ambiguous_interruption(label: &str) {
    let fixture = fixture();
    let (point, exit_code, head, reserved) = cut(label);
    let operation = Uuid::new_v4();
    let (_, mut child) = child_command("interrupt_unwitnessed_effect_in_child");
    child.env(
        "KAREERO_WRITING_REOPEN_CUT",
        serde_json::to_string(&(label, operation)).unwrap(),
    );
    let output = child.output().unwrap();
    let trace = String::from_utf8_lossy(&output.stderr);
    eprintln!(
        "WRITING_REOPEN_INTERRUPT point={point:?} child={:?} trace={trace}",
        output.status.code()
    );
    assert_eq!(
        output.status.code(),
        Some(exit_code),
        "must enter the real independent effect boundary before interruption"
    );
    assert!(trace.contains("WRITING_REOPEN_UNWITNESSED_CUT"));
    assert_cut_ledger(&fixture.paths, head, reserved, operation);
    assert_cold_refusal(&fixture, &[operation]);
    fixture.preserved();
}

#[test]
#[ignore = "started by the separate native effect interruption cases"]
fn interrupt_unwitnessed_effect_in_child() {
    let (label, operation): (String, Uuid) =
        serde_json::from_str(&std::env::var("KAREERO_WRITING_REOPEN_CUT").unwrap()).unwrap();
    let (point, exit_code, head, reserved) = cut(&label);
    let (location, config) = isolated_application_paths();
    let paths = StorePaths::original(&config, &location);
    paths.assert_pair();
    let candidate = DirectionCandidate::new(&config, &location);
    let (entered, outcome) =
        candidate.run_with(DirectionRequest::Commit(initial_intent(operation)), |at| {
            if at == point {
                assert!(independent_lock(&paths.root, libc::LOCK_SH).is_none());
                assert!(independent_lock(&paths.root, libc::LOCK_EX).is_none());
                assert_cut_ledger(&paths, head, reserved, operation);
                eprintln!("WRITING_REOPEN_UNWITNESSED_CUT point={point:?}");
                std::process::exit(exit_code);
            }
            Ok(())
        });
    eprintln!(
        "WRITING_REOPEN_INTERRUPT_CHILD entered={entered} status={}",
        outcome.status()
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_before_intent_pair_commit_is_unavailable_without_repair() {
    ambiguous_interruption("intent-started");
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_after_intent_pair_commit_is_unavailable_without_repair() {
    ambiguous_interruption("intent-pair-closed");
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_before_successor_pair_commit_is_unavailable_without_repair() {
    ambiguous_interruption("successor-started");
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_after_successor_pair_commit_is_unavailable_without_repair() {
    ambiguous_interruption("successor-pair-closed");
}
