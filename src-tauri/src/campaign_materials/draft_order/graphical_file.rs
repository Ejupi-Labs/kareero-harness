//! Separate graphical review, original file claim and passive exact readback.
use super::{
    commit_with_live_authority, layout_preview, read_with_store,
    retained_photo::{self, Decision as Photo, Evidence},
};
use crate::packet_export::same_parts::holds_the_same_parts;
use crate::{
    campaign::Error,
    campaign_materials::{
        self, Draft, DraftParagraph, Operation, Reviews, evidence_digest, required_option,
        storage_schema, valid_id, validate_operation,
    },
    career_document_db::{self, StoreKind},
    career_documents::{
        ClaimDestination, DocumentStore, GeneratedFileBinding, GeneratedFileCustody, StoredDocument,
    },
    contact_details::DocumentDetails,
    store_file::Witness,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

mod archive;
use archive::{read_saved_archive, verify_archive};
pub(super) mod unsaved;

const RECORD_LIMIT: usize = 256 * 1024;
const CLAIM_LIMIT: usize = 4096;
const FILENAME: &str = "CV variant.docx";

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Review {
        request_id: Uuid,
        composition: Box<layout_preview::Input>,
        photo: Photo,
        content_digest: String,
        byte_length: u32,
    },
    Save {
        goal_id: Uuid,
        operation: Operation,
    },
    Check {
        goal_id: Uuid,
        request_id: Uuid,
        #[serde(deserialize_with = "required_option")]
        review_digest: Option<String>,
    },
    ReadSavedFile {
        goal_id: Uuid,
        operation: Operation,
        file_version_id: Uuid,
        content_digest: String,
        byte_length: u32,
    },
}

pub(crate) struct Input(Request);
impl Input {
    pub(crate) fn capture_page(
        &self,
        presentations: &Presentations,
    ) -> Result<Option<Page>, Error> {
        if matches!(&self.0, Request::Review { .. } | Request::Save { .. }) {
            presentations.page().map(Some)
        } else {
            Ok(None)
        }
    }

    pub(crate) fn parse(value: &Value) -> Result<Self, Error> {
        encode(value, RECORD_LIMIT)?;
        let request = Request::deserialize(value).map_err(|_| Error::InvalidRequest)?;
        if serde_json::to_value(&request).map_err(|_| Error::InvalidRequest)? != *value {
            return Err(Error::InvalidRequest);
        }
        match &request {
            Request::Review {
                request_id,
                composition,
                content_digest,
                byte_length,
                photo,
            } => {
                composition.validate()?;
                if !photo.valid()
                    || !valid_id(*request_id)
                    || !valid_digest(content_digest)
                    || *byte_length == 0
                    || *byte_length as usize > layout_preview::ARCHIVE_LIMIT
                {
                    return Err(Error::InvalidRequest);
                }
            }
            Request::Save { goal_id, operation } => {
                if !valid_id(*goal_id) {
                    return Err(Error::InvalidRequest);
                }
                validate_operation(operation)?;
            }
            Request::Check {
                goal_id,
                request_id,
                review_digest,
            } => validate_check(*goal_id, *request_id, review_digest.as_deref())?,
            Request::ReadSavedFile {
                goal_id,
                operation,
                file_version_id,
                content_digest,
                byte_length,
            } => {
                if !valid_id(*goal_id)
                    || !valid_id(*file_version_id)
                    || !valid_digest(content_digest)
                    || *byte_length == 0
                    || *byte_length as usize > layout_preview::ARCHIVE_LIMIT
                {
                    return Err(Error::InvalidRequest);
                }
                validate_operation(operation)?;
            }
        }
        Ok(Self(request))
    }
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_check(goal: Uuid, request: Uuid, digest: Option<&str>) -> Result<(), Error> {
    if !valid_id(goal) || !valid_id(request) || digest.is_some_and(|value| !valid_digest(value)) {
        return Err(Error::InvalidRequest);
    }
    Ok(())
}

fn encode(value: &impl Serialize, limit: usize) -> Result<String, Error> {
    let value = serde_json::to_string(value).map_err(|_| Error::StoreUnavailable)?;
    if value.len() > limit {
        return Err(Error::InvalidRequest);
    }
    Ok(value)
}

fn decode<T: DeserializeOwned + Serialize>(record: &str, limit: usize) -> Result<T, Error> {
    let value = serde_json::from_str(record).map_err(|_| Error::StoreUnavailable)?;
    if encode(&value, limit).map_err(|_| Error::StoreUnavailable)? != record {
        return Err(Error::StoreUnavailable);
    }
    Ok(value)
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frozen {
    version: u8,
    request_id: Uuid,
    composition: layout_preview::Input,
    photo: Photo,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::campaign_materials::present_field"
    )]
    picture: Option<Evidence>,
    draft: Draft,
    parent: Option<Operation>,
    /// The store identities in these records are the device and file numbers
    /// seen by the run that wrote them. A remount, restore or move changes them,
    /// so only the running Save compares them. A later read relies on the
    /// digests, the claim and the generated origin.
    materials: Witness,
    token: Uuid,
    filename: String,
    byte_length: u32,
    content_digest: String,
}
impl Frozen {
    fn operation(&self) -> Result<Operation, Error> {
        Ok(Operation {
            operation_id: self.request_id,
            review_digest: evidence_digest(&(
                if self.version == 1 {
                    "retained-graphical-cv-review-v1"
                } else {
                    "retained-graphical-cv-review-v2"
                },
                self,
            ))
            .map_err(|_| Error::StoreUnavailable)?,
        })
    }

    /// Whether today's composition is of the same sources and holds what the
    /// reviewed file holds. Reading the record proves that file's digest.
    fn describes(&self, reviewed: &[u8], current: &layout_preview::Composition) -> bool {
        self.draft == current.draft
            && self.parent == current.parent
            && holds_the_same_parts(reviewed, &current.bytes)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Claim {
    operation: Operation,
    actor: Uuid,
    materials: Witness,
    initial_documents: Option<Witness>,
    execution: Option<Witness>,
}

struct Record {
    frozen: Frozen,
    operation: Operation,
    /// Empty once a review which was never saved no longer keeps its file.
    bytes: Vec<u8>,
    claim: Option<Claim>,
    receipt: Option<StoredDocument>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Reviewed,
    FileNotKept,
    SavePending,
    Saved,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Origin {
    Generated { review: Operation },
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GraphicalReview {
    pub(crate) operation: Operation,
    composition: layout_preview::Input,
    photo: Photo,
    paragraphs: Vec<DraftParagraph>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_details: Option<DocumentDetails>,
    byte_length: u32,
    pub(crate) content_digest: String,
    state: State,
    pub(crate) document: Option<StoredDocument>,
    origin: Option<Origin>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedFileRead {
    goal_id: Uuid,
    operation: Operation,
    file_version_id: String,
    content_digest: String,
    byte_length: u32,
    paragraphs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_details: Option<DocumentDetails>,
    preview_png: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Response {
    Review(Box<GraphicalReview>),
    ReadSavedFile(Box<SavedFileRead>),
}

#[derive(Debug, PartialEq, Eq)]
struct SavedFile {
    document: StoredDocument,
    bytes: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Page(u64);

struct PagePresentations {
    generation: Option<Page>,
    entries: VecDeque<(PathBuf, Witness, Operation)>,
}

impl Default for PagePresentations {
    fn default() -> Self {
        Self {
            generation: Some(Page(0)),
            entries: VecDeque::new(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Presentations(Mutex<PagePresentations>);

impl Presentations {
    pub(crate) fn page(&self) -> Result<Page, Error> {
        self.0
            .lock()
            .map_err(|_| Error::StoreUnavailable)?
            .generation
            .ok_or(Error::StoreUnavailable)
    }

    pub(crate) fn page_replaced(&self) {
        // A poisoned mutex is permanently unavailable to writers.
        if let Ok(mut live) = self.0.lock() {
            live.generation = live
                .generation
                .and_then(|Page(generation)| generation.checked_add(1).map(Page));
            live.entries.clear();
        }
    }

    fn require_page(&self, page: Page) -> Result<(), Error> {
        if self.page()? != page {
            return Err(Error::ReviewUnavailable);
        }
        Ok(())
    }

    fn remember(
        &self,
        page: Page,
        root: &Path,
        witness: Witness,
        operation: &Operation,
    ) -> Result<(), Error> {
        let mut live = self.0.lock().map_err(|_| Error::StoreUnavailable)?;
        if live.generation != Some(page) {
            return Err(Error::ReviewUnavailable);
        }
        let key = (root.to_owned(), witness, operation.clone());
        live.entries.retain(|entry| entry != &key);
        if live.entries.len() == 16 {
            live.entries.pop_front();
        }
        live.entries.push_back(key);
        Ok(())
    }

    /// Whether this page still shows the review for saving.
    pub(super) fn shows(&self, operation: Uuid) -> bool {
        self.0.lock().map_or(true, |live| {
            live.entries
                .iter()
                .any(|entry| entry.2.operation_id == operation)
        })
    }

    fn claim_guard(
        &self,
        page: Page,
        root: &Path,
        witness: Witness,
        operation: &Operation,
    ) -> Result<std::sync::MutexGuard<'_, PagePresentations>, Error> {
        let live = self.0.lock().map_err(|_| Error::StoreUnavailable)?;
        if live.generation != Some(page)
            || !live.entries.iter().any(|entry| {
                entry.0.as_path() == root && entry.1 == witness && &entry.2 == operation
            })
        {
            return Err(Error::ReviewUnavailable);
        }
        Ok(live)
    }
}

fn read_record(db: &Connection, id: Uuid) -> Result<Option<Record>, Error> {
    storage_schema::require_no_other_graphical_owner(db, id)?;
    if !storage_schema::recognize(db)?.has_graphical_cvs() {
        return Ok(None);
    }
    type Raw = (
        String,
        String,
        String,
        Vec<u8>,
        Option<String>,
        Option<String>,
    );
    let row: Option<Raw> = db
        .query_row(
            "SELECT CASE WHEN length(goal)=36 THEN goal END,
           CASE WHEN length(review_digest)=64 THEN review_digest END,
           CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END,
           CASE WHEN length(docx)<=?3 THEN docx END,
           CASE WHEN claim IS NULL OR length(CAST(claim AS BLOB))<=?4 THEN claim ELSE '' END,
           CASE WHEN receipt IS NULL OR length(CAST(receipt AS BLOB))<=?4 THEN receipt ELSE '' END
         FROM graphical_cv_reviews WHERE operation=?1",
            params![
                id.to_string(),
                RECORD_LIMIT as u32,
                layout_preview::ARCHIVE_LIMIT as u32,
                CLAIM_LIMIT as u32
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some((goal, digest, record, bytes, claim, receipt)) = row else {
        return Ok(None);
    };
    let frozen: Frozen = decode(&record, RECORD_LIMIT).map_err(|error| {
        if crate::contact_details::from_later_version(&record, "/draft") {
            Error::LaterVersion
        } else {
            error
        }
    })?;
    let operation = frozen.operation()?;
    frozen
        .composition
        .validate()
        .map_err(|_| Error::StoreUnavailable)?;
    if frozen.version != frozen.photo.version()
        || !frozen.photo.valid()
        || frozen.photo.choice().is_some() != frozen.picture.is_some()
        || frozen.request_id != id
        || !valid_id(frozen.token)
        || frozen.composition.goal_id()?.to_string() != goal
        || frozen.filename != FILENAME
        || !valid_digest(&digest)
        || operation.review_digest != digest
        || !bytes.is_empty()
            && (frozen.byte_length as usize != bytes.len()
                || format!("{:x}", Sha256::digest(&bytes)) != frozen.content_digest)
        // Only a review which was never saved can be without its file.
        || bytes.is_empty() && (claim.is_some() || receipt.is_some())
    {
        return Err(Error::StoreUnavailable);
    }
    let (draft, parent) = layout_preview::historical_source(db, &frozen.composition)
        .map_err(|_| Error::StoreUnavailable)?;
    if draft != frozen.draft || parent != frozen.parent || draft.request.facts.is_empty() {
        return Err(Error::StoreUnavailable);
    }
    if !bytes.is_empty() {
        verify_archive(&frozen, &bytes)?;
    }
    let claim: Option<Claim> = claim.map(|raw| decode(&raw, CLAIM_LIMIT)).transpose()?;
    let receipt: Option<StoredDocument> =
        receipt.map(|raw| decode(&raw, CLAIM_LIMIT)).transpose()?;
    if claim.as_ref().is_some_and(|claim| {
        claim.operation != operation
            || !valid_id(claim.actor)
            || claim
                .initial_documents
                .is_some_and(|before| before.0 != claim.materials.0)
            || claim.execution.is_some_and(|actual| {
                actual.0 != claim.materials.0
                    || claim
                        .initial_documents
                        .is_some_and(|before| before != actual)
            })
    }) || receipt.as_ref().is_some_and(|file| {
        claim.as_ref().is_none_or(|claim| claim.execution.is_none())
            || file.filename != FILENAME
            || !Uuid::parse_str(&file.file_version_id).is_ok_and(valid_id)
            || file.format != "docx"
            || file.interpretation != "document"
            || file.parent_version_id.is_some()
            || file.byte_length != frozen.byte_length
            || file.content_digest != frozen.content_digest
    }) {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(Record {
        frozen,
        operation,
        bytes,
        claim,
        receipt,
    }))
}

impl Record {
    fn has_file(&self) -> bool {
        !self.bytes.is_empty()
    }

    fn require_scope(&self, goal: Uuid, digest: Option<&str>) -> Result<(), Error> {
        if self.frozen.composition.goal_id()? != goal {
            return Err(Error::ReviewUnavailable);
        }
        if digest.is_some_and(|digest| digest != self.operation.review_digest) {
            return Err(Error::RequestConflict);
        }
        Ok(())
    }
    fn with_binding<T>(&self, action: impl FnOnce(GeneratedFileBinding<'_>) -> T) -> T {
        action(GeneratedFileBinding {
            operation: &self.operation.operation_id.to_string(),
            review_digest: &self.operation.review_digest,
            token: &self.frozen.token.to_string(),
            filename: &self.frozen.filename,
            content_digest: &self.frozen.content_digest,
            bytes: &self.bytes,
        })
    }
    fn observe(&self, root: &Path) -> Result<(State, Option<SavedFile>), Error> {
        let docs = DocumentStore::new(root);
        let before = docs.identity().map_err(|_| Error::StoreUnavailable)?;
        let mut saved = None;
        let state = match &self.claim {
            // Without its bytes there is nothing to look for among the saved files.
            None if !self.has_file() => State::FileNotKept,
            None => {
                if before.is_some()
                    && !matches!(
                        self.with_binding(|binding| docs.read_generated_file(binding))
                            .map_err(|_| Error::StoreUnavailable)?,
                        GeneratedFileCustody::Pending
                    )
                {
                    return Err(Error::StoreUnavailable);
                }
                State::Reviewed
            }
            Some(claim) => {
                if claim.execution.is_some() {
                    match self
                        .with_binding(|binding| docs.read_generated_file(binding))
                        .map_err(|_| Error::StoreUnavailable)?
                    {
                        GeneratedFileCustody::Pending if self.receipt.is_none() => {
                            State::SavePending
                        }
                        GeneratedFileCustody::Verified(file) => {
                            let (proven, bytes) = self
                                .with_binding(|binding| docs.read_saved_campaign_cv(binding))
                                .map_err(|_| Error::StoreUnavailable)?;
                            if file != proven
                                || self
                                    .receipt
                                    .as_ref()
                                    .is_some_and(|receipt| receipt != &proven)
                                || bytes != self.bytes
                            {
                                return Err(Error::StoreUnavailable);
                            }
                            saved = Some(SavedFile {
                                document: proven,
                                bytes,
                            });
                            State::Saved
                        }
                        _ => return Err(Error::StoreUnavailable),
                    }
                } else {
                    if before.is_some()
                        && !matches!(
                            self.with_binding(|binding| docs.read_generated_file(binding))
                                .map_err(|_| Error::StoreUnavailable)?,
                            GeneratedFileCustody::Pending
                        )
                    {
                        return Err(Error::StoreUnavailable);
                    }
                    State::SavePending
                }
            }
        };
        if docs.identity().map_err(|_| Error::StoreUnavailable)? != before {
            return Err(Error::StoreUnavailable);
        }
        Ok((state, saved))
    }

    fn answer(&self, root: &Path) -> Result<GraphicalReview, Error> {
        let (state, saved) = self.observe(root)?;
        let saved = saved.map(|file| file.document);
        Ok(GraphicalReview {
            operation: self.operation.clone(),
            composition: self.frozen.composition.clone(),
            photo: self.frozen.photo,
            paragraphs: self.frozen.draft.paragraphs.clone(),
            contact_details: self.frozen.draft.contact_details.clone(),
            byte_length: self.frozen.byte_length,
            content_digest: self.frozen.content_digest.clone(),
            state,
            origin: saved.as_ref().map(|_| Origin::Generated {
                review: self.operation.clone(),
            }),
            document: saved,
        })
    }
}

/// Reads a saved two-column review with every check of its record and file, and
/// writes its Word file again when it has no photo, which needs no saved image.
#[cfg(test)]
pub(in crate::campaign_materials) fn reread_saved_record(
    db: &Connection,
    id: Uuid,
) -> Result<(String, Option<Vec<u8>>), Error> {
    let record = read_record(db, id)?.ok_or(Error::StoreUnavailable)?;
    let frozen = &record.frozen;
    let start = frozen.composition.start_next().and_then(|source| {
        frozen
            .draft
            .request
            .facts
            .iter()
            .find(|fact| fact.id == source.id && fact.revision == source.revision)
    });
    let written = frozen
        .picture
        .is_none()
        .then(|| {
            crate::packet_export::graphical_cv::compose_retained(
                &frozen.draft,
                frozen.composition.widths(),
                start,
                None,
            )
        })
        .transpose()
        .map_err(|_| Error::StoreUnavailable)?;
    Ok((record.operation.review_digest, written))
}

/// Keeps a review of a saved revision as Review does, with the file which
/// `file` makes of the one this layout writes. Every digest agrees with it.
#[cfg(test)]
pub(in crate::campaign_materials) fn keep_review_of_file(
    root: &Path,
    composition: layout_preview::Input,
    file: impl FnOnce(&Draft, Vec<u8>) -> Vec<u8>,
) -> Result<Uuid, Error> {
    let request_id = Uuid::new_v4();
    let goal = composition.goal_id()?.to_string();
    write(root, |db, materials| {
        let (draft, parent) = layout_preview::historical_source(db, &composition)?;
        let start = composition.start_next().and_then(|source| {
            draft
                .request
                .facts
                .iter()
                .find(|fact| fact.id == source.id && fact.revision == source.revision)
        });
        let written = crate::packet_export::graphical_cv::compose_retained(
            &draft,
            composition.widths(),
            start,
            None,
        )
        .map_err(|_| Error::StoreUnavailable)?;
        let bytes = file(&draft, written);
        let photo: Photo = serde_json::from_str(r#""off""#).map_err(|_| Error::StoreUnavailable)?;
        let frozen = Frozen {
            version: photo.version(),
            picture: None,
            request_id,
            composition: composition.clone(),
            photo,
            draft,
            parent,
            materials,
            token: Uuid::new_v4(),
            filename: FILENAME.into(),
            byte_length: bytes.len() as u32,
            content_digest: format!("{:x}", Sha256::digest(&bytes)),
        };
        storage_schema::enable_graphical_cvs(db)?;
        db.execute("INSERT INTO graphical_cv_reviews(operation,goal,review_digest,record,docx,claim,receipt) VALUES(?,?,?,?,?,NULL,NULL)",
            params![request_id.to_string(), goal, frozen.operation()?.review_digest, encode(&frozen, RECORD_LIMIT)?, bytes])
            .map_err(|_| Error::StoreUnavailable)?;
        Ok(((), None))
    })?;
    Ok(request_id)
}

fn load<T>(
    root: &Path,
    id: Uuid,
    action: impl FnOnce(Record) -> Result<T, Error>,
) -> Result<Option<T>, Error> {
    read_with_store(root, |db, _| read_record(db, id)?.map(action).transpose()).map(Option::flatten)
}

pub(crate) fn check(
    root: &Path,
    goal_id: Uuid,
    request_id: Uuid,
    review_digest: Option<&str>,
) -> Result<Option<GraphicalReview>, Error> {
    validate_check(goal_id, request_id, review_digest)?;
    load(root, request_id, |record| {
        record.require_scope(goal_id, review_digest)?;
        record.answer(root)
    })
}

fn read_saved_file(
    root: &Path,
    goal_id: Uuid,
    operation: Operation,
    file_version_id: Uuid,
    content_digest: String,
    byte_length: u32,
) -> Result<SavedFileRead, Error> {
    load(root, operation.operation_id, |record| {
        record.require_scope(goal_id, Some(&operation.review_digest))?;
        if record.frozen.content_digest != content_digest
            || record.frozen.byte_length != byte_length
        {
            return Err(Error::RequestConflict);
        }
        let (_, observed) = record.observe(root)?;
        let saved = observed.ok_or(Error::ReviewUnavailable)?;
        if saved.document.file_version_id != file_version_id.to_string()
            || saved.document.content_digest != content_digest
            || saved.document.byte_length != byte_length
        {
            return Err(Error::RequestConflict);
        }
        let contents = read_saved_archive(&record.frozen, &saved.bytes)?;
        // Materials remains in the same held read transaction. Re-resolve the
        // Documents identity, original claim and exact bytes after decoding.
        let (_, current) = record.observe(root)?;
        if current.as_ref() != Some(&saved) {
            return Err(Error::StoreUnavailable);
        }
        Ok(SavedFileRead {
            goal_id,
            operation: record.operation,
            file_version_id: saved.document.file_version_id,
            content_digest: saved.document.content_digest,
            byte_length: saved.document.byte_length,
            paragraphs: contents.paragraphs,
            contact_details: record.frozen.draft.contact_details.clone(),
            preview_png: contents.preview_png.map(|png| STANDARD.encode(png)),
        })
    })?
    .ok_or(Error::ReviewUnavailable)
}

pub(super) fn write<T>(
    root: &Path,
    action: impl FnOnce(&Connection, Witness) -> Result<(T, Option<i64>), Error>,
) -> Result<T, Error> {
    write_guarded(root, action, |_, _| Ok(()))
}

fn write_guarded<T, Guard>(
    root: &Path,
    action: impl FnOnce(&Connection, Witness) -> Result<(T, Option<i64>), Error>,
    protect_commit: impl FnOnce(&T, Witness) -> Result<Guard, Error>,
) -> Result<T, Error> {
    let mut bound = career_document_db::open_existing_writer(
        root,
        campaign_materials::FILE,
        StoreKind::Materials,
    )
    .map_err(|_| Error::StoreUnavailable)?
    .ok_or(Error::ReviewUnavailable)?;
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::StoreUnavailable)?;
    storage_schema::recognize(&tx)?;
    let owner = bound
        .witness
        .witness()
        .map_err(|_| Error::StoreUnavailable)?;
    let (result, expiry) = action(&tx, owner)?;
    career_document_db::check_binding(&bound.witness, root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    // A successful claimant and page retirement serialize at this boundary.
    // Preparing the transaction does not hold the lifetime lock.
    let guard = protect_commit(&result, owner)?;
    if let Some(expiry) = expiry {
        commit_with_live_authority(&tx, expiry, crate::campaign::now)?;
    }
    tx.commit().map_err(|_| Error::WriteOutcomeUnknown)?;
    drop(guard);
    bound.recheck().map_err(|_| Error::WriteOutcomeUnknown)?;
    Ok(result)
}

struct PreviewArchive {
    content_digest: String,
    byte_length: u32,
}

fn review(
    reviews: &Reviews,
    page: Page,
    root: &Path,
    request_id: Uuid,
    composition: layout_preview::Input,
    photo: Photo,
    archive: PreviewArchive,
) -> Result<GraphicalReview, Error> {
    reviews.graphical_presented.require_page(page)?;
    let PreviewArchive {
        content_digest,
        byte_length,
    } = archive;
    let goal = composition.goal_id()?;
    let (operation, materials, unclaimed) = layout_preview::with_current(
        root,
        &composition,
        |selected, expiry| {
            write(root, |db, materials| {
                let existing = read_record(db, request_id)?;
                if existing.as_ref().is_some_and(|record| {
                    record.frozen.composition != composition
                        || record.frozen.photo != photo
                        || record.frozen.content_digest != content_digest
                        || record.frozen.byte_length != byte_length
                }) {
                    return Err(Error::RequestConflict);
                }
                let mut current =
                    layout_preview::compose_current(root, db, &composition, selected)?;
                let picture =
                    retained_photo::include_confirmed(db, &composition, photo, &mut current)?;
                // A review which was made keeps its own file and digest, which
                // this request named above.
                if current.draft.request.facts.is_empty()
                    || existing.is_none()
                        && (current.content_digest != content_digest
                            || current.byte_length != byte_length)
                {
                    return Err(Error::ReviewUnavailable);
                }
                if let Some(record) = existing {
                    if record.frozen.picture != picture
                        || record.has_file() && !record.frozen.describes(&record.bytes, &current)
                    {
                        return Err(Error::StoreUnavailable);
                    }
                    // A review without its file is presented to nobody.
                    let presentable = record.claim.is_none() && record.has_file();
                    return Ok(((record.operation, materials, presentable), Some(expiry)));
                }
                let frozen = Frozen {
                    version: photo.version(),
                    picture,
                    request_id,
                    composition: composition.clone(),
                    photo,
                    draft: current.draft,
                    parent: current.parent,
                    materials,
                    token: Uuid::new_v4(),
                    filename: FILENAME.into(),
                    byte_length,
                    content_digest: content_digest.clone(),
                };
                let operation = frozen.operation()?;
                verify_archive(&frozen, &current.bytes)?;
                let candidate = Record {
                    frozen,
                    operation,
                    bytes: current.bytes,
                    claim: None,
                    receipt: None,
                };
                // No unclaimed review may share an original file identity.
                candidate.answer(root)?;
                storage_schema::enable_graphical_cvs(db)?;
                db.execute("INSERT INTO graphical_cv_reviews(operation,goal,review_digest,record,docx,claim,receipt) VALUES(?,?,?,?,?,NULL,NULL)",
                params![request_id.to_string(),goal.to_string(),candidate.operation.review_digest,encode(&candidate.frozen, RECORD_LIMIT)?,candidate.bytes])
                .map_err(|_| Error::StoreUnavailable)?;
                unsaved::remove_earlier(db, &composition, Some(request_id))?;
                Ok(((candidate.operation, materials, true), Some(expiry)))
            })
        },
    )?;
    if unclaimed {
        reviews
            .graphical_presented
            .remember(page, root, materials, &operation)?;
    }
    let review = check(
        root,
        goal,
        operation.operation_id,
        Some(&operation.review_digest),
    )?
    .ok_or(Error::ReviewUnavailable)?;
    reviews.graphical_presented.require_page(page)?;
    Ok(review)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SavePoint {
    #[cfg(test)]
    BeforeClaimCommit,
    AfterClaim,
    AfterImport,
}

#[cfg(test)]
pub(super) fn save_with_hook(
    reviews: &Reviews,
    root: &Path,
    goal: Uuid,
    operation: Operation,
    hook: impl FnMut(SavePoint) -> Result<(), Error>,
) -> Result<GraphicalReview, Error> {
    let page = reviews.graphical_presented.page()?;
    save_on_page_with_hook(reviews, page, root, goal, operation, hook)
}

fn save_on_page_with_hook(
    reviews: &Reviews,
    page: Page,
    root: &Path,
    goal: Uuid,
    operation: Operation,
    mut hook: impl FnMut(SavePoint) -> Result<(), Error>,
) -> Result<GraphicalReview, Error> {
    validate_check(goal, operation.operation_id, Some(&operation.review_digest))?;
    let record = load(root, operation.operation_id, |record| {
        record.require_scope(goal, Some(&operation.review_digest))?;
        Ok(record)
    })?
    .ok_or(Error::ReviewUnavailable)?;
    // A review without its file claims nothing, and its answer says so.
    if record.claim.is_some() || !record.has_file() {
        return check(
            root,
            goal,
            operation.operation_id,
            Some(&operation.review_digest),
        )?
        .ok_or(Error::ReviewUnavailable);
    }
    let actor = Uuid::new_v4();
    let first = layout_preview::with_current(
        root,
        &record.frozen.composition,
        |selected, expiry| {
            let prepare_claim = |db: &Connection, materials: Witness| {
                let record =
                    read_record(db, operation.operation_id)?.ok_or(Error::ReviewUnavailable)?;
                record.require_scope(goal, Some(&operation.review_digest))?;
                if record.claim.is_some() || !record.has_file() {
                    return Ok((false, None));
                }
                drop(
                    reviews
                        .graphical_presented
                        .claim_guard(page, root, materials, &operation)?,
                );
                let mut current = layout_preview::compose_current(
                    root,
                    db,
                    &record.frozen.composition,
                    selected,
                )?;
                let picture = retained_photo::include_confirmed(
                    db,
                    &record.frozen.composition,
                    record.frozen.photo,
                    &mut current,
                )?;
                if record.frozen.picture != picture
                    || !record.frozen.describes(&record.bytes, &current)
                {
                    return Err(Error::ReviewUnavailable);
                }
                let docs = DocumentStore::new(root);
                let initial = docs
                    .read_file_destination()
                    .map_err(|_| Error::StoreUnavailable)?;
                record.answer(root)?;
                if initial.is_some_and(|identity| identity.0 != materials.0)
                    || docs.identity().map_err(|_| Error::StoreUnavailable)? != initial
                {
                    return Err(Error::StoreUnavailable);
                }
                let claim = Claim {
                    operation: operation.clone(),
                    actor,
                    materials,
                    initial_documents: initial,
                    execution: None,
                };
                let changed = db.execute("UPDATE graphical_cv_reviews SET claim=? WHERE operation=? AND review_digest=? AND claim IS NULL AND receipt IS NULL",
                params![encode(&claim, CLAIM_LIMIT)?,operation.operation_id.to_string(),operation.review_digest]).map_err(|_| Error::StoreUnavailable)?;
                if changed != 1 || docs.identity().map_err(|_| Error::StoreUnavailable)? != initial
                {
                    return Err(Error::StoreUnavailable);
                }
                Ok((true, Some(expiry)))
            };
            write_guarded(root, prepare_claim, |claimed, materials| {
                #[cfg(test)]
                if *claimed {
                    hook(SavePoint::BeforeClaimCommit)?;
                }
                claimed
                    .then(|| {
                        reviews
                            .graphical_presented
                            .claim_guard(page, root, materials, &operation)
                    })
                    .transpose()
            })
        },
    )?;
    if !first {
        return check(
            root,
            goal,
            operation.operation_id,
            Some(&operation.review_digest),
        )?
        .ok_or(Error::ReviewUnavailable);
    }
    hook(SavePoint::AfterClaim)?;
    // Only the original claimant can reserve the exact Documents destination.
    write(root, |db, materials| {
        let record = read_record(db, operation.operation_id)?.ok_or(Error::WriteOutcomeUnknown)?;
        record.require_scope(goal, Some(&operation.review_digest))?;
        let claim = record
            .claim
            .as_ref()
            .filter(|claim| {
                claim.actor == actor && claim.materials == materials && claim.execution.is_none()
            })
            .ok_or(Error::WriteOutcomeUnknown)?;
        let docs = DocumentStore::new(root);
        if record.receipt.is_some()
            || docs.identity().map_err(|_| Error::WriteOutcomeUnknown)? != claim.initial_documents
        {
            return Err(Error::WriteOutcomeUnknown);
        }
        let destination = docs
            .claim_graphical_destination(ClaimDestination {
                profile: materials.0,
                existing: claim.initial_documents,
            })
            .map_err(|_| Error::WriteOutcomeUnknown)?;
        if destination.0 != materials.0
            || claim
                .initial_documents
                .is_some_and(|before| before != destination)
        {
            return Err(Error::WriteOutcomeUnknown);
        }
        let entered = Claim {
            execution: Some(destination),
            ..claim.clone()
        };
        let changed = db.execute("UPDATE graphical_cv_reviews SET claim=? WHERE operation=? AND review_digest=? AND claim=? AND receipt IS NULL",
            params![encode(&entered, CLAIM_LIMIT)?,operation.operation_id.to_string(),operation.review_digest,encode(claim, CLAIM_LIMIT)?]).map_err(|_| Error::WriteOutcomeUnknown)?;
        if changed != 1 {
            return Err(Error::WriteOutcomeUnknown);
        }
        Ok(((), None))
    })?;
    // The durable execution proof is now present. No later caller can reach the importer.
    write(root, |db, materials| {
        let record = read_record(db, operation.operation_id)?.ok_or(Error::WriteOutcomeUnknown)?;
        record.require_scope(goal, Some(&operation.review_digest))?;
        let claim = record
            .claim
            .as_ref()
            .filter(|claim| claim.actor == actor && claim.materials == materials)
            .ok_or(Error::WriteOutcomeUnknown)?;
        let destination = claim.execution.ok_or(Error::WriteOutcomeUnknown)?;
        if record.receipt.is_some() {
            return Err(Error::WriteOutcomeUnknown);
        }
        let docs = DocumentStore::new(root);
        if docs.identity().map_err(|_| Error::WriteOutcomeUnknown)? != Some(destination) {
            return Err(Error::WriteOutcomeUnknown);
        }
        let before = record.answer(root)?;
        let imported = if let Some(saved) = before.document {
            saved
        } else {
            record
                .with_binding(|binding| {
                    docs.import_claimed_generated(
                        binding,
                        ClaimDestination {
                            profile: materials.0,
                            existing: Some(destination),
                        },
                    )
                })
                .map_err(|_| Error::WriteOutcomeUnknown)?
        };
        let verified = record.answer(root)?;
        if verified.document.as_ref() != Some(&imported) {
            return Err(Error::WriteOutcomeUnknown);
        }
        hook(SavePoint::AfterImport)?;
        let changed = db.execute("UPDATE graphical_cv_reviews SET receipt=? WHERE operation=? AND review_digest=? AND claim=? AND receipt IS NULL",
            params![encode(&imported, CLAIM_LIMIT)?, operation.operation_id.to_string(),operation.review_digest,encode(claim, CLAIM_LIMIT)?]).map_err(|_| Error::WriteOutcomeUnknown)?;
        if changed != 1
            || docs.identity().map_err(|_| Error::WriteOutcomeUnknown)? != Some(destination)
        {
            return Err(Error::WriteOutcomeUnknown);
        }
        Ok(((), None))
    })?;
    check(
        root,
        goal,
        operation.operation_id,
        Some(&operation.review_digest),
    )?
    .ok_or(Error::WriteOutcomeUnknown)
}

#[cfg(test)]
pub(crate) fn handle(
    reviews: &Reviews,
    root: &Path,
    input: Input,
) -> Result<Option<Response>, Error> {
    let page = input.capture_page(&reviews.graphical_presented)?;
    handle_on_page(reviews, root, input, page)
}

pub(crate) fn handle_on_page(
    reviews: &Reviews,
    root: &Path,
    input: Input,
    page: Option<Page>,
) -> Result<Option<Response>, Error> {
    match input.0 {
        Request::Review {
            request_id,
            composition,
            photo,
            content_digest,
            byte_length,
        } => {
            let result = review(
                reviews,
                page.ok_or(Error::ReviewUnavailable)?,
                root,
                request_id,
                *composition,
                photo,
                PreviewArchive {
                    content_digest,
                    byte_length,
                },
            );
            // A refused save can leave parts of the file in unused pages.
            if result.is_err() {
                retained_photo::fill_after_refusal(reviews, root, true);
            }
            result.map(|review| Some(Response::Review(Box::new(review))))
        }
        Request::Save { goal_id, operation } => save_on_page_with_hook(
            reviews,
            page.ok_or(Error::ReviewUnavailable)?,
            root,
            goal_id,
            operation,
            |_| Ok(()),
        )
        .map(|review| Some(Response::Review(Box::new(review)))),
        Request::Check {
            goal_id,
            request_id,
            review_digest,
        } => check(root, goal_id, request_id, review_digest.as_deref())
            .map(|review| review.map(|record| Response::Review(Box::new(record)))),
        Request::ReadSavedFile {
            goal_id,
            operation,
            file_version_id,
            content_digest,
            byte_length,
        } => read_saved_file(
            root,
            goal_id,
            operation,
            file_version_id,
            content_digest,
            byte_length,
        )
        .map(|read| Some(Response::ReadSavedFile(Box::new(read)))),
    }
}

#[cfg(test)]
mod presentation_generation_tests {
    use super::{Page, Presentations};

    #[test]
    fn exhausting_the_generation_disables_future_presentations() {
        let presentations = Presentations::default();
        presentations.0.lock().unwrap().generation = Some(Page(u64::MAX));
        assert!(presentations.page().is_ok());
        presentations.page_replaced();
        assert!(presentations.page().is_err());
        presentations.page_replaced();
        assert!(presentations.page().is_err());
    }

    #[test]
    fn replacing_a_poisoned_page_does_not_restore_authority() {
        let presentations = Presentations::default();
        let _ = std::panic::catch_unwind(|| {
            let _guard = presentations.0.lock().unwrap();
            panic!("test presentation owner failed");
        });
        assert!(presentations.page().is_err());
        presentations.page_replaced();
        assert!(presentations.page().is_err());
    }
}
