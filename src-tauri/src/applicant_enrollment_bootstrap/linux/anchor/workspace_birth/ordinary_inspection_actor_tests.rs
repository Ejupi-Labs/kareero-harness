use super::{after_confirmation, observe_recovery};
use crate::saved_cv_inspection::contract::ReservationResult;
use serde_json::json;
use std::{cell::RefCell, panic::AssertUnwindSafe};

#[cfg(target_arch = "aarch64")]
#[test]
fn the_installed_word_exercise_never_replaces_the_controlled_worker_by_default() {
    use super::recorded_worker::{Case, Profile};
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    for (selector, profile, flowing) in [
        ("short", Profile::Controlled, false),
        ("multipage", Profile::Controlled, true),
        ("installed-short", Profile::Installed, false),
        ("installed-multipage", Profile::Installed, true),
    ] {
        assert_eq!(
            Case::parse(OsStr::new(selector)),
            Some(Case { profile, flowing })
        );
    }
    for selector in [
        "",
        "installed",
        "installed-short ",
        "short,installed-short",
        "installed-Short",
        "installed/short",
        "controlled",
        "installed-multipage\n",
        "multipage:installed",
    ] {
        assert!(Case::parse(OsStr::new(selector)).is_none());
    }
    assert!(Case::parse(OsStr::from_bytes(b"installed-short\xff")).is_none());
}

#[test]
fn same_words_at_two_body_positions_can_hold_separate_confirmed_roles() {
    let repeated = json!({"style":"body","text":"Maintained systems","source":{"kind":"fact"}});
    let passages = json!([
        {"style":"title","text":"Title","source":{"kind":"fact"}},
        {"style":"body","text":"Vacancy","source":{"kind":"opportunity"}},
        repeated,
        {"style":"heading","text":"Experience","source":{"kind":"fact"}},
        {"style":"body","text":"  ","source":{"kind":"narrative"}},
        {"style":"body","text":"Profile","source":{"kind":"narrative"}},
        repeated,
    ]);
    let (first, last) = super::passage_positions(&passages);
    assert_eq!(first, json!({"name":3,"contact":[3],"essential":[3]}));
    assert_eq!(last, json!({"name":3,"contact":[7],"essential":[3,7]}));
}

#[test]
fn recovery_observes_ordinary_check_before_entering_private_diagnostics() {
    for (mode, state) in [
        ("cold", "reserved"),
        ("empty", "uninspected"),
        ("lock-without-proof", "unconfirmed"),
        ("unresolved", "unconfirmed"),
    ] {
        let sequence = RefCell::new(Vec::new());
        let (ordinary, private) = observe_recovery(
            mode,
            |expected| {
                assert_eq!(expected, state);
                sequence.borrow_mut().push("ordinary");
                if expected == "unconfirmed" {
                    json!({"state":expected,"reason":"inspection_unavailable"})
                } else {
                    json!({"state":expected,"binding":{"synthetic":true}})
                }
            },
            || {
                sequence.borrow_mut().push("private");
                true
            },
        );
        assert_eq!(ordinary["state"], state);
        assert!(private);
        assert_eq!(*sequence.borrow(), ["ordinary", "private"]);
    }
}

#[test]
fn compare_history_to_the_checked_file_not_the_editable_draft() {
    let draft = json!({"scope":{"goal":"first"}, "draftId":"editable"});
    let receipt = json!({"binding":draft,"revision":{"operation":"save"},
        "document":{"version":"original"}});
    for state in ["reserved", "uninspected"] {
        let history = json!({"state":state, "binding":{
            "opportunity":{"goalId":"first"}, "fileVersionId":"original",
            "contentDigest":"equal-bytes", "lineage":{"draft":"editable"}
        }});
        super::verify_history_receipt("first", &receipt, &history, |query| {
            assert_eq!(
                query,
                json!({"kind":"draft_receipt", "goalId":"first", "receipt":receipt})
            );
            history.clone()
        });
        let mut peer = history.clone();
        peer["binding"]["fileVersionId"] = json!("sibling");
        for wrong in [
            peer,
            json!({"state":state,"binding":draft}),
            json!({"state":"unconfirmed"}),
        ] {
            assert!(
                std::panic::catch_unwind(|| {
                    super::verify_history_receipt("first", &receipt, &history, |_| wrong);
                })
                .is_err()
            );
        }
    }
}

#[test]
fn unproved_absence_or_extra_reply_details_never_reach_private_diagnostics() {
    for (mode, invalid) in [
        (
            "lock-without-proof",
            json!({"state":"uninspected","binding":{"synthetic":true}}),
        ),
        (
            "unresolved",
            json!({"state":"unconfirmed","reason":"reference_unavailable"}),
        ),
        (
            "unresolved",
            json!({"state":"unconfirmed","reason":"inspection_unavailable","binding":{}}),
        ),
        (
            "cold",
            json!({"state":"reserved","binding":{},"operationId":"private"}),
        ),
    ] {
        let private_entered = std::cell::Cell::new(false);
        let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
            observe_recovery(mode, |_| invalid, || private_entered.set(true));
        }));
        assert!(result.is_err() && !private_entered.get());
    }
}

#[test]
fn the_withheld_reply_boundary_cannot_run_readback_or_retry() {
    let order = RefCell::new(Vec::new());
    after_confirmation(
        "reserve-withheld",
        ReservationResult::Confirmed,
        || order.borrow_mut().push("withheld"),
        || panic!("a withheld reply triggered producer readback"),
    );
    after_confirmation(
        "reserve",
        ReservationResult::Confirmed,
        || panic!("the ordinary producer changed its reply boundary"),
        || order.borrow_mut().push("ordinary"),
    );
    assert_eq!(*order.borrow(), ["withheld", "ordinary"]);

    let entered = std::cell::Cell::new(false);
    let refused = std::panic::catch_unwind(AssertUnwindSafe(|| {
        after_confirmation(
            "reserve-withheld",
            ReservationResult::Uncertain,
            || entered.set(true),
            || entered.set(true),
        );
    }));
    assert!(refused.is_err() && !entered.get());
}

#[test]
fn recorded_completion_rechecks_the_exact_durable_pair_after_reply() {
    use super::{FirstReservationCompletion, verify_reservation_completion};
    use std::{cell::Cell, fs, os::unix::fs::MetadataExt};

    let leaves = ["saved-cv-inspection.json", "saved-cv-inspection-admission"];
    for mode in ["bound-publication", "bound-cold-recorded"] {
        for change in [
            None,
            Some((0, false)),
            Some((1, false)),
            Some((0, true)),
            Some((1, true)),
        ] {
            let child = tempfile::tempdir().unwrap();
            let paths = leaves.map(|leaf| child.path().join(leaf));
            for (index, path) in paths.iter().enumerate() {
                fs::write(path, [index as u8]).unwrap();
            }
            let originals = paths.each_ref().map(|path| fs::File::open(path).unwrap());
            if let Some((index, replace)) = change {
                fs::remove_file(&paths[index]).unwrap();
                if replace {
                    // Same bytes under the same name must not transfer the original proof.
                    fs::write(&paths[index], [index as u8]).unwrap();
                }
            }

            let reads = Cell::new(0);
            let accepted = verify_reservation_completion(
                child.path(),
                FirstReservationCompletion::for_mode(mode),
                || {
                    reads.set(reads.get() + 1);
                    paths.iter().zip(&originals).all(|(path, original)| {
                        let Ok(current) = fs::symlink_metadata(path) else {
                            return false;
                        };
                        let original = original.metadata().unwrap();
                        current.is_file()
                            && (current.dev(), current.ino()) == (original.dev(), original.ino())
                    })
                },
            );
            assert_eq!(accepted, change.is_none(), "mode={mode} change={change:?}");
            assert_eq!(reads.get(), 1, "mode={mode} change={change:?}");
        }
    }
}

#[test]
fn unpublished_completion_refuses_unexpected_durable_members_and_dangling_links() {
    use super::{FirstReservationCompletion, verify_reservation_completion};
    use std::{fs, os::unix::fs::symlink};

    let leaves = ["saved-cv-inspection.json", "saved-cv-inspection-admission"];
    for mode in [
        "bound-publication-contender",
        "bound-inspection-first",
        "bound-cold-reserved",
    ] {
        let child = tempfile::tempdir().unwrap();
        let verify = || {
            verify_reservation_completion(
                child.path(),
                FirstReservationCompletion::for_mode(mode),
                || panic!("an unpublished mode has no recorded proof to adopt"),
            )
        };
        assert!(verify());
        for leaf in leaves {
            let path = child.path().join(leaf);
            fs::write(&path, b"unexpected").unwrap();
            assert!(!verify(), "mode={mode} leaf={leaf}");
            fs::remove_file(&path).unwrap();
            symlink("missing-original", &path).unwrap();
            assert!(!verify(), "mode={mode} leaf={leaf} dangling link");
            fs::remove_file(path).unwrap();
        }
    }
}
