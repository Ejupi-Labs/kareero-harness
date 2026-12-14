use crate::contract::*;
use crate::fault_controls::*;

#[test]
fn retry_intent_serializes_the_fixed_predecessor_and_refuses_extra_fields() {
    let request = retry(&binding(), "retry-request", "earlier-attempt");
    let mut wire = serde_json::to_value(&request).unwrap();
    assert_eq!(wire["intent"]["expectedPredecessor"], "earlier-attempt");
    assert_eq!(
        serde_json::from_value::<AdmissionRequest>(wire.clone()).unwrap(),
        request
    );
    wire["intent"]["replacementPredecessor"] = "different-attempt".into();
    assert!(serde_json::from_value::<AdmissionRequest>(wire).is_err());
}

#[test]
fn saved_scope_check_carries_the_full_binding_and_no_guessed_operation() {
    let check = saved_check(&binding());
    let wire = serde_json::to_value(&check).unwrap();
    assert_eq!(wire["kind"], "saved_binding");
    assert_eq!(
        wire["binding"]["opportunity"]["context"]["kind"],
        "campaign"
    );
    assert!(wire.get("operationId").is_none());
    assert_eq!(
        serde_json::from_value::<AdmissionCheck>(wire).unwrap(),
        check
    );
}

#[test]
fn custody_requires_actual_retained_bytes_and_matching_generated_origin() {
    let mut original = binding();
    assert!(
        VerifiedSavedVersion::from_custody(original.clone(), original_bytes(), b"other").is_none()
    );
    original.generated_origin.operation_id = "other-operation".into();
    assert!(
        VerifiedSavedVersion::from_custody(original, original_bytes(), original_bytes()).is_none()
    );
}

#[test]
fn frozen_generic_upgrade_proof_does_not_substitute_for_an_unconfirmed_draft_claim() {
    let draft = binding();
    let mut generic = draft.clone();
    generic.file_version_id = "generic-before-draft-takeover".into();
    generic.lineage = SavedLineage::Legacy {
        proof: LegacyProof::GenericSaveUnderV2,
    };
    assert!(
        VerifiedSavedVersion::from_custody(generic, original_bytes(), original_bytes()).is_some()
    );
    let mut wire = serde_json::to_value(draft).unwrap();
    let mut malformed = wire.clone();
    malformed["lineage"]["claimId"] = "".into();
    let malformed = serde_json::from_value::<SavedBinding>(malformed).unwrap();
    assert!(
        VerifiedSavedVersion::from_custody(malformed, original_bytes(), original_bytes()).is_none()
    );
    wire["lineage"].as_object_mut().unwrap().remove("claimId");
    assert!(serde_json::from_value::<SavedBinding>(wire).is_err());
}

#[test]
fn page_position_and_settlement_revision_are_distinct_exact_keys() {
    let attempt = "attempt";
    let set = page_set(attempt);
    let position = ResumePosition {
        evidence: set.key.clone(),
        page: set.pages[1].key.clone(),
    };
    let request = reviewed(&binding(), &set, "decision", 9);
    let wire = serde_json::to_value(request).unwrap();
    assert_eq!(wire["settlementRevision"], 9);
    assert_eq!(
        wire["evidence"],
        serde_json::to_value(position.evidence).unwrap()
    );
    assert!(wire.get("page").is_none());
    assert_eq!(
        CheckKind::required(1, 2).last(),
        Some(CheckKind::ContinuityToNext)
    );
    assert_eq!(
        CheckKind::required(2, 2).last(),
        Some(CheckKind::ContinuityFromPrevious)
    );
}
