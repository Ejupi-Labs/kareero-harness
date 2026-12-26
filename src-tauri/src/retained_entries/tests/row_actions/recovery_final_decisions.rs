use super::*;

#[tokio::test]
async fn disappearing_or_rehomed_reference_cannot_authorize_either_destination() {
    for kind in [RetainedRowKind::SaveMatch, RetainedRowKind::KeepSource] {
        for rehome in [false, true] {
            let f = Fixture::new();
            let page = first_page(&f, rehome).await;
            let caller = &f.caller;
            let view = released(&page.owner, caller, page.entry, page.selection);
            let (row, leaf) = match kind {
                RetainedRowKind::SaveMatch => (&view.saved, "goal-vacancies.sqlite3"),
                RetainedRowKind::KeepSource => (&view.pending, "pending-panta-sources-v2.sqlite3"),
            };
            let directory = caller.profile.join("retained-row-recovery");
            let published = directory.join(row.operation.to_string());
            let displaced = f._temp.path().join("displaced-recovery");
            let committed = std::cell::Cell::new(false);
            let refused = page.owner.keep_retained_row_with_recovery_barriers(
                caller,
                page.entry,
                view.display,
                row,
                || {
                    assert!(published.exists());
                    if rehome {
                        fs::rename(&directory, &displaced).unwrap();
                        fs::DirBuilder::new()
                            .mode(0o700)
                            .create(&directory)
                            .unwrap();
                    } else {
                        fs::remove_file(&published).unwrap();
                    }
                },
                || committed.set(true),
            );
            assert!(refused.is_err());
            assert!(!committed.get());
            assert!(!caller.profile.join(leaf).exists());
            if rehome {
                fs::remove_dir(&directory).unwrap();
                fs::rename(&displaced, &directory).unwrap();
            }
            assert!(
                page.owner
                    .keep_retained_row(caller, page.entry, view.display, row)
                    .is_err()
            );
            assert!(!caller.profile.join(leaf).exists());
            no_more_reads(&page).await;
        }
    }
}

#[tokio::test]
async fn ordinary_source_removal_during_return_prevents_retiring_the_reference() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, agent).await;
        let view = released(&page.owner, caller, page.entry, page.selection);
        let operation = view.pending.operation;
        page.owner
            .keep_retained_row(caller, page.entry, view.display, &view.pending)
            .unwrap();
        let (consent, status) = page
            .owner
            .review_retained_recovery_ack(caller, page.entry, operation)
            .unwrap();
        assert_eq!(status, RetainedRowStatus::SourceKept);
        let goal = f.first.to_string();
        let sources = pending_source_store::list(&caller.profile, &goal).unwrap();
        let [source] = sources.as_slice() else {
            panic!("expected exactly the original source")
        };
        let ack = page.owner.ack_retained_recovery_with(
            caller,
            page.entry,
            operation,
            consent,
            || {
                assert!(pending_source_store::remove(&caller.profile, &goal, &source.id).unwrap());
                Ok(())
            },
            || (),
        );
        assert!(ack.is_err());
        assert_eq!(
            page.owner
                .check_retained_recovery(caller, page.entry, operation)
                .unwrap(),
            RetainedRowStatus::SourceRemoved
        );
        assert!(
            page.owner
                .ack_retained_recovery(caller, page.entry, operation, consent)
                .is_err()
        );
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn returning_callback_cannot_release_an_unlinked_check_or_review_reference() {
    for review in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let page = first_page(&f, review).await;
        let view = released(&page.owner, caller, page.entry, page.selection);
        let operation = view.saved.operation;
        page.owner
            .keep_retained_row(caller, page.entry, view.display, &view.saved)
            .unwrap();
        let file = caller
            .profile
            .join("retained-row-recovery")
            .join(operation.to_string());
        let remove = || {
            fs::remove_file(&file).unwrap();
            Ok(())
        };
        if review {
            assert!(
                page.owner
                    .review_retained_recovery_ack_with(caller, page.entry, operation, remove)
                    .is_err()
            );
        } else {
            assert!(
                page.owner
                    .check_retained_recovery_with(caller, page.entry, operation, remove, || ())
                    .is_err()
            );
        }
        no_more_reads(&page).await;
    }
}

#[tokio::test]
async fn destination_decision_holds_the_actual_source_snapshot_until_it_returns() {
    use crate::vacancy_store::retained_destination::RetainedProfile;
    let f = Fixture::new();
    let caller = &f.caller;
    let page = first_page(&f, false).await;
    let view = released(&page.owner, caller, page.entry, page.selection);
    page.owner
        .keep_retained_row(caller, page.entry, view.display, &view.pending)
        .unwrap();
    let goal = f.first.to_string();
    let sources = pending_source_store::list(&caller.profile, &goal).unwrap();
    let [source] = sources.as_slice() else {
        panic!("expected exactly the original source")
    };
    let operation = view.pending.operation.to_string();
    let (row, tuple) = pending_source_store::recovery_source_ids(
        &goal,
        &source.read_id,
        &source.lead.listing_id,
        &operation,
    );
    let meta = fs::symlink_metadata(&caller.profile).unwrap();
    let profile = RetainedProfile {
        root: &caller.profile,
        original: (meta.dev(), meta.ino()),
    };
    pending_source_store::with_retained_source_id(
        profile,
        pending_source_store::RecoverySource {
            goal: &goal,
            read: &source.read_id,
            operation: &operation,
            row: &row,
            tuple: &tuple,
        },
        |status| {
            assert!(matches!(status, pending_source_store::Existing::Active(_)));
            assert!(pending_source_store::remove(&caller.profile, &goal, &source.id).is_err());
            Ok(())
        },
    )
    .unwrap();
    assert!(pending_source_store::remove(&caller.profile, &goal, &source.id).unwrap());
    assert_eq!(
        page.owner
            .check_retained_recovery(caller, page.entry, view.pending.operation)
            .unwrap(),
        RetainedRowStatus::SourceRemoved
    );
    no_more_reads(&page).await;
}
