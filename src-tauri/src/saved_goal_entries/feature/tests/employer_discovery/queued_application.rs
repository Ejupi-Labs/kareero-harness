//! Exercise the real prior decision proof independently of approval storage.
use super::*;
use crate::saved_goal_entries::{
    ApplicationDecision, ApplicationPolicy, ApplicationStamp, DiscoveryEvidence, ProposalEmployer,
};

pub(super) struct Proposals<'a> {
    pub entries: &'a Entries,
    pub caller: &'a Caller,
    pub issuer: &'a FirstApplicantAuthority,
}

pub(super) struct Original {
    application: Uuid,
    mandate: Uuid,
    stamp: ApplicationStamp,
}

impl Original {
    fn new(policy: &ApplicationPolicy<'_>, employer: ProposalEmployer) -> Self {
        let application = Uuid::new_v4();
        let mandate = Uuid::new_v4();
        let stamp = policy.stamp(employer, application, mandate).unwrap();
        Self {
            application,
            mandate,
            stamp,
        }
    }

    fn check(
        &self,
        policy: &ApplicationPolicy<'_>,
        employer: ProposalEmployer,
    ) -> ApplicationDecision {
        policy.check(employer, self.application, self.mandate, Some(&self.stamp))
    }
}

fn selected(evidence: &DiscoveryEvidence) -> ProposalEmployer {
    evidence
        .proposal_employer(PAGE, BOARD, TITLE, PUBLISHER, observed())
        .unwrap()
}

fn namesake(evidence: &DiscoveryEvidence) -> ProposalEmployer {
    evidence
        .proposal_employer(OTHER_PAGE, OTHER_BOARD, TITLE, PUBLISHER, observed())
        .unwrap()
}

impl Proposals<'_> {
    fn read<T>(
        &self,
        child: Uuid,
        use_policy: impl FnOnce(&DiscoveryEvidence, &ApplicationPolicy<'_>) -> T,
    ) -> Result<T, Unavailable> {
        self.entries.with_feature_purpose_for(
            self.caller,
            child,
            SavedGoalFeature::VerifiedOpenings,
            ApplicantPurpose::CampaignApplication,
            self.issuer,
            |held| {
                assert!(held.with_employer_decisions(|_| Ok(())).is_err());
                assert!(held.assessment_root().is_err());
                held.with_campaign_employer(|evidence, policy, current| {
                    current()?;
                    let answer = use_policy(evidence, policy);
                    current()?;
                    Ok(answer)
                })
            },
        )
    }

    pub fn unavailable(&self, child: Uuid) {
        assert!(
            self.read(child, |_, _| panic!(
                "unavailable owner lent proposal evidence"
            ))
            .is_err()
        );
    }

    pub fn before_first_decision(
        &self,
        child: Uuid,
        saved: &FollowReceipt,
        other: &FollowReceipt,
    ) -> [Original; 2] {
        self.read(child, |evidence, policy| {
            let identity = selected(evidence);
            assert_eq!(identity.company, saved.company);
            assert_eq!(identity.association, saved.association);
            assert_eq!(identity.observed_at, observed());
            assert_eq!(identity.observation, saved.observation);
            assert_ne!(identity.observation, namesake(evidence).observation);
            assert_eq!(namesake(evidence).company, other.company);
            for (page, board, when) in [
                (PAGE, OTHER_BOARD, observed()),
                (OTHER_PAGE, BOARD, observed()),
                (PAGE, BOARD, observed() - 1),
                (PAGE, BOARD, observed() + 86_400),
            ] {
                assert!(
                    evidence
                        .proposal_employer(page, board, TITLE, PUBLISHER, when)
                        .is_none()
                );
            }
            let original = Original::new(policy, identity);
            let sibling = Original::new(policy, namesake(evidence));
            assert!(matches!(
                original.check(policy, selected(evidence)),
                ApplicationDecision::Clear
            ));
            assert!(matches!(
                sibling.check(policy, namesake(evidence)),
                ApplicationDecision::Clear
            ));
            assert!(matches!(
                original.check(policy, namesake(evidence)),
                ApplicationDecision::Held
            ));
            assert!(matches!(
                policy.check(
                    selected(evidence),
                    original.application,
                    original.mandate,
                    None
                ),
                ApplicationDecision::Held
            ));
            for (application, mandate) in [
                (original.application, sibling.mandate),
                (sibling.application, original.mandate),
            ] {
                assert!(matches!(
                    policy.check(
                        selected(evidence),
                        application,
                        mandate,
                        Some(&original.stamp)
                    ),
                    ApplicationDecision::Held
                ));
            }
            [original, sibling]
        })
        .unwrap()
    }

    pub fn excluded(&self, child: Uuid, original: &Original, sibling: Option<&Original>) {
        self.read(child, |evidence, policy| {
            assert!(matches!(
                original.check(policy, selected(evidence)),
                ApplicationDecision::Excluded
            ));
            assert!(
                policy
                    .stamp(selected(evidence), Uuid::new_v4(), Uuid::new_v4())
                    .is_err()
            );
            if let Some(other) = sibling {
                assert!(matches!(
                    other.check(policy, namesake(evidence)),
                    ApplicationDecision::Clear
                ));
            }
        })
        .unwrap()
    }

    pub fn other_destination(&self, child: Uuid, original: &Original) -> Original {
        self.read(child, |evidence, policy| {
            assert!(matches!(
                original.check(policy, selected(evidence)),
                ApplicationDecision::Held
            ));
            Original::new(policy, selected(evidence))
        })
        .unwrap()
    }

    pub fn after_reinstatement(
        &self,
        child: Uuid,
        original: &Original,
        sibling: &Original,
    ) -> Original {
        self.read(child, |evidence, policy| {
            assert!(matches!(
                original.check(policy, selected(evidence)),
                ApplicationDecision::FreshProposalRequired
            ));
            assert!(matches!(
                sibling.check(policy, namesake(evidence)),
                ApplicationDecision::Clear
            ));
            let fresh = Original::new(policy, selected(evidence));
            assert!(matches!(
                fresh.check(policy, selected(evidence)),
                ApplicationDecision::Clear
            ));
            fresh
        })
        .unwrap()
    }

    pub fn still_clear(&self, child: Uuid, fresh: &Original) {
        self.read(child, |evidence, policy| {
            assert!(matches!(
                fresh.check(policy, selected(evidence)),
                ApplicationDecision::Clear
            ));
        })
        .unwrap()
    }
}
