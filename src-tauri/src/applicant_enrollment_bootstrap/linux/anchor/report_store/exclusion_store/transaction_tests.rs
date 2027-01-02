use super::{transaction::*, *};
use crate::applicant_enrollment_bootstrap::linux::anchor::route_checks::{self, Between};
use crate::{
    applicant_enrollment_review::local_letter_test_owner,
    employer_exclusion::native_decisions::{
        DecisionScopeChoice, FrozenRequest, ReceiptOutcome, VerifiedEmployerEvidence, prepared,
    },
};
use std::{
    cell::{Cell, RefCell},
    io::Write,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::Path,
    rc::Rc,
};
use time::OffsetDateTime;

fn entry(goal: Uuid) -> Entry {
    Entry {
        goal,
        entry: Uuid::new_v4(),
    }
}

fn employer() -> EmployerLabel {
    EmployerLabel {
        company_name: "Synthetic Rail Cooperative".into(),
        domain: "rail.example".into(),
    }
}

fn time() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(2_000).unwrap()
}

fn original_files(pair: &Pair<'_>) -> Result<[(u64, u64, u64); 2], Unconfirmed> {
    let main = pair.0.main.metadata()?;
    let journal = pair.0.journal.metadata()?;
    Ok([
        (main.dev(), main.ino(), main.len()),
        (journal.dev(), journal.ino(), journal.len()),
    ])
}

/// Freeze a reviewed exclusion of the synthetic employer, without saving it.
fn frozen_exclusion(
    (config, root): (&Path, &Path),
    selected: Entry,
    (company, association): (Uuid, Uuid),
    observed_at: OffsetDateTime,
    cue: &str,
) -> (FrozenRequest, prepared::ReviewCoverage) {
    let observation = Uuid::new_v4();
    with_protected_writing(config, root, WritingAccess::Read, |owner| {
        assert!(
            read_page(owner, selected, &|| true, ShelfPosition::first())?
                .decisions
                .ok_or(Unconfirmed)?
                .rows
                .is_empty()
        );
        let evidence = |account: &crate::employer_exclusion::native_decisions::Account| {
            Some(VerifiedEmployerEvidence {
                account: *account,
                company,
                association,
                observation,
                observed_at,
                cue: cue.into(),
            })
        };
        let policy = opening_coverage(owner, selected, &|| true, evidence)?;
        assert!(policy.allows(DecisionScopeChoice::ThisGoal));
        assert!(policy.allows(DecisionScopeChoice::AllGoals));
        let frozen = with_account(owner, selected, &|| true, |authority| {
            prepared::freeze_exclusion(authority, evidence, DecisionScopeChoice::ThisGoal)
                .map_err(|_| Unconfirmed)
        })?;
        Ok((frozen, policy))
    })
    .unwrap()
}

#[test]
#[ignore = "needs an isolated account"]
fn deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let goal = Uuid::new_v4();
    let first = entry(goal);
    let company = Uuid::new_v4();
    let association = Uuid::new_v4();
    let prepare = |selected: Entry, observed_at: OffsetDateTime, cue: &str| {
        frozen_exclusion(
            (&fixture.config, &fixture.root),
            selected,
            (company, association),
            observed_at,
            cue,
        )
    };
    let requests = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.requests");
    let (rejected, rejected_policy) = prepare(
        first,
        OffsetDateTime::UNIX_EPOCH,
        "Synthetic Rail Cooperative, Utrecht",
    );
    let (_, other_policy) = prepare(
        entry(goal),
        OffsetDateTime::UNIX_EPOCH,
        "Synthetic Rail Cooperative, Utrecht",
    );
    let rejected_review = |bytes: &[u8]| bytes == rejected.as_bytes();
    let retain_rejected = |_: &[u8]| true;
    let rejected_decision = |policy| DeliberateDecision {
        request: &rejected,
        policy: ReviewedAction::Exclusion(policy),
        employer: employer(),
        review: &rejected_review,
        retain: &retain_rejected,
    };
    assert!(!requests.exists());
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            assert!(
                submit(
                    owner,
                    first,
                    &|| true,
                    DeliberateDecision {
                        review: &|_| false,
                        ..rejected_decision(&rejected_policy)
                    },
                    || panic!("a withdrawn review entered the writer"),
                )
                .is_err()
            );
            assert!(!requests.exists());
            Ok(())
        },
    )
    .unwrap();
    // Exercise the real exclusive writer's final coverage comparison after
    // staging. A comparison from another entry fails before any page changes.
    let originals_after_rollback = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            prepare_first_then(owner, &|| true, |pair, custody| {
                let before = original_files(&pair)?;
                assert!(before.iter().all(|(_, _, size)| *size == 0));
                assert!(matches!(
                    exercise_first_writer_with_rejected_review(
                        owner,
                        first,
                        &pair,
                        custody,
                        &rejected_decision(&other_policy),
                    )?,
                    CheckOutcome::NoEffect
                ));
                assert_eq!(original_files(&pair)?, before);
                Ok(before)
            })
        },
    )
    .unwrap();
    let after_rollback = std::fs::read(&requests).unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let returned = entry(goal);
            let page = read_page(owner, returned, &|| true, ShelfPosition::first())?;
            assert!(page.decisions.ok_or(Unconfirmed)?.rows.is_empty());
            assert_eq!(page.originals.originals.len(), 1);
            let original = &page.originals.originals[0];
            assert_eq!(original.request, rejected.as_bytes());
            assert!(!original.pending);
            assert!(original.rolled_back);
            assert!(matches!(
                check(owner, returned, &|| true, rejected.as_bytes())?,
                CheckOutcome::NoEffect
            ));
            assert!(check(owner, entry(Uuid::new_v4()), &|| true, rejected.as_bytes()).is_err());
            with_existing(owner, &|| true, |pair, _| {
                assert_eq!(
                    original_files(&pair.ok_or(Unconfirmed)?)?,
                    originals_after_rollback
                );
                Ok(())
            })
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), after_rollback);
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            assert!(
                submit(
                    owner,
                    first,
                    &|| true,
                    rejected_decision(&rejected_policy),
                    || panic!("the disposed original entered the writer"),
                )
                .is_err()
            );
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), after_rollback);

    // Three new reviews observe the proved first rollback. The second meets
    // the first winner, and the third encounters the winner and its closure.
    let (opening, first_policy) = prepare(
        first,
        OffsetDateTime::UNIX_EPOCH,
        "Synthetic Rail Cooperative, Utrecht",
    );
    let later_entry = entry(goal);
    let (later, later_policy) = prepare(later_entry, time(), "Synthetic Rail Network, Utrecht");
    let stale_entry = entry(goal);
    let (stale, stale_policy) = prepare(stale_entry, time(), "Synthetic Rail Cooperative, Utrecht");
    assert_eq!(std::fs::read(&requests).unwrap(), after_rollback);
    let retained = RefCell::new(Vec::new());
    let original = opening.as_bytes();
    let review = |bytes: &[u8]| bytes == original;
    let retain = |bytes: &[u8]| {
        *retained.borrow_mut() = bytes.to_vec();
        true
    };
    let deliberate = || DeliberateDecision {
        request: &opening,
        policy: ReviewedAction::Exclusion(&first_policy),
        employer: employer(),
        review: &review,
        retain: &retain,
    };
    let result = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            let outcome = route_checks::few_in_each_answer(|| {
                submit(owner, first, &|| true, deliberate(), time)
            })?;
            with_existing(owner, &|| true, |pair, _| {
                let committed = original_files(&pair.ok_or(Unconfirmed)?)?;
                for ((device, inode, size), (original_device, original_inode, _)) in
                    committed.into_iter().zip(originals_after_rollback)
                {
                    assert_eq!((device, inode), (original_device, original_inode));
                    assert!(size > 0);
                }
                Ok(())
            })?;
            Ok(outcome)
        },
    )
    .unwrap();
    let CheckOutcome::Recorded {
        receipt,
        employer: recorded,
        ..
    } = result
    else {
        panic!("the deliberate original must be returned after passive recovery");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
    assert_eq!(recorded, employer());
    assert_eq!(retained.borrow().as_slice(), original);

    let renamed = EmployerLabel {
        company_name: "Synthetic Rail Network".into(),
        ..employer()
    };
    let overlapping = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            submit(
                owner,
                later_entry,
                &|| true,
                DeliberateDecision {
                    request: &later,
                    policy: ReviewedAction::Exclusion(&later_policy),
                    employer: renamed.clone(),
                    review: &|bytes| bytes == later.as_bytes(),
                    retain: &|_| true,
                },
                || OffsetDateTime::from_unix_timestamp(2_001).unwrap(),
            )
        },
    )
    .unwrap();
    let CheckOutcome::Recorded {
        receipt,
        employer: winner,
        request_employer,
    } = overlapping
    else {
        panic!("the overlapping review must recover its own committed outcome");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::AlreadyExcluded);
    assert_eq!(receipt.decision.original_request(), original);
    assert_eq!(receipt.decision.cue, "Synthetic Rail Cooperative, Utrecht");
    assert_eq!(winner, employer());
    assert_eq!(request_employer, renamed);

    let returned = entry(goal);
    let after_commit = std::fs::read(&requests).unwrap();
    let closure = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let other_goal = entry(Uuid::new_v4());
            let other = read_page(owner, other_goal, &|| true, ShelfPosition::first())?;
            assert!(other.decisions.ok_or(Unconfirmed)?.rows.is_empty());
            assert!(other.originals.originals.is_empty());
            assert!(matches!(
                check(owner, other_goal, &|| true, original),
                Ok(CheckOutcome::Unconfirmed)
            ));
            let history = read_page(owner, returned, &|| true, ShelfPosition::first())?;
            let page = history.originals;
            assert_eq!(page.originals.len(), 2);
            assert_eq!(page.originals[0].request, later.as_bytes());
            assert_eq!(page.originals[0].employer, renamed);
            assert_eq!(page.originals[1].request, original);
            let shelf = history.decisions.ok_or(Unconfirmed)?;
            assert_eq!(shelf.rows.len(), 1);
            assert_eq!(shelf.rows[0].employer, employer());
            with_account(owner, returned, &|| true, |authority| {
                prepared::freeze_reinstatement(authority, &shelf.rows[0].decision)
                    .map_err(|_| Unconfirmed)
            })
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), after_commit);

    let close = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            submit(
                owner,
                returned,
                &|| true,
                DeliberateDecision {
                    request: &closure,
                    policy: ReviewedAction::Reinstatement,
                    employer: employer(),
                    review: &|bytes| bytes == closure.as_bytes(),
                    retain: &|_| true,
                },
                || OffsetDateTime::from_unix_timestamp(2_002).unwrap(),
            )
        },
    )
    .unwrap();
    let CheckOutcome::Recorded { receipt, .. } = close else {
        panic!("the exact reinstatement must be returned after passive recovery");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::Reinstated);

    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let latest = entry(goal);
            let CheckOutcome::Recorded { receipt, .. } = check(owner, latest, &|| true, original)?
            else {
                panic!("cold Check did not recover the original");
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
            assert!(!receipt.decision.active);
            assert_eq!(receipt.decision.closure_request(), Some(closure.as_bytes()));
            let CheckOutcome::Recorded {
                receipt,
                employer: winner,
                request_employer,
            } = check(owner, latest, &|| true, later.as_bytes())?
            else {
                panic!("cold Check did not recover the overlapping review");
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::AlreadyExcluded);
            assert!(!receipt.decision.active);
            assert_eq!(winner, employer());
            assert_eq!(request_employer, renamed);
            assert_eq!(
                read_page(owner, latest, &|| true, ShelfPosition::first())?
                    .originals
                    .originals
                    .len(),
                3
            );
            Ok(())
        },
    )
    .unwrap();
    // The same scope looks clear again. It was not continuously clear.
    let after_reinstatement = std::fs::read(&requests).unwrap();
    let result = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            submit(
                owner,
                stale_entry,
                &|| true,
                DeliberateDecision {
                    request: &stale,
                    policy: ReviewedAction::Exclusion(&stale_policy),
                    employer: employer(),
                    review: &|bytes| bytes == stale.as_bytes(),
                    retain: &|_| panic!("stale confirmation attempted to retain another request"),
                },
                || panic!("stale confirmation reached the decision writer"),
            )
        },
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&requests).unwrap(), after_reinstatement);

    // Simulate exit after retaining a later request, before changing the
    // established pair. Only a passive check of the prior results is safe.
    let interrupted = entry(goal);
    let staged = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            let frozen = with_account(owner, interrupted, &|| true, |authority| {
                prepared::freeze_exclusion(
                    authority,
                    |account| {
                        Some(VerifiedEmployerEvidence {
                            account: *account,
                            company,
                            association,
                            observation: Uuid::new_v4(),
                            observed_at: OffsetDateTime::UNIX_EPOCH,
                            cue: "Synthetic Rail Cooperative, Utrecht".into(),
                        })
                    },
                    DecisionScopeChoice::ThisGoal,
                )
                .map_err(|_| Unconfirmed)
            })?;
            let account = selected_account(owner, interrupted, &|| true)?;
            with_existing(owner, &|| true, |_, custody| {
                let mut retained = custody.open_requests()?;
                retained.stage(
                    account,
                    &frozen,
                    "Synthetic Rail Cooperative",
                    "rail.example",
                )?;
                Ok(frozen.as_bytes().to_vec())
            })
        },
    )
    .unwrap();
    let before_check = std::fs::read(&requests).unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let latest = entry(goal);
            let page = read_page(owner, latest, &|| true, ShelfPosition::first())?;
            assert!(page.decisions.is_none());
            assert_eq!(page.originals.originals.len(), 4);
            let most_recent = &page.originals.originals[0];
            assert!(most_recent.pending);
            assert_eq!(most_recent.request, staged);
            assert!(page.originals.originals[1..].iter().all(|row| !row.pending));
            assert!(matches!(
                check(owner, latest, &|| true, &staged)?,
                CheckOutcome::Unconfirmed
            ));
            let CheckOutcome::Recorded { receipt, .. } = check(owner, latest, &|| true, original)?
            else {
                panic!("the pending request displaced a confirmed original")
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
            assert_eq!(receipt.decision.closure_request(), Some(closure.as_bytes()));
            assert!(with_account(owner, latest, &|| true, |_| Ok(())).is_err());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), before_check);

    println!(
        "KAREERO_EMPLOYER_STORE_CHECK deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision"
    );
}

/// The store already holds one decision. Its first write would not do: there
/// the visit itself contains the review, which hides a missing fact.
#[test]
#[ignore = "needs an isolated account"]
fn each_fact_of_a_decision_write_refuses_in_its_own_answer() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let goal = Uuid::new_v4();
    let first = entry(goal);
    let account = (fixture.config.as_path(), fixture.root.as_path());
    let publisher = (Uuid::new_v4(), Uuid::new_v4());
    let cue = "Synthetic Rail Cooperative, Utrecht";
    let (retained, policy) = frozen_exclusion(account, first, publisher, time(), cue);
    let (never_staged, _) = frozen_exclusion(account, entry(goal), publisher, time(), cue);
    let recorded = with_protected_writing(account.0, account.1, WritingAccess::Write, |owner| {
        submit(
            owner,
            first,
            &|| true,
            DeliberateDecision {
                request: &retained,
                policy: ReviewedAction::Exclusion(&policy),
                employer: employer(),
                review: &|bytes| bytes == retained.as_bytes(),
                retain: &|_| true,
            },
            time,
        )
    })
    .unwrap();
    assert!(matches!(recorded, CheckOutcome::Recorded { .. }));
    let requests = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.requests");
    let original = std::fs::read(&requests).unwrap();

    // Ask one guard about `bytes`. The visit which holds it can fail to close
    // after a change, so only what the guard answered counts.
    type Ask<'a> = &'a dyn Fn(&dyn Fn() -> bool);
    let ask = |bytes: &[u8], reviewed: &Cell<bool>, other_selection: bool, run: Ask<'_>| {
        let ran = Cell::new(false);
        let _ = with_protected_writing(account.0, account.1, WritingAccess::Write, |owner| {
            with_writer_guard(
                owner,
                entry(goal),
                bytes,
                &|_| reviewed.get(),
                |mut held| {
                    if other_selection {
                        held.selection = Uuid::new_v4();
                    }
                    held
                },
                |guard| {
                    run(guard);
                    ran.set(true);
                },
            )
        });
        assert!(ran.get(), "the guard was never asked");
    };
    for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
        // One more byte in the undisputed request file.
        ask(retained.as_bytes(), &Cell::new(true), false, &|guard| {
            assert!(guard());
            let changed = requests.clone();
            let change = move || {
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(changed)
                    .unwrap()
                    .write_all(b" ")
                    .unwrap();
            };
            assert!(
                route_checks::refuses_a_change(between, change, guard),
                "a changed request file was accepted {between:?}"
            );
        });
        std::fs::write(&requests, &original).unwrap();
        // The Review ends.
        let reviewed = Rc::new(Cell::new(true));
        ask(retained.as_bytes(), &reviewed, false, &|guard| {
            assert!(guard());
            let ends = Rc::clone(&reviewed);
            assert!(
                route_checks::refuses_a_change(between, move || ends.set(false), guard),
                "an ended Review was accepted {between:?}"
            );
        });
    }
    let live = Cell::new(true);
    ask(never_staged.as_bytes(), &live, false, &|guard| {
        assert!(!guard(), "a request which was never retained was accepted");
    });
    ask(retained.as_bytes(), &live, true, &|guard| {
        assert!(!guard(), "another selection of the applicant was accepted");
    });
    ask(retained.as_bytes(), &live, false, &|guard| {
        assert!(guard());
    });
    assert_eq!(std::fs::read(&requests).unwrap(), original);
    println!(
        "\nKAREERO_EMPLOYER_STORE_CHECK each_fact_of_a_decision_write_refuses_in_its_own_answer"
    );
}

const STOPPED_LEAF: &str = "KAREERO_STOPPED_DECISION_DATABASE";
const STOPPED_CUT: &str = "KAREERO_STOPPED_DECISION_CUT";
const STOPPED_SIGNAL: &str = "KAREERO_STOPPED_DECISION_SIGNAL";

/// In the second process: begin a save which would drop every decision and wait
/// at the asked cut to be killed.
fn stop_a_decision_save_when_asked() {
    let Some(database) = std::env::var_os(STOPPED_LEAF) else {
        return;
    };
    let database = Path::new(&database);
    let cut = std::env::var(STOPPED_CUT).unwrap();
    let cut = ordinary_store::pause::Cut::BOTH
        .into_iter()
        .find(|found| found.name() == cut)
        .unwrap();
    ordinary_store::pause::arm(
        database.file_name().unwrap().to_str().unwrap(),
        cut,
        Path::new(&std::env::var_os(STOPPED_SIGNAL).unwrap()),
    );
    let connection = rusqlite::Connection::open(database).unwrap();
    connection
        .execute_batch(
            "PRAGMA journal_mode=PERSIST; PRAGMA foreign_keys=OFF; BEGIN;
             DROP TABLE employer_exclusion_events; COMMIT",
        )
        .unwrap();
    panic!("the decision save was not held");
}

fn journal_is_active(database: &Path) -> bool {
    let mut journal = database.as_os_str().to_owned();
    journal.push("-journal");
    let bytes = std::fs::read(journal).unwrap();
    bytes.iter().take(28).any(|byte| *byte != 0)
}

#[test]
#[ignore = "needs an isolated account"]
fn a_stopped_later_decision_save_gives_back_the_earlier_decisions_at_the_next_start() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::restore_stopped_saves;
    stop_a_decision_save_when_asked();
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let test = "a_stopped_later_decision_save_gives_back_the_earlier_decisions_at_the_next_start";
    let goal = Uuid::new_v4();
    let first = entry(goal);
    let account = (fixture.config.as_path(), fixture.root.as_path());
    let (retained, policy) = frozen_exclusion(
        account,
        first,
        (Uuid::new_v4(), Uuid::new_v4()),
        time(),
        "Synthetic Rail Cooperative, Utrecht",
    );
    with_protected_writing(account.0, account.1, WritingAccess::Write, |owner| {
        submit(
            owner,
            first,
            &|| true,
            DeliberateDecision {
                request: &retained,
                policy: ReviewedAction::Exclusion(&policy),
                employer: employer(),
                review: &|bytes| bytes == retained.as_bytes(),
                retain: &|_| true,
            },
            time,
        )
    })
    .unwrap();
    let decisions = || {
        with_protected_writing(account.0, account.1, WritingAccess::Read, |owner| {
            let page = read_page(owner, entry(goal), &|| true, ShelfPosition::first())?;
            let rows = page.decisions.ok_or(Unconfirmed)?.rows;
            Ok(rows
                .into_iter()
                .map(|row| {
                    (
                        row.employer,
                        row.decision.scope == DecisionScopeChoice::ThisGoal,
                        row.decision.active,
                        row.decision.cue,
                        row.decision.excluded_at,
                    )
                })
                .collect::<Vec<_>>())
        })
        .unwrap()
    };
    let earlier = decisions();
    assert_eq!(earlier.len(), 1);
    let database = with_protected_writing(account.0, account.1, WritingAccess::Read, |owner| {
        with_existing(owner, &|| true, |pair, _| {
            let pair = pair.ok_or(Unconfirmed)?;
            let held = format!("/proc/self/fd/{}", pair.0.main.as_raw_fd());
            Ok(std::fs::read_link(held)?)
        })
    })
    .unwrap();
    let saved = std::fs::read(&database).unwrap();

    let selector = module_path!().split_once("::").unwrap().1;
    for cut in ordinary_store::pause::Cut::BOTH {
        let signal = std::env::temp_dir().join(format!("decision-save-{}", Uuid::new_v4()));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                &format!("{selector}::{test}"),
                "--exact",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(STOPPED_LEAF, &database)
            .env(STOPPED_CUT, cut.name())
            .env(STOPPED_SIGNAL, &signal)
            // The hosted check reads one test's report; the child's must not join it.
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let held = (0..3000).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            signal.exists() || child.try_wait().unwrap().is_some()
        }) && signal.exists();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(held, "the decision save was not held");
        assert!(journal_is_active(&database));

        let recovery = restore_stopped_saves(account.0, account.1);
        assert!(recovery.exclusions.is_ok());
        assert!(!journal_is_active(&database));
        assert!(
            std::fs::read(&database).unwrap() == saved,
            "the decisions changed"
        );
        assert!(decisions() == earlier, "the decisions read differently");
    }
    println!(
        "\nKAREERO_EMPLOYER_STORE_CHECK a_stopped_later_decision_save_gives_back_the_earlier_decisions_at_the_next_start"
    );
}
