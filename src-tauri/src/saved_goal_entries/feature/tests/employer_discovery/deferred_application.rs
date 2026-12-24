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
        let selected = follow_opening(fixture, goal, "rail", "Synthetic 47", PAGE, BOARD);
        let other = follow_opening(
            fixture,
            goal,
            "signal",
            "Synthetic 83",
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
fn an_original_campaign_approval_cannot_resume_after_reinstatement() {
    let Some(fixture) = local_letter_test_owner::enrolled_for_employer_decisions() else {
        return;
    };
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
    println!("PROTECTED_CAMPAIGN_REVIEW_RETAINED");
}
