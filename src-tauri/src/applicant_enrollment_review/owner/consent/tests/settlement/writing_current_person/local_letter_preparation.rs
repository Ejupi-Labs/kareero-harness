//! Protected local letter admission against the independent original writing store.
use super::{snapshot, store_initialization::initialized_command_applicant};
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{
            WritingAccess, with_protected_writing,
            writing_store::{
                self, DirectionAction, DirectionContent, DirectionIntent, DirectionRevision,
                WritingStorePoint, WritingStoreRequest, WritingStoreState,
            },
        },
    },
    campaign_materials::{
        FactChoice, Kind, NarrativeChoice, Request,
        local_letter::Style,
        local_letter_preparation::{self as local, Inputs, Intent, Proof, PublicDirection},
    },
    profile_facts::ProfileFact,
    vacancies::OfficialVacancySource,
    vacancy_assessment::{EvidenceSource, Selection},
};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone)]
struct Material {
    request: Request,
    source: EvidenceSource,
    facts: Vec<ProfileFact>,
}

impl Material {
    fn synthetic() -> Self {
        let goal_id = Uuid::new_v4().to_string();
        let vacancy_id = Uuid::new_v4().to_string();
        let selection = Selection {
            goal_id: goal_id.clone(),
            vacancy_id: vacancy_id.clone(),
            posting_index: None,
            revision: "a".repeat(64),
        };
        let fact = ProfileFact {
            id: Uuid::new_v4().to_string(),
            revision: Uuid::new_v4().to_string(),
            kind: "project".into(),
            contribution: "The inventory note records the inspection of two storage shelves."
                .into(),
            source: "Practice inventory".into(),
            confirmed_at: "2026-02-01T10:00:00.000Z".into(),
        };
        let mut request = Request {
            operation_id: Some(Uuid::new_v4()),
            campaign_id: Some(Uuid::new_v4()),
            panta_context_id: None,
            assessment_id: Uuid::new_v4(),
            selection,
            kind: Kind::Letter,
            language: "it".into(),
            facts: vec![FactChoice {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
                wording: fact.contribution.clone(),
            }],
            narrative: Some(NarrativeChoice {
                file_version_id: Uuid::new_v4().to_string(),
                content_digest: "b".repeat(64),
                excerpt: "The exact practice document passage.".into(),
            }),
        };
        let source = EvidenceSource {
            goal_id,
            goal_title: "Synthetic inventory goal".into(),
            vacancy_id,
            listing_id: "4317".into(),
            listing_title: "Inventory assistant".into(),
            provider: "official_campaign".into(),
            posting_index: None,
            source: None,
            observed_at: "2026-02-01T10:00:00Z".into(),
            last_checked_at: None,
            reference_state: "observed".into(),
            advertised_type: None,
            browser_observation: None,
            manual_observation: None,
            official_source: Some(OfficialVacancySource {
                authority: "greenhouse".into(),
                tenant: "synthetic".into(),
                posting_id: "4317".into(),
                verification_id: Uuid::new_v4(),
                response_sha256: "c".repeat(64),
                content_sha256: "d".repeat(64),
                text_sha256: "e".repeat(64),
            }),
        };
        request.selection.revision = crate::assessment_store::evidence_revision(&source).unwrap();
        Self {
            request,
            source,
            facts: vec![fact],
        }
    }

    fn inputs(&self) -> Inputs<'_> {
        Inputs {
            request: &self.request,
            source: &self.source,
            facts: &self.facts,
        }
    }
}

fn direction(
    config: &Path,
    root: &Path,
    action: DirectionIntent,
) -> Result<DirectionRevision, Unconfirmed> {
    with_protected_writing(config, root, WritingAccess::Write, |held| {
        let result = writing_store::prepare(held, WritingStoreRequest::Commit(action), |_| Ok(()))?
            .release(held)?
            .outcome()?;
        let WritingStoreState::Settled { receipt, .. } = result.outcome else {
            return Err(Unconfirmed);
        };
        Ok(receipt.revision)
    })
}

fn save_direction(config: &Path, root: &Path) -> DirectionRevision {
    direction(
        config,
        root,
        DirectionIntent {
            operation: Uuid::new_v4(),
            expected_base: 0,
            action: DirectionAction::Save(DirectionContent {
                wording: "Use short sentences.".into(),
                languages: vec!["it".into(), "fr-CH".into()],
            }),
        },
    )
    .unwrap()
}

fn revise_direction(
    config: &Path,
    root: &Path,
    previous: &DirectionRevision,
    wording: &str,
) -> DirectionRevision {
    direction(
        config,
        root,
        DirectionIntent {
            operation: Uuid::new_v4(),
            expected_base: previous.revision,
            action: DirectionAction::Revise {
                direction: previous.direction,
                content: DirectionContent {
                    wording: wording.into(),
                    languages: vec!["it".into(), "fr-CH".into()],
                },
            },
        },
    )
    .unwrap()
}

fn withdraw_intent(previous: &DirectionRevision, operation: Uuid) -> DirectionIntent {
    DirectionIntent {
        operation,
        expected_base: previous.revision,
        action: DirectionAction::Withdraw {
            direction: previous.direction,
        },
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn writing_claim_orders_withdrawal_and_reopens_the_original_source_without_effects() {
    let owner = crate::applicant_enrollment_review::local_letter_test_owner::initialized();
    let (root, config, receipt) = (&owner.root, &owner.config, &owner.receipt);
    eprintln!("LOCAL_LETTER_WRITING_CUSTODY_FIXTURE_ENTERED");
    let work = Material::synthetic();
    let before = snapshot(config, root);
    let empty = local::with_current(config, root, |guard| guard.expect(work.inputs())).unwrap();
    assert_eq!(empty.direction, PublicDirection::VerifiedEmpty);
    let public = serde_json::to_string(&empty).unwrap();
    for id in [
        receipt.applicant_id,
        receipt.operation_id,
        receipt.enrollment_generation,
        receipt.selection_generation,
    ] {
        assert!(!public.contains(&id.to_string()));
    }
    assert_eq!(snapshot(config, root), before);
    let first = crate::applicant_enrollment_review::local_letter_test_owner::save_short(&owner);
    let withdrawal_operation = Uuid::new_v4();
    let confirmed_before = snapshot(config, root);
    let mut unadmitted_work = work.clone();
    unadmitted_work.request.operation_id = Some(Uuid::new_v4());
    let (proof, unadmitted) = local::with_current(config, root, |guard| {
        let expected = guard.expect(work.inputs())?;
        let unadmitted = guard.expect(unadmitted_work.inputs())?.intent;
        assert!(matches!(
            expected.direction,
            PublicDirection::Applied { .. }
        ));
        assert_ne!(expected.intent, empty.intent);
        assert!(guard.admit(&empty.intent, work.inputs()).is_err());
        let proof = guard.admit(&expected.intent, work.inputs())?;
        assert_eq!(proof.intent(), &expected.intent);
        assert_eq!(proof.letter().style, Style::ShortSentences);
        // Admission winner is still holding the genuine shared directory lock.
        assert!(
            crate::applicant_enrollment_review::local_letter_test_owner::withdraw(
                &owner,
                &first,
                withdrawal_operation
            )
            .is_err()
        );
        guard.recheck()?;
        Ok((proof, unadmitted))
    })
    .unwrap();
    assert_eq!(snapshot(config, root), confirmed_before);
    let withdrawn = crate::applicant_enrollment_review::local_letter_test_owner::withdraw(
        &owner,
        &first,
        withdrawal_operation,
    )
    .unwrap();
    assert_eq!(withdrawn.predecessor, first.revision);
    let before_reopen = snapshot(config, root);
    let mut fresh_work = work.clone();
    fresh_work.request.operation_id = Some(Uuid::new_v4());
    let fresh = local::with_current(config, root, |guard| {
        assert!(guard.admit(proof.intent(), work.inputs()).is_err());
        assert!(guard.admit(&unadmitted, unadmitted_work.inputs()).is_err());
        let expected = guard.expect(fresh_work.inputs())?;
        assert!(matches!(
            expected.direction,
            PublicDirection::Withdrawn { .. }
        ));
        guard.admit(&expected.intent, fresh_work.inputs())
    })
    .unwrap();
    assert_eq!(fresh.letter().style, Style::Regular);
    let encoded = serde_json::to_vec(&proof).unwrap();
    let recovered: Proof = serde_json::from_slice(&encoded).unwrap();
    local::with_historical(config, root, &recovered, work.inputs(), |guard, status| {
        assert!(matches!(status, PublicDirection::Applied { .. }));
        assert_eq!(recovered.letter(), proof.letter());
        assert!(guard.expect(work.inputs()).is_err());
        assert!(guard.admit(proof.intent(), work.inputs()).is_err());
        guard.recheck()
    })
    .unwrap();
    assert_eq!(snapshot(config, root), before_reopen);
}

#[test]
#[ignore = "needs an isolated account"]
fn writing_claim_refuses_crossed_request_proof_and_owner_before_releasing_any_historical_body() {
    let owner = crate::applicant_enrollment_review::local_letter_test_owner::initialized();
    let (root, config) = (&owner.root, &owner.config);
    eprintln!("LOCAL_LETTER_WRITING_CUSTODY_FIXTURE_ENTERED");
    let work = Material::synthetic();
    let proof = local::with_current(config, root, |guard| {
        let expected = guard.expect(work.inputs())?;
        let mut switched = json!(expected.intent);
        assert_eq!(switched["version"], "v2");
        switched["version"] = json!("v1");
        let first: Intent = serde_json::from_value(switched).unwrap();
        assert!(guard.verify_intent(&first, work.inputs()).is_err());
        assert!(guard.admit(&first, work.inputs()).is_err());
        let mut changed = work.clone();
        changed.request.language = "fr-CH".into();
        assert!(guard.admit(&expected.intent, changed.inputs()).is_err());
        changed = work.clone();
        changed.request.operation_id = Some(Uuid::new_v4());
        assert!(guard.admit(&expected.intent, changed.inputs()).is_err());
        changed = work.clone();
        changed.request.kind = Kind::Cv;
        assert!(guard.expect(changed.inputs()).is_err());
        changed.request.kind = Kind::Letter;
        changed.request.panta_context_id = Some(Uuid::new_v4());
        changed.request.campaign_id = None;
        assert!(guard.expect(changed.inputs()).is_err());
        guard.admit(&expected.intent, work.inputs())
    })
    .unwrap();
    // A genuine original first-use preparation remains provable after a new Save.
    let current = crate::applicant_enrollment_review::local_letter_test_owner::save_short(&owner);
    let pending = DirectionIntent {
        operation: Uuid::new_v4(),
        expected_base: current.revision,
        action: DirectionAction::Revise {
            direction: current.direction,
            content: DirectionContent {
                wording: "Keep the wording direct.".into(),
                languages: vec!["it".into()],
            },
        },
    };
    let interrupted = with_protected_writing(config, root, WritingAccess::Write, |held| {
        writing_store::prepare(held, WritingStoreRequest::Commit(pending), |point| {
            if point == WritingStorePoint::IntentDurable {
                Err(Unconfirmed)
            } else {
                Ok(())
            }
        })
        .map(|_| ())
    });
    assert!(interrupted.is_err());
    let before = snapshot(config, root);
    assert!(
        local::with_current::<()>(config, root, |_| panic!(
            "pending direction was presented as current"
        ))
        .is_err()
    );
    local::with_historical(config, root, &proof, work.inputs(), |_, status| {
        assert_eq!(status, &PublicDirection::VerifiedEmpty);
        Ok(())
    })
    .unwrap();
    let mut changed = work.clone();
    changed.source.listing_title.push_str(" elsewhere");
    changed.request.selection.revision =
        crate::assessment_store::evidence_revision(&changed.source).unwrap();
    assert!(
        local::with_historical::<()>(config, root, &proof, changed.inputs(), |_, _| panic!(
            "crossed role escaped"
        ))
        .is_err()
    );
    changed = work.clone();
    changed.facts[0].source.push_str(" other source");
    assert!(
        local::with_historical::<()>(config, root, &proof, changed.inputs(), |_, _| panic!(
            "crossed fact source escaped"
        ))
        .is_err()
    );
    changed = work.clone();
    changed
        .request
        .narrative
        .as_mut()
        .unwrap()
        .excerpt
        .push_str(" changed");
    assert!(
        local::with_historical::<()>(config, root, &proof, changed.inputs(), |_, _| panic!(
            "crossed literal escaped"
        ))
        .is_err()
    );
    changed = work.clone();
    changed
        .source
        .official_source
        .as_mut()
        .unwrap()
        .posting_id
        .push('2');
    changed.request.selection.revision =
        crate::assessment_store::evidence_revision(&changed.source).unwrap();
    assert!(
        local::with_historical::<()>(config, root, &proof, changed.inputs(), |_, _| panic!(
            "crossed posting escaped"
        ))
        .is_err()
    );
    let mut value = serde_json::to_value(&proof).unwrap();
    value["letter"]["passages"][0]["segments"][0]["text"] = json!("Unattributed replacement");
    let forged: Proof = serde_json::from_value(value).unwrap();
    assert!(
        proof
            .validate_content(proof.intent(), work.inputs())
            .is_ok()
    );
    assert!(
        forged
            .validate_content(proof.intent(), work.inputs())
            .is_err()
    );
    assert!(
        local::with_historical::<()>(config, root, &forged, work.inputs(), |_, _| panic!(
            "changed body escaped"
        ))
        .is_err()
    );
    let mut value = serde_json::to_value(proof.intent()).unwrap();
    value["version"] = json!("v3");
    assert!(serde_json::from_value::<Intent>(value).is_err());
    let mut value = serde_json::to_value(proof.intent()).unwrap();
    value["expected"] = json!("not a native expectation");
    assert!(serde_json::from_value::<Intent>(value).is_err());
    let mut value = serde_json::to_value(&proof).unwrap();
    value.as_object_mut().unwrap().remove("direction");
    assert!(serde_json::from_value::<Proof>(value).is_err());
    let mut value: Value = serde_json::to_value(&proof).unwrap();
    value["direction"]["unknownAuthority"] = json!("forged");
    assert!(serde_json::from_value::<Proof>(value).is_err());
    let wrong_config = config.with_extension("unknown-owner");
    assert!(
        local::with_historical::<()>(&wrong_config, root, &proof, work.inputs(), |_, _| panic!(
            "unverified owner escaped"
        ))
        .is_err()
    );
    assert_eq!(snapshot(config, root), before);
    crate::applicant_enrollment_review::local_letter_test_owner::retire(&owner);
    let retired = snapshot(config, root);
    assert!(
        local::with_current::<()>(config, root, |_| panic!("retired original owner escaped"))
            .is_err()
    );
    assert!(
        local::with_historical::<()>(config, root, &proof, work.inputs(), |_, _| panic!(
            "retired historical owner escaped"
        ))
        .is_err()
    );
    assert_eq!(snapshot(config, root), retired);
}

/// Test-only access to the already qualified synthetic original applicant.
/// The helpers neither bypass ordinary custody nor enable a production route.
pub(crate) mod local_letter_test_owner {
    use super::{
        DirectionRevision, Unconfirmed, direction, initialized_command_applicant, revise_direction,
        save_direction, withdraw_intent,
    };
    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::{
            WritingAccess, exclusion_store, with_protected_writing,
        },
        applicant_enrollment_commands::EnrollmentReceipt,
    };
    use std::path::PathBuf;
    use uuid::Uuid;

    pub(crate) struct Fixture {
        pub(crate) root: PathBuf,
        pub(crate) config: PathBuf,
        pub(super) receipt: EnrollmentReceipt,
    }

    pub(crate) fn isolated_location() -> (PathBuf, PathBuf) {
        super::super::isolated_application_paths()
    }

    pub(crate) fn initialized() -> Fixture {
        let (root, config, receipt) = initialized_command_applicant();
        eprintln!("LOCAL_LETTER_MATERIAL_OWNER_FIXTURE_ENTERED");
        Fixture {
            root,
            config,
            receipt,
        }
    }

    pub(crate) fn enrolled_for_employer_decisions() -> Fixture {
        let (root, config, receipt) = super::super::protected_operation::first_original();
        with_protected_writing(&config, &root, WritingAccess::Read, |owner| {
            assert_eq!(owner.receipt, &receipt);
            exclusion_store::with_existing(owner, &|| true, |pair, custody| {
                assert!(pair.is_none());
                let identity = custody.identity();
                assert!(!identity.workspace.is_nil() && !identity.lineage.is_nil());
                assert_ne!(identity.workspace, identity.lineage);
                Ok(())
            })
        })
        .expect("the original enrollment must have its unused employer decision owner");
        Fixture {
            root,
            config,
            receipt,
        }
    }

    pub(crate) fn save_short(owner: &Fixture) -> DirectionRevision {
        save_direction(&owner.config, &owner.root)
    }

    pub(crate) fn revise(
        owner: &Fixture,
        previous: &DirectionRevision,
        wording: &str,
    ) -> DirectionRevision {
        revise_direction(&owner.config, &owner.root, previous, wording)
    }

    pub(crate) fn withdraw(
        owner: &Fixture,
        previous: &DirectionRevision,
        operation: Uuid,
    ) -> Result<DirectionRevision, Unconfirmed> {
        direction(
            &owner.config,
            &owner.root,
            withdraw_intent(previous, operation),
        )
    }

    /// Advance the same synthetic applicant's selection generation using the
    /// existing controlled registry protocol under conflicting native custody.
    pub(crate) fn retire(owner: &Fixture) {
        super::super::protected_operation::select_original_again(
            &owner.config,
            &owner.root,
            &owner.receipt,
        );
    }
}
