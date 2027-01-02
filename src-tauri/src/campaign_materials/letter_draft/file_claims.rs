//! Admission and settlement of the immutable DOCX for one reviewed, authored letter revision.
use super::{
    ActiveAnchor, Draft, Error, Kind, Operation, Revision, encode, evidence_digest, read_revision,
    storage_schema, valid_id, validate_operation, with_current,
};
use crate::{
    campaign_materials::{
        self, Stored, draft_order, filename,
        prepared_letter::{OriginalAccess, Projection},
    },
    career_document_db::{self, StoreKind},
    career_documents::{
        ClaimDestination, DocumentFormat, DocumentStore, GeneratedFileBinding,
        GeneratedFileCustody, StoredDocument,
    },
    recorded_object::RecordedObject,
    store_file::{StoreFile, Witness},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FileRequest {
    pub anchor: ActiveAnchor,
    pub revision_id: Uuid,
    pub request_id: Uuid,
    pub review_digest: String,
}

impl FileRequest {
    pub(crate) fn origin(&self) -> Operation {
        Operation {
            operation_id: self.request_id,
            review_digest: self.review_digest.clone(),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        validate_operation(&self.anchor.original)?;
        validate_operation(&self.origin())?;
        if !valid_id(self.revision_id) {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

/// Produced by the native review renderer from the original and selected immutable revision.
pub(crate) struct PreparedFile {
    pub review_digest: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum Admission {
    Earlier(Revision),
    Existing(FileStatus),
    First,
}

#[derive(Debug)]
pub(crate) enum FileStatus {
    Pending,
    Uncertain,
    Saved(StoredDocument),
    Unavailable { recorded: Option<StoredDocument> },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Frozen {
    request: FileRequest,
    revision_digest: String,
    materials: Witness,
    documents: Option<Witness>,
    token: Uuid,
    filename: String,
    byte_length: usize,
    content_digest: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Execution {
    actor: Uuid,
    documents: Witness,
    entered: bool,
}

/// Whether today's Documents store is the one a claim recorded.
fn is_recorded_store(recorded: Witness, found: Option<Witness>) -> bool {
    found.is_some_and(|found| recorded.is_same_object(&found))
}

struct Claim {
    frozen: Frozen,
    bytes: Vec<u8>,
    executor: Option<Execution>,
    receipt: Option<StoredDocument>,
    revision: Revision,
    original: Stored,
}

/// A generated origin used by a letter file cannot later be claimed by a generic or CV operation.
pub(in crate::campaign_materials) fn require_unused_request(
    db: &Connection,
    id: Uuid,
) -> Result<(), Error> {
    storage_schema::require_no_graphical_review(db, id)?;
    if storage_schema::recognize(db)?.has_letter_files() {
        let used: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM letter_file_claims WHERE request=?)",
                [id.to_string()],
                |row| row.get(0),
            )
            .map_err(|_| Error::StoreUnavailable)?;
        if used {
            return Err(Error::RequestConflict);
        }
    }
    Ok(())
}

/// The reviewed letter from whose edit this file operation was admitted. A
/// routing hint like the record's marker: it verifies nothing about the file.
pub(in crate::campaign_materials) fn original_of_file(
    db: &Connection,
    operation: &Operation,
) -> Result<Option<Operation>, Error> {
    if !storage_schema::recognize(db)?.has_letter_files() {
        return Ok(None);
    }
    Ok(claimed_request(db, operation)?.map(|request| request.anchor.original))
}

/// The letter of a saved file, checked as its claim is, with what the person
/// wrote in it. It needs no applicant, so a personal letter does not pass.
pub(in crate::campaign_materials) fn letter_of_file(
    db: &Connection,
    materials: Witness,
    operation: &Operation,
) -> Result<(Stored, Vec<u8>, Vec<String>), Error> {
    let request = claimed_request(db, operation)?.ok_or(Error::StoreUnavailable)?;
    let claim = read_claim(db, materials, &request, OriginalAccess::plain())?
        .ok_or(Error::StoreUnavailable)?;
    let words = claim.revision.wording.written();
    Ok((claim.original, claim.bytes, words))
}

/// The Word file of a claim and the letter it was made from, without reading
/// that letter, which for a personal one needs the applicant.
pub(in crate::campaign_materials) fn bytes_of_file(
    db: &Connection,
    operation: &Operation,
) -> Result<(Operation, Vec<u8>), Error> {
    let original = original_of_file(db, operation)?.ok_or(Error::StoreUnavailable)?;
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT docx FROM letter_file_claims WHERE request=?1 AND length(docx) BETWEEN 1 AND ?2",
            params![
                operation.operation_id.to_string(),
                campaign_materials::DOCX_LIMIT as u32
            ],
            |row| row.get(0),
        )
        .map_err(|_| Error::StoreUnavailable)?;
    Ok((original, bytes))
}

fn claimed_request(db: &Connection, operation: &Operation) -> Result<Option<FileRequest>, Error> {
    let record: Option<String> = db
        .query_row(
            "SELECT frozen FROM letter_file_claims WHERE request=?1 AND length(CAST(frozen AS BLOB))<=65536",
            [operation.operation_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| Error::StoreUnavailable)?;
    let Some(record) = record else {
        return Ok(None);
    };
    let frozen: Frozen = serde_json::from_str(&record).map_err(|_| Error::StoreUnavailable)?;
    Ok((frozen.request.origin() == *operation).then_some(frozen.request))
}

fn read_claim(
    db: &Connection,
    materials: Witness,
    request: &FileRequest,
    access: OriginalAccess<'_>,
) -> Result<Option<Claim>, Error> {
    access.recheck()?;
    if !storage_schema::recognize(db)?.has_letter_files() {
        return Ok(None);
    }
    storage_schema::require_no_graphical_review(db, request.request_id)?;
    let raw = db.query_row(
        "SELECT original,revision,CASE WHEN length(CAST(frozen AS BLOB)) <= 65536 THEN frozen END,
            binding_digest,CASE WHEN length(docx) BETWEEN 1 AND ?2 THEN docx END,
            CASE WHEN executor IS NULL OR length(CAST(executor AS BLOB)) <= 256 THEN executor ELSE '' END,
            CASE WHEN receipt IS NULL OR length(CAST(receipt AS BLOB)) <= 4096 THEN receipt ELSE '' END
         FROM letter_file_claims WHERE request=?1",
        params![request.request_id.to_string(), campaign_materials::DOCX_LIMIT as u32],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?,
                 r.get::<_, String>(3)?, r.get::<_, Vec<u8>>(4)?, r.get::<_, Option<String>>(5)?,
                 r.get::<_, Option<String>>(6)?)),
    ).optional().map_err(|_| Error::StoreUnavailable)?;
    let Some((original, revision, record, digest, bytes, executor, receipt)) = raw else {
        return Ok(None);
    };
    let frozen: Frozen = serde_json::from_str(&record).map_err(|_| Error::StoreUnavailable)?;
    let saved = &frozen.request;
    saved.validate().map_err(|_| Error::StoreUnavailable)?;
    if saved.request_id != request.request_id
        || saved.anchor.original.operation_id.to_string() != original
        || saved.revision_id.to_string() != revision
        || !frozen.materials.is_same_object(&materials)
        || frozen
            .documents
            .is_some_and(|owner| !owner.0.is_same_object(&materials.0))
        || !valid_id(frozen.token)
        || frozen.byte_length != bytes.len()
        || frozen.filename != filename(&Kind::Letter)
        || format!("{:x}", Sha256::digest(&bytes)) != frozen.content_digest
        || evidence_digest(&frozen).map_err(|_| Error::StoreUnavailable)? != digest
    {
        return Err(Error::StoreUnavailable);
    }
    if saved != request {
        return Err(Error::RequestConflict);
    }
    let retained = access
        .lookup_in(db, &saved.anchor.original)?
        .ok_or(Error::StoreUnavailable)?;
    let revision = read_revision(db, &saved.anchor.original, Some(saved.revision_id))?
        .ok_or(Error::StoreUnavailable)?;
    if retained.draft.request.kind != Kind::Letter
        || !saved.anchor.matches(&retained.draft)
        || evidence_digest(&revision).map_err(|_| Error::StoreUnavailable)?
            != frozen.revision_digest
    {
        return Err(Error::StoreUnavailable);
    }
    super::file::verify_local_claim(
        saved,
        &retained,
        &revision,
        &bytes,
        &frozen.content_digest,
        frozen.byte_length,
    )?;
    let executor: Option<Execution> = executor
        .map(|raw| serde_json::from_str(&raw).map_err(|_| Error::StoreUnavailable))
        .transpose()?;
    let receipt: Option<StoredDocument> = receipt
        .map(|raw| serde_json::from_str(&raw).map_err(|_| Error::StoreUnavailable))
        .transpose()?;
    if executor.as_ref().is_some_and(|execution| {
        !valid_id(execution.actor)
            || !execution.documents.0.is_same_object(&materials.0)
            || frozen
                .documents
                .is_some_and(|before| !before.is_same_object(&execution.documents))
    }) || receipt.as_ref().is_some_and(|file| {
        executor.as_ref().is_none_or(|execution| !execution.entered)
            || !Uuid::parse_str(&file.file_version_id).is_ok_and(valid_id)
            || file.content_digest != frozen.content_digest
            || file.filename != frozen.filename
            || file.byte_length as usize != frozen.byte_length
            || file.format != "docx"
            || file.interpretation != "document"
            || file.parent_version_id.is_some()
    }) {
        return Err(Error::StoreUnavailable);
    }
    access.recheck()?;
    Ok(Some(Claim {
        frozen,
        bytes,
        executor,
        receipt,
        revision,
        original: retained,
    }))
}

impl Claim {
    fn with_binding<T>(&self, action: impl FnOnce(GeneratedFileBinding<'_>) -> T) -> T {
        let f = &self.frozen;
        action(GeneratedFileBinding {
            format: DocumentFormat::Word,
            operation: &f.request.request_id.to_string(),
            review_digest: &f.request.review_digest,
            token: &f.token.to_string(),
            content_digest: &f.content_digest,
            filename: &f.filename,
            bytes: &self.bytes,
        })
    }

    fn with_custody(
        &self,
        root: &Path,
        inspect: impl FnOnce(
            &DocumentStore,
            GeneratedFileBinding<'_>,
        ) -> Result<GeneratedFileCustody, crate::vacancies::VacancyError>,
    ) -> Result<GeneratedFileCustody, Error> {
        let docs = DocumentStore::new(root);
        let before = docs.identity().map_err(|_| Error::StoreUnavailable)?;
        if self
            .executor
            .as_ref()
            .is_some_and(|executor| !is_recorded_store(executor.documents, before))
            || self
                .frozen
                .documents
                .is_some_and(|recorded| !is_recorded_store(recorded, before))
            || before.is_some_and(|owner| !owner.0.is_same_object(&self.frozen.materials.0))
        {
            return Err(Error::StoreUnavailable);
        }
        let result = if before.is_none() {
            GeneratedFileCustody::Pending
        } else {
            self.with_binding(|binding| inspect(&docs, binding))
                .map_err(|_| Error::StoreUnavailable)?
        };
        if docs.identity().map_err(|_| Error::StoreUnavailable)? != before {
            return Err(Error::StoreUnavailable);
        }
        Ok(result)
    }

    fn custody(&self, root: &Path) -> Result<GeneratedFileCustody, Error> {
        self.with_custody(root, DocumentStore::read_generated_file)
    }

    fn status(&self, root: &Path) -> FileStatus {
        match self.custody(root) {
            Ok(GeneratedFileCustody::Verified(file))
                if self.executor.as_ref().is_some_and(|actor| actor.entered)
                    && self
                        .receipt
                        .as_ref()
                        .is_none_or(|recorded| recorded == &file) =>
            {
                FileStatus::Saved(file)
            }
            Ok(GeneratedFileCustody::Pending) if self.receipt.is_none() => {
                if self.executor.as_ref().is_some_and(|actor| actor.entered) {
                    FileStatus::Uncertain
                } else {
                    FileStatus::Pending
                }
            }
            Ok(GeneratedFileCustody::Unavailable(file, _)) => FileStatus::Unavailable {
                recorded: self.receipt.clone().or(Some(file)),
            },
            _ => FileStatus::Unavailable {
                recorded: self.receipt.clone(),
            },
        }
    }
}

/// Acquire an existing physical store only. The SQLite write reservation remains held through
/// the callback, including Documents import for the winning settlement process.
fn write<T>(
    root: &Path,
    action: impl FnOnce(&Connection, Witness) -> Result<(T, Option<i64>), Error>,
    access: OriginalAccess<'_>,
) -> Result<T, Error> {
    write_before_commit(
        root,
        |db, store| action(db, store.witness().map_err(|_| Error::StoreUnavailable)?),
        |_, _, _| Ok(()),
        access,
    )
}

fn write_before_commit<T>(
    root: &Path,
    action: impl FnOnce(&Connection, &StoreFile) -> Result<(T, Option<i64>), Error>,
    validate: impl FnOnce(&Connection, &StoreFile, &T) -> Result<(), Error>,
    access: OriginalAccess<'_>,
) -> Result<T, Error> {
    access.recheck()?;
    #[cfg(all(test, target_os = "linux"))]
    draft_order::tests::reservation_writer_point(root, "letter-file-open", None);
    let mut bound = career_document_db::open_existing_writer(
        root,
        campaign_materials::FILE,
        StoreKind::Materials,
    )
    .map_err(|_| Error::StoreUnavailable)?
    .ok_or(Error::ReviewUnavailable)?;
    #[cfg(all(test, target_os = "linux"))]
    draft_order::tests::reservation_writer_point(root, "letter-file-begin", None);
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::StoreUnavailable)?;
    #[cfg(all(test, target_os = "linux"))]
    draft_order::tests::reservation_writer_point(root, "letter-file-begin", Some(&tx));
    storage_schema::recognize(&tx)?;
    let (result, expiry) = action(&tx, &bound.witness)?;
    career_document_db::check_binding(&bound.witness, root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    validate(&tx, &bound.witness, &result)?;
    if let Some(expiry) = expiry {
        draft_order::commit_with_live_authority(&tx, expiry, crate::campaign::now)?;
    }
    access.recheck()?;
    tx.commit().map_err(|_| Error::WriteOutcomeUnknown)?;
    bound.recheck().map_err(|_| Error::WriteOutcomeUnknown)?;
    access.recheck().map_err(|_| Error::WriteOutcomeUnknown)?;
    Ok(result)
}

/// A packet supplies independently verified scope, never a renderer-supplied claim.
pub(crate) struct PacketLetterScope<'a> {
    pub campaign: Uuid,
    pub assessment: Uuid,
    pub selection: &'a crate::vacancy_assessment::Selection,
    pub source: &'a crate::vacancy_assessment::EvidenceSource,
    pub publication: &'a crate::vacancy_assessment::matching::ObservationVersion,
}

impl PacketLetterScope<'_> {
    fn matches(&self, request: &FileRequest) -> bool {
        request.anchor.assessment == self.assessment
            && request.anchor.selection == *self.selection
            && matches!(request.anchor.vacancy, crate::campaign_materials::standalone_letter::Vacancy::Campaign {
                campaign_id
            } if campaign_id == self.campaign)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PacketLetterPin {
    pub original: Operation,
    pub revision_id: Uuid,
    pub ordinal: u32,
    pub origin: Operation,
    pub document: StoredDocument,
}

impl PacketLetterPin {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        validate_operation(&self.original)?;
        validate_operation(&self.origin)?;
        if !valid_id(self.revision_id)
            || self.ordinal == 0
            || !crate::career_documents::valid_uuid(&self.document.file_version_id)
            || !crate::career_documents::valid_digest(&self.document.content_digest)
            || self.document.filename != filename(&Kind::Letter)
            || self.document.format != "docx"
            || self.document.interpretation != "document"
            || self.document.parent_version_id.is_some()
            || !(1..=campaign_materials::DOCX_LIMIT as u32).contains(&self.document.byte_length)
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }
}

pub(crate) struct PacketLetter {
    pub pin: PacketLetterPin,
    /// A personal letter, which only its own applicant can read and Kareero cannot send.
    pub personal: bool,
    pub available: bool,
    pub file: Option<super::file::ReviewedFile>,
}

const SCAN_LIMIT: usize = 128;

fn decode_discovered(row: &rusqlite::Row<'_>, store: Witness) -> Result<FileRequest, Error> {
    let text = |index: usize| {
        row.get::<_, String>(index)
            .map_err(|_| Error::StoreUnavailable)
    };
    let id = text(0)?;
    let original = text(1)?;
    let revision = text(2)?;
    let raw = text(3)?;
    let hash = text(4)?;
    let goal = text(5)?;
    let frozen: Frozen = serde_json::from_str(&raw).map_err(|_| Error::StoreUnavailable)?;
    let request = &frozen.request;
    request.validate()?;
    if !frozen.materials.is_same_object(&store)
        || request.request_id.to_string() != id
        || request.anchor.original.operation_id.to_string() != original
        || request.revision_id.to_string() != revision
        || request.anchor.selection.goal_id != goal
        || evidence_digest(&frozen).map_err(|_| Error::StoreUnavailable)? != hash
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(frozen.request)
}

// Walk a bounded primary-key prefix. The goal join checks that a frozen
// request cannot hide a local original by merely naming a different goal.
pub(crate) fn packet_candidates(
    root: &Path,
    scope: &PacketLetterScope<'_>,
    selected: Option<Uuid>,
) -> Result<(Vec<FileRequest>, bool), Error> {
    let mut bound = campaign_materials::store(root, false)?.ok_or(Error::StoreUnavailable)?;
    let tx = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let result = if storage_schema::recognize(&tx)?.has_letter_files() {
        let witness = bound
            .witness
            .witness()
            .map_err(|_| Error::StoreUnavailable)?;
        scan_packet_candidates(&tx, witness, scope, selected)?
    } else {
        (Vec::new(), false)
    };
    career_document_db::check_read_snapshot(&bound.witness, root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}

fn scan_packet_candidates(
    db: &Connection,
    witness: Witness,
    scope: &PacketLetterScope<'_>,
    selected: Option<Uuid>,
) -> Result<(Vec<FileRequest>, bool), Error> {
    let columns = "SELECT
            CASE WHEN length(CAST(f.request AS BLOB))=36 THEN f.request END,
            CASE WHEN length(CAST(f.original AS BLOB))=36 THEN f.original END,
            CASE WHEN length(CAST(f.revision AS BLOB))=36 THEN f.revision END,
            CASE WHEN length(CAST(f.frozen AS BLOB))<=65536 THEN f.frozen END,
            CASE WHEN length(CAST(f.binding_digest AS BLOB))=64 THEN f.binding_digest END,
            CASE WHEN length(CAST(m.goal AS BLOB))=36 THEN m.goal END
            FROM letter_file_claims f LEFT JOIN material_reviews m ON m.operation=f.original";
    let sql = match selected {
        Some(_) => format!("{columns} WHERE f.request=?1"),
        None => format!("{columns} ORDER BY f.request LIMIT ?1"),
    };
    let mut statement = db.prepare(&sql).map_err(|_| Error::StoreUnavailable)?;
    let mut rows = match selected {
        Some(id) => statement.query([id.to_string()]),
        None => statement.query([(SCAN_LIMIT + 1) as i64]),
    }
    .map_err(|_| Error::StoreUnavailable)?;
    let mut matches = Vec::new();
    let mut incomplete = false;
    let mut seen = 0;
    while let Some(row) = rows.next().map_err(|_| Error::StoreUnavailable)? {
        if seen == SCAN_LIMIT {
            incomplete = true;
            break;
        }
        seen += 1;
        match decode_discovered(row, witness) {
            Ok(request) if scope.matches(&request) => matches.push(request),
            Ok(_) => {}
            Err(_) => incomplete = true,
        }
    }
    Ok((matches, incomplete))
}

pub(crate) fn read_packet_letter(
    root: &Path,
    scope: &PacketLetterScope<'_>,
    request: &FileRequest,
    open: bool,
    access: OriginalAccess<'_>,
) -> Result<Option<PacketLetter>, Error> {
    if !scope.matches(request) {
        return Err(Error::ReviewUnavailable);
    }
    access.recheck()?;
    let result = draft_order::read_with_store(root, |db, store| {
        let witness = store.witness().map_err(|_| Error::StoreUnavailable)?;
        let claim = read_claim(db, witness, request, access)?.ok_or(Error::ReviewUnavailable)?;
        let local = claim.original.local_letter.clone();
        let original = &claim.original.draft;
        let evidence: crate::vacancy_assessment::matching::Eligibility =
            serde_json::from_value(original.eligibility.clone())
                .map_err(|_| Error::StoreUnavailable)?;
        if original.source != *scope.source
            || evidence.assessment_id != scope.assessment
            || evidence.goal_id.to_string() != scope.selection.goal_id
            || evidence.observation_revision != *scope.publication
            || evidence.vacancy_source_identity != scope.publication.identity
        {
            return Err(Error::ReviewUnavailable);
        }
        let Some(document) = claim.receipt.as_ref() else {
            return Ok(None);
        };
        if document.duplicate_of.as_ref().is_some_and(|version| {
            version == &document.file_version_id || !crate::career_documents::valid_uuid(version)
        }) {
            return Err(Error::StoreUnavailable);
        }
        let pin = PacketLetterPin {
            original: request.anchor.original.clone(),
            revision_id: request.revision_id,
            ordinal: claim.revision.ordinal,
            origin: request.origin(),
            document: document.clone(),
        };
        let available = match claim.with_custody(root, |docs, binding| {
            docs.read_recorded_letter_file(binding, document)
        })? {
            GeneratedFileCustody::Verified(_) => true,
            GeneratedFileCustody::Unavailable(_, _) => false,
            GeneratedFileCustody::Pending => return Err(Error::ReviewUnavailable),
        };
        let projection = super::file::retained_projection(
            request,
            &claim.original.draft,
            claim.revision,
            local.as_deref(),
            claim.frozen.byte_length,
            &claim.frozen.content_digest,
        )?;
        let file = (open && available).then_some(projection);
        Ok(Some(PacketLetter {
            pin,
            personal: local.is_some(),
            available,
            file,
        }))
    })?
    .flatten();
    access.recheck()?;
    Ok(result)
}

#[cfg(test)]
pub(crate) fn check(root: &Path, request: &FileRequest) -> Result<Option<FileStatus>, Error> {
    check_with_access(root, request, OriginalAccess::plain())
}

pub(crate) fn check_with_access(
    root: &Path,
    request: &FileRequest,
    access: OriginalAccess<'_>,
) -> Result<Option<FileStatus>, Error> {
    request.validate()?;
    access.recheck()?;
    let result = draft_order::read_with_store(root, |db, store| {
        let materials = store.witness().map_err(|_| Error::StoreUnavailable)?;
        Ok(read_claim(db, materials, request, access)?.map(|claim| claim.status(root)))
    })?
    .flatten();
    access.recheck()?;
    Ok(result)
}

#[cfg(test)]
pub(crate) fn admit(
    root: &Path,
    request: &FileRequest,
    prepare: impl FnOnce(&Draft, &Revision) -> Result<PreparedFile, Error>,
) -> Result<Admission, Error> {
    admit_with_access(
        root,
        request,
        |draft, revision, _| prepare(draft, revision),
        OriginalAccess::plain(),
    )
}

#[cfg(test)]
pub(crate) fn admit_with_access(
    root: &Path,
    request: &FileRequest,
    prepare: impl FnOnce(&Draft, &Revision, Option<&Projection>) -> Result<PreparedFile, Error>,
    access: OriginalAccess<'_>,
) -> Result<Admission, Error> {
    admit_file(root, request, prepare, None, access)
}

/// The caller retains the original Review custody and active-view guard until this call returns.
/// Only a new current claim checks that presentation, before migration and just before commit.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn admit_guarded(
    root: &Path,
    request: &FileRequest,
    prepare: impl FnOnce(&Draft, &Revision) -> Result<PreparedFile, Error>,
    validate: impl Fn(Witness, Option<Witness>) -> Result<(), Error>,
) -> Result<Admission, Error> {
    admit_guarded_with_access(
        root,
        request,
        |draft, revision, _| prepare(draft, revision),
        validate,
        OriginalAccess::plain(),
    )
}

pub(crate) fn admit_guarded_with_access(
    root: &Path,
    request: &FileRequest,
    prepare: impl FnOnce(&Draft, &Revision, Option<&Projection>) -> Result<PreparedFile, Error>,
    validate: impl Fn(Witness, Option<Witness>) -> Result<(), Error>,
    access: OriginalAccess<'_>,
) -> Result<Admission, Error> {
    admit_file(root, request, prepare, Some(&validate), access)
}

type PresentationCheck<'a> = &'a dyn Fn(Witness, Option<Witness>) -> Result<(), Error>;

fn verify_presentation(
    db: &Connection,
    root: &Path,
    store: &StoreFile,
    documents: Option<Witness>,
    validate: PresentationCheck<'_>,
) -> Result<(), Error> {
    // Ask the VFS about the connection which owns this transaction. Opening a second ordinary
    // main-file descriptor here could release the process's POSIX SQLite locks when it closes.
    let mut moved: std::ffi::c_int = -1;
    let rc = unsafe {
        rusqlite::ffi::sqlite3_file_control(
            db.handle(),
            c"main".as_ptr(),
            rusqlite::ffi::SQLITE_FCNTL_HAS_MOVED,
            std::ptr::addr_of_mut!(moved).cast(),
        )
    };
    if rc != rusqlite::ffi::SQLITE_OK {
        return Err(Error::StoreUnavailable);
    }
    if moved != 0 {
        return Err(Error::StaleEvidence);
    }
    // Recheck the store retained by this writer. On Unix this only stats its original names.
    let owner = store.witness().map_err(|_| Error::StoreUnavailable)?;
    if DocumentStore::new(root)
        .identity()
        .map_err(|_| Error::StoreUnavailable)?
        != documents
    {
        return Err(Error::StaleEvidence);
    }
    validate(owner, documents)
}

fn admit_file(
    root: &Path,
    request: &FileRequest,
    prepare: impl FnOnce(&Draft, &Revision, Option<&Projection>) -> Result<PreparedFile, Error>,
    presentation: Option<PresentationCheck<'_>>,
    access: OriginalAccess<'_>,
) -> Result<Admission, Error> {
    if let Some(state) = check_with_access(root, request, access)? {
        return Ok(Admission::Existing(state));
    }
    let original = &request.anchor.original;
    let (retained, before) = {
        let bound = campaign_materials::store(root, false)?.ok_or(Error::ReviewUnavailable)?;
        let retained = access
            .lookup_in(&bound.db, original)?
            .ok_or(Error::ReviewUnavailable)?;
        bound.recheck().map_err(|_| Error::StoreUnavailable)?;
        let owner = bound
            .witness
            .witness()
            .map_err(|_| Error::StoreUnavailable)?;
        (retained, owner)
    };
    if retained.draft.request.kind != Kind::Letter || !request.anchor.matches(&retained.draft) {
        return Err(Error::ReviewUnavailable);
    }
    let result = with_current(root, &retained.draft, |expiry| {
        write_before_commit(root, |db, store| {
        let owner = store.witness().map_err(|_| Error::StoreUnavailable)?;
        if owner != before { return Err(Error::StoreUnavailable); }
        if let Some(existing) = read_claim(db, owner, request, access)? {
            return Ok(((Admission::Existing(existing.status(root)), None), None));
        }
        if !storage_schema::recognize(db)?.has_letter_drafts()
            || access.lookup_in(db, original)?.is_none_or(|stored| stored.draft != retained.draft || stored.local_letter != retained.local_letter) {
            return Err(Error::ReviewUnavailable);
        }
        let selected = read_revision(db, original, Some(request.revision_id))?.ok_or(Error::ReviewUnavailable)?;
        let current = read_revision(db, original, None)?.ok_or(Error::ReviewUnavailable)?;
        let reviewed = prepare(&retained.draft, &selected, retained.local_letter.as_deref())?;
        if reviewed.review_digest != request.review_digest { return Err(Error::RequestConflict); }
        if selected != current { return Ok(((Admission::Earlier(current), None), None)); }
        if reviewed.bytes.is_empty() || reviewed.bytes.len() > campaign_materials::DOCX_LIMIT { return Err(Error::InvalidRequest); }
        let inspected = crate::career_documents::inspect(filename(&Kind::Letter), reviewed.bytes.clone()).map_err(|_| Error::InvalidRequest)?;
        super::file::verify_local_claim(request, &retained, &selected, &reviewed.bytes, &inspected.metadata().content_digest, reviewed.bytes.len())?;
        let documents = DocumentStore::new(root).identity().map_err(|_| Error::StoreUnavailable)?;
        if documents.is_some_and(|id| id.0 != owner.0) { return Err(Error::StoreUnavailable); }
        let frozen = Frozen {
            request: request.clone(), revision_digest: evidence_digest(&current).map_err(|_| Error::StoreUnavailable)?,
            materials: owner, documents, token: Uuid::new_v4(), filename: filename(&Kind::Letter).into(),
            byte_length: reviewed.bytes.len(), content_digest: inspected.metadata().content_digest.clone(),
        };
        let request_id = request.request_id.to_string();
        let occupied: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE operation=?1)
                 OR EXISTS(SELECT 1 FROM cv_order_saves WHERE request=?1)
                 OR EXISTS(SELECT 1 FROM letter_draft_saves WHERE request=?1)
                 OR EXISTS(SELECT 1 FROM letter_draft_revisions WHERE revision=?1)",
            [&request_id], |r| r.get(0),
        ).map_err(|_| Error::StoreUnavailable)?;
        if occupied { return Err(Error::RequestConflict); }
        draft_order::wording::reject_admitted_key(db, request.request_id)?;
        storage_schema::require_no_graphical_review(db, request.request_id)?;
        #[cfg(test)]
        draft_order::tests::interrupt_letter_file_claim(root, db, "before-file-upgrade");
        if let Some(validate) = presentation {
            verify_presentation(db, root, store, documents, validate)?;
        }
        storage_schema::enable_letter_file_claims(db)?;
        #[cfg(test)]
        draft_order::tests::interrupt_letter_file_claim(root, db, "after-file-upgrade");
        db.execute(
            "INSERT INTO letter_file_claims(request,original,revision,frozen,binding_digest,docx) VALUES(?,?,?,?,?,?)",
            params![request_id,original.operation_id.to_string(),request.revision_id.to_string(),encode(&frozen)?,
                evidence_digest(&frozen).map_err(|_| Error::StoreUnavailable)?,reviewed.bytes],
        ).map_err(|_| Error::StoreUnavailable)?;
        #[cfg(test)]
        draft_order::tests::interrupt_letter_file_claim(root, db, "after-file-insert");
        Ok(((Admission::First, documents), Some(expiry)))
    }, |db, store, (admission, documents)| {
        if let Some(validate) = presentation && matches!(admission, Admission::First) {
            verify_presentation(db, root, store, *documents, validate)?;
        }
        Ok(())
    }, access).map(|(admission, _)| admission)
    });
    match result {
        Err(original_error) => match check_with_access(root, request, access)? {
            Some(state) => Ok(Admission::Existing(state)),
            None => Err(original_error),
        },
        ok => ok,
    }
}

/// A missing import after a previous executor started is ambiguous. Only an exact committed
/// Documents record can settle that state; a cold process never starts a second import.
#[cfg(test)]
pub(crate) fn finish(root: &Path, request: &FileRequest) -> Result<FileStatus, Error> {
    finish_with_access(root, request, OriginalAccess::plain())
}

pub(crate) fn finish_with_access(
    root: &Path,
    request: &FileRequest,
    access: OriginalAccess<'_>,
) -> Result<FileStatus, Error> {
    request.validate()?;
    let actor = Uuid::new_v4();
    let reserved = write(
        root,
        |db, owner| {
            let claim = read_claim(db, owner, request, access)?.ok_or(Error::ReviewUnavailable)?;
            let status = claim.status(root);
            if matches!(status, FileStatus::Pending) {
                let docs = DocumentStore::new(root);
                let before = docs.identity().map_err(|_| Error::StoreUnavailable)?;
                if claim
                    .frozen
                    .documents
                    .is_some_and(|recorded| !is_recorded_store(recorded, before))
                {
                    return Err(Error::StoreUnavailable);
                }
                access.recheck()?;
                let documents = docs
                    .claim_destination(ClaimDestination {
                        profile: owner.0,
                        existing: before,
                    })
                    .map_err(|_| Error::StoreUnavailable)?;
                let previous = claim.executor.as_ref().map(encode).transpose()?;
                let execution = Execution {
                    actor,
                    documents,
                    entered: false,
                };
                let changed = db.execute("UPDATE letter_file_claims SET executor=?1 WHERE request=?2 AND executor IS ?3 AND receipt IS NULL",
                params![encode(&execution)?,request.request_id.to_string(),previous]).map_err(|_| Error::StoreUnavailable)?;
                if changed != 1 {
                    return Err(Error::WriteOutcomeUnknown);
                }
                return Ok((None, None));
            }
            if let FileStatus::Saved(ref file) = status
                && claim.receipt.is_none()
            {
                record_receipt(db, request, &claim, file)?;
            }
            Ok((Some(status), None))
        },
        access,
    )?;
    if let Some(status) = reserved {
        return Ok(status);
    }
    // A later explicit finisher can replace this reservation until the irreversible boundary.
    // The superseded actor always re-reads its own token before it can enter the importer.
    #[cfg(test)]
    draft_order::tests::pause_at(root, "claimed-letter-reserved");
    let entered = write(
        root,
        |db, owner| {
            let claim =
                read_claim(db, owner, request, access)?.ok_or(Error::WriteOutcomeUnknown)?;
            let Some(execution) = claim
                .executor
                .as_ref()
                .filter(|execution| execution.actor == actor && !execution.entered)
            else {
                return Ok((Some(claim.status(root)), None));
            };
            let observed = claim.status(root);
            if !matches!(observed, FileStatus::Pending) {
                return Ok((Some(observed), None));
            }
            let started = Execution {
                actor,
                documents: execution.documents,
                entered: true,
            };
            let changed = db.execute("UPDATE letter_file_claims SET executor=?1 WHERE request=?2 AND executor=?3 AND receipt IS NULL",
            params![encode(&started)?,request.request_id.to_string(),encode(execution)?]).map_err(|_| Error::WriteOutcomeUnknown)?;
            if changed != 1 {
                return Err(Error::WriteOutcomeUnknown);
            }
            Ok((None, None))
        },
        access,
    )?;
    if let Some(status) = entered {
        return Ok(status);
    }
    write(
        root,
        |db, owner| {
            let claim =
                read_claim(db, owner, request, access)?.ok_or(Error::WriteOutcomeUnknown)?;
            #[cfg(test)]
            draft_order::tests::pause_at(root, "claimed-letter-before-import");
            let Some(execution) = claim
                .executor
                .as_ref()
                .filter(|execution| execution.actor == actor && execution.entered)
            else {
                return Ok((claim.status(root), None));
            };
            if claim.receipt.is_some() {
                return Ok((claim.status(root), None));
            }
            let file = match claim.custody(root)? {
                GeneratedFileCustody::Verified(file) => file,
                GeneratedFileCustody::Unavailable(file, _) => {
                    return Ok((
                        FileStatus::Unavailable {
                            recorded: Some(file),
                        },
                        None,
                    ));
                }
                GeneratedFileCustody::Pending => {
                    let docs = DocumentStore::new(root);
                    let destination = ClaimDestination {
                        profile: owner.0,
                        existing: Some(execution.documents),
                    };
                    access.recheck()?;
                    let imported = claim
                        .with_binding(|binding| docs.import_claimed_generated(binding, destination))
                        .map_err(|_| Error::WriteOutcomeUnknown)?;
                    match claim.custody(root)? {
                        GeneratedFileCustody::Verified(file) if file == imported => file,
                        _ => return Err(Error::WriteOutcomeUnknown),
                    }
                }
            };
            #[cfg(test)]
            draft_order::tests::pause_at(root, "claimed-letter-after-import");
            record_receipt(db, request, &claim, &file)?;
            Ok((FileStatus::Saved(file), None))
        },
        access,
    )
}

/// Rewrite one claim's recorded numbers, and its binding digest to match, as a
/// fixture for a claim written while the disk had other numbers.
#[cfg(test)]
pub(crate) fn rewrite_recorded_numbers(
    root: &Path,
    request: &FileRequest,
    admission: impl Fn(&mut Witness),
    execution: impl Fn(&mut Witness),
) {
    let db = Connection::open(root.join(campaign_materials::FILE)).unwrap();
    let id = request.request_id.to_string();
    let (frozen, executor): (String, Option<String>) = db
        .query_row(
            "SELECT frozen,executor FROM letter_file_claims WHERE request=?1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let mut frozen: Frozen = serde_json::from_str(&frozen).unwrap();
    admission(&mut frozen.materials);
    if let Some(documents) = &mut frozen.documents {
        admission(documents);
    }
    let executor = executor.map(|raw| {
        let mut recorded: Execution = serde_json::from_str(&raw).unwrap();
        execution(&mut recorded.documents);
        encode(&recorded).unwrap()
    });
    let changed = db
        .execute(
            "UPDATE letter_file_claims SET frozen=?1,binding_digest=?2,executor=?3 WHERE request=?4",
            params![
                encode(&frozen).unwrap(),
                evidence_digest(&frozen).unwrap(),
                executor,
                id
            ],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

fn record_receipt(
    db: &Connection,
    request: &FileRequest,
    claim: &Claim,
    file: &StoredDocument,
) -> Result<(), Error> {
    let execution = claim.executor.as_ref().ok_or(Error::StoreUnavailable)?;
    let changed = db.execute("UPDATE letter_file_claims SET receipt=?1 WHERE request=?2 AND executor=?3 AND receipt IS NULL",
        params![encode(file)?,request.request_id.to_string(),encode(execution)?]).map_err(|_| Error::WriteOutcomeUnknown)?;
    if changed != 1 {
        return Err(Error::WriteOutcomeUnknown);
    }
    Ok(())
}
