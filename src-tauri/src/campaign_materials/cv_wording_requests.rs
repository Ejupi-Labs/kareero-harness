//! Native review, admission and exact readback for one authored CV paragraph.
use super::{
    DraftBinding, Error, METADATA_LIMIT, Operation, PreparedRevision, RetainedDraft, Revision,
    decode_record, digest_text, encode, key, read, storage_schema, validate_operation,
    verified_draft, verified_material, write_with_commit,
};
use crate::campaign_materials::cv_wording::{
    ConfirmedParagraph, ParagraphAnchor, revise_occurrence,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    pub(crate) binding: DraftBinding,
    pub(crate) request_id: Uuid,
    pub(crate) parent: Operation,
    pub(crate) target: ParagraphAnchor,
    pub(crate) proposed: String,
}

impl ReviewInput {
    fn validate(&self) -> Result<(), Error> {
        self.binding.validate_request(self.request_id)?;
        validate_operation(&self.parent)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewedWording {
    pub(crate) request: ReviewInput,
    pub(crate) root: Operation,
    pub(crate) source: ConfirmedParagraph,
    pub(crate) actor: String,
    pub(crate) candidate: Operation,
    pub(crate) content_digest: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    pub(crate) wording: ReviewedWording,
    pub(crate) review_digest: String,
}

#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StageInput {
    pub(crate) request: ReviewInput,
    pub(crate) review_digest: String,
    pub(crate) accuracy_confirmed: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReceiptInput {
    pub(crate) binding: DraftBinding,
    pub(crate) request_id: Uuid,
    pub(crate) review_digest: String,
}

impl ReceiptInput {
    fn validate(&self) -> Result<(), Error> {
        self.binding.validate_request(self.request_id)?;
        digest_text(&self.review_digest)
            .then_some(())
            .ok_or(Error::InvalidRequest)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Outcome {
    Pending,
    Committed { revision: Operation },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Receipt {
    pub(crate) wording: ReviewedWording,
    pub(crate) review_digest: String,
    pub(crate) accuracy_confirmed: bool,
    pub(crate) outcome: Outcome,
}

pub(in crate::campaign_materials) fn reject_admitted_key(
    db: &Connection,
    request: Uuid,
) -> Result<(), Error> {
    let catalogue = storage_schema::recognize(db)?;
    // A request which sets contact details gives its ID to the revision it saves.
    if catalogue.has_cv_drafts()
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_order_saves WHERE request=?1)",
                [request.to_string()],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|_| Error::StoreUnavailable)?
    {
        return Err(Error::RequestConflict);
    }
    if catalogue.has_cv_wording()
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM cv_wording_saves WHERE request=?1)",
                [request.to_string()],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|_| Error::StoreUnavailable)?
    {
        return Err(Error::RequestConflict);
    }
    Ok(())
}

pub(super) fn unused_request(db: &Connection, request: Uuid) -> Result<(), Error> {
    if db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM cv_order_saves WHERE request=?1)
             OR EXISTS(SELECT 1 FROM material_reviews WHERE operation=?1)",
            [request.to_string()],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|_| Error::StoreUnavailable)?
    {
        return Err(Error::RequestConflict);
    }
    Ok(())
}

fn original_material(
    db: &Connection,
    draft: &RetainedDraft,
) -> Result<(Operation, super::Draft), Error> {
    let root = draft
        .revision(db, draft.root)?
        .ok_or(Error::StoreUnavailable)?;
    let material = verified_material(db, &draft.scope, &root)?;
    if material.draft.authored_wording.is_some() || material.draft.section_membership.is_some() {
        return Err(Error::StoreUnavailable);
    }
    Ok((root.operation, material.draft))
}

fn prepare(
    request: &ReviewInput,
    (root, original): (&Operation, &super::Draft),
    parent: &Revision,
    actual: &super::Draft,
) -> Result<(ReviewedWording, PreparedRevision), Error> {
    let revise = |draft| {
        revise_occurrence(
            draft,
            request.binding.draft_id,
            root,
            &request.target,
            &request.proposed,
        )
    };
    let (source, mut candidate) = if let Some(membership) = &actual.section_membership {
        if !actual.facts.iter().any(|fact| {
            fact.id == request.target.fact_id && fact.revision == request.target.fact_revision
        }) {
            return Err(Error::StaleEvidence);
        }
        // The overlay is rooted in the full source. Edit one visible occurrence
        // there, then project only the parent's included sections into the CV.
        let mut complete = original.clone();
        if let Some(words) = &actual.authored_wording {
            complete = words.apply(complete)?;
        }
        let (source, edited) = revise(&complete)?;
        let projected = membership.project(
            original,
            request.request_id,
            edited.authored_wording.as_ref(),
            actual.contact_details.as_ref(),
        )?;
        (source, projected)
    } else {
        revise(actual)?
    };
    candidate.request.operation_id = Some(request.request_id);
    let prepared = PreparedRevision::new(candidate, parent)?;
    let wording = ReviewedWording {
        request: request.clone(),
        root: root.clone(),
        source,
        actor: prepared.revision.author.clone(),
        candidate: prepared.revision.operation.clone(),
        content_digest: prepared.content_digest.clone(),
    };
    Ok((wording, prepared))
}

/// Whether a recorded request is the one which was prepared. The record holds
/// the digest of the file as it was written then, which today's writer does not
/// give on every system. The saved file of a finished request is compared by
/// what it holds and proven by that digest.
fn is_recorded_as(
    (mut expected, prepared): (ReviewedWording, PreparedRevision),
    recorded: &ReviewedWording,
) -> Result<bool, Error> {
    expected.candidate.review_digest = prepared.review_digest_over(&recorded.content_digest)?;
    expected.content_digest.clone_from(&recorded.content_digest);
    Ok(expected == *recorded)
}

fn recorded_receipt(
    db: &Connection,
    binding: &DraftBinding,
    request_id: Uuid,
    expected_digest: Option<&str>,
) -> Result<Option<Receipt>, Error> {
    if !storage_schema::recognize(db)?.has_cv_wording() {
        return Ok(None);
    }
    let raw: Option<(String, Option<String>, String, Option<String>)> = db
        .query_row(
            "SELECT draft, CASE WHEN length(CAST(record AS BLOB)) <= ?2 THEN record END,
                review_digest, CASE WHEN length(CAST(outcome AS BLOB)) <= ?2 THEN outcome END
         FROM cv_wording_saves WHERE request=?1",
            params![request_id.to_string(), METADATA_LIMIT],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some((owner, raw_wording, review_digest, raw_outcome)) = raw else {
        return Ok(None);
    };
    let (Some(raw_wording), Some(raw_outcome)) = (raw_wording, raw_outcome) else {
        return Err(Error::StoreUnavailable);
    };
    if owner != binding.draft_id.to_string()
        || expected_digest.is_some_and(|digest| digest != review_digest)
    {
        return Err(Error::RequestConflict);
    }
    let wording: ReviewedWording = decode_record(&raw_wording)?;
    if &wording.request.binding != binding
        || wording.request.request_id != request_id
        || key(&wording)? != review_digest
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(Receipt {
        wording,
        review_digest,
        accuracy_confirmed: true,
        outcome: decode_record(&raw_outcome)?,
    }))
}

// The membership walk already owns the exact parent material. Rebuild this
// single transition without recursively reading the entire draft ancestry.
pub(super) fn verify_membership_edit(
    db: &Connection,
    binding: &DraftBinding,
    original: (&Operation, &super::Draft),
    parent: &Revision,
    previous: &super::Draft,
    current: &Operation,
) -> Result<(), Error> {
    let receipt = recorded_receipt(db, binding, current.operation_id, None)
        .map_err(|_| Error::StoreUnavailable)?
        .ok_or(Error::StoreUnavailable)?;
    let request = &receipt.wording.request;
    if request.parent != parent.operation
        || !matches!(receipt.outcome, Outcome::Committed { revision } if revision == *current)
        || receipt.wording.candidate != *current
        || !is_recorded_as(
            prepare(request, original, parent, previous)?,
            &receipt.wording,
        )?
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}

fn read_exact(db: &Connection, input: &ReceiptInput) -> Result<Option<Receipt>, Error> {
    let Some(receipt) = recorded_receipt(
        db,
        &input.binding,
        input.request_id,
        Some(&input.review_digest),
    )?
    else {
        return Ok(None);
    };
    let wording = &receipt.wording;
    let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
    let parent = draft.exact_revision(db, &wording.request.parent)?;
    let parent_material = verified_material(db, &draft.scope, &parent)?;
    let (root, original) = original_material(db, &draft)?;
    let prepared = prepare(
        &wording.request,
        (&root, &original),
        &parent,
        &parent_material.draft,
    )?;
    if !is_recorded_as(prepared, wording)? {
        return Err(Error::StoreUnavailable);
    }
    match &receipt.outcome {
        Outcome::Pending => {
            let candidate_exists = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM cv_draft_revisions WHERE operation=?1)
                     OR EXISTS(SELECT 1 FROM material_reviews WHERE operation=?1)",
                    [wording.candidate.operation_id.to_string()],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(|_| Error::StoreUnavailable)?;
            if candidate_exists {
                return Err(Error::StoreUnavailable);
            }
        }
        Outcome::Committed { revision } => {
            if *revision != wording.candidate {
                return Err(Error::StoreUnavailable);
            }
            let child = draft.exact_revision(db, revision)?;
            let stored = verified_material(db, &draft.scope, &child)?;
            if child.parent.as_ref() != Some(&wording.request.parent)
                || stored.draft.authored_wording.is_none()
                || stored.digest != wording.content_digest
            {
                return Err(Error::StoreUnavailable);
            }
        }
    }
    Ok(Some(receipt))
}

fn current_input(
    db: &Connection,
    request: &ReviewInput,
) -> Result<(RetainedDraft, Revision), Error> {
    let draft = RetainedDraft::exact(db, &request.binding.scope, request.binding.draft_id)?;
    let parent = draft.head(db)?;
    if parent.operation != request.parent {
        return Err(Error::StaleParent);
    }
    Ok((draft, parent))
}

fn with_current<T>(
    root: &Path,
    input: &ReviewInput,
    action: impl FnOnce(ReviewedWording, PreparedRevision, i64) -> Result<T, Error>,
) -> Result<T, Error> {
    let ((root_key, original), parent, material) = read(root, |db| {
        let (draft, parent) = current_input(db, input)?;
        let material = verified_material(db, &draft.scope, &parent)?;
        Ok((original_material(db, &draft)?, parent, material))
    })?
    .ok_or(Error::ReviewUnavailable)?;
    #[cfg(test)]
    super::tests::pause_at(root, "wording-before-current-source");
    let authority = if material.draft.section_membership.is_some() {
        &original
    } else {
        &material.draft
    };
    verified_draft(
        root,
        &input.binding.scope,
        authority,
        |_, _, _, expires_at| {
            let (wording, prepared) =
                prepare(input, (&root_key, &original), &parent, &material.draft)?;
            action(wording, prepared, expires_at)
        },
    )
}

pub(crate) fn review(root: &Path, input: ReviewInput) -> Result<Review, Error> {
    input.validate()?;
    with_current(root, &input, |wording, _, expires_at| {
        super::require_current_authority(expires_at, crate::campaign::now())?;
        let review_digest = key(&wording)?;
        Ok(Review {
            wording,
            review_digest,
        })
    })
}

pub(crate) fn check(root: &Path, input: &ReceiptInput) -> Result<Option<Receipt>, Error> {
    input.validate()?;
    Ok(read(root, |db| read_exact(db, input))?.flatten())
}

/// Reopen an exact receipt chosen by the native draft, never by renderer text.
pub(crate) fn latest(root: &Path, binding: DraftBinding) -> Result<Option<Receipt>, Error> {
    binding.scope.validate()?;
    if !super::valid_id(binding.draft_id) {
        return Err(Error::InvalidRequest);
    }
    Ok(read(root, |db| {
        RetainedDraft::exact(db, &binding.scope, binding.draft_id)?;
        if !storage_schema::recognize(db)?.has_cv_wording() {
            return Ok(None);
        }
        let key: Option<(String, String)> = db.query_row(
            "SELECT request,review_digest FROM cv_wording_saves WHERE draft=?1 ORDER BY rowid DESC LIMIT 1",
            [binding.draft_id.to_string()], |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional().map_err(|_| Error::StoreUnavailable)?;
        let Some((request, review_digest)) = key else { return Ok(None) };
        let request_id = Uuid::parse_str(&request).map_err(|_| Error::StoreUnavailable)?;
        let exact = ReceiptInput { binding, request_id, review_digest };
        exact.validate().map_err(|_| Error::StoreUnavailable)?;
        read_exact(db, &exact)
    })?.flatten())
}

pub(crate) fn stage(root: &Path, input: StageInput) -> Result<Receipt, Error> {
    stage_at_commit(root, input, crate::campaign::now)
}

pub(in crate::campaign_materials) fn stage_at_commit(
    root: &Path,
    input: StageInput,
    clock: impl FnOnce() -> i64,
) -> Result<Receipt, Error> {
    input.request.validate()?;
    if !input.accuracy_confirmed || !digest_text(&input.review_digest) {
        return Err(Error::InvalidRequest);
    }
    let lookup = ReceiptInput {
        binding: input.request.binding.clone(),
        request_id: input.request.request_id,
        review_digest: input.review_digest.clone(),
    };
    let same_original = |receipt: Receipt| {
        if receipt.wording.request != input.request {
            Err(Error::RequestConflict)
        } else {
            Ok(receipt)
        }
    };
    if let Some(existing) = check(root, &lookup)? {
        return same_original(existing);
    }
    #[cfg(test)]
    super::tests::pause_at(root, "wording-stage-after-absent");
    let result = with_current(root, &input.request, |wording, _, expires_at| {
        if key(&wording)? != input.review_digest {
            return Err(Error::RequestConflict);
        }
        write_with_commit(
            root,
            &super::MaterialsWrite::ExistingDraft,
            |db| {
                if let Some(existing) = read_exact(db, &lookup)? {
                    return Ok((same_original(existing)?, None));
                }
                let (draft, parent) = current_input(db, &input.request)?;
                if original_material(db, &draft)?.0 != wording.root {
                    return Err(Error::StaleEvidence);
                }
                verified_material(db, &draft.scope, &parent)?;
                unused_request(db, lookup.request_id)?;
                crate::campaign_materials::letter_draft::file_claims::require_unused_request(
                    db,
                    lookup.request_id,
                )?;
                let record = encode(&wording)?;
                if record.len() > METADATA_LIMIT as usize {
                    return Err(Error::InvalidRequest);
                }
                storage_schema::enable_authored_drafts(db)?;
                db.execute(
                    "INSERT INTO cv_wording_saves VALUES(?,?,?,?,?)",
                    params![
                        lookup.request_id.to_string(),
                        draft.id.to_string(),
                        input.review_digest,
                        record,
                        encode(&Outcome::Pending)?,
                    ],
                )
                .map_err(|_| Error::StoreUnavailable)?;
                Ok((
                    Receipt {
                        wording,
                        review_digest: input.review_digest.clone(),
                        accuracy_confirmed: true,
                        outcome: Outcome::Pending,
                    },
                    Some(expires_at),
                ))
            },
            clock,
        )
    });
    recover_exact(root, &lookup, result, Replay::Admission).and_then(same_original)
}

pub(crate) fn commit(root: &Path, input: ReceiptInput) -> Result<Receipt, Error> {
    let admitted = check(root, &input)?.ok_or(Error::ReviewUnavailable)?;
    if admitted.outcome != Outcome::Pending {
        return Ok(admitted);
    }
    let result = with_current(
        root,
        &admitted.wording.request,
        |wording, prepared, expires_at| {
            if wording != admitted.wording {
                return Err(Error::StaleEvidence);
            }
            write_with_commit(
                root,
                &super::MaterialsWrite::ExistingDraft,
                |db| {
                    let mut receipt = read_exact(db, &input)?.ok_or(Error::ReviewUnavailable)?;
                    if receipt.outcome != Outcome::Pending {
                        return Ok((receipt, None));
                    }
                    let (draft, parent) = current_input(db, &wording.request)?;
                    if receipt != admitted || original_material(db, &draft)?.0 != wording.root {
                        return Err(Error::StaleEvidence);
                    }
                    verified_material(db, &draft.scope, &parent)?;
                    let revision = prepared.append(db, &draft)?;
                    receipt.outcome = Outcome::Committed {
                        revision: revision.operation,
                    };
                    let updated = db.execute(
                "UPDATE cv_wording_saves SET outcome=?1 WHERE request=?2 AND draft=?3 AND review_digest=?4 AND outcome=?5",
                params![encode(&receipt.outcome)?, input.request_id.to_string(), draft.id.to_string(),
                        input.review_digest, encode(&Outcome::Pending)?],
            ).map_err(|_| Error::StoreUnavailable)?;
                    if updated != 1 {
                        return Err(Error::StoreUnavailable);
                    }
                    Ok((receipt, Some(expires_at)))
                },
                crate::campaign::now,
            )
        },
    );
    recover_exact(root, &input, result, Replay::Settlement)
}

enum Replay {
    Admission,
    Settlement,
}

fn recover_exact(
    root: &Path,
    input: &ReceiptInput,
    result: Result<Receipt, Error>,
    replay: Replay,
) -> Result<Receipt, Error> {
    // A racing original may finish admission or settlement before the live guard.
    if matches!(
        result,
        Err(Error::WriteOutcomeUnknown
            | Error::StaleParent
            | Error::StaleEvidence
            | Error::GoalUnavailable
            | Error::StoreUnavailable
            | Error::ReviewUnavailable)
    ) {
        match check(root, input) {
            Ok(Some(receipt))
                if matches!(replay, Replay::Admission) || receipt.outcome != Outcome::Pending =>
            {
                return Ok(receipt);
            }
            Err(Error::RequestConflict) => return Err(Error::RequestConflict),
            _ => {}
        }
    }
    result
}
