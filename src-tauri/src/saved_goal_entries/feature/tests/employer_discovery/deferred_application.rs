//! Begin with an actual enrolled goal, two current official postings and
//! their separate, reviewed packets. No application enters a mail provider.
use super::*;
use crate::goal_agent::{
    AgentError, CampaignMailPacket,
    controlled_campaign::{
        self as campaign, DeliveryStatus, LocalAccount, SendInput, Session, UpdateAction,
        UpdateInput,
    },
};

struct Visit<'a> {
    fixture: &'a local_letter_test_owner::Fixture,
    caller: Caller,
    entries: Entries,
    issuer: FirstApplicantAuthority,
    current: store::Entry,
    selected: FollowReceipt,
    other: FollowReceipt,
    packets: [CampaignMailPacket; 2],
    account: LocalAccount,
}

impl<'a> Visit<'a> {
    fn open(fixture: &'a local_letter_test_owner::Fixture) -> Self {
        let caller = Caller {
            window: "main".into(),
            profile: fixture.root.clone(),
        };
        let goal = Uuid::new_v4();
        GoalStore::new(&caller.profile)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic rail applications".into(),
                aim: None,
            })
            .unwrap();
        let account = LocalAccount::prepare().unwrap();
        let issuer = FirstApplicantAuthority::new(fixture.config.clone());
        let entries = Entries::default();
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
            .unwrap();
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::VerifiedOpenings,
                false,
                &issuer,
            )
            .unwrap();
        let selected = follow_opening(fixture, goal, "rail", RAIL_REGISTER, PAGE, BOARD);
        let other = follow_opening(
            fixture,
            goal,
            "signal",
            SIGNAL_REGISTER,
            OTHER_PAGE,
            OTHER_BOARD,
        );
        assert_ne!(selected.company, other.company);
        let packets = crate::campaign::review_employer_packets(
            &fixture.root,
            goal,
            [(42, PAGE), (43, OTHER_PAGE)],
            PUBLISHER,
            TITLE,
            observed(),
        );
        let this = Self {
            fixture,
            caller,
            entries,
            issuer,
            current: store::Entry { goal, entry },
            selected,
            other,
            packets,
            account,
        };
        this.use_entry(campaign::initialize).unwrap();
        assert!(this.use_entry(campaign::initialize).is_err());
        assert!(
            crate::goal_agent::original_person_session(&fixture.root, &goal.to_string()).is_err()
        );
        this
    }

    fn use_entry<T>(
        &self,
        action: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, AgentError>,
    ) -> Result<T, AgentError> {
        self.entries
            .with_feature_purpose_for(
                &self.caller,
                self.current.entry,
                SavedGoalFeature::VerifiedOpenings,
                ApplicantPurpose::CampaignApplication,
                &self.issuer,
                |held| Ok(action(held)),
            )
            .unwrap()
    }

    fn reopen(&mut self) {
        let parent = self.entries.begin_open().unwrap();
        self.entries
            .accept_goal_with_applicant(&self.caller, parent, self.current.goal, Some(&self.issuer))
            .unwrap();
        let next = self
            .entries
            .change_feature(
                &self.caller,
                parent,
                SavedGoalFeature::VerifiedOpenings,
                false,
                &self.issuer,
            )
            .unwrap();
        assert_ne!(next, self.current.entry);
        self.current.entry = next;
    }

    fn read(&self) -> Session {
        self.use_entry(campaign::history).unwrap()
    }

    fn review(&self, which: usize, revision: u64) -> UpdateInput {
        UpdateInput {
            goal_id: self.current.goal.to_string(),
            request_id: Uuid::new_v4().to_string(),
            expected_revision: revision,
            action: UpdateAction::ReviewApplication {
                account_id: "synthetic-account".into(),
                account_generation: "original-generation".into(),
                recipient: "hiring@example.invalid".into(),
                subject: "Rail engineer application".into(),
                body: "Please find both reviewed documents.".into(),
                campaign_packet: Some(Box::new(self.packets[which].clone())),
                panta_packet: None,
            },
        }
    }

    fn approve(&self, state: &Session, which: usize) -> UpdateInput {
        let app = &state.applications[which];
        UpdateInput {
            goal_id: state.goal_id.clone(),
            request_id: Uuid::new_v4().to_string(),
            expected_revision: state.revision,
            action: UpdateAction::ApproveApplication {
                application_id: app.id.clone(),
                review_digest: app.review_digest.clone(),
            },
        }
    }

    fn apply(&self, input: &UpdateInput) -> Result<Session, AgentError> {
        self.use_entry(|held| campaign::update(held, &self.account, input))
    }

    fn submit(&self, state: &Session, which: usize) -> SendInput {
        let app = &state.applications[which];
        SendInput {
            goal_id: state.goal_id.clone(),
            request_id: Uuid::new_v4().to_string(),
            expected_revision: state.revision,
            application_id: app.id.clone(),
            mandate_id: app.mandate_id.clone().unwrap(),
        }
    }

    fn exclude(&self, scope: DecisionScopeChoice) {
        exclude_company(
            self.fixture,
            self.current,
            self.selected,
            RAIL_REGISTER,
            scope,
            observed() + 2,
        );
    }

    fn reinstate(&self) {
        let request = with_protected_writing(
            &self.fixture.config,
            &self.fixture.root,
            WritingAccess::Read,
            |owner| {
                let shelf =
                    store::read_page(owner, self.current, &|| true, store::ShelfPosition::first())?
                        .decisions
                        .ok_or(Unconfirmed)?;
                assert_eq!(shelf.rows.len(), 1);
                store::with_account(owner, self.current, &|| true, |held| {
                    prepared::freeze_reinstatement(held, &shelf.rows[0].decision)
                        .map_err(|_| Unconfirmed)
                })
            },
        )
        .unwrap();
        assert_eq!(
            submit_choice(
                self.fixture,
                self.current,
                &request,
                store::ReviewedAction::Reinstatement,
                observed() + 3
            ),
            ReceiptOutcome::Reinstated
        );
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn an_original_campaign_approval_cannot_resume_after_reinstatement() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let mut visit = Visit::open(&fixture);
    assert_eq!(visit.read().revision, 0);
    let mut wrong = visit.review(0, 0);
    if let UpdateAction::ReviewApplication { recipient, .. } = &mut wrong.action {
        *recipient = "someone-else@example.invalid".into();
    }
    assert!(visit.apply(&wrong).is_err());
    let mut mixed = visit.review(0, 0);
    if let UpdateAction::ReviewApplication {
        campaign_packet: Some(packet),
        ..
    } = &mut mixed.action
    {
        packet.assessment_id = visit.packets[1].assessment_id;
    }
    assert!(visit.apply(&mixed).is_err());
    assert_eq!(visit.read().revision, 0);
    let first = visit.apply(&visit.review(0, 0)).unwrap();
    assert_eq!(first.applications[0].status, DeliveryStatus::Review);
    let undelivered = visit.apply(&visit.review(0, first.revision)).unwrap();
    let approve = visit.approve(&undelivered, 0);
    let initial = visit.apply(&approve).unwrap();
    let approval = initial.applications[0].mandate_id.clone().unwrap();
    let digest = initial.applications[0].review_digest.clone();
    assert_eq!(initial.applications[0].status, DeliveryStatus::Approved);
    assert_eq!(initial.applications[1].status, DeliveryStatus::Review);
    assert_eq!(initial.applications[1].review_digest, digest);
    visit.reopen();
    let recovered = visit.apply(&approve).unwrap();
    assert_eq!(recovered.revision, initial.revision);
    assert_eq!(
        recovered.applications[0].mandate_id.as_ref(),
        Some(&approval)
    );
    let mut conflict = visit.approve(&recovered, 1);
    conflict.request_id = approve.request_id.clone();
    assert_eq!(visit.apply(&conflict).unwrap_err().code, "request_conflict");
    visit
        .use_entry(|held| {
            campaign::integrity::require_original_approval(held, &recovered.applications[0].id)
        })
        .unwrap();
    campaign::integrity::require_ordinary_refusal(&fixture.root, visit.submit(&recovered, 0));
    let send = visit.submit(&recovered, 0);
    visit.exclude(DecisionScopeChoice::AllGoals);
    let blocked = visit.use_entry(|held| campaign::claim(held, &visit.account, &send));
    assert!(matches!(
        blocked,
        Err(AgentError {
            code: "employer_excluded",
            ..
        })
    ));
    visit.reinstate();
    visit.reopen();
    let blocked = visit.use_entry(|held| campaign::claim(held, &visit.account, &send));
    assert!(matches!(
        blocked,
        Err(AgentError {
            code: "new_review_required",
            ..
        })
    ));
    let waiting = visit.read();
    assert_eq!(waiting.revision, recovered.revision);
    assert_eq!(waiting.applications[0].status, DeliveryStatus::Approved);
    assert_eq!(waiting.applications[0].mandate_id.as_ref(), Some(&approval));
    assert!(waiting.applications[0].receipt.is_none());
    assert_eq!(
        visit.apply(&visit.approve(&waiting, 1)).unwrap_err().code,
        "new_review_required"
    );
    let fresh = visit.apply(&visit.review(0, waiting.revision)).unwrap();
    let next = visit.apply(&visit.approve(&fresh, 2)).unwrap();
    assert_eq!(next.applications[2].review_digest, digest);
    assert_ne!(next.applications[2].mandate_id.as_ref(), Some(&approval));
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [0, 0, 0]
    );
    assert!(crate::goal_agent::original_person_session(&fixture.root, &next.goal_id).is_err());
    visit.cold_read();
    println!("PROTECTED_CAMPAIGN_REVIEW_RETAINED");
}

const COLD_ORIGINAL: &str = "COLD_CAMPAIGN_ORIGINAL_CONFIRMED";

impl Visit<'_> {
    fn approved(&self, posting: usize) -> Session {
        let state = self.read();
        let reviewed = self.apply(&self.review(posting, state.revision)).unwrap();
        self.apply(&self.approve(&reviewed, reviewed.applications.len() - 1))
            .unwrap()
    }

    fn claim(&self, request: &SendInput) -> campaign::Claim {
        self.use_entry(|held| campaign::claim(held, &self.account, request))
            .unwrap()
    }

    fn retry_refused(&self, request: &SendInput) {
        self.use_entry(|held| {
            let before = campaign::history(held)?;
            let reservations = campaign::reservation_counts(held)?;
            let index = before
                .applications
                .iter()
                .position(|app| app.id == request.application_id)
                .unwrap();
            let repeated = self.submit(&before, index);
            assert_eq!(repeated.mandate_id, request.mandate_id);
            assert_ne!(repeated.request_id, request.request_id);
            // A lost reply can lead to either the same request or a new one
            // against the latest revision. Neither can reuse this approval.
            for attempt in [request, &repeated] {
                assert!(matches!(
                    campaign::claim(held, &self.account, attempt),
                    Err(AgentError {
                        code: "mandate_unavailable",
                        ..
                    })
                ));
            }
            campaign::integrity::require_ordinary_refusal(&self.fixture.root, repeated);
            assert_eq!(campaign::history(held)?.revision, before.revision);
            assert_eq!(campaign::reservation_counts(held)?, reservations);
            Ok(())
        })
        .unwrap();
    }

    fn cold_read(&self) {
        let (_, module) = module_path!().split_once("::").unwrap();
        let selector = format!("{module}::read_the_original_review_and_its_attempt");
        let proof = self.use_entry(original_evidence).unwrap();
        let wire = serde_json::to_vec(&(self.current.goal, proof)).unwrap();
        assert!(super::cold_replay::observe_reader(
            self.fixture,
            &selector,
            COLD_ORIGINAL,
            wire
        ));
    }
}

fn original_evidence(held: &HeldSavedGoal<'_>) -> Result<[u8; 32], AgentError> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    let state = campaign::history(held)?;
    digest.update(serde_json::to_vec(&state).unwrap());
    digest.update(serde_json::to_vec(&campaign::reservation_counts(held)?).unwrap());
    for app in state.applications {
        if let Some((id, reason)) = campaign::prevention(held, &app.id)? {
            digest.update(id.as_bytes());
            digest.update(match reason {
                campaign::Prevention::Excluded => [1],
                campaign::Prevention::NewReviewRequired => [2],
            });
        } else {
            digest.update([0]);
        }
    }
    Ok(digest.finalize().into())
}

#[test]
#[ignore = "fresh-process read of the marked disposable goal from a private pipe"]
fn read_the_original_review_and_its_attempt() {
    use std::io::Read;
    let (profile, config) = local_letter_test_owner::isolated_location();
    let mut handoff = Vec::new();
    std::io::stdin()
        .lock()
        .take(513)
        .read_to_end(&mut handoff)
        .unwrap();
    assert!(handoff.len() <= 512);
    let (goal, expected): (Uuid, [u8; 32]) = serde_json::from_slice(&handoff).unwrap();
    let issuer = FirstApplicantAuthority::new(config);
    let entries = Entries::default();
    let caller = Caller {
        profile,
        window: "main".into(),
    };
    let parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
        .unwrap();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let child = entries
        .change_feature(&caller, parent, feature, false, &issuer)
        .unwrap();
    let actual = entries
        .with_feature_purpose_for(
            &caller,
            child,
            feature,
            ApplicantPurpose::CampaignApplication,
            &issuer,
            |held| Ok(original_evidence(held)),
        )
        .unwrap()
        .unwrap();
    assert!(actual == expected);
    assert!(
        crate::goal_agent::original_person_session(&caller.profile, &goal.to_string()).is_err()
    );
    println!("{COLD_ORIGINAL}");
}

#[test]
#[ignore = "needs an isolated account"]
fn an_exclusion_after_claim_keeps_both_reservations_without_contact() {
    use campaign::{Prevention, TransferOutcome};
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let mut visit = Visit::open(&fixture);
    let approved = visit.approved(0);
    let input = visit.submit(&approved, 0);
    let (ready, observer) = visit.claim(&input).prepare().unwrap();
    let counts = observer.counts();
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [1, 1, 1]
    );
    let claimed = visit.read();
    assert_eq!(claimed.applications[0].status, DeliveryStatus::Uncertain);
    assert_eq!((counts.entries(), counts.arrivals()), (0, 0));
    visit.exclude(DecisionScopeChoice::ThisGoal);
    visit.reopen();
    assert_eq!(
        visit
            .use_entry(|held| ready.enter(held, &visit.account))
            .unwrap(),
        TransferOutcome::Prevented(Prevention::Excluded)
    );
    assert!(observer.receive().unwrap().is_none());
    assert_eq!((counts.entries(), counts.arrivals()), (0, 0));
    let before = visit
        .use_entry(|held| campaign::prevention(held, &input.application_id))
        .unwrap()
        .unwrap();
    assert_eq!(before.1, Prevention::Excluded);
    campaign::integrity::require_attempt(&claimed.applications[0], Some(&before.0));
    visit.retry_refused(&input);
    // The other employer shares the same publisher, title and recipient.
    let other = visit.approved(1);
    let sibling = visit.submit(&other, 1);
    let (ready, observer) = visit.claim(&sibling).prepare().unwrap();
    let delivered = observer.counts();
    assert_eq!(
        visit
            .use_entry(|held| ready.enter(held, &visit.account))
            .unwrap(),
        TransferOutcome::Entered
    );
    let arrival = observer.receive().unwrap().unwrap();
    let final_state = visit
        .use_entry(|held| campaign::accept(held, arrival))
        .unwrap();
    assert!(final_state.applications[0].receipt.is_none());
    assert_eq!(final_state.applications[1].status, DeliveryStatus::Sent);
    assert_eq!((delivered.entries(), delivered.arrivals()), (1, 1));
    assert_eq!((counts.entries(), counts.arrivals()), (0, 0));
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [2, 2, 2]
    );
    visit.reinstate();
    visit.reopen();
    assert_eq!(
        visit
            .use_entry(|held| campaign::prevention(held, &input.application_id))
            .unwrap(),
        Some(before)
    );
    let fresh = visit.approved(0);
    let duplicate = visit.submit(&fresh, 2);
    let denied = visit.use_entry(|held| campaign::claim(held, &visit.account, &duplicate));
    assert!(matches!(
        denied,
        Err(AgentError {
            code: "duplicate_application",
            ..
        })
    ));
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [2, 2, 2]
    );
    visit.cold_read();
    println!("PROTECTED_CAMPAIGN_CONTACT_PREVENTED");
}

#[test]
#[ignore = "needs an isolated account"]
fn a_later_exclusion_preserves_the_original_application_arrival() {
    use campaign::TransferOutcome;
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
    let mut visit = Visit::open(&fixture);
    let original = visit.approved(0);
    let approved = visit.approved(0);
    assert_ne!(
        original.applications[0].mandate_id,
        approved.applications[1].mandate_id
    );
    let input = visit.submit(&approved, 0);
    let (ready, observer) = visit.claim(&input).prepare().unwrap();
    let counts = observer.counts();
    assert_eq!(
        visit
            .use_entry(|held| ready.enter(held, &visit.account))
            .unwrap(),
        TransferOutcome::Entered
    );
    assert_eq!((counts.entries(), counts.arrivals()), (1, 0));
    // The whole message has left the protected owner. The receiving end
    // remains untouched until the competing exclusion is durable.
    visit.exclude(DecisionScopeChoice::AllGoals);
    // The competing approval is still unused. The employer decision must
    // prevent that second claim even as the earlier message is in flight.
    let pending = visit.read();
    let another = visit.submit(&pending, 1);
    let refused = visit.use_entry(|held| campaign::claim(held, &visit.account, &another));
    assert!(matches!(
        refused,
        Err(AgentError {
            code: "employer_excluded",
            ..
        })
    ));
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [1, 1, 1]
    );
    assert_eq!((counts.entries(), counts.arrivals()), (1, 0));
    let actual = observer.receive().unwrap().unwrap();
    assert_eq!((counts.entries(), counts.arrivals()), (1, 1));
    visit.reopen();
    let result = visit
        .use_entry(|held| campaign::accept(held, actual))
        .unwrap();
    assert_eq!(result.applications[0].status, DeliveryStatus::Sent);
    let receipt = result.applications[0].receipt.as_ref().unwrap();
    visit
        .use_entry(|held| {
            campaign::integrity::require_original_receipt(held, &input.application_id)
        })
        .unwrap();
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [1, 1, 1]
    );
    assert!(
        visit
            .use_entry(|held| campaign::prevention(held, &input.application_id))
            .unwrap()
            .is_none()
    );
    visit.retry_refused(&input);

    let second = visit.approved(1);
    let sibling = visit.submit(&second, 2);
    let (ready, observer) = visit.claim(&sibling).prepare().unwrap();
    let lost = observer.counts();
    assert_eq!(
        visit
            .use_entry(|held| ready.enter(held, &visit.account))
            .unwrap(),
        TransferOutcome::Entered
    );
    let unacknowledged = observer.receive().unwrap().unwrap();
    assert_eq!((lost.entries(), lost.arrivals()), (1, 1));
    exclude_company(
        visit.fixture,
        visit.current,
        visit.other,
        SIGNAL_REGISTER,
        DecisionScopeChoice::ThisGoal,
        observed() + 4,
    );
    drop(unacknowledged);
    visit.reopen();
    let later = visit.read();
    assert_eq!(
        later.applications[0].receipt.as_ref().unwrap().attempt_id,
        receipt.attempt_id
    );
    assert_eq!(later.applications[1].status, DeliveryStatus::Approved);
    campaign::integrity::require_attempt(&later.applications[1], None);
    assert_eq!(later.applications[2].status, DeliveryStatus::Uncertain);
    assert!(later.applications[2].receipt.is_none());
    assert!(
        visit
            .use_entry(|held| campaign::prevention(held, &sibling.application_id))
            .unwrap()
            .is_none()
    );
    visit.retry_refused(&sibling);
    assert_eq!(
        visit.use_entry(campaign::reservation_counts).unwrap(),
        [2, 2, 2]
    );
    visit.cold_read();
    println!("PROTECTED_CAMPAIGN_CONTACT_OBSERVED");
}
