//! Guarded native proof of a historical CV saved while reviewed Materials was still on v1.
#![cfg(test)]

use super::*;
use crate::{
    saved_cv_inspection::{contract::SavedBinding, native_custody::CustodyUnavailable},
    store_file::{StoreFile, Witness},
};
#[cfg(target_os = "linux")]
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub(super) mod original;
#[cfg(unix)]
use crate::{
    career_documents::{DocumentMember, DocumentOrigin},
    saved_cv_inspection::{
        contract::{
            FileFormat, FileInterpretation, LegacyProof, OfficialObservation, Opportunity,
            OpportunityContext, ReviewKey, SavedLineage, VerifiedSavedVersion,
        },
        native_custody::{FirstInspectionAuthority, InspectionProfile, NativeInspectionCustody},
    },
    vacancy_assessment::matching::ObservationVersion,
};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LegacySaveProof {
    binding: SavedBinding,
    materials: Witness,
    token: Uuid,
    adoption_id: Uuid,
    adoption_digest: String,
}

impl LegacySaveProof {
    pub(crate) fn binding(&self) -> &SavedBinding {
        &self.binding
    }
    pub(crate) fn materials(&self) -> Witness {
        self.materials
    }
}

#[cfg(unix)]
pub(crate) struct HistoricalInspection {
    pub(crate) file: VerifiedSavedVersion,
    pub(crate) custody: NativeInspectionCustody,
}

/// Held only by the fresh, authorized Start. Never serialize review bytes into custody.
#[cfg(target_os = "linux")]
pub(crate) struct OriginalMaterials {
    stored: Stored,
    goal: Uuid,
    review: Operation,
    document: StoredDocument,
}

/// Resolve the same original review and confirmed file from either local receipt or scoped
/// History. These arguments come from their existing native readers at the call site.
#[derive(Clone, Copy)]
pub(crate) struct LegacyEntry<'a> {
    pub(crate) goal: Uuid,
    pub(crate) review: &'a Operation,
    pub(crate) document: &'a StoredDocument,
}

/// Hold the profile before collecting the original evidence. All source guards are
/// released by resolve before submit enters custody. A detached supplier cannot start.
#[cfg(unix)]
pub(crate) fn with_still_v1_admission<T>(
    profile: &InspectionProfile,
    authority: Option<&FirstInspectionAuthority>,
    entry: LegacyEntry<'_>,
    submit: impl FnOnce(HistoricalInspection) -> T,
) -> Result<T, CustodyUnavailable> {
    let order = authority.ok_or(CustodyUnavailable)?.enter(profile)?;
    let (file, proof, stored) = resolve(profile.root(), entry, true)?;
    #[cfg(target_os = "linux")]
    let original = Arc::new(OriginalMaterials {
        stored,
        goal: entry.goal,
        review: entry.review.clone(),
        document: entry.document.clone(),
    });
    #[cfg(not(target_os = "linux"))]
    let _ = stored;
    let custody = profile.for_still_v1_save(
        &file,
        proof,
        &order,
        #[cfg(target_os = "linux")]
        &original,
    )?;
    Ok(submit(HistoricalInspection { file, custody }))
}

/// An upgraded record is legible as a prior v1 inspection only with independently retained
/// provider evidence. The source recheck and the ledger reads release their guards separately.
#[cfg(unix)]
pub(crate) fn recover_recorded_v1(
    profile: &InspectionProfile,
    entry: LegacyEntry<'_>,
) -> Result<HistoricalInspection, CustodyUnavailable> {
    let review = review_key(entry.review);
    let proof = profile.recorded_legacy(&entry.document.file_version_id, &review)?;
    let (file, source, _) = resolve(profile.root(), entry, false)?;
    if proof != source {
        return Err(CustodyUnavailable);
    }
    let custody = profile.for_recorded_v1_save(&file)?;
    Ok(HistoricalInspection { file, custody })
}

#[cfg(unix)]
fn resolve(
    root: &Path,
    entry: LegacyEntry<'_>,
    still_v1: bool,
) -> Result<(VerifiedSavedVersion, LegacySaveProof, Stored), CustodyUnavailable> {
    let (stored, witness) = exact_material(root, entry, still_v1)?;
    let request = &stored.draft.request;
    let selection = &request.selection;
    let Scope::Panta { goal, context } = request.scope().map_err(|_| CustodyUnavailable)? else {
        return Err(CustodyUnavailable);
    };
    if goal != entry.goal || request.kind != Kind::Cv || !stored.save_attempted {
        return Err(CustodyUnavailable);
    }
    let publication: ObservationVersion =
        serde_json::from_value(stored.draft.eligibility["observationRevision"].clone())
            .map_err(|_| CustodyUnavailable)?;
    let source = &stored.draft.source;
    let official = source.official_source.as_ref().ok_or(CustodyUnavailable)?;
    if source.goal_id != selection.goal_id
        || source.vacancy_id != selection.vacancy_id
        || source.posting_index != selection.posting_index
        || crate::assessment_store::evidence_revision(source).map_err(|_| CustodyUnavailable)?
            != selection.revision
        || official.authority != publication.identity.authority
        || official.tenant != publication.identity.tenant
        || official.posting_id != publication.identity.posting_id
        || official.verification_id != publication.verification_id
        || official.response_sha256 != publication.response_sha256
        || official.content_sha256 != publication.content_sha256
        || official.text_sha256 != publication.text_sha256
    {
        return Err(CustodyUnavailable);
    }
    let adoption = crate::campaign::read_historical_adoption(
        root,
        context,
        request.assessment_id,
        selection,
        &publication,
        &stored.draft.eligibility,
    )
    .map_err(|_| CustodyUnavailable)?;
    let document = saved_document(root, entry.review, &stored)
        .map_err(|_| CustodyUnavailable)?
        .ok_or(CustodyUnavailable)?;
    if &document != entry.document {
        return Err(CustodyUnavailable);
    }
    let member = DocumentMember {
        file_version_id: document.file_version_id.clone(),
        filename: document.filename.clone(),
        content_digest: document.content_digest.clone(),
    };
    let reads = DocumentStore::new(root)
        .read_verified_members(&[member])
        .map_err(|_| CustodyUnavailable)?;
    let [retained] = reads.as_slice() else {
        return Err(CustodyUnavailable);
    };
    let key = review_key(entry.review);
    if retained.origin
        != (DocumentOrigin::Generated {
            review_operation: key.operation_id.clone(),
            review_digest: key.review_digest.clone(),
        })
    {
        return Err(CustodyUnavailable);
    }
    let binding = SavedBinding {
        opportunity: Opportunity {
            goal_id: selection.goal_id.clone(),
            context: OpportunityContext::Panta {
                panta_context_id: context.to_string(),
            },
            assessment_id: request.assessment_id.to_string(),
            vacancy_id: selection.vacancy_id.clone(),
            posting_index: selection
                .posting_index
                .map(u32::try_from)
                .transpose()
                .map_err(|_| CustodyUnavailable)?,
            selection_revision: selection.revision.clone(),
            observation: OfficialObservation {
                authority: publication.identity.authority,
                tenant: publication.identity.tenant,
                posting_id: publication.identity.posting_id,
                verification_id: publication.verification_id.to_string(),
                response_sha256: publication.response_sha256,
                content_sha256: publication.content_sha256,
                text_sha256: publication.text_sha256,
            },
        },
        review: key.clone(),
        generated_origin: key,
        file_version_id: document.file_version_id,
        filename: document.filename,
        format: FileFormat::Docx,
        interpretation: FileInterpretation::Document,
        byte_length: u64::from(document.byte_length),
        content_digest: document.content_digest,
        lineage: SavedLineage::Legacy {
            proof: LegacyProof::SavedUnderV1,
        },
    };
    let file = VerifiedSavedVersion::from_custody(binding.clone(), &stored.bytes, &retained.bytes)
        .ok_or(CustodyUnavailable)?;
    let proof = LegacySaveProof {
        binding,
        materials: witness.witness().map_err(|_| CustodyUnavailable)?,
        token: Uuid::parse_str(&stored.token).map_err(|_| CustodyUnavailable)?,
        adoption_id: adoption.id,
        adoption_digest: adoption.request_digest,
    };
    if still_v1 {
        // Rejoin the full saved record and original Materials file after the other source
        // reads. A matching reread alone cannot establish chronology through first admission.
        let (original, current) = exact_material(root, entry, true)?;
        if current.witness().map_err(|_| CustodyUnavailable)? != proof.materials
            || original != stored
        {
            return Err(CustodyUnavailable);
        }
    }
    Ok((file, proof, stored))
}

fn exact_material(
    root: &Path,
    entry: LegacyEntry<'_>,
    still_v1: bool,
) -> Result<(Stored, StoreFile), CustodyUnavailable> {
    let (mut db, witness) =
        career_document_db::open_initialized_read(root, FILE).map_err(|_| CustodyUnavailable)?;
    let tx = db.transaction().map_err(|_| CustodyUnavailable)?;
    let stored = material_in_snapshot(&tx, entry, still_v1)?;
    career_document_db::check_read_snapshot(&witness, root, FILE)
        .map_err(|_| CustodyUnavailable)?;
    tx.commit().map_err(|_| CustodyUnavailable)?;
    career_document_db::check_read_snapshot(&witness, root, FILE)
        .map_err(|_| CustodyUnavailable)?;
    Ok((stored, witness))
}

/// The caller owns the connection and transaction. Reuse its catalogue and original
/// review row without opening Materials again or taking another application store lock.
fn material_in_snapshot(
    db: &rusqlite::Connection,
    entry: LegacyEntry<'_>,
    still_v1: bool,
) -> Result<Stored, CustodyUnavailable> {
    #[cfg(all(test, target_os = "linux"))]
    crate::career_document_db::tests::reservation_probe::observed("borrowed snapshot");
    let catalogue = storage_schema::recognize(db).map_err(|_| CustodyUnavailable)?;
    if still_v1 && catalogue != storage_schema::Catalogue::Legacy {
        return Err(CustodyUnavailable);
    }
    let stored = lookup_in(db, entry.review)
        .map_err(|_| CustodyUnavailable)?
        .ok_or(CustodyUnavailable)?;
    if stored.draft.request.selection.goal_id != entry.goal.to_string() {
        return Err(CustodyUnavailable);
    }
    Ok(stored)
}

#[cfg(unix)]
fn review_key(review: &Operation) -> ReviewKey {
    ReviewKey {
        operation_id: review.operation_id.to_string(),
        review_digest: review.review_digest.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign_materials::standalone_letter::tests::{letter_fixture, store_bytes};

    #[cfg(target_os = "linux")]
    #[test]
    fn original_reservation_survives_an_ordinary_read_and_holds_on_kernel_lock_loss() {
        crate::career_document_db::tests::reservation_probe::isolated(
            concat!(
                "campaign_materials::historical_inspection::tests::",
                "original_reservation_survives_an_ordinary_read_and_holds_on_kernel_lock_loss"
            ),
            &[
                "crossed version refused",
                "callback entered",
                "blocked",
                "managed read intact",
                "blocked",
                "released",
                "lock lost",
                "uncertain with unchanged stores",
            ],
            check_reservation_loss,
        );
    }

    #[cfg(target_os = "linux")]
    fn check_reservation_loss() {
        use crate::career_document_db::tests::reservation_probe::record;
        use crate::{
            career_document_db::tests::assert_writer_reservation,
            saved_cv_inspection::contract::ReservationResult,
        };
        tauri::async_runtime::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let fixture = letter_fixture(root, true).await;
            let reviews = Reviews::default();
            reviews.present(root, &fixture.cv).unwrap();
            let document = reviews.save(root, &fixture.cv).unwrap();
            let entry = LegacyEntry {
                goal: Uuid::parse_str(&fixture.request.selection.goal_id).unwrap(),
                review: &fixture.cv,
                document: &document,
            };
            let (_, proof, stored) = resolve(root, entry, true).unwrap();
            let original = OriginalMaterials {
                stored,
                goal: entry.goal,
                review: fixture.cv.clone(),
                document: document.clone(),
            };
            let before = store_bytes(root);
            let file = root.join(FILE);
            let mut crossed = proof.clone();
            crossed.binding.file_version_id = Uuid::new_v4().to_string();
            assert_eq!(
                original.reserve(root, &crossed, |_| panic!(
                    "crossed version reached custody"
                )),
                ReservationResult::Refused
            );
            record("crossed version refused");
            let mut entered = false;
            let result = original.reserve(root, &proof, |intact| {
                entered = true;
                record("callback entered");
                assert_writer_reservation(&file, true);
                let (read, witness) = exact_material(root, entry, true).unwrap();
                assert!(read == original.stored);
                assert_eq!(witness.witness().unwrap(), proof.materials());
                assert!(intact());
                record("managed read intact");
                assert_writer_reservation(&file, true);
                // A raw close, unlike SQLite's managed reader, forfeits the process lock.
                drop(std::fs::File::open(&file).unwrap());
                assert_writer_reservation(&file, false);
                assert!(!intact());
                record("lock lost");
                ReservationResult::Confirmed
            });
            assert!(entered, "The original reservation callback did not run");
            assert_eq!(result, ReservationResult::Uncertain);
            assert_eq!(store_bytes(root), before);
            record("uncertain with unchanged stores");
        });
    }

    #[test]
    fn original_cv_read_uses_the_callers_materials_transaction_and_preserves_the_saved_profile() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let fixture = letter_fixture(root, true).await;
            let reviews = Reviews::default();
            reviews.present(root, &fixture.cv).unwrap();
            let document = reviews.save(root, &fixture.cv).unwrap();
            let entry = LegacyEntry {
                goal: Uuid::parse_str(&fixture.request.selection.goal_id).unwrap(),
                review: &fixture.cv,
                document: &document,
            };
            let (initial, _) = exact_material(root, entry, true).unwrap();
            let before = store_bytes(root);

            // Exercise the borrowed read only. The inspection provider has no role
            // in this transaction and the caller rolls it back without changing data.
            let mut bound =
                career_document_db::open_existing_writer(root, FILE, StoreKind::Materials)
                    .unwrap()
                    .unwrap();
            let tx = bound
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            assert!(material_in_snapshot(&tx, entry, true).unwrap() == initial);
            let other_goal = LegacyEntry {
                goal: Uuid::new_v4(),
                ..entry
            };
            assert!(material_in_snapshot(&tx, other_goal, true).is_err());
            assert_eq!(tx.total_changes(), 0);
            tx.rollback().unwrap();
            bound.recheck().unwrap();
            drop(bound);

            assert_eq!(
                reviews.check(root, &fixture.cv).unwrap().as_ref(),
                Some(entry.document)
            );
            assert_eq!(store_bytes(root), before);
        });
    }
}
