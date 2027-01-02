//! Private custody for explicitly selected, inert source documents.
//!
//! This module neither selects files nor authorizes external use. The caller must
//! resolve the private profile and obtain bytes through a native choice.
use crate::{
    career_document_db::{self, BoundDatabase, StoreKind},
    vacancies::VacancyError,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    io::Cursor,
    path::{Path, PathBuf},
};
use uuid::{Uuid, Variant};

#[cfg(target_os = "linux")]
mod open_application;

pub(crate) const APP: i64 = 0x4b444f43;
pub(crate) const FILE: &str = "career-documents.sqlite3";
const SCHEMA: &str = "CREATE TABLE document_versions(operation TEXT PRIMARY KEY NOT NULL,token TEXT NOT NULL,version_id TEXT NOT NULL UNIQUE,filename TEXT NOT NULL,format TEXT NOT NULL,interpretation TEXT NOT NULL,digest TEXT NOT NULL,byte_length INTEGER NOT NULL,bytes BLOB NOT NULL,duplicate_of TEXT,parent_version_id TEXT) STRICT";
const ORIGIN_SCHEMA: &str = "CREATE TABLE document_origins(version_id TEXT PRIMARY KEY NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('provided','generated')),review_operation TEXT,review_digest TEXT,CHECK((kind='provided' AND review_operation IS NULL AND review_digest IS NULL) OR (kind='generated' AND review_operation IS NOT NULL AND review_digest IS NOT NULL))) STRICT";
const DOCUMENT_LIMIT: usize = 16 * 1024 * 1024;
const TEXT_LIMIT: usize = 256 * 1024;
const MEMBER_LIMIT: usize = 32;
const TOTAL_MEMBER_LIMIT: usize = 64 * 1024 * 1024;
type HistorySourceRow = (Option<String>, Option<String>, u32, Vec<u8>);
type StoredRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    u32,
    Vec<u8>,
    Option<String>,
    Option<String>,
);
type CheckedRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    u32,
    Option<Vec<u8>>,
    Option<String>,
    Option<String>,
);

struct ImportOptions<'a> {
    inspection: &'a InspectedDocument,
    token: &'a str,
    expected_digest: &'a str,
    interpretation: &'a str,
    parent_version_id: Option<&'a str>,
    operation: &'a str,
    /// The review which made a generated file, with the format its record expects.
    reviewed: Option<(&'a str, DocumentFormat)>,
    interrupt: bool,
}

/// The formats of a file which can be sent. The store records one for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DocumentFormat {
    Pdf,
    Word,
}

impl DocumentFormat {
    pub(crate) const fn stored_name(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "docx",
        }
    }
    fn stored(format: &str) -> Option<Self> {
        [Self::Pdf, Self::Word]
            .into_iter()
            .find(|known| known.stored_name() == format)
    }
    /// What the ending of a name says, in any letter case.
    pub(crate) fn of_name(filename: &str) -> Option<Self> {
        let (_, ending) = filename.rsplit_once('.')?;
        Self::stored(&ending.to_ascii_lowercase())
    }
    pub(crate) const fn content_type(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Word => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        }
    }
    /// The stored format of a file, when its name ends in it.
    pub(crate) fn of_stored_file(format: &str, filename: &str) -> Option<Self> {
        Self::stored(format).filter(|stored| Self::of_name(filename) == Some(*stored))
    }
}

fn refused() -> VacancyError {
    VacancyError::new("document_invalid")
}
fn conflict() -> VacancyError {
    VacancyError::new("document_conflict")
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn valid_uuid(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|value| {
        value.get_version_num() == 4
            && value.get_variant() == Variant::RFC4122
            && value.hyphenated().to_string() == id
    })
}
pub(crate) fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
}
pub(crate) fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_interpretation(format: &str, role: &str) -> bool {
    matches!(
        (format, role),
        ("pdf" | "docx", "document")
            | ("text" | "markdown", "narrative" | "fact_candidate")
            | ("history_json", "history")
    )
}
fn duplicate_matches(
    db: &rusqlite::Connection,
    id: &str,
    duplicate: &str,
) -> Result<bool, VacancyError> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM document_versions a JOIN document_versions b ON b.version_id=? WHERE a.version_id=? AND a.digest=b.digest AND a.byte_length=b.byte_length AND a.bytes=b.bytes)", params![duplicate, id], |r| r.get(0))?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DocumentOrigin {
    Provided,
    Generated {
        review_operation: String,
        review_digest: String,
    },
}

fn origin(
    db: &rusqlite::Connection,
    version_id: &str,
    operation: &str,
) -> Result<DocumentOrigin, VacancyError> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version == 1 {
        return Ok(DocumentOrigin::Provided);
    }
    if version != 2 {
        return Err(VacancyError::store());
    }
    let row:Option<(String,Option<String>,Option<String>)>=db.query_row("SELECT kind,review_operation,review_digest FROM document_origins WHERE version_id=? AND length(CAST(kind AS BLOB))<=9 AND (review_operation IS NULL OR length(CAST(review_operation AS BLOB))<=36) AND (review_digest IS NULL OR length(CAST(review_digest AS BLOB))<=64)",[version_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    match row {
        Some((kind, None, None)) if kind == "provided" => Ok(DocumentOrigin::Provided),
        Some((kind, Some(review_operation), Some(review_digest)))
            if kind == "generated"
                && review_operation == operation
                && valid_uuid(&review_operation)
                && valid_digest(&review_digest) =>
        {
            Ok(DocumentOrigin::Generated {
                review_operation,
                review_digest,
            })
        }
        _ => Err(conflict()),
    }
}
fn origin_for_version(
    db: &rusqlite::Connection,
    version_id: &str,
) -> Result<DocumentOrigin, VacancyError> {
    let operation: Option<String> = db.query_row(
        "SELECT operation FROM document_versions WHERE version_id=? AND length(CAST(operation AS BLOB))<=36",
        [version_id], |r| r.get(0)
    ).optional()?;
    let operation = operation.ok_or_else(conflict)?;
    if !valid_uuid(&operation) {
        return Err(conflict());
    }
    origin(db, version_id, &operation)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMetadata {
    pub token: String,
    pub filename: String,
    pub format: String,
    pub content_digest: String,
    pub byte_length: usize,
}

/// Owns the exact snapshot inspected, not a path that can change afterwards.
pub struct InspectedDocument {
    metadata: DocumentMetadata,
    bytes: Vec<u8>,
}
impl InspectedDocument {
    pub fn metadata(&self) -> &DocumentMetadata {
        &self.metadata
    }
    pub fn text(&self) -> Option<&str> {
        matches!(self.metadata.format.as_str(), "text" | "markdown")
            .then(|| std::str::from_utf8(&self.bytes).ok())
            .flatten()
    }
    /// Rebind an explicit CLI inspection after re-reading the same exact bytes.
    pub fn bind_inspection(
        mut self,
        token: &str,
        expected_digest: &str,
    ) -> Result<Self, VacancyError> {
        if !valid_uuid(token)
            || !valid_digest(expected_digest)
            || self.metadata.content_digest != expected_digest
            || digest(&self.bytes) != expected_digest
        {
            return Err(conflict());
        }
        self.metadata.token = token.to_owned();
        Ok(self)
    }
}

pub fn inspect(filename: &str, bytes: Vec<u8>) -> Result<InspectedDocument, VacancyError> {
    if !valid_filename(filename) {
        return Err(refused());
    }
    let lower = filename.to_ascii_lowercase();
    let format = if lower.ends_with(".pdf") {
        if bytes.len() > DOCUMENT_LIMIT || !bytes.starts_with(b"%PDF-") {
            return Err(refused());
        }
        "pdf"
    } else if lower.ends_with(".docx") {
        if bytes.len() > DOCUMENT_LIMIT {
            return Err(refused());
        }
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|_| refused())?;
        if archive.len() > 4096 {
            return Err(refused());
        }
        let mut content_types = false;
        let mut document = false;
        for index in 0..archive.len() {
            let file = archive.by_index(index).map_err(|_| refused())?;
            let name = file.name().map_err(|_| refused())?;
            if name.contains('\\')
                || name.starts_with('/')
                || name.split('/').any(|p| p == "..")
                || name.to_ascii_lowercase().contains("vbaproject")
            {
                return Err(refused());
            }
            content_types |= name == "[Content_Types].xml";
            document |= name == "word/document.xml";
        }
        if !content_types || !document {
            return Err(refused());
        }
        "docx"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        if bytes.len() > TEXT_LIMIT || bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
            return Err(refused());
        }
        if lower.ends_with(".md") {
            "markdown"
        } else {
            "text"
        }
    } else {
        return Err(VacancyError::new("document_unsupported"));
    };
    if bytes.is_empty() {
        return Err(refused());
    }
    Ok(InspectedDocument {
        metadata: DocumentMetadata {
            token: Uuid::new_v4().to_string(),
            filename: filename.to_owned(),
            format: format.to_owned(),
            content_digest: digest(&bytes),
            byte_length: bytes.len(),
        },
        bytes,
    })
}
/// A separate path ensures ordinary document selection does not silently import history.
pub fn inspect_history_document(
    filename: &str,
    preview: &crate::career_history::HistoryPreview,
) -> Result<InspectedDocument, VacancyError> {
    if !valid_filename(filename) || !filename.to_ascii_lowercase().ends_with(".json") {
        return Err(refused());
    }
    let bytes = preview.bytes().to_vec();
    Ok(InspectedDocument {
        metadata: DocumentMetadata {
            token: Uuid::new_v4().to_string(),
            filename: filename.to_owned(),
            format: "history_json".to_owned(),
            content_digest: digest(&bytes),
            byte_length: bytes.len(),
        },
        bytes,
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredDocument {
    pub file_version_id: String,
    pub filename: String,
    pub format: String,
    pub interpretation: String,
    pub content_digest: String,
    pub byte_length: u32,
    pub duplicate_of: Option<String>,
    pub parent_version_id: Option<String>,
}
#[derive(Clone, Copy)]
pub(crate) struct ClaimDestination {
    pub profile: (u64, u64),
    pub existing: Option<crate::store_file::Witness>,
}
pub(crate) struct GeneratedFileBinding<'a> {
    pub operation: &'a str,
    pub review_digest: &'a str,
    pub token: &'a str,
    pub filename: &'a str,
    pub content_digest: &'a str,
    pub bytes: &'a [u8],
    pub format: DocumentFormat,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RecordedFileUnavailable {
    MissingBytes,
    LengthMismatch,
    DigestMismatch,
    UnreadableBytes,
}

pub(crate) enum GeneratedFileCustody {
    Pending,
    Verified(StoredDocument),
    Unavailable(StoredDocument, RecordedFileUnavailable),
}
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateMatch {
    pub file_version_id: String,
    pub filename: String,
}
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListedDocumentOrigin {
    Provided,
    Generated,
}

#[derive(Serialize)]
pub struct ListedDocument {
    #[serde(flatten)]
    pub document: StoredDocument,
    pub origin: ListedDocumentOrigin,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentList {
    pub documents: Vec<ListedDocument>,
    pub next_before: Option<String>,
}

fn document_schema_identity(db: &rusqlite::Connection) -> Result<(i64, i64, i64), VacancyError> {
    Ok(db.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

fn require_initialized_document_schema(
    db: &rusqlite::Connection,
    identity: (i64, i64, i64),
) -> Result<(), VacancyError> {
    let schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='document_versions'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let origin_schema: Option<String> = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE name='document_origins'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let valid = (identity == (APP, 1, 1) && origin_schema.is_none())
        || (identity == (APP, 2, 2) && origin_schema.as_deref() == Some(ORIGIN_SCHEMA));
    if !valid || schema.as_deref() != Some(SCHEMA) {
        return Err(VacancyError::store());
    }
    Ok(())
}

fn generated_file_custody(
    db: &rusqlite::Connection,
    version: i64,
    expected: GeneratedFileBinding<'_>,
) -> Result<GeneratedFileCustody, VacancyError> {
    let row: Option<(String, StoredDocument)> = db
        .query_row(
            "SELECT CASE WHEN length(CAST(token AS BLOB))<=36 THEN token END,
                    CASE WHEN length(CAST(version_id AS BLOB))<=36 THEN version_id END,
                    CASE WHEN length(CAST(filename AS BLOB))<=255 THEN filename END,
                    CASE WHEN length(CAST(format AS BLOB))<=4 THEN format END,
                    CASE WHEN length(CAST(interpretation AS BLOB))<=8 THEN interpretation END,
                    CASE WHEN length(CAST(digest AS BLOB))<=64 THEN digest END, byte_length,
                    CASE WHEN length(CAST(duplicate_of AS BLOB))>36 THEN '' ELSE duplicate_of END,
                    parent_version_id IS NULL
             FROM document_versions WHERE operation=?",
            [expected.operation],
            |r| {
                if !r.get::<_, bool>(8)? {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                Ok((
                    r.get(0)?,
                    StoredDocument {
                        file_version_id: r.get(1)?,
                        filename: r.get(2)?,
                        format: r.get(3)?,
                        interpretation: r.get(4)?,
                        content_digest: r.get(5)?,
                        byte_length: r.get(6)?,
                        duplicate_of: r.get(7)?,
                        parent_version_id: None,
                    },
                ))
            },
        )
        .optional()?;
    let token_conflict: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM document_versions WHERE token=? AND operation<>?)",
        params![expected.token, expected.operation],
        |r| r.get(0),
    )?;
    let version_id = row.as_ref().map(|(_, file)| file.file_version_id.as_str());
    let other_origin: bool = version == 2
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM document_origins WHERE review_operation=?1 AND (?2 IS NULL OR version_id<>?2))",
            params![expected.operation, version_id],
            |r| r.get(0),
        )?;
    if token_conflict || other_origin {
        return Err(conflict());
    }
    let Some((token, mut file)) = row else {
        return Ok(GeneratedFileCustody::Pending);
    };
    if token != expected.token
        || !valid_uuid(&file.file_version_id)
        || file.filename != expected.filename
        || DocumentFormat::of_stored_file(&file.format, &file.filename) != Some(expected.format)
        || file.interpretation != "document"
        || file.content_digest != expected.content_digest
        || file.byte_length as usize != expected.bytes.len()
        || origin(db, &file.file_version_id, expected.operation)?
            != (DocumentOrigin::Generated {
                review_operation: expected.operation.into(),
                review_digest: expected.review_digest.into(),
            })
    {
        return Err(conflict());
    }
    if let Some(duplicate) = &file.duplicate_of {
        let matches = valid_uuid(duplicate)
            && duplicate != &file.file_version_id
            && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM document_versions WHERE version_id=? AND digest=? AND byte_length=?)",
                params![duplicate, file.content_digest, file.byte_length],
                |r| r.get::<_, bool>(0),
            )?;
        if !matches {
            return Err(conflict());
        }
    }

    // The bound metadata and Generated origin are known before attempting to
    // read bytes. A corrupt or oversized blob cannot enlarge that read.
    let bytes: Result<(i64, Option<Vec<u8>>), _> = db.query_row(
        "SELECT length(bytes),CASE WHEN length(bytes)=?1 THEN bytes END
         FROM document_versions WHERE operation=?2 AND version_id=?3",
        params![file.byte_length, expected.operation, file.file_version_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    let reason = match bytes {
        Ok((0, _)) => RecordedFileUnavailable::MissingBytes,
        Ok((length, _)) if length != i64::from(file.byte_length) => {
            RecordedFileUnavailable::LengthMismatch
        }
        Ok((_, Some(bytes))) if bytes == expected.bytes => {
            if let Some(duplicate) = &file.duplicate_of {
                let peer_bytes: Option<Vec<u8>> = db.query_row(
                    "SELECT CASE WHEN length(bytes)=? THEN bytes END
                     FROM document_versions WHERE version_id=?",
                    params![file.byte_length, duplicate],
                    |r| r.get(0),
                )?;
                if peer_bytes.as_deref() != Some(expected.bytes) {
                    return Err(conflict());
                }
            }
            return Ok(GeneratedFileCustody::Verified(file));
        }
        Ok((_, Some(_))) => RecordedFileUnavailable::DigestMismatch,
        _ => RecordedFileUnavailable::UnreadableBytes,
    };
    // Recorded identity survives unavailable bytes, but equality cannot be reverified.
    file.duplicate_of = None;
    Ok(GeneratedFileCustody::Unavailable(file, reason))
}

#[derive(Clone)]
pub struct DocumentStore(PathBuf);
impl DocumentStore {
    pub fn new(private_profile: &Path) -> Self {
        Self(private_profile.join(FILE))
    }
    pub(crate) fn identity(&self) -> Result<Option<crate::store_file::Witness>, VacancyError> {
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        match std::fs::symlink_metadata(&self.0) {
            Ok(_) => crate::store_file::StoreFile::bind(root, FILE, true)
                .and_then(|store| store.witness())
                .map(Some)
                .map_err(|_| VacancyError::store()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                for suffix in ["-wal", "-shm", "-journal"] {
                    if !matches!(std::fs::symlink_metadata(root.join(format!("{FILE}{suffix}"))),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound)
                    {
                        return Err(VacancyError::store());
                    }
                }
                Ok(None)
            }
            Err(_) => Err(VacancyError::store()),
        }
    }

    /// Describe a possible Generated destination without creating a store or an
    /// origin. Existing stores must pass the ordinary read-only schema check.
    pub(crate) fn read_file_destination(
        &self,
    ) -> Result<Option<crate::store_file::Witness>, VacancyError> {
        let existing = self.connection(false)?;
        let observed = existing
            .as_ref()
            .map(|bound| {
                bound.recheck()?;
                bound.witness.witness().map_err(|_| VacancyError::store())
            })
            .transpose()?;
        if self.identity()? != observed {
            return Err(VacancyError::store());
        }
        Ok(observed)
    }

    /// Called only by a deliberately settling, still-unspent Materials file claim.
    pub(crate) fn claim_destination(
        &self,
        owner: ClaimDestination,
    ) -> Result<crate::store_file::Witness, VacancyError> {
        let bound = self
            .connection_for_owner(true, Some(owner))?
            .ok_or_else(VacancyError::store)?;
        bound.witness.witness().map_err(|_| VacancyError::store())
    }

    pub(crate) fn claim_graphical_destination(
        &self,
        owner: ClaimDestination,
    ) -> Result<crate::store_file::Witness, VacancyError> {
        if owner.existing.is_some() {
            return self.claim_destination(owner);
        }
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        let bound = career_document_db::create_claimed_documents(root, FILE, owner.profile)?;
        let bound = Self::initialize_connection(bound, true, Some(owner))?;
        bound.witness.witness().map_err(|_| VacancyError::store())
    }

    fn connection(&self, create: bool) -> Result<Option<BoundDatabase>, VacancyError> {
        self.connection_for_owner(create, None)
    }

    fn connection_for_owner(
        &self,
        create: bool,
        owner: Option<ClaimDestination>,
    ) -> Result<Option<BoundDatabase>, VacancyError> {
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        let opened = if owner.is_some_and(|owner| owner.existing.is_some()) {
            career_document_db::open_existing_writer(root, FILE, StoreKind::Documents)?
        } else {
            career_document_db::open(root, FILE, create, StoreKind::Documents)?
        };
        let Some(bound) = opened else {
            return Ok(None);
        };
        Self::initialize_connection(bound, create, owner).map(Some)
    }

    fn initialize_connection(
        mut bound: BoundDatabase,
        create: bool,
        owner: Option<ClaimDestination>,
    ) -> Result<BoundDatabase, VacancyError> {
        if let Some(owner) = owner {
            let actual = bound.witness.witness().map_err(|_| VacancyError::store())?;
            if owner.profile != actual.0
                || owner.existing.is_some_and(|expected| actual != expected)
            {
                return Err(VacancyError::store());
            }
        }
        let tx = bound.db.transaction_with_behavior(if create {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })?;
        let identity = document_schema_identity(&tx)?;
        if create && owner.is_none_or(|o| o.existing.is_none()) && identity == (0, 0, 0) {
            tx.execute(SCHEMA, [])?;
            tx.pragma_update(None, "application_id", APP)?;
            tx.pragma_update(None, "user_version", 1)?;
        } else {
            require_initialized_document_schema(&tx, identity)?;
        }
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(bound)
    }

    /// Resolve a retained Generated import in one initialized, read-only snapshot.
    pub(crate) fn read_generated_file(
        &self,
        expected: GeneratedFileBinding<'_>,
    ) -> Result<GeneratedFileCustody, VacancyError> {
        self.with_generated_file(expected, |_, custody| Ok(custody))
    }

    /// Verify custody for an independently recorded letter receipt. On a
    /// byte failure the normal reader suppresses duplicate equality, so match
    /// the original stored pointer separately without implying byte equality.
    pub(crate) fn read_recorded_letter_file(
        &self,
        expected: GeneratedFileBinding<'_>,
        recorded: &StoredDocument,
    ) -> Result<GeneratedFileCustody, VacancyError> {
        self.with_generated_file(expected, |db, custody| {
            match &custody {
                GeneratedFileCustody::Verified(file) if file == recorded => {}
                GeneratedFileCustody::Unavailable(file, _) => {
                    let duplicate: Option<String> = db.query_row(
                        "SELECT duplicate_of FROM document_versions WHERE version_id=?1
                         AND (duplicate_of IS NULL OR length(CAST(duplicate_of AS BLOB))=36)",
                        [&recorded.file_version_id],
                        |row| row.get(0),
                    )?;
                    let mut expected = recorded.clone();
                    expected.duplicate_of = None;
                    if file != &expected || duplicate != recorded.duplicate_of {
                        return Err(conflict());
                    }
                }
                _ => return Err(conflict()),
            }
            Ok(custody)
        })
    }

    /// Check the selected CV and its direct duplicate reference in the same
    /// snapshot that verified the generated origin, import token and bytes.
    pub(crate) fn read_saved_campaign_cv(
        &self,
        expected: GeneratedFileBinding<'_>,
    ) -> Result<(StoredDocument, Vec<u8>), VacancyError> {
        self.with_generated_file(expected, |db, custody| {
            let GeneratedFileCustody::Verified(file) = custody else {
                return Err(conflict());
            };
            // Match import_for_owner's first exact file. A later damaged peer
            // cannot change the reference the writer chose for this version.
            let (first, original, bytes): (String, bool, Vec<u8>) = db.query_row(
                "SELECT CASE WHEN length(CAST(peer.version_id AS BLOB))=36 THEN peer.version_id END,
                        peer.duplicate_of IS NULL, selected.bytes
                 FROM document_versions AS selected JOIN document_versions AS peer
                   ON peer.digest=selected.digest AND peer.byte_length=selected.byte_length
                  AND CASE WHEN length(peer.bytes)=selected.byte_length THEN peer.bytes=selected.bytes END
                 WHERE selected.version_id=? AND length(selected.bytes)=?
                 ORDER BY peer.rowid LIMIT 1",
                params![file.file_version_id, file.byte_length],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let duplicate = (first != file.file_version_id).then_some(first.as_str());
            if !original || !valid_uuid(&first) || file.duplicate_of.as_deref() != duplicate {
                return Err(conflict());
            }
            if duplicate.is_some() {
                origin_for_version(db, &first)?;
            }
            Ok((file, bytes))
        })
    }

    fn with_generated_file<T>(
        &self,
        expected: GeneratedFileBinding<'_>,
        read: impl FnOnce(&rusqlite::Connection, GeneratedFileCustody) -> Result<T, VacancyError>,
    ) -> Result<T, VacancyError> {
        if !valid_uuid(expected.operation)
            || !valid_uuid(expected.token)
            || !valid_digest(expected.review_digest)
            || !valid_digest(expected.content_digest)
            || !valid_filename(expected.filename)
            || expected.bytes.is_empty()
            || expected.bytes.len() > DOCUMENT_LIMIT
            || digest(expected.bytes) != expected.content_digest
        {
            return Err(conflict());
        }
        let root = self.0.parent().ok_or_else(VacancyError::store)?;
        let mut bound = career_document_db::open(root, FILE, false, StoreKind::Documents)?
            .ok_or_else(VacancyError::store)?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        let identity = document_schema_identity(&tx)?;
        require_initialized_document_schema(&tx, identity)?;
        let custody = generated_file_custody(&tx, identity.1, expected)?;
        let result = read(&tx, custody)?;
        career_document_db::check_read_snapshot(&bound.witness, root, FILE)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(result)
    }
    /// An exact comparison, not a digest-only inference; does not create storage.
    pub fn find_duplicate(
        &self,
        inspection: &InspectedDocument,
    ) -> Result<Option<DuplicateMatch>, VacancyError> {
        if digest(&inspection.bytes) != inspection.metadata.content_digest
            || inspection.bytes.len() != inspection.metadata.byte_length
        {
            return Err(conflict());
        }
        let Some(bound) = self.connection(false)? else {
            return Ok(None);
        };
        let found: Option<(String, String)> = bound.db.query_row("SELECT version_id,filename FROM document_versions WHERE digest=? AND byte_length=? AND bytes=? ORDER BY rowid LIMIT 1", params![inspection.metadata.content_digest, inspection.bytes.len() as u32, inspection.bytes], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((id, _)) = &found {
            origin_for_version(&bound.db, id)?;
        }
        bound.recheck()?;
        match found {
            None => Ok(None),
            Some((file_version_id, filename))
                if valid_uuid(&file_version_id) && valid_filename(&filename) =>
            {
                Ok(Some(DuplicateMatch {
                    file_version_id,
                    filename,
                }))
            }
            _ => Err(conflict()),
        }
    }
    pub fn import(
        &self,
        inspection: &InspectedDocument,
        token: &str,
        expected_digest: &str,
        interpretation: &str,
        parent_version_id: Option<&str>,
        operation: &str,
    ) -> Result<StoredDocument, VacancyError> {
        self.import_inner(ImportOptions {
            inspection,
            token,
            expected_digest,
            interpretation,
            parent_version_id,
            operation,
            reviewed: None,
            interrupt: false,
        })
    }
    /// Generated bytes and the exact reviewed origin are admitted atomically.
    pub(crate) fn import_generated(
        &self,
        inspection: &InspectedDocument,
        token: &str,
        expected_digest: &str,
        operation: &str,
        review_digest: &str,
        format: DocumentFormat,
    ) -> Result<StoredDocument, VacancyError> {
        self.import_inner(ImportOptions {
            inspection,
            token,
            expected_digest,
            interpretation: "document",
            parent_version_id: None,
            operation,
            reviewed: Some((review_digest, format)),
            interrupt: false,
        })
    }
    /// Rejoin the selected profile and its existing leaf inside the real importer's bound open.
    pub(crate) fn import_claimed_generated(
        &self,
        binding: GeneratedFileBinding<'_>,
        owner: ClaimDestination,
    ) -> Result<StoredDocument, VacancyError> {
        let inspected = inspect(binding.filename, binding.bytes.to_vec())?
            .bind_inspection(binding.token, binding.content_digest)?;
        self.import_for_owner(
            ImportOptions {
                inspection: &inspected,
                token: binding.token,
                expected_digest: binding.content_digest,
                interpretation: "document",
                parent_version_id: None,
                operation: binding.operation,
                reviewed: Some((binding.review_digest, binding.format)),
                interrupt: false,
            },
            Some(owner),
        )
    }

    fn import_inner(&self, input: ImportOptions<'_>) -> Result<StoredDocument, VacancyError> {
        self.import_for_owner(input, None)
    }

    fn import_for_owner(
        &self,
        input: ImportOptions<'_>,
        owner: Option<ClaimDestination>,
    ) -> Result<StoredDocument, VacancyError> {
        let ImportOptions {
            inspection,
            token,
            expected_digest,
            interpretation,
            parent_version_id,
            operation,
            reviewed,
            interrupt,
        } = input;
        let review_digest = reviewed.map(|(digest, _)| digest);
        if !valid_uuid(operation)
            || token != inspection.metadata.token
            || expected_digest != inspection.metadata.content_digest
            || digest(&inspection.bytes) != expected_digest
            || inspection.bytes.len() != inspection.metadata.byte_length
            || parent_version_id.is_some_and(|id| !valid_uuid(id))
            || !valid_interpretation(&inspection.metadata.format, interpretation)
            || reviewed.is_some_and(|(value, format)| {
                !valid_digest(value)
                    || inspection.metadata.format != format.stored_name()
                    || interpretation != "document"
                    || parent_version_id.is_some()
            })
        {
            return Err(refused());
        }
        let mut bound = self
            .connection_for_owner(true, owner)?
            .ok_or_else(VacancyError::store)?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<StoredRow> = tx.query_row(
            "SELECT token,version_id,filename,format,interpretation,digest,byte_length,bytes,duplicate_of,parent_version_id FROM document_versions WHERE operation=?", [operation],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?))).optional()?;
        if let Some((
            old_token,
            id,
            filename,
            format,
            old_role,
            old_digest,
            length,
            bytes,
            duplicate_of,
            parent,
        )) = existing
        {
            let expected_origin = match review_digest {
                Some(value) => DocumentOrigin::Generated {
                    review_operation: operation.to_owned(),
                    review_digest: value.to_owned(),
                },
                None => DocumentOrigin::Provided,
            };
            if old_token != token
                || filename != inspection.metadata.filename
                || format != inspection.metadata.format
                || old_role != interpretation
                || old_digest != expected_digest
                || length as usize != bytes.len()
                || bytes != inspection.bytes
                || parent.as_deref() != parent_version_id
                || origin(&tx, &id, operation)? != expected_origin
            {
                return Err(conflict());
            }
            if let Some(other) = &duplicate_of
                && (!valid_uuid(other) || other == &id || !duplicate_matches(&tx, &id, other)?)
            {
                return Err(conflict());
            }
            career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
            tx.commit()?;
            bound.recheck()?;
            return Ok(StoredDocument {
                file_version_id: id,
                filename,
                format,
                interpretation: old_role,
                content_digest: old_digest,
                byte_length: length,
                duplicate_of,
                parent_version_id: parent,
            });
        }
        if let Some(parent) = parent_version_id {
            let eligible: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM document_versions WHERE version_id=? AND format=? AND interpretation=?)", params![parent, inspection.metadata.format, interpretation], |r| r.get(0))?;
            if !eligible {
                return Err(conflict());
            }
            origin_for_version(&tx, parent)?;
        }
        let duplicate_of: Option<String> = tx.query_row("SELECT version_id FROM document_versions WHERE digest=? AND byte_length=? AND bytes=? ORDER BY rowid LIMIT 1", params![expected_digest, inspection.bytes.len() as u32, inspection.bytes], |r| r.get(0)).optional()?;
        if duplicate_of.as_deref().is_some_and(|id| !valid_uuid(id)) {
            return Err(conflict());
        }
        if let Some(id) = &duplicate_of {
            origin_for_version(&tx, id)?;
        }
        let result = StoredDocument {
            file_version_id: Uuid::new_v4().to_string(),
            filename: inspection.metadata.filename.clone(),
            format: inspection.metadata.format.clone(),
            interpretation: interpretation.to_owned(),
            content_digest: expected_digest.to_owned(),
            byte_length: inspection.bytes.len() as u32,
            duplicate_of,
            parent_version_id: parent_version_id.map(str::to_owned),
        };
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if review_digest.is_some() && version == 1 {
            tx.execute(ORIGIN_SCHEMA, [])?;
            tx.execute("INSERT INTO document_origins(version_id,kind) SELECT version_id,'provided' FROM document_versions", [])?;
            tx.pragma_update(None, "user_version", 2)?;
        }
        tx.execute("INSERT INTO document_versions(operation,token,version_id,filename,format,interpretation,digest,byte_length,bytes,duplicate_of,parent_version_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            params![operation, token, result.file_version_id, result.filename, result.format, result.interpretation, result.content_digest, result.byte_length, inspection.bytes, result.duplicate_of, result.parent_version_id])?;
        if version == 2 || review_digest.is_some() {
            match review_digest {
                Some(value) => tx.execute("INSERT INTO document_origins(version_id,kind,review_operation,review_digest) VALUES(?,'generated',?,?)", params![result.file_version_id, operation, value])?,
                None => tx.execute("INSERT INTO document_origins(version_id,kind) VALUES(?,'provided')", [&result.file_version_id])?,
            };
        }
        if interrupt {
            return Err(VacancyError::store());
        }
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)?;
        tx.commit()?;
        bound.recheck()?;
        Ok(result)
    }
    /// Read the exact operation after a lost response; this never starts an import.
    pub fn check_import(
        &self,
        operation: &str,
        token: &str,
        expected_digest: &str,
    ) -> Result<Option<StoredDocument>, VacancyError> {
        if !valid_uuid(operation) || !valid_uuid(token) || !valid_digest(expected_digest) {
            return Err(refused());
        }
        let Some(bound) = self.connection(false)? else {
            return Ok(None);
        };
        let row: Option<CheckedRow> = bound.db.query_row(
            "SELECT token,version_id,filename,format,interpretation,digest,byte_length,CASE WHEN length(bytes)<=? THEN bytes ELSE NULL END,duplicate_of,parent_version_id FROM document_versions WHERE operation=?",
            params![DOCUMENT_LIMIT as u32, operation],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?)),
        ).optional()?;
        let Some((
            stored_token,
            id,
            filename,
            format,
            interpretation,
            stored_digest,
            length,
            bytes,
            duplicate_of,
            parent_version_id,
        )) = row
        else {
            bound.recheck()?;
            return Ok(None);
        };
        let bytes = bytes.ok_or_else(conflict)?;
        if stored_token != token
            || stored_digest != expected_digest
            || !valid_uuid(&id)
            || !valid_filename(&filename)
            || length as usize != bytes.len()
            || digest(&bytes) != stored_digest
            || duplicate_of
                .as_deref()
                .is_some_and(|value| !valid_uuid(value) || value == id)
            || parent_version_id
                .as_deref()
                .is_some_and(|value| !valid_uuid(value) || value == id)
            || !valid_interpretation(&format, &interpretation)
        {
            return Err(conflict());
        }
        if let Some(parent) = &parent_version_id {
            let valid: bool = bound.db.query_row("SELECT EXISTS(SELECT 1 FROM document_versions WHERE version_id=? AND format=? AND interpretation=?)", params![parent, format, interpretation], |r| r.get(0))?;
            if !valid {
                return Err(conflict());
            }
        }
        if let Some(other) = &duplicate_of
            && !duplicate_matches(&bound.db, &id, other)?
        {
            return Err(conflict());
        }
        origin(&bound.db, &id, operation)?;
        bound.recheck()?;
        Ok(Some(StoredDocument {
            file_version_id: id,
            filename,
            format,
            interpretation,
            content_digest: stored_digest,
            byte_length: length,
            duplicate_of,
            parent_version_id,
        }))
    }
    /// Metadata is informational; byte custody is checked again on use.
    pub fn list_documents(&self, before: Option<&str>) -> Result<DocumentList, VacancyError> {
        if before.is_some_and(|id| !valid_uuid(id)) {
            return Err(refused());
        }
        let Some(bound) = self.connection(false)? else {
            if before.is_some() {
                return Err(conflict());
            }
            return Ok(DocumentList {
                documents: Vec::new(),
                next_before: None,
            });
        };
        let boundary: Option<i64> = match before {
            Some(id) => Some(
                bound
                    .db
                    .query_row(
                        "SELECT rowid FROM document_versions WHERE version_id=?",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or_else(conflict)?,
            ),
            None => None,
        };
        let mut stmt = bound.db.prepare("SELECT version_id,filename,format,interpretation,digest,byte_length,duplicate_of,length(bytes),parent_version_id,operation FROM document_versions WHERE (?1 IS NULL OR rowid < ?1) ORDER BY rowid DESC LIMIT 101")?;
        let mut rows = stmt.query([boundary])?;
        let mut documents = Vec::new();
        while let Some(row) = rows.next()? {
            let entry = StoredDocument {
                file_version_id: row.get(0)?,
                filename: row.get(1)?,
                format: row.get(2)?,
                interpretation: row.get(3)?,
                content_digest: row.get(4)?,
                byte_length: row.get(5)?,
                duplicate_of: row.get(6)?,
                parent_version_id: row.get(8)?,
            };
            let actual: u32 = row.get(7)?;
            let operation: String = row.get(9)?;
            if !valid_uuid(&entry.file_version_id)
                || !valid_filename(&entry.filename)
                || !valid_digest(&entry.content_digest)
                || entry.byte_length == 0
                || entry.byte_length != actual
                || actual as usize > DOCUMENT_LIMIT
                || (matches!(entry.format.as_str(), "text" | "markdown")
                    && actual as usize > TEXT_LIMIT)
                || (entry.format == "history_json" && actual as usize > 1024 * 1024)
                || entry
                    .duplicate_of
                    .as_deref()
                    .is_some_and(|id| !valid_uuid(id) || id == entry.file_version_id)
                || entry
                    .parent_version_id
                    .as_deref()
                    .is_some_and(|id| !valid_uuid(id) || id == entry.file_version_id)
                || !valid_interpretation(&entry.format, &entry.interpretation)
                || !valid_uuid(&operation)
            {
                return Err(conflict());
            }
            let origin = match origin(&bound.db, &entry.file_version_id, &operation)? {
                DocumentOrigin::Provided => ListedDocumentOrigin::Provided,
                DocumentOrigin::Generated { .. } => ListedDocumentOrigin::Generated,
            };
            if let Some(duplicate) = &entry.duplicate_of {
                let equal = duplicate_matches(&bound.db, &entry.file_version_id, duplicate)?;
                if !equal {
                    return Err(conflict());
                }
            }
            if let Some(parent) = &entry.parent_version_id {
                let valid: bool = bound.db.query_row("SELECT EXISTS(SELECT 1 FROM document_versions WHERE version_id=? AND format=? AND interpretation=?)", params![parent, entry.format, entry.interpretation], |r| r.get(0))?;
                if !valid {
                    return Err(conflict());
                }
            }
            documents.push(ListedDocument {
                document: entry,
                origin,
            });
        }
        let has_more = documents.len() > 100;
        documents.truncate(100);
        let next_before = if has_more {
            documents
                .last()
                .map(|item| item.document.file_version_id.clone())
        } else {
            None
        };
        bound.recheck()?;
        Ok(DocumentList {
            documents,
            next_before,
        })
    }
    /// Return only the exact retained history source for the native mapping flow.
    pub fn read_history_source(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<Vec<u8>, VacancyError> {
        self.read_named_history_source(file_version_id, content_digest)
            .map(|(_, bytes)| bytes)
    }
    pub(crate) fn read_named_history_source(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<(String, Vec<u8>), VacancyError> {
        if !valid_uuid(file_version_id) || !valid_digest(content_digest) {
            return Err(refused());
        }
        let bound = self.connection(false)?.ok_or_else(VacancyError::store)?;
        let row: Option<HistorySourceRow> = bound.db.query_row(
            "SELECT CASE WHEN length(CAST(filename AS BLOB))<=255 THEN filename END,
                    CASE WHEN length(CAST(digest AS BLOB))<=64 THEN digest END,
                    byte_length,bytes FROM document_versions
             WHERE version_id=? AND format='history_json' AND interpretation='history' AND length(bytes)<=?",
            params![file_version_id, 1024u32 * 1024],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional()?;
        let (filename, stored_digest, length, bytes) = row.ok_or_else(conflict)?;
        let filename = filename.ok_or_else(conflict)?;
        let stored_digest = stored_digest.ok_or_else(conflict)?;
        if !valid_filename(&filename)
            || stored_digest != content_digest
            || length as usize != bytes.len()
            || digest(&bytes) != stored_digest
        {
            return Err(conflict());
        }
        if origin_for_version(&bound.db, file_version_id)? != DocumentOrigin::Provided {
            return Err(conflict());
        }
        bound.recheck()?;
        Ok((filename, bytes))
    }
    /// Return the exact retained narrative only to a native review owner.
    pub(crate) fn read_narrative_source(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<String, VacancyError> {
        self.narrative_version(file_version_id, content_digest)
            .map(|(_, text)| text)
    }

    /// The displayed basename and the selected literal must come from the same
    /// immutable Provided version, even when two versions contain identical bytes.
    pub(crate) fn read_named_narrative_source(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<(String, String), VacancyError> {
        let (filename, text) = self.narrative_version(file_version_id, content_digest)?;
        let filename = filename
            .filter(|name| valid_filename(name))
            .ok_or_else(conflict)?;
        Ok((filename, text))
    }

    fn narrative_version(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<(Option<String>, String), VacancyError> {
        self.with_narrative_version(file_version_id, content_digest, |filename, text, _| {
            (filename, text)
        })
    }

    /// Keep a verified Provided version open for a synchronous material claim.
    /// No lock is retained while an applicant is reading or choosing an excerpt.
    pub(crate) fn with_narrative_version<T>(
        &self,
        file_version_id: &str,
        content_digest: &str,
        action: impl FnOnce(Option<String>, String, &dyn Fn() -> Result<(), VacancyError>) -> T,
    ) -> Result<T, VacancyError> {
        if !valid_uuid(file_version_id) || !valid_digest(content_digest) {
            return Err(refused());
        }
        let mut bound = self.connection(false)?.ok_or_else(VacancyError::store)?;
        let tx = bound.db.transaction()?;
        let row: Option<(Option<String>, String, u32, Vec<u8>)> = tx.query_row(
            "SELECT CASE WHEN length(CAST(filename AS BLOB))<=255 THEN filename END, digest,byte_length,bytes FROM document_versions WHERE version_id=? AND format IN ('text','markdown') AND interpretation='narrative' AND length(bytes)<=? AND length(CAST(digest AS BLOB))<=64",
            params![file_version_id, TEXT_LIMIT as u32],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).optional()?;
        let (filename, stored_digest, length, bytes) = row.ok_or_else(conflict)?;
        if stored_digest != content_digest
            || length as usize != bytes.len()
            || digest(&bytes) != stored_digest
            || bytes.contains(&0)
        {
            return Err(conflict());
        }
        if origin_for_version(&tx, file_version_id)? != DocumentOrigin::Provided {
            return Err(conflict());
        }
        let text = String::from_utf8(bytes).map_err(|_| conflict())?;
        let recheck = || career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf);
        recheck()?;
        let result = action(filename, text, &recheck);
        tx.commit()?;
        bound.recheck()?;
        Ok(result)
    }

    /// Resolve a retained document's import operation only after checking its exact bytes.
    pub(crate) fn document_operation(
        &self,
        file_version_id: &str,
        content_digest: &str,
    ) -> Result<(String, DocumentOrigin), VacancyError> {
        if !valid_uuid(file_version_id) || !valid_digest(content_digest) {
            return Err(refused());
        }
        let bound = self.connection(false)?.ok_or_else(VacancyError::store)?;
        let row: Option<(String,String,String,u32,Vec<u8>)>=bound.db.query_row(
            "SELECT operation,filename,digest,byte_length,bytes FROM document_versions WHERE version_id=? AND format IN ('pdf','docx') AND interpretation='document' AND length(bytes)<=? AND length(CAST(operation AS BLOB))<=36 AND length(CAST(filename AS BLOB))<=255 AND length(CAST(digest AS BLOB))<=64",
            params![file_version_id,DOCUMENT_LIMIT as u32],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)),
        ).optional()?;
        let (operation, filename, digest_value, length, bytes) = row.ok_or_else(conflict)?;
        if !valid_uuid(&operation)
            || !valid_filename(&filename)
            || digest_value != content_digest
            || length as usize != bytes.len()
            || digest(&bytes) != digest_value
        {
            return Err(conflict());
        }
        let document_origin = origin(&bound.db, file_version_id, &operation)?;
        bound.recheck()?;
        Ok((operation, document_origin))
    }
    /// The caller must first authorize the exact manifest against its own native stores.
    pub fn read_verified_members(
        &self,
        members: &[DocumentMember],
    ) -> Result<Vec<VerifiedMember>, VacancyError> {
        if members.is_empty() || members.len() > MEMBER_LIMIT {
            return Err(refused());
        }
        let mut seen = HashSet::new();
        if members.iter().any(|m| {
            !valid_uuid(&m.file_version_id)
                || !valid_filename(&m.filename)
                || !valid_digest(&m.content_digest)
                || !seen.insert(&m.file_version_id)
        }) {
            return Err(refused());
        }
        let mut bound = self.connection(false)?.ok_or_else(VacancyError::store)?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Deferred)?;
        let mut verified = Vec::with_capacity(members.len());
        let mut total = 0usize;
        for member in members {
            let row: Option<(String,String,u32,Vec<u8>,String,String)> = tx.query_row("SELECT filename,digest,byte_length,bytes,operation,format FROM document_versions WHERE version_id=? AND length(bytes)<=? AND interpretation='document' AND format IN ('pdf','docx')", params![member.file_version_id, DOCUMENT_LIMIT as u32], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
            let (name, expected, length, bytes, operation, format) = row.ok_or_else(conflict)?;
            if name != member.filename
                || expected != member.content_digest
                || length as usize != bytes.len()
                || length as usize > DOCUMENT_LIMIT
                || digest(&bytes) != expected
                || !valid_uuid(&operation)
            {
                return Err(conflict());
            }
            total = total.checked_add(length as usize).ok_or_else(refused)?;
            if total > TOTAL_MEMBER_LIMIT {
                return Err(refused());
            }
            verified.push(VerifiedMember {
                member: member.clone(),
                bytes,
                origin: origin(&tx, &member.file_version_id, &operation)?,
                format,
            });
        }
        tx.commit()?;
        bound.recheck()?;
        Ok(verified)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentMember {
    pub file_version_id: String,
    pub filename: String,
    pub content_digest: String,
}
pub struct VerifiedMember {
    pub member: DocumentMember,
    pub bytes: Vec<u8>,
    pub(crate) origin: DocumentOrigin,
    format: String,
}

impl VerifiedMember {
    /// The format the file is sent and offered to a form in: the stored one,
    /// when the name ends in it.
    pub(crate) fn file_format(&self) -> Option<DocumentFormat> {
        DocumentFormat::of_stored_file(&self.format, &self.member.filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, DocumentStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(dir.path());
        (dir, store)
    }

    #[test]
    fn a_graphical_claim_never_adopts_an_intervening_documents_store() {
        let (dir, store) = setup();
        let (other_dir, other) = setup();
        let profile = crate::store_file::directory_identity(dir.path()).unwrap();
        let absent = ClaimDestination {
            profile,
            existing: None,
        };
        assert!(other.claim_graphical_destination(absent).is_err());
        assert!(!other_dir.path().join(FILE).exists());
        assert_eq!(store.read_file_destination().unwrap(), None);
        let first = store.claim_graphical_destination(absent).unwrap();
        assert_eq!(first.0, profile);
        assert_eq!(store.read_file_destination().unwrap(), Some(first));
        let before = std::fs::read(dir.path().join(FILE)).unwrap();
        assert!(store.claim_graphical_destination(absent).is_err());
        let exact = ClaimDestination {
            profile,
            existing: Some(first),
        };
        assert_eq!(store.claim_graphical_destination(exact).unwrap(), first);
        assert_eq!(std::fs::read(dir.path().join(FILE)).unwrap(), before);
    }
    fn import(store: &DocumentStore, filename: &str, bytes: &[u8]) -> StoredDocument {
        let item = inspect(filename, bytes.to_vec()).unwrap();
        store
            .import(
                &item,
                &item.metadata.token,
                &item.metadata.content_digest,
                if matches!(item.metadata.format.as_str(), "text" | "markdown") {
                    "narrative"
                } else {
                    "document"
                },
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap()
    }
    fn member(item: &StoredDocument) -> DocumentMember {
        DocumentMember {
            file_version_id: item.file_version_id.clone(),
            filename: item.filename.clone(),
            content_digest: item.content_digest.clone(),
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn open_application_keeps_the_chosen_import_when_a_namesake_is_added() {
        let (_home, store) = setup();
        let first = import(&store, "CV.pdf", b"%PDF-1.7\nFirst applicant CV");
        let later = import(&store, "CV.pdf", b"%PDF-1.7\nUpdated applicant CV");
        let text = import(&store, "private.txt", b"Private context only");
        let original = store.identity().unwrap().unwrap();
        let accepts = |item: &StoredDocument| {
            store
                .with_open_application_cv(
                    original,
                    &item.file_version_id,
                    &item.filename,
                    &item.format,
                    &item.content_digest,
                    |live| live(),
                )
                .unwrap_or(false)
        };
        assert!(accepts(&first));
        assert!(accepts(&later));
        assert!(!accepts(&text));
        let mut wrong = first;
        wrong.content_digest = later.content_digest.clone();
        assert!(!accepts(&wrong));
        let mut renamed = later;
        renamed.filename = "draft.pdf".to_owned();
        assert!(!accepts(&renamed));
        renamed.filename = "CV.pdf".to_owned();
        renamed.format = "docx".to_owned();
        assert!(!accepts(&renamed));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_open_application_cannot_switch_to_a_copy_of_the_document_store() {
        let (home, store) = setup();
        let first = import(&store, "CV.pdf", b"%PDF-1.7\nSaved original");
        let original = store.identity().unwrap().unwrap();
        let old = home.path().join("previous-database");
        std::fs::rename(&store.0, &old).unwrap();
        std::fs::copy(old, &store.0).unwrap();
        let reached = std::cell::Cell::new(false);
        assert!(
            store
                .with_open_application_cv(
                    original,
                    &first.file_version_id,
                    &first.filename,
                    &first.format,
                    &first.content_digest,
                    |_| reached.set(true)
                )
                .is_err()
        );
        assert!(!reached.get());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_open_application_cannot_accept_changed_bytes_or_generated_material() {
        use crate::application_packet::{Paragraph, ParagraphStyle};
        let (_home, store) = setup();
        let first = import(&store, "CV.pdf", b"%PDF-1.7\nMy document");
        let bytes = crate::packet_export::doc_bytes(&[Paragraph {
            style: ParagraphStyle::Body,
            text: "Generated draft for another role".to_owned(),
        }])
        .unwrap();
        let file = inspect("CV.docx", bytes).unwrap();
        let generated = store
            .import_inner(ImportOptions {
                inspection: &file,
                token: &file.metadata.token,
                expected_digest: &file.metadata.content_digest,
                interpretation: "document",
                parent_version_id: None,
                operation: &Uuid::new_v4().to_string(),
                reviewed: Some((&"b".repeat(64), DocumentFormat::Word)),
                interrupt: false,
            })
            .unwrap();
        let original = store.identity().unwrap().unwrap();
        let refused = |file: &StoredDocument| {
            store
                .with_open_application_cv(
                    original,
                    &file.file_version_id,
                    &file.filename,
                    &file.format,
                    &file.content_digest,
                    |_| panic!("Unexpected document admission"),
                )
                .is_err()
        };
        assert!(refused(&generated));
        {
            let db = rusqlite::Connection::open(&store.0).unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE document_versions SET bytes=zeroblob(byte_length) WHERE version_id=?1",
                    [&first.file_version_id]
                )
                .unwrap(),
                1
            );
        }
        assert!(refused(&first));
    }
    #[test]
    fn generated_origin_and_v1_migration_are_atomic_and_missing_marker_refuses_use() {
        use crate::application_packet::{Paragraph, ParagraphStyle};
        let (dir, store) = setup();
        let first = import(&store, "first.pdf", b"%PDF-1.7\nfirst synthetic");
        let second = import(&store, "second.pdf", b"%PDF-1.7\nsecond synthetic");
        let bytes = crate::packet_export::doc_bytes(&[Paragraph {
            style: ParagraphStyle::Body,
            text: "Synthetic reviewed material".to_owned(),
        }])
        .unwrap();
        let inspected = inspect("letter.docx", bytes.clone()).unwrap();
        let operation = Uuid::new_v4().to_string();
        let review_digest = "a".repeat(64);
        assert!(
            store
                .import_inner(ImportOptions {
                    inspection: &inspected,
                    token: &inspected.metadata.token,
                    expected_digest: &inspected.metadata.content_digest,
                    interpretation: "document",
                    parent_version_id: None,
                    operation: &operation,
                    reviewed: Some((&review_digest, DocumentFormat::Word)),
                    interrupt: true,
                })
                .is_err()
        );
        let path = dir.path().join("career-documents.sqlite3");
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            let version: i64 = db
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            let count: i64 = db
                .query_row("SELECT count(*) FROM document_versions", [], |r| r.get(0))
                .unwrap();
            assert_eq!((version, count), (1, 2));
        }
        assert_eq!(
            store
                .read_verified_members(&[member(&first), member(&second)])
                .unwrap()
                .len(),
            2
        );
        let saved = store
            .import_generated(
                &inspected,
                &inspected.metadata.token,
                &inspected.metadata.content_digest,
                &operation,
                &review_digest,
                DocumentFormat::Word,
            )
            .unwrap();
        assert_eq!(
            store
                .import_generated(
                    &inspected,
                    &inspected.metadata.token,
                    &inspected.metadata.content_digest,
                    &operation,
                    &review_digest,
                    DocumentFormat::Word,
                )
                .unwrap(),
            saved
        );
        assert!(
            store
                .import(
                    &inspected,
                    &inspected.metadata.token,
                    &inspected.metadata.content_digest,
                    "document",
                    None,
                    &operation
                )
                .is_err()
        );
        let read = store
            .read_verified_members(&[member(&first), member(&second), member(&saved)])
            .unwrap();
        assert_eq!(read[0].bytes, b"%PDF-1.7\nfirst synthetic");
        assert_eq!(read[1].bytes, b"%PDF-1.7\nsecond synthetic");
        assert_eq!(read[2].bytes, bytes);
        assert_eq!(
            read[2].origin,
            DocumentOrigin::Generated {
                review_operation: operation,
                review_digest
            }
        );
        {
            let db = rusqlite::Connection::open(&path).unwrap();
            db.execute(
                "DELETE FROM document_origins WHERE version_id=?",
                [&saved.file_version_id],
            )
            .unwrap();
        }
        assert!(store.read_verified_members(&[member(&saved)]).is_err());
        assert!(store.list_documents(None).is_err());
    }
    #[test]
    fn a_generated_file_is_admitted_only_in_the_format_its_record_expects() {
        let (_home, store) = setup();
        let word = crate::packet_export::doc_bytes(&[crate::application_packet::Paragraph {
            style: crate::application_packet::ParagraphStyle::Body,
            text: "Synthetic reviewed material".to_owned(),
        }])
        .unwrap();
        let review = "c".repeat(64);
        for (name, bytes, format, other) in [
            (
                "Prepared.pdf",
                b"%PDF-1.7\nsynthetic prepared".to_vec(),
                DocumentFormat::Pdf,
                DocumentFormat::Word,
            ),
            (
                "Prepared.DOCX",
                word,
                DocumentFormat::Word,
                DocumentFormat::Pdf,
            ),
        ] {
            let inspected = inspect(name, bytes.clone()).unwrap();
            let token = inspected.metadata.token.clone();
            let digest = inspected.metadata.content_digest.clone();
            let operation = Uuid::new_v4().to_string();
            let import = |format| {
                store.import_generated(&inspected, &token, &digest, &operation, &review, format)
            };
            assert!(import(other).is_err());
            let saved = import(format).unwrap();
            let read = |format| {
                store.read_generated_file(GeneratedFileBinding {
                    operation: &operation,
                    review_digest: &review,
                    token: &token,
                    filename: name,
                    content_digest: &digest,
                    bytes: &bytes,
                    format,
                })
            };
            assert!(matches!(
                read(format),
                Ok(GeneratedFileCustody::Verified(file)) if file == saved
            ));
            assert!(read(other).is_err());
            assert!(import(other).is_err());
            let members = store.read_verified_members(&[member(&saved)]).unwrap();
            assert!(members[0].file_format() == Some(format));
        }
    }
    #[test]
    fn inspection_refuses_unsupported_and_does_not_create_storage() {
        let (dir, _) = setup();
        assert_eq!(
            inspect("file.exe", vec![1]).err().unwrap().code,
            "document_unsupported"
        );
        assert!(inspect("../sample.pdf", b"%PDF-1.7".to_vec()).is_err());
        assert!(inspect("sample.pdf", b"not a pdf".to_vec()).is_err());
        assert!(inspect("sample.docx", b"not a zip".to_vec()).is_err());
        assert!(inspect("sample.txt", vec![0xff]).is_err());
        assert!(inspect("sample.txt", vec![b'a'; TEXT_LIMIT + 1]).is_err());
        assert!(!valid_uuid("123e4567-e89b-42d3-0456-426614174000"));
        assert!(!dir.path().join("career-documents.sqlite3").exists());
    }
    #[test]
    fn unsupported_sidecar_is_refused_without_changing_custody() {
        let (dir, store) = setup();
        let saved = import(&store, "sample.pdf", b"%PDF-1.7\nsynthetic");
        let db_path = dir.path().join("career-documents.sqlite3");
        let before = std::fs::read(&db_path).unwrap();
        let sidecar = dir.path().join("career-documents.sqlite3-wal");
        std::fs::write(&sidecar, b"untrusted").unwrap();
        assert!(store.list_documents(None).is_err());
        assert_eq!(std::fs::read(&db_path).unwrap(), before);
        assert_eq!(std::fs::read(sidecar).unwrap(), b"untrusted");
        assert!(!saved.file_version_id.is_empty());
    }
    #[test]
    fn bound_reader_detects_sidecar_appearing_after_open() {
        let (dir, store) = setup();
        import(&store, "sample.pdf", b"%PDF-1.7\nsynthetic");
        let bound = store.connection(false).unwrap().unwrap();
        let sidecar = dir.path().join("career-documents.sqlite3-wal");
        std::fs::write(&sidecar, b"untrusted").unwrap();
        assert!(bound.recheck().is_err());
        assert_eq!(std::fs::read(sidecar).unwrap(), b"untrusted");
    }
    #[cfg(unix)]
    #[test]
    fn linked_profile_root_never_exposes_documents() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        import(
            &DocumentStore::new(&real),
            "sample.pdf",
            b"%PDF-1.7\nsynthetic",
        );
        let linked = dir.path().join("linked");
        symlink(&real, &linked).unwrap();
        assert!(DocumentStore::new(&linked).list_documents(None).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn replacing_an_open_store_fails_its_bound_recheck() {
        let (dir, store) = setup();
        import(&store, "sample.pdf", b"%PDF-1.7\nsynthetic");
        let bound = store.connection(false).unwrap().unwrap();
        let path = dir.path().join("career-documents.sqlite3");
        let old = dir.path().join("original.sqlite3");
        std::fs::rename(&path, &old).unwrap();
        std::fs::copy(&old, &path).unwrap();
        assert!(bound.recheck().is_err());
    }
    #[cfg(windows)]
    #[test]
    fn open_bound_store_refuses_a_competing_rename() {
        let (dir, store) = setup();
        import(&store, "sample.pdf", b"%PDF-1.7\nsynthetic");
        let bound = store.connection(false).unwrap().unwrap();
        let path = dir.path().join("career-documents.sqlite3");
        let renamed = dir.path().join("other.sqlite3");
        assert!(std::fs::rename(&path, &renamed).is_err());
        assert!(bound.recheck().is_ok());
    }
    #[test]
    fn docx_snapshot_is_retained_exactly_and_unsafe_names_are_refused() {
        use std::io::Write;
        fn archive(names: &[&str]) -> Vec<u8> {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for name in names {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(b"synthetic").unwrap();
            }
            writer.finish().unwrap().into_inner()
        }
        let (_dir, store) = setup();
        let bytes = archive(&["[Content_Types].xml", "word/document.xml"]);
        let saved = import(&store, "sample.docx", &bytes);
        assert_eq!(
            store.read_verified_members(&[member(&saved)]).unwrap()[0].bytes,
            bytes
        );
        assert!(
            inspect(
                "sample.docx",
                archive(&["[Content_Types].xml", "word/document.xml", "../outside"])
            )
            .is_err()
        );
    }
    #[test]
    fn snapshot_import_is_idempotent_and_rejects_changed_input() {
        let (_dir, store) = setup();
        let inspected = inspect("sample.pdf", b"%PDF-1.7\nsynthetic".to_vec()).unwrap();
        assert!(store.find_duplicate(&inspected).unwrap().is_none());
        let operation = Uuid::new_v4().to_string();
        let first = store
            .import(
                &inspected,
                &inspected.metadata.token,
                &inspected.metadata.content_digest,
                "document",
                None,
                &operation,
            )
            .unwrap();
        let again = store
            .import(
                &inspected,
                &inspected.metadata.token,
                &inspected.metadata.content_digest,
                "document",
                None,
                &operation,
            )
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(
            store.find_duplicate(&inspected).unwrap(),
            Some(DuplicateMatch {
                file_version_id: first.file_version_id.clone(),
                filename: first.filename.clone()
            })
        );
        assert_eq!(
            store
                .check_import(
                    &operation,
                    &inspected.metadata.token,
                    &inspected.metadata.content_digest
                )
                .unwrap(),
            Some(first)
        );
        assert!(
            store
                .check_import(
                    &operation,
                    &Uuid::new_v4().to_string(),
                    &inspected.metadata.content_digest
                )
                .is_err()
        );
        let another = inspect("sample.pdf", b"%PDF-1.7\nother".to_vec()).unwrap();
        assert_eq!(
            store
                .import(
                    &another,
                    &another.metadata.token,
                    &another.metadata.content_digest,
                    "document",
                    None,
                    &operation
                )
                .unwrap_err()
                .code,
            "document_conflict"
        );
        assert!(
            store
                .import(
                    &inspected,
                    &inspected.metadata.token,
                    &"0".repeat(64),
                    "document",
                    None,
                    &Uuid::new_v4().to_string()
                )
                .is_err()
        );
    }
    #[test]
    fn verified_members_are_exact_ordered_and_all_or_nothing() {
        let (_dir, store) = setup();
        let a = import(&store, "first.pdf", b"%PDF-1.7\nfirst");
        let b = import(&store, "second.pdf", b"%PDF-1.7\nsecond");
        let verified = store
            .read_verified_members(&[member(&b), member(&a)])
            .unwrap();
        assert_eq!(verified[0].bytes, b"%PDF-1.7\nsecond");
        assert_eq!(verified[1].member.file_version_id, a.file_version_id);
        assert!(
            store
                .read_verified_members(&[member(&a), member(&a)])
                .is_err()
        );
        let mut wrong = member(&b);
        wrong.content_digest = "0".repeat(64);
        assert!(store.read_verified_members(&[member(&a), wrong]).is_err());
    }
    #[test]
    fn tampered_stored_bytes_are_never_returned() {
        let (dir, store) = setup();
        let a = import(&store, "first.pdf", b"%PDF-1.7\nfirst");
        let db = rusqlite::Connection::open(dir.path().join("career-documents.sqlite3")).unwrap();
        db.execute(
            "UPDATE document_versions SET bytes=?",
            [b"%PDF-1.7\nother".as_slice()],
        )
        .unwrap();
        assert!(store.read_verified_members(&[member(&a)]).is_err());
    }
    #[test]
    fn text_is_only_an_unconfirmed_candidate_and_versions_remain_distinct() {
        let (_dir, store) = setup();
        let text = inspect("source.md", b"Synthetic experience".to_vec()).unwrap();
        assert_eq!(text.text(), Some("Synthetic experience"));
        let first = store
            .import(
                &text,
                &text.metadata.token,
                &text.metadata.content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let second = store
            .import(
                &text,
                &text.metadata.token,
                &text.metadata.content_digest,
                "fact_candidate",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        assert_ne!(first.file_version_id, second.file_version_id);
        assert_eq!(first.content_digest, second.content_digest);
        assert_ne!(first.interpretation, second.interpretation);
        assert_eq!(
            second.duplicate_of.as_deref(),
            Some(first.file_version_id.as_str())
        );
        let list = store.list_documents(None).unwrap();
        assert_eq!(list.documents.len(), 2);
        let listed_fact_candidate = &list.documents[0];
        let listed_narrative = &list.documents[1];
        assert_eq!(listed_fact_candidate.document, second);
        assert_eq!(listed_narrative.document, first);
        assert!(matches!(
            listed_fact_candidate.origin,
            ListedDocumentOrigin::Provided
        ));
        assert!(matches!(
            listed_narrative.origin,
            ListedDocumentOrigin::Provided
        ));
        assert!(list.next_before.is_none());
        assert!(store.read_verified_members(&[member(&first)]).is_err());
        assert_eq!(
            store
                .read_narrative_source(&first.file_version_id, &first.content_digest)
                .unwrap(),
            "Synthetic experience"
        );
        assert!(
            store
                .read_narrative_source(&second.file_version_id, &second.content_digest)
                .is_err()
        );
        assert!(
            store
                .read_narrative_source(&first.file_version_id, &"0".repeat(64))
                .is_err()
        );
    }
    #[test]
    fn parent_is_explicit_scoped_and_part_of_idempotent_request() {
        let (_dir, store) = setup();
        let first = import(&store, "first.pdf", b"%PDF-1.7\nfirst");
        let next = inspect("next.pdf", b"%PDF-1.7\nnext".to_vec()).unwrap();
        let operation = Uuid::new_v4().to_string();
        let saved = store
            .import(
                &next,
                &next.metadata.token,
                &next.metadata.content_digest,
                "document",
                Some(&first.file_version_id),
                &operation,
            )
            .unwrap();
        assert_eq!(
            saved.parent_version_id.as_deref(),
            Some(first.file_version_id.as_str())
        );
        assert!(
            store
                .import(
                    &next,
                    &next.metadata.token,
                    &next.metadata.content_digest,
                    "document",
                    None,
                    &operation
                )
                .is_err()
        );
        assert!(
            store
                .import(
                    &next,
                    &next.metadata.token,
                    &next.metadata.content_digest,
                    "document",
                    Some(&Uuid::new_v4().to_string()),
                    &Uuid::new_v4().to_string()
                )
                .is_err()
        );
        assert_eq!(
            store
                .check_import(
                    &operation,
                    &next.metadata.token,
                    &next.metadata.content_digest
                )
                .unwrap(),
            Some(saved)
        );
    }
    #[test]
    fn historical_original_is_inert_and_cannot_be_a_packet_member() {
        let (_dir, store) = setup();
        let raw = br#"{"version":1,"rows":[{"status":"sent"}]}"#.to_vec();
        let preview = crate::career_history::inspect_history(raw.clone()).unwrap();
        let item = inspect_history_document("history.json", &preview).unwrap();
        let saved = store
            .import(
                &item,
                &item.metadata.token,
                &item.metadata.content_digest,
                "history",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        assert_eq!(saved.content_digest, digest(&raw));
        assert!(store.read_verified_members(&[member(&saved)]).is_err());
        assert_eq!(
            store.list_documents(None).unwrap().documents[0].document,
            saved
        );
    }
    #[test]
    fn library_pages_do_not_hide_older_versions_or_accept_foreign_cursor() {
        let (_dir, store) = setup();
        for i in 0..101 {
            import(
                &store,
                &format!("file-{i}.pdf"),
                format!("%PDF-1.7\n{i}").as_bytes(),
            );
        }
        let page = store.list_documents(None).unwrap();
        assert_eq!(page.documents.len(), 100);
        let rest = store.list_documents(page.next_before.as_deref()).unwrap();
        assert_eq!(rest.documents.len(), 1);
        assert!(rest.next_before.is_none());
        assert!(
            store
                .list_documents(Some(&Uuid::new_v4().to_string()))
                .is_err()
        );
    }
}
