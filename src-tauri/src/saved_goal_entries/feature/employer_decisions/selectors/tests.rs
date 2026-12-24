use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::OriginalSummary;
use crate::employer_exclusion::native_decisions::{
    Intent, StoreAvailability, VerifiedEmployerEvidence, prepared::HeldAccount,
};
use serde_json::json;
use time::OffsetDateTime;

struct Held(Account);

impl HeldAccount for Held {
    fn current(&self) -> Option<Account> {
        Some(self.0)
    }

    fn holds_intent(&self, _: Intent, _: &[u8]) -> bool {
        false
    }
}

fn account() -> Account {
    Account {
        applicant: Uuid::new_v4(),
        workspace: Uuid::new_v4(),
        lineage: Uuid::new_v4(),
        enrollment: Uuid::new_v4(),
        selection: Uuid::new_v4(),
        entry: Uuid::new_v4(),
        goal: Uuid::new_v4(),
        availability: StoreAvailability::Fresh,
    }
}

fn owner() -> OwnerLabel {
    OwnerLabel {
        account: "Local account".into(),
        applicant: "Test applicant".into(),
        goal: "Test goal".into(),
    }
}

fn label() -> EmployerLabel {
    EmployerLabel {
        company_name: "Test employer".into(),
        domain: "example.org".into(),
    }
}

fn request(account: Account, scope: DecisionScopeChoice) -> FrozenRequest {
    prepared::freeze_exclusion(
        &Held(account),
        |account| {
            Some(VerifiedEmployerEvidence {
                account: *account,
                company: Uuid::new_v4(),
                association: Uuid::new_v4(),
                observation: Uuid::new_v4(),
                observed_at: OffsetDateTime::from_unix_timestamp(1_750_000_000).unwrap(),
                cue: "example.org · Test Register".into(),
            })
        },
        scope,
    )
    .unwrap()
}

fn empty_decisions() -> DecisionShelf {
    DecisionShelf {
        rows: Vec::new(),
        next: None,
    }
}

#[test]
fn original_check_retains_only_the_one_claimed_request_for_the_live_owner() {
    let account = account();
    let other = Account {
        selection: Uuid::new_v4(),
        ..account
    };
    let now = Instant::now();
    let first = request(account, DecisionScopeChoice::ThisGoal);
    let second = request(account, DecisionScopeChoice::AllGoals);
    let mut views = Views::default();
    let key = views.reserve_original(account, now).unwrap();
    assert!(views.original(account, key, now).is_err());
    assert!(
        views
            .claim_confirmation(other, key, label(), first.as_bytes(), now, None)
            .is_err()
    );
    let claim = views
        .claim_confirmation(account, key, label(), first.as_bytes(), now, None)
        .unwrap();
    assert!(
        views
            .claim_confirmation(account, key, label(), second.as_bytes(), now, None)
            .is_err()
    );
    assert!(views.original(account, key, now).is_err());
    assert!(claim.current(first.as_bytes(), now));
    assert!(!claim.current(second.as_bytes(), now));
    assert!(!views.retain_original(account, &claim, second.as_bytes(), now));
    assert!(!views.retain_original(other, &claim, first.as_bytes(), now));
    assert!(views.retain_original(account, &claim, first.as_bytes(), now));
    let established = Account {
        availability: StoreAvailability::Established,
        ..account
    };
    assert_eq!(
        views.original(established, key, now).unwrap(),
        first.as_bytes()
    );
    assert!(views.original(other, key, now).is_err());
    assert!(Views::default().original(account, key, now).is_err());
    assert!(!claim.current(first.as_bytes(), now + LIFETIME));
    assert!(views.original(account, key, now + LIFETIME).is_err());
}

#[test]
fn retirement_discards_only_its_original_and_never_resurrects_a_confirmation() {
    let account = account();
    let now = Instant::now();
    let frozen = request(account, DecisionScopeChoice::ThisGoal);
    let mut views = Views::default();
    let retired = views.reserve_original(account, now).unwrap();
    let keep = views.reserve_original(account, now).unwrap();
    let claim = views
        .claim_confirmation(account, retired, label(), frozen.as_bytes(), now, None)
        .unwrap();
    assert!(views.retire_original(account, retired, now).is_ok());
    assert!(!views.retain_original(account, &claim, frozen.as_bytes(), now));
    assert!(
        views
            .claim_confirmation(account, retired, label(), frozen.as_bytes(), now, None)
            .is_err()
    );
    assert!(
        views
            .claim_confirmation(account, keep, label(), frozen.as_bytes(), now, None)
            .is_ok()
    );
    assert!(
        views
            .shelf_position(account, Some(ShelfPageKey(retired.0)), now)
            .is_err()
    );
}

#[test]
fn owner_matching_refuses_every_changed_authority_generation_and_store_regression() {
    let now = Instant::now();
    let held = Account {
        availability: StoreAvailability::Established,
        ..account()
    };
    let mut views = Views::default();
    let key = views.reserve_original(held, now).unwrap();
    let frozen = request(held, DecisionScopeChoice::ThisGoal);
    for changed in [
        Account {
            applicant: Uuid::new_v4(),
            ..held
        },
        Account {
            workspace: Uuid::new_v4(),
            ..held
        },
        Account {
            lineage: Uuid::new_v4(),
            ..held
        },
        Account {
            enrollment: Uuid::new_v4(),
            ..held
        },
        Account {
            selection: Uuid::new_v4(),
            ..held
        },
        Account {
            entry: Uuid::new_v4(),
            ..held
        },
        Account {
            goal: Uuid::new_v4(),
            ..held
        },
        Account {
            availability: StoreAvailability::Fresh,
            ..held
        },
    ] {
        assert!(
            views
                .claim_confirmation(changed, key, label(), frozen.as_bytes(), now, None)
                .is_err()
        );
        assert!(views.reserve_original(changed, now).is_err());
    }
    assert!(
        views
            .claim_confirmation(held, key, label(), frozen.as_bytes(), now, None)
            .is_ok()
    );
}

#[test]
fn review_requires_its_exact_key_and_unexpired_slot() {
    let now = Instant::now();
    let key = ExclusionReviewKey(Uuid::new_v4());
    let another = ExclusionReviewKey(Uuid::new_v4());
    let original = OriginalKey(Uuid::new_v4());
    let mut review = Some(Review {
        lease: Lease {
            key,
            expires: now + LIFETIME,
            value: "Exact reviewed evidence",
        },
        original,
        employer: label(),
    });
    assert!(current_review(&review, ExclusionReviewKey(original.0), now).is_err());
    assert!(current_review(&review, another, now).is_err());
    assert!(current_review(&review, key, now + LIFETIME).is_err());
    assert_eq!(
        current_review(&review, key, now).unwrap().lease.value,
        "Exact reviewed evidence"
    );
    review.take();
    assert!(current_review(&review, key, now).is_err());
}

#[test]
fn original_shelf_cursor_is_independent_and_projects_no_native_request_data() {
    let account = account();
    let now = Instant::now();
    let frozen = request(account, DecisionScopeChoice::AllGoals);
    let mut views = Views::default();
    let first = views.shelf_position(account, None, now).unwrap();
    assert!(matches!(first.decisions, PagePart::Start));
    assert!(matches!(first.originals, PagePart::Start));
    let page = views
        .publish_shelf(
            account,
            owner(),
            HistoryPage::fixture(
                Some(empty_decisions()),
                OriginalPage {
                    originals: vec![OriginalSummary {
                        request: frozen.as_bytes().to_vec(),
                        employer: label(),
                        facts: prepared::inspect_original(frozen.as_bytes(), account).unwrap(),
                        pending: false,
                        rolled_back: false,
                    }],
                    next: Some(12),
                },
            ),
            now,
        )
        .unwrap();
    let selector = page.originals[0].selector;
    let next = page.next.unwrap();
    let position = views.shelf_position(account, Some(next), now).unwrap();
    assert!(matches!(position.decisions, PagePart::End));
    assert!(matches!(position.originals, PagePart::Continue(12)));
    assert_eq!(
        views.original(account, selector, now).unwrap(),
        frozen.as_bytes()
    );
    let changed = Account {
        goal: Uuid::new_v4(),
        ..account
    };
    assert!(views.shelf_position(changed, Some(next), now).is_err());
    assert!(views.original(changed, selector, now).is_err());
    assert!(
        views
            .shelf_position(account, Some(next), now + LIFETIME)
            .is_err()
    );
    assert_eq!(
        serde_json::to_value(page).unwrap(),
        json!({
            "status": "available",
            "owner": {"account":"Local account", "applicant":"Test applicant", "goal":"Test goal"},
            "decisions": [],
            "originals": [{
                "kind": "exclusion", "scope": "all-goals",
                "employer": {"name":"Test employer","officialDomain":"example.org","officialCue":"example.org · Test Register"},
                "selector": selector,
            }],
            "next": next,
        })
    );
}

#[test]
fn shelf_originals_expire_and_evict_independently_of_the_confirmation_check() {
    let account = account();
    let now = Instant::now();
    let frozen = request(account, DecisionScopeChoice::ThisGoal);
    let mut views = Views::default();
    let key = views.reserve_original(account, now).unwrap();
    let claim = views
        .claim_confirmation(account, key, label(), frozen.as_bytes(), now, None)
        .unwrap();
    assert!(views.retain_original(account, &claim, frozen.as_bytes(), now));
    let mut first = None;
    for _ in 0..=MAX_SHELF_ORIGINALS {
        let historical = request(account, DecisionScopeChoice::ThisGoal);
        let page = views
            .publish_shelf(
                account,
                owner(),
                HistoryPage::fixture(
                    Some(empty_decisions()),
                    OriginalPage {
                        originals: vec![OriginalSummary {
                            request: historical.as_bytes().to_vec(),
                            employer: label(),
                            facts: prepared::inspect_original(historical.as_bytes(), account)
                                .unwrap(),
                            pending: false,
                            rolled_back: false,
                        }],
                        next: None,
                    },
                ),
                now,
            )
            .unwrap();
        first.get_or_insert(page.originals[0].selector);
    }
    assert!(views.original(account, first.unwrap(), now).is_err());
    assert_eq!(
        views.original(account, key, now).unwrap(),
        frozen.as_bytes()
    );
    assert!(views.original(account, key, now + LIFETIME).is_err());
}

#[test]
fn pending_originals_allow_exact_checks_without_an_empty_decision_list() {
    let account = account();
    let now = Instant::now();
    let original = request(account, DecisionScopeChoice::ThisGoal);
    let mut views = Views::default();
    let originals = OriginalPage {
        originals: vec![OriginalSummary {
            request: original.as_bytes().to_vec(),
            employer: label(),
            facts: prepared::inspect_original(original.as_bytes(), account).unwrap(),
            pending: true,
            rolled_back: false,
        }],
        next: Some(2),
    };
    let page = views
        .publish_shelf(account, owner(), HistoryPage::fixture(None, originals), now)
        .unwrap();
    let position = views.shelf_position(account, page.next, now).unwrap();
    assert!(matches!(position.originals, PagePart::Continue(2)));
    let key = page.originals[0].selector;
    let value = serde_json::to_value(page).unwrap();
    assert_eq!(value["status"], "unresolved");
    assert_eq!(value.as_object().unwrap().len(), 4);
    assert!(value.get("decisions").is_none());
    assert_eq!(
        views.original(account, key, now).unwrap(),
        original.as_bytes()
    );
}

#[test]
fn refusal_consumes_only_the_exact_unretained_exclusion_claim() {
    let account = account();
    let now = Instant::now();
    let review = ExclusionReviewKey(Uuid::new_v4());
    let other_review = ExclusionReviewKey(Uuid::new_v4());
    let frozen = request(account, DecisionScopeChoice::ThisGoal);
    let unrelated = request(account, DecisionScopeChoice::AllGoals);
    let mut views = Views::default();
    let original = views.reserve_original(account, now).unwrap();
    let other = views.reserve_original(account, now).unwrap();
    let confirmation = views
        .claim_confirmation(
            account,
            original,
            label(),
            frozen.as_bytes(),
            now,
            Some(review),
        )
        .unwrap();
    let other_confirmation = views
        .claim_confirmation(
            account,
            other,
            label(),
            unrelated.as_bytes(),
            now,
            Some(other_review),
        )
        .unwrap();

    assert!(!views.refuse_unretained_exclusion(
        account,
        other_review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &other_confirmation,
        unrelated.as_bytes(),
        now
    ));
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        unrelated.as_bytes(),
        now
    ));
    let stale = Account {
        selection: Uuid::new_v4(),
        ..account
    };
    assert!(!views.refuse_unretained_exclusion(
        stale,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now + LIFETIME
    ));

    assert!(views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    assert!(!views.retain_original(account, &confirmation, frozen.as_bytes(), now));
    assert!(views.original(account, original, now).is_err());
    assert!(views.retain_original(account, &other_confirmation, unrelated.as_bytes(), now));
    assert_eq!(
        views.original(account, other, now).unwrap(),
        unrelated.as_bytes()
    );
}

#[test]
fn retained_or_unproved_claims_cannot_release_an_exclusion_refusal() {
    let account = account();
    let now = Instant::now();
    let review = ExclusionReviewKey(Uuid::new_v4());
    let frozen = request(account, DecisionScopeChoice::ThisGoal);
    let mut views = Views::default();
    let original = views.reserve_original(account, now).unwrap();
    let mut confirmation = views
        .claim_confirmation(
            account,
            original,
            label(),
            frozen.as_bytes(),
            now,
            Some(review),
        )
        .unwrap();

    let expiry = confirmation.expires;
    confirmation.expires += Duration::from_secs(1);
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    confirmation.expires = expiry;
    let claimed = Arc::clone(&confirmation.bytes);
    confirmation.bytes = Arc::from(frozen.as_bytes());
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    confirmation.bytes = claimed;

    assert!(views.retain_original(account, &confirmation, frozen.as_bytes(), now));
    assert!(!views.refuse_unretained_exclusion(
        account,
        review,
        &confirmation,
        frozen.as_bytes(),
        now
    ));
    assert_eq!(
        views.original(account, original, now).unwrap(),
        frozen.as_bytes()
    );
}
