use super::{
    Error, Found, OfficialIdentity, OfficialObservation, Origin, Positive, Publications, Uuid,
    positive_age, reviewed_application::qualified_employer,
};
use crate::vacancy_assessment::matching::AssessmentBinding;

const AT: i64 = 20;
const PLAN_OUTLIVES_OBSERVATIONS: i64 = AT + 86_401;

fn binding() -> AssessmentBinding {
    AssessmentBinding {
        campaign_id: Uuid::new_v4(),
        revision: 1,
        goal_id: Uuid::new_v4(),
        operation_id: Uuid::new_v4(),
        verification_id: Uuid::new_v4(),
    }
}

fn positive(binding: &AssessmentBinding, observed_at: i64) -> Positive {
    Positive {
        origin: Origin {
            goal_id: binding.goal_id,
            campaign_id: binding.campaign_id,
            operation_id: binding.operation_id,
            revision: binding.revision,
            position: 0,
            producer_digest: "ab".repeat(32),
        },
        current_campaign: true,
        observation: OfficialObservation {
            version: 1,
            verification_id: binding.verification_id,
            identity: OfficialIdentity {
                authority: "greenhouse".into(),
                tenant: "synthetic".into(),
                posting_id: "42".into(),
            },
            source_url: "https://boards.greenhouse.io/synthetic/jobs/42".into(),
            api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42".into(),
            observed_at,
            response_sha256: "12".repeat(32),
            content_sha256: "34".repeat(32),
            text_sha256: "56".repeat(32),
            text_complete: true,
            title: "Synthetic engineer".into(),
            organization: Some("Synthetic employer".into()),
            location: None,
            text: "Synthetic opening evidence".into(),
            heading_spans: Vec::new(),
            transport: None,
            application_email: None,
        },
        employer_page: None,
        withdrawn: None,
    }
}

#[test]
fn the_application_requires_its_exact_assessed_publication_even_among_current_ties() {
    let reviewed = binding();
    let peer = binding();
    let selected = positive(&reviewed, AT);
    let observation = selected.observation.clone();
    let mut group = Publications {
        verified: vec![positive(&peer, AT), selected],
        incomplete: false,
    };
    let verify =
        |group: &Publications, binding: &AssessmentBinding, observation: &OfficialObservation| {
            qualified_employer(
                group,
                binding,
                observation,
                AT,
                PLAN_OUTLIVES_OBSERVATIONS,
                |_, _| Some("same employer"),
            )
        };
    assert_eq!(verify(&group, &reviewed, &observation), Ok("same employer"));
    for substituted in [
        AssessmentBinding {
            goal_id: peer.goal_id,
            ..reviewed.clone()
        },
        AssessmentBinding {
            campaign_id: peer.campaign_id,
            ..reviewed.clone()
        },
        AssessmentBinding {
            operation_id: peer.operation_id,
            ..reviewed.clone()
        },
        AssessmentBinding {
            revision: 2,
            ..reviewed.clone()
        },
        AssessmentBinding {
            verification_id: peer.verification_id,
            ..reviewed.clone()
        },
    ] {
        assert!(verify(&group, &substituted, &observation).is_err());
    }
    let altered = OfficialObservation {
        text: "Substituted public observation".into(),
        ..observation.clone()
    };
    assert!(verify(&group, &reviewed, &altered).is_err());
    assert!(
        qualified_employer(
            &group,
            &reviewed,
            &observation,
            AT,
            PLAN_OUTLIVES_OBSERVATIONS,
            |candidate, _| { Some(candidate.observation.verification_id) }
        )
        .is_err()
    );
    assert!(
        qualified_employer(
            &group,
            &reviewed,
            &observation,
            AT,
            PLAN_OUTLIVES_OBSERVATIONS,
            |candidate, _| {
                (candidate.observation.verification_id == reviewed.verification_id)
                    .then_some("identified")
            }
        )
        .is_err()
    );
    group.verified[0].observation.observed_at += 1;
    assert!(
        qualified_employer(
            &group,
            &reviewed,
            &observation,
            AT + 1,
            PLAN_OUTLIVES_OBSERVATIONS,
            |_, _| Some("same employer")
        )
        .is_err()
    );
}

#[test]
fn campaign_and_company_age_must_each_pass_at_the_final_second() {
    let reviewed = binding();
    let selected = positive(&reviewed, AT);
    let observation = selected.observation.clone();
    let group = Publications {
        verified: vec![selected],
        incomplete: false,
    };
    let confirm = |now, employer_at| {
        qualified_employer(
            &group,
            &reviewed,
            &observation,
            now,
            PLAN_OUTLIVES_OBSERVATIONS,
            |_, now| positive_age(now, employer_at).then_some("identified"),
        )
    };
    assert_eq!(confirm(AT, AT), Ok("identified"));
    assert_eq!(confirm(AT + 86_399, AT), Ok("identified"));
    assert!(confirm(AT - 1, AT - 1).is_err());
    assert!(confirm(AT, AT + 1).is_err());
    assert!(confirm(AT + 86_400, AT + 1).is_err());
    assert!(confirm(AT + 86_399, AT - 1).is_err());
}

#[test]
fn the_application_refuses_a_publication_which_a_later_check_found_changed_or_closed() {
    let reviewed = binding();
    let observation = positive(&reviewed, AT).observation;
    let confirm = |withdrawn| {
        let group = Publications {
            verified: vec![Positive {
                withdrawn,
                ..positive(&reviewed, AT)
            }],
            incomplete: false,
        };
        qualified_employer(
            &group,
            &reviewed,
            &observation,
            AT,
            PLAN_OUTLIVES_OBSERVATIONS,
            |_, _| Some("same employer"),
        )
    };
    assert_eq!(confirm(None), Ok("same employer"));
    for found in [Found::Changed, Found::Closed] {
        assert_eq!(confirm(Some(found)), Err(Error::StaleEvidence));
    }
}

#[test]
fn the_final_cut_refuses_an_expired_campaign_even_when_both_observations_and_ties_are_fresh() {
    let reviewed = binding();
    let selected = positive(&reviewed, AT);
    let observation = selected.observation.clone();
    let group = Publications {
        verified: vec![positive(&binding(), AT), selected],
        incomplete: false,
    };
    let company_observed_at = AT + 1;
    let expires_at = AT + 10;
    let confirm = |at, deadline| {
        assert!(positive_age(at, AT));
        assert!(positive_age(at, company_observed_at));
        qualified_employer(&group, &reviewed, &observation, at, deadline, |_, now| {
            positive_age(now, company_observed_at).then_some("identified")
        })
    };
    assert_eq!(confirm(expires_at - 1, expires_at), Ok("identified"));
    assert_eq!(confirm(expires_at, expires_at), Err(Error::StaleEvidence));
    assert_eq!(
        confirm(expires_at + 1, expires_at),
        Err(Error::StaleEvidence)
    );
    assert_eq!(confirm(expires_at, expires_at + 1), Ok("identified"));
}
