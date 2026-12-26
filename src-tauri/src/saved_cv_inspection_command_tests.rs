use super::consent::{LIFETIME, Permission};
use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput};
use serde_json::json;
use std::time::Instant;

#[test]
fn an_interrupted_inspection_reply_contains_only_its_original_binding() {
    let binding = crate::fault_controls::binding();
    let reply = Reply::Reserved {
        binding: Box::new(binding.clone()),
    };
    let value = serde_json::to_value(reply).unwrap();
    assert_eq!(value, json!({"state": "reserved", "binding": binding}));
}

#[test]
fn a_recorded_first_request_returns_the_original_binding_without_private_attempts() {
    let binding = crate::fault_controls::binding();
    let reply = Reply::Recorded {
        binding: Box::new(binding.clone()),
    };
    let value = serde_json::to_value(reply).unwrap();
    assert_eq!(value, json!({"state": "recorded", "binding": binding}));
}

#[test]
fn setup_only_accepts_a_closed_action_and_the_original_tagged_file() {
    let token = Uuid::new_v4();
    let reference = json!({"kind":"history"});
    let prepare = json!({"action":"prepare","reference":reference});
    let confirm = json!({"action":"confirm","reference":reference,"confirmationId":token});
    let cancel = json!({"action":"cancel","reference":reference,"confirmationId":token});
    assert_eq!(parse_action(&prepare), Some((Action::Prepare, &reference)));
    assert_eq!(
        parse_action(&confirm),
        Some((Action::Confirm(token), &reference))
    );
    assert_eq!(
        parse_action(&cancel),
        Some((Action::Cancel(token), &reference))
    );
    let mut extra = confirm.clone();
    extra["directory"] = json!("elsewhere");
    for invalid in [
        extra,
        json!({"action":"prepare","reference":reference,"confirmationId":token}),
        json!({"action":"prepare","reference":reference,"applicant":"alternate"}),
        json!({"action":"confirm","reference":reference}),
        json!({"action":"confirm","reference":reference,"confirmationId":token.simple().to_string()}),
        json!({"action":"confirm","reference":reference,"confirmationId":Uuid::nil()}),
        json!({"action":"cancel","reference":reference,"confirmationId":null}),
        json!({"action":"confirm","confirmationId":token}),
        json!({"action":"start","reference":reference}),
        json!({"action":"check","reference":reference}),
        json!(null),
    ] {
        assert!(parse_action(&invalid).is_none());
    }
}

#[test]
fn workspace_identity_is_only_shown_if_the_complete_native_location_can_be_read() {
    assert_eq!(
        workspace_name(Path::new("/home/test/.local/share/a role")),
        Some("/home/test/.local/share/a role")
    );
    for held in [
        "relative",
        "/unsafe\nname",
        "/unsafe\u{202e}name",
        "/unsafe\u{2067}name",
    ] {
        assert!(workspace_name(Path::new(held)).is_none());
    }
}

pub(super) fn goal_profile() -> (tempfile::TempDir, Caller, Entries, Uuid) {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("workspace");
    let id = Uuid::new_v4();
    GoalStore::new(&profile)
        .create_goal(CreateGoalInput {
            id: id.to_string(),
            title: "Synthetic warehouse role".to_owned(),
            aim: None,
        })
        .unwrap();
    let caller = Caller {
        window: "main".to_owned(),
        profile,
    };
    let entries = Entries::default();
    let handle = entries.begin_open().unwrap();
    entries.accept_goal(&caller, handle, id).unwrap();
    (directory, caller, entries, id)
}

#[test]
fn a_new_goal_or_document_cannot_revive_a_previous_offer_even_at_the_same_path() {
    let (_directory, caller, entries, goal) = goal_profile();
    let opening = entries.inspection_owner(&caller, goal).unwrap();
    assert!(opening.current(&entries));
    assert!(opening.verified(&entries));
    assert!(entries.inspection_owner(&caller, Uuid::new_v4()).is_none());
    let other = Caller {
        window: "other".into(),
        profile: caller.profile.clone(),
    };
    assert!(entries.inspection_owner(&other, goal).is_none());
    let handle = entries.begin_open().unwrap();
    assert!(!opening.current(&entries));
    entries.accept_goal(&caller, handle, goal).unwrap();
    let next = entries.inspection_owner(&caller, goal).unwrap();
    assert!(!opening.verified(&entries));
    entries.teardown("other");
    assert!(next.verified(&entries));
    entries.teardown("main");
    assert!(!next.current(&entries));
}

#[test]
fn only_the_latest_exact_file_can_consume_or_withdraw_its_request() {
    let (_directory, caller, entries, goal) = goal_profile();
    let owner = entries.inspection_owner(&caller, goal).unwrap();
    let offers = Offers::default();
    let earlier = offers.start(owner.clone(), "original".into()).unwrap();
    let later = offers.start(owner.clone(), "later".into()).unwrap();
    assert!(!earlier.permission.current());
    assert!(offers.matching(&owner, "original", earlier.id).is_none());
    assert!(offers.matching(&owner, "original", later.id).is_none());
    assert!(offers.matching(&owner, "later", earlier.id).is_none());
    assert!(offers.matching(&owner, "later", later.id).is_some());
    offers.retire();
    assert!(!later.permission.current());
    assert!(offers.matching(&owner, "later", later.id).is_none());
}

#[test]
fn withdrawal_before_reservation_and_monotonic_expiry_leave_no_effect() {
    let expired = Permission::new(Instant::now().checked_sub(LIFETIME).unwrap());
    assert!(!expired.claim());
    assert!(!expired.current());
    let pending = Permission::new(Instant::now());
    assert!(pending.claim());
    assert!(!pending.claim());
    assert!(pending.cancel());
    assert!(!pending.current());
    assert!(
        pending
            .reserve(|| true, &mut || panic!("withdrawn reservation"))
            .is_err()
    );
    let replaced = Permission::new(Instant::now());
    assert!(replaced.claim());
    assert!(
        replaced
            .reserve(|| false, &mut || panic!("different goal"))
            .is_err()
    );
}

#[test]
fn only_one_reservation_can_start_and_a_lost_reply_is_never_cancellation() {
    for succeeds in [true, false] {
        let permit = Permission::new(Instant::now());
        assert!(permit.claim());
        let mut writes = 0;
        let result = permit.reserve(|| true, &mut || {
            assert!(permit.current());
            writes += 1;
            if succeeds { Ok(()) } else { Err(Unconfirmed) }
        });
        assert_eq!(result.is_ok(), succeeds);
        assert!(
            permit
                .reserve(|| true, &mut || panic!("duplicate reservation"))
                .is_err()
        );
        assert!(!permit.cancel());
        assert!(!permit.claim());
        assert_eq!(writes, 1);
    }
}

#[test]
fn another_request_cannot_claim_the_same_confirmation_while_the_winner_is_active() {
    let permission = Permission::new(Instant::now());
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            barrier.wait();
            permission.claim()
        });
        let second = scope.spawn(|| {
            barrier.wait();
            permission.claim()
        });
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
}
