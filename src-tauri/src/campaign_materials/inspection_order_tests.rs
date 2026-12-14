use super::*;
use crate::{
    campaign_materials::historical_inspection::{self, HistoricalInspection, LegacyEntry},
    contract::{
        AdmissionCheck, AdmissionCustody, AdmissionIntent, AdmissionProvenance, AdmissionReadback,
        AdmissionRequest, AdmissionResult, AttemptStatus, INSPECTION_LOCK_FILE,
        INSPECTION_SNAPSHOT_FILE, INSPECTION_SNAPSHOT_WITNESS_FILE, Stage, UnresolvedReason,
    },
    fault_controls::{Artifacts, CONFIGURATION},
    saved_cv_inspection::native_custody::{FirstInspectionAuthority, InspectionProfile},
    state::InspectionStore,
};
use std::{os::unix::fs::MetadataExt, sync::Arc};

#[cfg(target_os = "linux")]
#[path = "inspection_reservation_tests.rs"]
mod original_reservation;

const ADMIT: &str = "profile-order-start";
const CV: &str = "profile-order-take-over";
const LETTER: &str = "profile-order-save-letter";

#[derive(Serialize, Deserialize)]
struct Original {
    generation: Uuid,
    goal: Uuid,
    review: Operation,
    document: crate::career_documents::StoredDocument,
}

fn entry(original: &Original) -> LegacyEntry<'_> {
    LegacyEntry {
        goal: original.goal,
        review: &original.review,
        document: &original.document,
    }
}

const ORIGINAL_START: &str = "original-inspection";

fn start(root: &Path, prepared: &HistoricalInspection) -> AdmissionResult {
    let store = InspectionStore::new(root, Some(Arc::new(prepared.custody.clone())));
    let request = AdmissionRequest {
        operation_id: ORIGINAL_START.into(),
        binding: prepared.file.binding().clone(),
        intent: AdmissionIntent::Start {},
    };
    store.admit(
        &prepared.file,
        &request,
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    )
}

fn assert_detached_start_preserves_v1(
    root: &Path,
    detached: &HistoricalInspection,
) -> AdmissionResult {
    assert_eq!(catalogue(root), Catalogue::Legacy);
    let result = start(root, detached);
    assert!(matches!(
        result,
        AdmissionResult::Refused {
            reason: UnresolvedReason::InspectionStateUnreadable
        }
    ));
    assert_eq!(catalogue(root), Catalogue::Legacy);
    assert_eq!(
        detached
            .custody
            .custody(detached.file.binding(), Some(ORIGINAL_START)),
        Some(AdmissionCustody {
            store: None,
            operation: None,
            latest_for_binding: None
        }),
    );
    for leaf in [
        INSPECTION_LOCK_FILE,
        INSPECTION_SNAPSHOT_FILE,
        INSPECTION_SNAPSHOT_WITNESS_FILE,
    ] {
        assert!(
            !root.join(leaf).try_exists().unwrap(),
            "detached Start created {leaf}"
        );
    }
    result
}

pub(in crate::campaign_materials::draft_order::tests) fn run(root: &Path, action: &str) {
    let original: Original = load_fixture(root, "original-cv.json");
    let profile = InspectionProfile::open_provisioned(root, original.generation).unwrap();
    let authority = FirstInspectionAuthority::for_controlled_writers(&profile);
    let reviews = Reviews::default();
    let dir = fs::metadata(root).unwrap();
    let identity = (dir.dev(), dir.ino());
    let mut observation = json!({
        "action": action, "pid": std::process::id(), "rootIdentity":identity,
        "generation": original.generation, "fileVersion":original.document.file_version_id,
    });
    match action {
        CV => {
            let reviewed = reviews.present(root, &original.review).unwrap();
            let draft = selected(root, &reviewed);
            assert_eq!(draft.root, original.review);
            observation["draftRoot"] = json!(draft.root);
        }
        LETTER => {
            let reply = save_reply(root, load_fixture(root, "letter-intent.json"));
            assert_eq!(reply["outcome"]["status"], "saved");
            observation["letterStatus"] = reply["outcome"]["status"].clone();
        }
        "profile-order-blocked-cv" => {
            let reviewed = reviews.present(root, &original.review).unwrap();
            let input = TakeOverInput {
                review: original.review.clone(),
                context: DraftScope::from_material(&reviewed.draft).unwrap().context,
            };
            assert!(matches!(
                take_over(root, input),
                Err(Error::StoreUnavailable)
            ));
        }
        "profile-order-blocked-letter" => {
            let input = load_fixture(root, "letter-intent.json");
            assert_eq!(
                letter_draft::save(root, input).unwrap_err(),
                Error::StoreUnavailable
            );
        }
        ADMIT => {
            let attempt = historical_inspection::with_still_v1_admission(
                &profile,
                Some(&authority),
                entry(&original),
                |prepared| {
                    pause_at(root, "before-inspection-admission");
                    let AdmissionResult::Admitted { attempt } = start(root, &prepared) else {
                        panic!("expected the original Start to commit");
                    };
                    assert_eq!(attempt.stage, Stage::Admitted);
                    assert_eq!(attempt.status, AttemptStatus::Open {});
                    assert!(attempt.pages.is_none() && attempt.text_evidence.is_none());
                    attempt
                },
            )
            .unwrap();
            observation["attempt"] = json!(attempt.attempt_id);
            observation["stage"] = json!(attempt.stage);
            save_fixture(root, "original-attempt.json", &attempt);
        }
        #[cfg(target_os = "linux")]
        "profile-order-interrupted" => {
            let outcome = historical_inspection::with_still_v1_admission(
                &profile,
                Some(&authority),
                entry(&original),
                |prepared| {
                    pause_at(root, "before-inspection-admission");
                    match start(root, &prepared) {
                        AdmissionResult::Refused {
                            reason: UnresolvedReason::InspectionStateUnreadable,
                        } => "refused",
                        AdmissionResult::Unconfirmed {
                            request,
                            reason: UnresolvedReason::InspectionStateUnreadable,
                        } => {
                            assert_eq!(
                                *request,
                                AdmissionRequest {
                                    operation_id: ORIGINAL_START.into(),
                                    binding: prepared.file.binding().clone(),
                                    intent: AdmissionIntent::Start {},
                                }
                            );
                            "unconfirmed"
                        }
                        other => panic!("unexpected interruption outcome {other:?}"),
                    }
                },
            )
            .unwrap();
            observation["outcome"] = json!(outcome);
        }
        #[cfg(target_os = "linux")]
        "profile-order-interrupt-writer" => original_reservation::interrupt_writer(root),
        "profile-order-held" => {
            assert!(
                historical_inspection::with_still_v1_admission(
                    &profile,
                    Some(&authority),
                    entry(&original),
                    |_| ()
                )
                .is_err()
            );
            assert!(
                historical_inspection::recover_recorded_v1(&profile, entry(&original)).is_err()
            );
        }
        #[cfg(target_os = "linux")]
        "profile-order-original-changed" => {
            let reply = historical_inspection::with_still_v1_admission(
                &profile,
                Some(&authority),
                entry(&original),
                |prepared| start(root, &prepared),
            )
            .unwrap();
            let AdmissionResult::Unconfirmed { request, .. } = reply else {
                panic!("loss of the original through commit must hold publication");
            };
            assert_eq!(request.operation_id, ORIGINAL_START);
            assert_eq!(
                request.binding.file_version_id,
                original.document.file_version_id
            );
            assert!(!root.join(INSPECTION_SNAPSHOT_FILE).exists());
            assert!(!root.join(INSPECTION_SNAPSHOT_WITNESS_FILE).exists());
        }
        "profile-order-cold-receipt" | "profile-order-cold-history" => {
            let exact = reviews.check(root, &original.review).unwrap().unwrap();
            assert_eq!(exact, original.document);
            let page = reviews
                .list_goal(
                    root,
                    original.goal,
                    None,
                    Some(original.review.operation_id),
                )
                .unwrap();
            let [item] = page.reviews.as_slice() else {
                panic!("expected one exact saved review");
            };
            assert_eq!(item.document.as_ref(), Some(&exact));
            let original_entry = if action == "profile-order-cold-history" {
                LegacyEntry {
                    goal: original.goal,
                    review: &item.operation,
                    document: item.document.as_ref().unwrap(),
                }
            } else {
                LegacyEntry {
                    goal: original.goal,
                    review: &original.review,
                    document: &exact,
                }
            };
            assert!(
                historical_inspection::with_still_v1_admission(
                    &profile,
                    Some(&authority),
                    original_entry,
                    |_| ()
                )
                .is_err()
            );
            let recovered = historical_inspection::recover_recorded_v1(&profile, original_entry);
            if root.join("original-attempt.json").exists() {
                let recovered = recovered.unwrap();
                let store = InspectionStore::new(root, Some(Arc::new(recovered.custody)));
                let check = AdmissionCheck::SavedBinding {
                    binding: recovered.file.binding().clone(),
                };
                let AdmissionReadback::Confirmed { attempt } =
                    store.check(&recovered.file, &check, &Artifacts::AVAILABLE)
                else {
                    panic!("expected the same committed attempt on cold Check");
                };
                assert_eq!(attempt, load_fixture(root, "original-attempt.json"));
                observation["attempt"] = json!(attempt.attempt_id);
            } else {
                assert!(recovered.is_err());
                observation["priorAttempt"] = json!(false);
            }
        }
        _ => panic!("unknown profile ordering action"),
    }
    save_fixture(
        root.parent().unwrap(),
        &format!("{action}.json"),
        &observation,
    );
}

#[test]
fn first_inspection_and_both_first_materials_upgrades_order_cooperating_processes() {
    tauri::async_runtime::block_on(async {
        for upgrade in [CV, LETTER] {
            for inspection_first in [true, false] {
                let temp = tempfile::tempdir().unwrap();
                let root = temp.path().join("profile");
                let profile = InspectionProfile::provision_new(&root).unwrap();
                let fixture = letter_fixture(&root, true).await;
                let reviews = Reviews::default();
                reviews.present(&root, &fixture.cv).unwrap();
                let original = Original {
                    generation: profile.generation(),
                    goal: Uuid::parse_str(&fixture.request.selection.goal_id).unwrap(),
                    review: fixture.cv.clone(),
                    document: reviews.save(&root, &fixture.cv).unwrap(),
                };
                save_fixture(&root, "original-cv.json", &original);
                save_fixture(&root, "letter-intent.json", &letter_input(&fixture));
                assert_eq!(catalogue(&root), Catalogue::Legacy);
                assert!(
                    historical_inspection::with_still_v1_admission(
                        &profile,
                        None,
                        entry(&original),
                        |_| ()
                    )
                    .is_err()
                );
                let other =
                    InspectionProfile::provision_new(&temp.path().join("other-profile")).unwrap();
                let crossed = FirstInspectionAuthority::for_controlled_writers(&other);
                assert!(
                    historical_inspection::with_still_v1_admission(
                        &profile,
                        Some(&crossed),
                        entry(&original),
                        |_| ()
                    )
                    .is_err()
                );
                assert!(!root.join(crate::contract::INSPECTION_LOCK_FILE).exists());
                let authority = FirstInspectionAuthority::for_controlled_writers(&profile);
                // A proof prepared on v1 cannot be carried into a later Start.
                let detached = historical_inspection::with_still_v1_admission(
                    &profile,
                    Some(&authority),
                    entry(&original),
                    |value| value,
                )
                .unwrap();
                let detached_on_v1 = assert_detached_start_preserves_v1(&root, &detached);
                if inspection_first {
                    let first = PausedChild::start(&root, ADMIT, "before-inspection-admission");
                    // The actual second process attempts the normal writer and reaches
                    // its bounded busy result while the first process owns this directory.
                    let result = child(
                        &root,
                        if upgrade == CV {
                            "profile-order-blocked-cv"
                        } else {
                            "profile-order-blocked-letter"
                        },
                    );
                    succeeded(result);
                    assert_eq!(catalogue(&root), Catalogue::Legacy);
                    first.release();
                    succeeded(child(&root, upgrade));
                } else {
                    let first = PausedChild::start(&root, upgrade, "bound-order-commit");
                    succeeded(child(&root, "profile-order-held"));
                    first.release();
                    assert!(matches!(
                        start(&root, &detached),
                        AdmissionResult::Refused { .. }
                    ));
                    assert!(!root.join(crate::contract::INSPECTION_LOCK_FILE).exists());
                    assert!(
                        !root
                            .join(crate::contract::INSPECTION_SNAPSHOT_FILE)
                            .exists()
                    );
                }
                let expected = if upgrade == CV {
                    Catalogue::CvDraft
                } else {
                    Catalogue::Authored
                };
                assert_eq!(catalogue(&root), expected);
                succeeded(child(&root, "profile-order-cold-receipt"));
                succeeded(child(&root, "profile-order-cold-history"));
                let observations: Vec<Value> = fs::read_dir(temp.path())
                    .unwrap()
                    .map(|path| path.unwrap().path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
                    .map(|path| serde_json::from_slice(&fs::read(path).unwrap()).unwrap())
                    .collect();
                assert_eq!(observations.len(), if inspection_first { 5 } else { 4 });
                let pids: std::collections::BTreeSet<_> = observations
                    .iter()
                    .map(|record| record["pid"].as_u64().unwrap())
                    .collect();
                assert_eq!(pids.len(), observations.len());
                let dir = fs::metadata(&root).unwrap();
                assert!(
                    observations
                        .iter()
                        .all(|record| record["rootIdentity"] == json!([dir.dev(), dir.ino()]))
                );
                println!(
                    "{}",
                    json!({"upgrade":upgrade, "inspectionFirst":inspection_first, "detachedStartOnV1":detached_on_v1, "children":observations})
                );
            }
        }
    });
}
