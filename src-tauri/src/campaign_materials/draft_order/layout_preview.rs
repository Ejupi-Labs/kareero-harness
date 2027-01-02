//! Passive, in-memory composition from the exact current retained CV head.
use super::{
    Draft, DraftBinding, Error, ExportInput, FactReference, METADATA_LIMIT, Operation,
    RetainedDraft, Revision, SaveOutcome, StageInput, confirmed_file_claim, current_export,
    decode_record, encode, export_material, permutation, read, require_current_authority,
    storage_schema, validate_operation, verified_material, with_export_source, wording,
};
use crate::{
    campaign_materials::{DraftParagraph, required_option, saved_document},
    contact_details::DocumentDetails,
    packet_export::graphical_cv::{ColumnWidths, compose_retained, header_with_details},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Profile {
    TwoColumnsV1,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Layout {
    profile: Profile,
    widths: ColumnWidths,
    #[serde(deserialize_with = "required_option")]
    start_next: Option<FactReference>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Input {
    binding: DraftBinding,
    root: Operation,
    revision: Operation,
    layout: Layout,
}

impl Input {
    pub(crate) fn parse(value: &Value) -> Result<Self, Error> {
        encode(value)?;
        let input = Self::deserialize(value).map_err(|_| Error::InvalidRequest)?;
        // Serde supports positional struct encoding and alternate UUID spellings.
        // Accept only the named, canonical representation of the retained binding.
        if serde_json::to_value(&input).map_err(|_| Error::InvalidRequest)? != *value {
            return Err(Error::InvalidRequest);
        }
        input.validate()?;
        Ok(input)
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        self.binding.validate_request(self.revision.operation_id)?;
        validate_operation(&self.root)?;
        validate_operation(&self.revision)?;
        if self
            .layout
            .start_next
            .as_ref()
            .is_some_and(|fact| !fact.is_valid())
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }

    pub(super) fn goal_id(&self) -> Result<uuid::Uuid, Error> {
        uuid::Uuid::parse_str(&self.binding.scope.context.selection.goal_id)
            .map_err(|_| Error::InvalidRequest)
    }

    pub(super) fn widths(&self) -> ColumnWidths {
        self.layout.widths
    }

    pub(super) fn start_next(&self) -> Option<&FactReference> {
        self.layout.start_next.as_ref()
    }

    pub(super) fn document(&self) -> (&DraftBinding, &Operation) {
        (&self.binding, &self.root)
    }
    pub(super) fn draft_id(&self) -> uuid::Uuid {
        self.binding.draft_id
    }

    fn export(&self) -> ExportInput {
        ExportInput {
            scope: self.binding.scope.clone(),
            draft_id: self.binding.draft_id,
            revision: self.revision.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    binding: DraftBinding,
    root: Operation,
    revision: Operation,
    layout: Layout,
    paragraphs: Vec<DraftParagraph>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_details: Option<DocumentDetails>,
    byte_length: u32,
    content_digest: String,
}

fn exact_lineage(db: &Connection, draft: &RetainedDraft, input: &Input) -> Result<Revision, Error> {
    let root = draft.exact_revision(db, &input.root)?;
    if root.ordinal != 1 || draft.root != input.root.operation_id {
        return Err(Error::ReviewUnavailable);
    }
    let head = draft.exact_revision(db, &input.revision)?;
    let mut revision = head.clone();
    while let Some(parent) = &revision.parent {
        let previous = draft.exact_revision(db, parent)?;
        if revision.section_membership_digest.is_none()
            && !permutation(&revision.order, &previous.order)
        {
            return Err(Error::StoreUnavailable);
        }
        // The current membership decoder has already verified the continuous
        // membership ancestry. Verify any earlier ordinary or authored material too.
        if previous.section_membership_digest.is_none() {
            verified_material(db, &draft.scope, &previous)?;
        }
        revision = previous;
    }
    if revision != root {
        return Err(Error::StoreUnavailable);
    }
    Ok(head)
}

/// Refuses while a request of this draft can still be saved. A pending request
/// whose expected revision is no longer the saved head never can be, so it is
/// not waited for.
fn settled<O: DeserializeOwned, R: DeserializeOwned>(
    db: &Connection,
    query: &str,
    draft: &RetainedDraft,
    pending: impl Fn(O) -> bool,
    overtaken: impl Fn(R) -> bool,
) -> Result<(), Error> {
    let mut statement = db.prepare(query).map_err(|_| Error::StoreUnavailable)?;
    let rows = statement
        .query_map(params![draft.id.to_string(), METADATA_LIMIT], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
            ))
        })
        .map_err(|_| Error::StoreUnavailable)?;
    for row in rows {
        let (outcome, record) = row.map_err(|_| Error::StoreUnavailable)?;
        let outcome = outcome.ok_or(Error::StoreUnavailable)?;
        // A request which cannot be read may still be saved.
        if pending(decode_record(&outcome)?)
            && !record
                .and_then(|record| decode_record(&record).ok())
                .is_some_and(&overtaken)
        {
            return Err(Error::ReviewUnavailable);
        }
    }
    Ok(())
}

fn require_settled(db: &Connection, draft: &RetainedDraft, head: &Operation) -> Result<(), Error> {
    settled(
        db,
        "SELECT CASE WHEN length(CAST(outcome AS BLOB))<=?2 THEN outcome END,
                CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END
         FROM cv_order_saves WHERE draft=?1",
        draft,
        |outcome: SaveOutcome| outcome == SaveOutcome::Pending,
        |request: StageInput| request.parent != *head,
    )?;
    if storage_schema::recognize(db)?.has_cv_wording() {
        settled(
            db,
            "SELECT CASE WHEN length(CAST(outcome AS BLOB))<=?2 THEN outcome END,
                    CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END
             FROM cv_wording_saves WHERE draft=?1",
            draft,
            |outcome: wording::Outcome| outcome == wording::Outcome::Pending,
            |wording: wording::ReviewedWording| wording.request.parent != *head,
        )?;
    }
    Ok(())
}

/// A CV which holds contact details and reads from right to left has two equal
/// columns and no other width.
pub(super) fn equal_columns_only(draft: &Draft) -> bool {
    header_with_details(draft).is_some_and(|document| document.right_to_left)
}

pub(super) const ARCHIVE_LIMIT: usize = 6 * 1024 * 1024;

pub(super) struct Composition {
    pub draft: Draft,
    pub parent: Option<Operation>,
    pub bytes: Vec<u8>,
    pub byte_length: u32,
    pub content_digest: String,
}

impl Composition {
    /// Called only on a just-validated current composition in the same transaction.
    pub(super) fn include_photo(
        &mut self,
        input: &Input,
        image: &cv_photo::RenderedPhoto,
    ) -> Result<(), Error> {
        let start = input
            .start_next()
            .map(|reference| {
                self.draft
                    .request
                    .facts
                    .iter()
                    .find(|f| f.id == reference.id && f.revision == reference.revision)
                    .ok_or(Error::StoreUnavailable)
            })
            .transpose()?;
        let bytes = compose_retained(&self.draft, input.widths(), start, Some(image))
            .map_err(|_| Error::ReviewUnavailable)?;
        #[cfg(test)]
        let bytes = crate::campaign_materials::kept_word_files::from_the_writer(bytes);
        if bytes.is_empty() || bytes.len() > ARCHIVE_LIMIT {
            return Err(Error::ReviewUnavailable);
        }
        self.byte_length = u32::try_from(bytes.len()).map_err(|_| Error::ReviewUnavailable)?;
        self.content_digest = format!("{:x}", Sha256::digest(&bytes));
        self.bytes = bytes;
        Ok(())
    }
}

fn start_index(input: &Input, head: &Revision) -> Result<Option<usize>, Error> {
    input
        .start_next()
        .map(|source| {
            head.order
                .iter()
                .position(|fact| fact == source)
                .filter(|&index| index > 0)
                .ok_or(Error::InvalidRequest)
        })
        .transpose()
}

/// The historical source has its own immutable exact scope and ancestry. It
/// does not depend on the current head or current publication authority.
pub(super) fn historical_source(
    db: &Connection,
    input: &Input,
) -> Result<(Draft, Option<Operation>), Error> {
    input.validate()?;
    let (draft, stored) = export_material(db, &input.export())?;
    let revision = exact_lineage(db, &draft, input)?;
    start_index(input, &revision)?;
    Ok((stored.draft, revision.parent))
}

pub(super) fn with_current<T>(
    root: &Path,
    input: &Input,
    action: impl FnOnce(&Draft, i64) -> Result<T, Error>,
) -> Result<T, Error> {
    input.validate()?;
    with_export_source(root, &input.export(), action)
}

/// Call only inside the held live source authority and the caller's Materials
/// transaction. Preview reads that transaction, while Review and Save also own
/// their immediate transaction through their distinct durable boundary.
pub(super) fn compose_current(
    root: &Path,
    db: &Connection,
    input: &Input,
    selected: &Draft,
) -> Result<Composition, Error> {
    let export = input.export();
    let draft = RetainedDraft::exact(db, &export.scope, export.draft_id)?;
    let stored = current_export(db, &export)?;
    if &stored.draft != selected {
        return Err(Error::StoreUnavailable);
    }
    let head = exact_lineage(db, &draft, input)?;
    require_settled(db, &draft, &draft.head(db)?.operation)?;
    confirmed_file_claim(db, &export, &stored)?;
    if stored.save_attempted && saved_document(root, &input.revision, &stored)?.is_none() {
        return Err(Error::ReviewUnavailable);
    }
    if input.widths() != ColumnWidths::Equal && equal_columns_only(&stored.draft) {
        return Err(Error::EqualColumnsOnly);
    }
    let start = start_index(input, &head)?
        .map(|index| {
            stored
                .draft
                .request
                .facts
                .get(index)
                .ok_or(Error::StoreUnavailable)
        })
        .transpose()?;
    let bytes = compose_retained(&stored.draft, input.widths(), start, None)
        .map_err(|_| Error::ReviewUnavailable)?;
    #[cfg(test)]
    let bytes = crate::campaign_materials::kept_word_files::from_the_writer(bytes);
    if bytes.is_empty() || bytes.len() > ARCHIVE_LIMIT {
        return Err(Error::ReviewUnavailable);
    }
    let byte_length = u32::try_from(bytes.len()).map_err(|_| Error::ReviewUnavailable)?;
    let content_digest = format!("{:x}", Sha256::digest(&bytes));
    Ok(Composition {
        draft: stored.draft,
        parent: head.parent,
        bytes,
        byte_length,
        content_digest,
    })
}

pub(crate) fn preview(root: &Path, input: Input) -> Result<Preview, Error> {
    preview_bytes(root, input).map(|(preview, _)| preview)
}

pub(super) fn preview_bytes(root: &Path, input: Input) -> Result<(Preview, Vec<u8>), Error> {
    let result = with_current(root, &input, |selected, expires_at| {
        let result = read(root, |db| compose_current(root, db, &input, selected))?
            .ok_or(Error::ReviewUnavailable)?;
        require_current_authority(expires_at, crate::campaign::now())?;
        Ok(result)
    })?;
    Ok((
        Preview {
            binding: input.binding,
            root: input.root,
            revision: input.revision,
            layout: input.layout,
            paragraphs: result.draft.paragraphs,
            contact_details: result.draft.contact_details,
            byte_length: result.byte_length,
            content_digest: result.content_digest,
        },
        result.bytes,
    ))
}
