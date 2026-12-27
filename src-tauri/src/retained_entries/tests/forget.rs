use super::*;
use panta_source::{RetainedDispatchStatus, RetainedForgetStatus};

fn display(entries: &Entries, caller: &Caller, handle: Uuid, selection: (Uuid, Uuid)) -> Uuid {
    let computed = entries
        .compute_first_result(caller, handle, selection)
        .unwrap();
    let (_, display) = entries
        .release_displayed_first(caller, handle, selection, computed)
        .unwrap();
    display
}

#[tokio::test]
async fn forget_uses_only_the_current_display_and_reopens_a_content_free_receipt() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        let history = caller.profile.join("swiss-listing-access");
        fs::remove_dir_all(&history).unwrap();
        let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner = Arc::new(Entries::default());
        let entry = open_first_search(&f, &owner, agent);
        let start = owner
            .review_retained_first(caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        let selection = (start.collection, start.consent);
        let waiter = owner
            .confirm_retained_fixture(caller, entry, start.consent, receiver.local_addr().unwrap())
            .unwrap();
        // Keep the original in-flight debit. The detached worker has not polled yet.
        let old_shelf = owner.list(caller, entry, || ()).unwrap();
        let delayed = owner
            .compute_first_result(caller, entry, selection)
            .unwrap();
        let first = display(&owner, caller, entry, selection);
        assert!(
            owner
                .release_displayed_first(caller, entry, selection, delayed)
                .is_err()
        );
        let files = original_files(&history);
        let dismissed = owner.review_retained_forget(caller, entry, first).unwrap();
        assert_eq!(dismissed.goal_title, "Research");
        assert_eq!(dismissed.brief, start.brief);
        assert_eq!(dismissed.reference.goal, f.first);
        assert_eq!(dismissed.reference.collection, start.collection);
        assert_eq!(dismissed.reference.consent, start.consent);
        owner
            .cancel_retained_forget(caller, entry, first, dismissed.reference)
            .unwrap();
        assert!(
            owner
                .confirm_retained_forget(caller, entry, first, dismissed.reference)
                .is_err()
        );
        let replaced = owner.review_retained_forget(caller, entry, first).unwrap();
        let current = display(&owner, caller, entry, selection);
        assert_ne!(first, current);
        assert!(owner.review_retained_forget(caller, entry, first).is_err());
        let reference = owner
            .review_retained_forget(caller, entry, current)
            .unwrap()
            .reference;
        assert_ne!(reference.operation, replaced.reference.operation);
        assert!(
            owner
                .cancel_retained_forget(caller, entry, first, replaced.reference)
                .is_err()
        );
        assert!(
            owner
                .confirm_retained_forget(caller, entry, first, replaced.reference)
                .is_err()
        );
        assert!(
            owner
                .confirm_retained_forget(caller, entry, current, replaced.reference)
                .is_err()
        );
        let foreign = Caller {
            window: "other".into(),
            profile: caller.profile.clone(),
        };
        assert!(
            owner
                .confirm_retained_forget(&foreign, entry, current, reference)
                .is_err()
        );
        assert_eq!(
            owner
                .check_retained_forget(caller, entry, reference)
                .unwrap(),
            RetainedForgetStatus::Uncertain
        );
        let observer = Entries::default();
        let other_handle = open_first_search(&f, &observer, !agent);
        let parallel = display(&observer, caller, other_handle, selection);
        let other_review = observer
            .review_retained_forget(caller, other_handle, parallel)
            .unwrap();
        assert_eq!(original_files(&history), files);

        assert_eq!(
            owner
                .confirm_retained_forget(caller, entry, current, reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        assert!(
            owner
                .confirm_retained_forget(caller, entry, current, reference)
                .is_err()
        );
        assert!(
            owner
                .review_retained_forget(caller, entry, current)
                .is_err()
        );
        assert!(owner.release_list(caller, entry, old_shelf).is_err());
        // A confirmed Check also retires a matching display in another visit.
        assert_eq!(
            observer
                .check_retained_forget(caller, other_handle, reference)
                .unwrap(),
            RetainedForgetStatus::Confirmed
        );
        assert!(
            observer
                .cancel_retained_forget(caller, other_handle, parallel, other_review.reference)
                .is_err()
        );
        assert!(
            observer
                .dismiss_retained_display(caller, other_handle, parallel)
                .is_err()
        );
        assert_eq!(waiter.wait().await, RetainedDispatchStatus::Settled);

        let after = original_files(&history);
        owner.teardown("main");
        let cold = Entries::default();
        let next = open_first_search(&f, &cold, !agent);
        assert_eq!(
            cold.check_retained_forget(caller, next, reference).unwrap(),
            RetainedForgetStatus::Confirmed
        );
        assert_eq!(
            cold.check_retained_forget(caller, next, reference).unwrap(),
            RetainedForgetStatus::Confirmed
        );
        assert!(cold.compute_first_result(caller, next, selection).is_err());
        assert!(cold.list(caller, next, || ()).unwrap().rows.is_empty());
        for mutation in 0..4 {
            let mut other = reference;
            match mutation {
                0 => other.operation = Uuid::new_v4(),
                1 => other.consent = Uuid::new_v4(),
                2 => other.collection = Uuid::new_v4(),
                _ => other.goal = f.other,
            }
            assert!(!matches!(
                cold.check_retained_forget(caller, next, other),
                Ok(RetainedForgetStatus::Confirmed)
            ));
        }
        let other_entry = f.open(&cold, f.other);
        assert!(
            cold.check_retained_forget(caller, other_entry, reference)
                .is_err()
        );
        assert_eq!(original_files(&history), after);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn closing_a_retained_result_or_leaving_its_goal_retires_the_confirmation() {
    for agent in [false, true] {
        let f = Fixture::new();
        let caller = &f.caller;
        fs::remove_dir_all(caller.profile.join("swiss-listing-access")).unwrap();
        let receiver = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let owner = Arc::new(Entries::default());
        let entry = open_first_search(&f, &owner, agent);
        let start = owner
            .review_retained_first(caller, entry, first_fields("research", true))
            .unwrap()
            .unwrap();
        let selection = (start.collection, start.consent);
        let waiter = owner
            .confirm_retained_fixture(caller, entry, start.consent, receiver.local_addr().unwrap())
            .unwrap();
        let panel = display(&owner, caller, entry, selection);
        let reference = owner
            .review_retained_forget(caller, entry, panel)
            .unwrap()
            .reference;
        owner
            .dismiss_retained_display(caller, entry, panel)
            .unwrap();
        assert!(
            owner
                .confirm_retained_forget(caller, entry, panel, reference)
                .is_err()
        );
        let replacement = display(&owner, caller, entry, selection);
        let current = owner
            .review_retained_forget(caller, entry, replacement)
            .unwrap()
            .reference;
        assert!(
            owner
                .dismiss_retained_display(caller, entry, panel)
                .is_err()
        );
        owner.teardown("main");
        assert_eq!(waiter.wait().await, RetainedDispatchStatus::Settled);
        let reopened = open_first_search(&f, &owner, agent);
        assert!(
            owner
                .confirm_retained_forget(caller, reopened, replacement, current)
                .is_err()
        );
        assert_eq!(
            released_first_json(&owner, caller, reopened, selection)["result"]["status"],
            "withdrawn"
        );
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
    }
}
