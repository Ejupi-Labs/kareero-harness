//! A separate document review over one immutable, person-authored letter revision.
use super::*;
pub(crate) mod presentation;
mod presentation_custody;
use super::file_claims::{self, Admission, FileRequest, FileStatus, PreparedFile};
use crate::career_documents::{DocumentStore, StoredDocument};
use crate::packet_export::same_parts::holds_the_same_parts;
use crate::store_file::{StoreFile, Witness};
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::{
        FactChoice, NarrativeChoice, Stored, draft_order,
        prepared_letter::{OriginalAccess, Projection, document_paragraphs, letter_bytes},
    },
    contact_details::DocumentDetails,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    anchor: ActiveAnchor,
    revision_id: Uuid,
}

impl ReviewInput {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.anchor.original
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Contents {
    title: String,
    revision: Revision,
    narrative: Option<NarrativeChoice>,
    facts: Vec<FactChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_letter: Option<Box<Projection>>,
    /// Those of the original letter. Absent without them, so the review digest
    /// of an earlier claim is unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_details: Option<DocumentDetails>,
}

impl Contents {
    fn new(original: &Draft, revision: Revision, local: Option<&Projection>) -> Self {
        Self {
            title: original.source.listing_title.clone(),
            revision,
            narrative: original.request.narrative.clone(),
            facts: original.request.facts.clone(),
            local_letter: local.cloned().map(Box::new),
            contact_details: original.contact_details.clone(),
        }
    }

    fn document(&self) -> Result<Vec<u8>, Error> {
        let wording = &self.revision.wording;
        let paragraphs = if let Some(local) = &self.local_letter {
            if local.letter.role != self.title {
                return Err(Error::StoreUnavailable);
            }
            document_paragraphs(
                &local.letter,
                &wording.opening,
                &wording.motivation,
                &wording.closing,
            )?
        } else {
            let mut paragraphs = vec![Paragraph {
                style: ParagraphStyle::Title,
                text: self.title.clone(),
            }];
            let mut append = |text: &str| {
                if !text.is_empty() {
                    paragraphs.extend(text.split('\n').map(|line| Paragraph {
                        style: ParagraphStyle::Body,
                        text: line.to_owned(),
                    }));
                }
            };
            append(&wording.opening);
            append(&wording.motivation);
            if let Some(narrative) = &self.narrative {
                append(&narrative.excerpt);
            }
            for fact in &self.facts {
                append(&fact.wording);
            }
            append(&wording.closing);
            paragraphs
        };
        let bytes = letter_bytes(&paragraphs, self.contact_details.as_ref())?;
        if bytes.len() > crate::campaign_materials::DOCX_LIMIT {
            return Err(Error::StoreUnavailable);
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewedFile {
    input: ReviewInput,
    contents: Contents,
    filename: String,
    byte_length: usize,
    content_digest: String,
    review_digest: String,
}

impl ReviewedFile {
    /// Whether a saved Word file holds what is written for these contents today.
    /// The caller proves with the recorded digest that the file is unchanged.
    pub(super) fn describes(&self, saved: &[u8]) -> Result<bool, Error> {
        Ok(holds_the_same_parts(saved, &self.contents.document()?))
    }
}

fn prepare(
    input: &ReviewInput,
    original: &Draft,
    revision: Revision,
    local: Option<&Projection>,
) -> Result<(ReviewedFile, Vec<u8>), Error> {
    let contents = Contents::new(original, revision, local);
    let bytes = contents.document()?;
    let content_digest = format!("{:x}", Sha256::digest(&bytes));
    let filename = crate::campaign_materials::filename(&Kind::Letter).to_owned();
    let review_digest =
        evidence_digest(&(input, &contents, &filename, bytes.len(), &content_digest))
            .map_err(|_| Error::StoreUnavailable)?;
    let file = ReviewedFile {
        input: input.clone(),
        contents,
        filename,
        byte_length: bytes.len(),
        content_digest,
        review_digest,
    };
    Ok((file, bytes))
}

/// A local claim's file holds what is independently written from the qualified
/// original and exact immutable authored revision, including during recovery.
/// The review which was confirmed is of the claimed file's digest and length.
/// Legacy claim formats retain their prior byte and custody interpretation.
pub(super) fn verify_local_claim(
    request: &FileRequest,
    original: &Stored,
    revision: &Revision,
    bytes: &[u8],
    content_digest: &str,
    byte_length: usize,
) -> Result<(), Error> {
    if original.local_letter.is_some() {
        if bytes.len() != byte_length || format!("{:x}", Sha256::digest(bytes)) != content_digest {
            return Err(Error::StoreUnavailable);
        }
        let file = retained_projection(
            request,
            &original.draft,
            revision.clone(),
            original.local_letter.as_deref(),
            byte_length,
            content_digest,
        )?;
        if !file.describes(bytes)? {
            return Err(Error::StoreUnavailable);
        }
    }
    Ok(())
}

/// Reconstruct only the read-only projection of an independently verified claim.
pub(super) fn retained_projection(
    request: &FileRequest,
    original: &Draft,
    revision: Revision,
    local: Option<&Projection>,
    byte_length: usize,
    content_digest: &str,
) -> Result<ReviewedFile, Error> {
    let input = ReviewInput {
        anchor: request.anchor.clone(),
        revision_id: request.revision_id,
    };
    let contents = Contents::new(original, revision, local);
    let filename = crate::campaign_materials::filename(&Kind::Letter).to_owned();
    let review_digest =
        evidence_digest(&(&input, &contents, &filename, byte_length, content_digest))
            .map_err(|_| Error::StoreUnavailable)?;
    if review_digest != request.review_digest {
        return Err(Error::StoreUnavailable);
    }
    Ok(ReviewedFile {
        input,
        contents,
        filename,
        byte_length,
        content_digest: content_digest.to_owned(),
        review_digest,
    })
}

/// Reads a saved edited letter from its frozen claim, then writes its Word file
/// again. A copied store has other file numbers than the claim recorded, so this
/// does not go through the claim's custody.
#[cfg(test)]
pub(in crate::campaign_materials) fn rewrite_saved_claim(
    db: &Connection,
    frozen: &str,
    original: impl FnOnce(&Operation) -> Result<(Draft, Option<Projection>), Error>,
) -> Result<Vec<u8>, Error> {
    let frozen: serde_json::Value =
        serde_json::from_str(frozen).map_err(|_| Error::StoreUnavailable)?;
    let request: FileRequest =
        serde_json::from_value(frozen["request"].clone()).map_err(|_| Error::StoreUnavailable)?;
    let (original, local) = original(&request.anchor.original)?;
    let revision = read_revision(db, &request.anchor.original, Some(request.revision_id))?
        .ok_or(Error::StoreUnavailable)?;
    retained_projection(
        &request,
        &original,
        revision,
        local.as_ref(),
        frozen["byteLength"].as_u64().unwrap_or_default() as usize,
        frozen["contentDigest"].as_str().unwrap_or_default(),
    )?
    .contents
    .document()
}

/// Checks these bytes as the file of a saved edited letter. Like
/// `rewrite_saved_claim` it does not go through the claim's custody.
#[cfg(test)]
pub(in crate::campaign_materials) fn verify_saved_claim(
    db: &Connection,
    frozen: &str,
    bytes: &[u8],
    original: impl FnOnce(&Operation) -> Result<(Draft, Projection), Error>,
) -> Result<(), Error> {
    let frozen: serde_json::Value =
        serde_json::from_str(frozen).map_err(|_| Error::StoreUnavailable)?;
    let request: FileRequest =
        serde_json::from_value(frozen["request"].clone()).map_err(|_| Error::StoreUnavailable)?;
    let (draft, projection) = original(&request.anchor.original)?;
    let revision = read_revision(db, &request.anchor.original, Some(request.revision_id))?
        .ok_or(Error::StoreUnavailable)?;
    let stored = Stored {
        draft,
        token: String::new(),
        bytes: Vec::new(),
        digest: String::new(),
        save_attempted: false,
        local_letter: Some(Box::new(projection)),
    };
    verify_local_claim(
        &request,
        &stored,
        &revision,
        bytes,
        frozen["contentDigest"].as_str().unwrap_or_default(),
        frozen["byteLength"].as_u64().unwrap_or_default() as usize,
    )
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ReviewResult {
    Current {
        file: Box<ReviewedFile>,
        can_save: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        presentation: Option<Uuid>,
    },
    Earlier {
        file: Box<ReviewedFile>,
        current: Box<Revision>,
    },
    Held {
        file: Box<ReviewedFile>,
    },
}

fn original_in(
    db: &Connection,
    input: &ReviewInput,
    access: OriginalAccess<'_>,
) -> Result<Stored, Error> {
    let stored = access
        .lookup_in(db, &input.anchor.original)?
        .ok_or(Error::ReviewUnavailable)?;
    if stored.draft.request.kind != Kind::Letter || !input.anchor.matches(&stored.draft) {
        return Err(Error::ReviewUnavailable);
    }
    Ok(stored)
}

fn exact_revision(db: &Connection, input: &ReviewInput) -> Result<Revision, Error> {
    if !storage_schema::recognize(db)?.has_letter_drafts() {
        return Err(Error::ReviewUnavailable);
    }
    read_revision(db, &input.anchor.original, Some(input.revision_id))?
        .ok_or(Error::ReviewUnavailable)
}

/// The reviewed contents are immutable. Current eligibility is a separate
/// observation, so a held or superseded letter can remain readable.
pub(super) struct RetainedReview {
    original: Stored,
    file: ReviewedFile,
    materials: StoreFile,
    destination: Result<Option<Witness>, Error>,
}

impl RetainedReview {
    #[cfg(test)]
    pub(super) fn read(root: &Path, input: ReviewInput) -> Result<Self, Error> {
        Self::read_with_access(root, input, OriginalAccess::plain())
    }

    pub(super) fn read_with_access(
        root: &Path,
        input: ReviewInput,
        access: OriginalAccess<'_>,
    ) -> Result<Self, Error> {
        access.recheck()?;
        validate_operation(&input.anchor.original)?;
        if !valid_id(input.revision_id) {
            return Err(Error::InvalidRequest);
        }
        let (original, selected, materials) = draft_order::read_with_store(root, |db, source| {
            // Retain a caller-owned binding, verified against the actual store
            // supplied by the common Materials reader while it owns this read.
            let materials = StoreFile::bind(root, crate::campaign_materials::FILE, true)
                .map_err(|_| Error::StoreUnavailable)?;
            let retained = materials.witness().map_err(|_| Error::StoreUnavailable)?;
            if source.witness().map_err(|_| Error::StoreUnavailable)? != retained {
                return Err(Error::StoreUnavailable);
            }
            let original = original_in(db, &input, access)?;
            Ok((original, exact_revision(db, &input)?, materials))
        })?
        .ok_or(Error::ReviewUnavailable)?;
        let (file, bytes) = prepare(
            &input,
            &original.draft,
            selected,
            original.local_letter.as_deref(),
        )?;
        let destination = crate::career_documents::inspect(&file.filename, bytes)
            .map_err(|_| Error::InvalidRequest)
            .and_then(|inspected| {
                if inspected.metadata().content_digest != file.content_digest {
                    return Err(Error::InvalidRequest);
                }
                DocumentStore::new(root)
                    .read_file_destination()
                    .map_err(|_| Error::StoreUnavailable)
            });
        access.recheck()?;
        Ok(Self {
            original,
            file,
            materials,
            destination,
        })
    }

    #[cfg(test)]
    pub(super) fn qualify(self, root: &Path) -> ReviewResult {
        self.qualification(root, OriginalAccess::plain()).unwrap().0
    }

    fn recheck_original(&self, db: &Connection, access: OriginalAccess<'_>) -> Result<(), Error> {
        let input = &self.file.input;
        if access
            .lookup_in(db, &input.anchor.original)?
            .is_none_or(|stored| {
                stored.draft != self.original.draft
                    || stored.local_letter != self.original.local_letter
            })
            || exact_revision(db, input)? != self.file.contents.revision
        {
            return Err(Error::ReviewUnavailable);
        }
        Ok(())
    }

    fn qualification(
        self,
        root: &Path,
        access: OriginalAccess<'_>,
    ) -> Result<(ReviewResult, Option<i64>), Error> {
        access.recheck()?;
        let input = &self.file.input;
        let current = with_current(root, &self.original.draft, |expiry| {
            let owner = self
                .materials
                .witness()
                .map_err(|_| Error::StoreUnavailable)?;
            let current = draft_order::read_with_store(root, |db, source| {
                if source.witness().map_err(|_| Error::StoreUnavailable)? != owner {
                    return Err(Error::StoreUnavailable);
                }
                self.recheck_original(db, access)?;
                read_revision(db, &input.anchor.original, None)?.ok_or(Error::ReviewUnavailable)
            })?
            .ok_or(Error::ReviewUnavailable)?;
            let can_save = current.id == input.revision_id
                && self.destination.is_ok_and(|prior| {
                    prior.is_none_or(|documents| documents.0 == owner.0)
                        && DocumentStore::new(root)
                            .read_file_destination()
                            .is_ok_and(|actual| actual == prior)
                });
            self.materials
                .recheck()
                .map_err(|_| Error::StoreUnavailable)?;
            if expiry <= crate::campaign::now() {
                return Err(Error::StaleEvidence);
            }
            access.recheck()?;
            Ok((current, can_save, expiry))
        });
        if self.original.local_letter.is_some() {
            // Stale live opportunity/facts can hold a Save while preserving the
            // original review. They do not excuse a missing or crossed local
            // material row or revision when returning that personal body.
            let expected = self
                .materials
                .witness()
                .map_err(|_| Error::StoreUnavailable)?;
            draft_order::read_with_store(root, |db, source| {
                if source.witness().map_err(|_| Error::StoreUnavailable)? != expected {
                    return Err(Error::StoreUnavailable);
                }
                self.recheck_original(db, access)
            })?
            .ok_or(Error::ReviewUnavailable)?;
            self.materials
                .recheck()
                .map_err(|_| Error::StoreUnavailable)?;
        }
        access.recheck()?;
        Ok(match current {
            Ok((current, can_save, expiry)) if current.id == input.revision_id => (
                ReviewResult::Current {
                    file: Box::new(self.file),
                    can_save,
                    presentation: None,
                },
                Some(expiry),
            ),
            Ok((current, _, _)) => (
                ReviewResult::Earlier {
                    file: Box::new(self.file),
                    current: Box::new(current),
                },
                None,
            ),
            Err(_) => (
                ReviewResult::Held {
                    file: Box::new(self.file),
                },
                None,
            ),
        })
    }
}

#[cfg(test)]
pub(crate) fn review(root: &Path, input: ReviewInput) -> Result<ReviewResult, Error> {
    review_with_access(root, input, OriginalAccess::plain())
}

pub(crate) fn review_with_access(
    root: &Path,
    input: ReviewInput,
    access: OriginalAccess<'_>,
) -> Result<ReviewResult, Error> {
    let mut result = RetainedReview::read_with_access(root, input, access)?
        .qualification(root, access)?
        .0;
    // A passive review, including the source-only path, grants no live claim.
    if let ReviewResult::Current { can_save, .. } = &mut result {
        *can_save = false;
    }
    Ok(result)
}

/// Identifies the independently requested file Save. The renderer never supplies
/// its contents, destination, origin or bytes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FileSaveInput {
    review: ReviewInput,
    request_id: Uuid,
    review_digest: String,
}

impl FileSaveInput {
    pub(crate) fn original_operation(&self) -> &Operation {
        self.review.original_operation()
    }

    fn claim(&self) -> FileRequest {
        FileRequest {
            anchor: self.review.anchor.clone(),
            revision_id: self.review.revision_id,
            request_id: self.request_id,
            review_digest: self.review_digest.clone(),
        }
    }

    /// A frozen claim can be checked even after a later draft or lost live
    /// opportunity. A recorded Save answers with the claimed file; without one,
    /// resolve only the retained original and the selected revision.
    #[cfg(test)]
    pub(super) fn reviewed_file(&self, root: &Path) -> Result<ReviewedFile, Error> {
        self.reviewed_file_with_access(root, OriginalAccess::plain())
    }

    pub(super) fn reviewed_file_with_access(
        &self,
        root: &Path,
        access: OriginalAccess<'_>,
    ) -> Result<ReviewedFile, Error> {
        access.recheck()?;
        validate_operation(&self.claim().origin())?;
        validate_operation(self.original_operation())?;
        if !valid_id(self.review.revision_id) {
            return Err(Error::InvalidRequest);
        }
        let file = draft_order::read_with_store(root, |db, store| {
            let materials = store.witness().map_err(|_| Error::StoreUnavailable)?;
            if let Some(file) = file_claims::recorded_review(db, materials, &self.claim(), access)?
            {
                access.recheck()?;
                return Ok(file);
            }
            let original = original_in(db, &self.review, access)?;
            let revision = exact_revision(db, &self.review)?;
            let (file, _) = prepare(
                &self.review,
                &original.draft,
                revision,
                original.local_letter.as_deref(),
            )?;
            if file.review_digest != self.review_digest {
                return Err(Error::RequestConflict);
            }
            access.recheck()?;
            Ok(file)
        })?
        .ok_or(Error::ReviewUnavailable)?;
        access.recheck()?;
        Ok(file)
    }
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum FileOutcome {
    NotObserved,
    Pending {
        can_finish: bool,
    },
    Uncertain,
    Held,
    Earlier {
        current: Revision,
    },
    Saved {
        origin: Operation,
        document: StoredDocument,
    },
    Unavailable {
        recorded: Option<StoredDocument>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileReply {
    request_id: Uuid,
    file: ReviewedFile,
    #[serde(flatten)]
    outcome: FileOutcome,
}

fn outcome(status: FileStatus, request: &FileRequest, passive_check: bool) -> FileOutcome {
    match status {
        FileStatus::Pending => FileOutcome::Pending {
            can_finish: passive_check,
        },
        FileStatus::Uncertain => FileOutcome::Uncertain,
        FileStatus::Saved(document) => FileOutcome::Saved {
            origin: request.origin(),
            document,
        },
        FileStatus::Unavailable { recorded } => FileOutcome::Unavailable { recorded },
    }
}

#[cfg(test)]
pub(crate) fn check(root: &Path, request: FileSaveInput) -> Result<FileReply, Error> {
    check_with_access(root, request, OriginalAccess::plain())
}

pub(crate) fn check_with_access(
    root: &Path,
    request: FileSaveInput,
    access: OriginalAccess<'_>,
) -> Result<FileReply, Error> {
    let file = request.reviewed_file_with_access(root, access)?;
    let claim = request.claim();
    let observed = file_claims::check_with_access(root, &claim, access)?;
    access.recheck()?;
    let outcome = observed.map_or(FileOutcome::NotObserved, |status| {
        outcome(status, &claim, true)
    });
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome,
    })
}

#[cfg(test)]
pub(crate) fn finish(root: &Path, request: FileSaveInput) -> Result<FileReply, Error> {
    finish_with_access(root, request, OriginalAccess::plain())
}

pub(crate) fn finish_with_access(
    root: &Path,
    request: FileSaveInput,
    access: OriginalAccess<'_>,
) -> Result<FileReply, Error> {
    let file = request.reviewed_file_with_access(root, access)?;
    let claim = request.claim();
    let status = file_claims::finish_with_access(root, &claim, access)?;
    access.recheck()?;
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome: outcome(status, &claim, false),
    })
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn save_presented(
    root: &Path,
    views: &presentation::Presentations,
    window: &str,
    token: Option<Uuid>,
    request: FileSaveInput,
    continuing: bool,
) -> Result<FileReply, Error> {
    save_presented_with_access(
        root,
        views,
        window,
        token,
        request,
        continuing,
        OriginalAccess::plain(),
    )
}

pub(crate) fn save_presented_with_access(
    root: &Path,
    views: &presentation::Presentations,
    window: &str,
    token: Option<Uuid>,
    request: FileSaveInput,
    continuing: bool,
    access: OriginalAccess<'_>,
) -> Result<FileReply, Error> {
    let file = request.reviewed_file_with_access(root, access)?;
    let claim = request.claim();
    if let Some(recorded) = file_claims::check_with_access(root, &claim, access)? {
        access.recheck()?;
        return Ok(FileReply {
            request_id: request.request_id,
            file,
            outcome: outcome(recorded, &claim, false),
        });
    }
    let admission = views.first(
        root,
        window,
        presentation::PresentedClaim {
            token,
            file: &file,
            request: &request,
            continuing,
        },
        access,
        |shown_bytes, guard| {
            file_claims::admit_guarded_with_access(
                root,
                &claim,
                |original, revision, local| {
                    let (reviewed, bytes) =
                        prepare(&request.review, original, revision.clone(), local)?;
                    if reviewed != file || shown_bytes != bytes {
                        return Err(Error::RequestConflict);
                    }
                    Ok(PreparedFile {
                        review_digest: reviewed.review_digest,
                        bytes,
                    })
                },
                guard,
                access,
            )
        },
    );
    let outcome = match admission {
        Ok(Admission::First) => {
            #[cfg(test)]
            if std::env::var_os("KAREERO_TEST_EXIT_AFTER_PRESENTED_FILE_CLAIM").is_some() {
                eprintln!("interrupted after original presented file claim");
                std::process::exit(42);
            }
            outcome(
                file_claims::finish_with_access(root, &claim, access)?,
                &claim,
                false,
            )
        }
        Ok(Admission::Earlier(current)) => FileOutcome::Earlier { current },
        Ok(Admission::Existing(recorded)) => outcome(recorded, &claim, false),
        Err(
            Error::ReviewUnavailable
            | Error::StaleEvidence
            | Error::StaleParent
            | Error::StaleRevision,
        ) => file_claims::check_with_access(root, &claim, access)?
            .map_or(FileOutcome::Held, |recorded| {
                outcome(recorded, &claim, false)
            }),
        Err(other) => return Err(other),
    };
    access.recheck()?;
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome,
    })
}

// Domain comparisons use the same common native claim directly to interleave
// independently controlled Save and Finish actors. Renderer commands use the
// live guarded presentation above at every first admission.
#[cfg(test)]
pub(crate) fn save(root: &Path, request: FileSaveInput) -> Result<FileReply, Error> {
    save_with_hooks(root, request, || {}, || {})
}

#[cfg(test)]
#[allow(
    dead_code,
    reason = "controlled native local-material journey uses this entry"
)]
pub(crate) fn save_with_access(
    root: &Path,
    request: FileSaveInput,
    access: OriginalAccess<'_>,
) -> Result<FileReply, Error> {
    save_with_hooks_with_access(root, request, || {}, || {}, access)
}

#[cfg(test)]
pub(super) fn save_with_hooks(
    root: &Path,
    request: FileSaveInput,
    before_claim: impl FnOnce(),
    after_first: impl FnOnce(),
) -> Result<FileReply, Error> {
    save_with_hooks_with_access(
        root,
        request,
        before_claim,
        after_first,
        OriginalAccess::plain(),
    )
}

#[cfg(test)]
pub(super) fn save_with_hooks_with_access(
    root: &Path,
    request: FileSaveInput,
    before_claim: impl FnOnce(),
    after_first: impl FnOnce(),
    access: OriginalAccess<'_>,
) -> Result<FileReply, Error> {
    let file = request.reviewed_file_with_access(root, access)?;
    let claim = request.claim();
    before_claim();
    let admission = file_claims::admit_with_access(
        root,
        &claim,
        |original, revision, local| {
            let (reviewed, bytes) = prepare(&request.review, original, revision.clone(), local)?;
            Ok(PreparedFile {
                review_digest: reviewed.review_digest,
                bytes,
            })
        },
        access,
    );
    let outcome = match admission {
        Ok(Admission::Earlier(current)) => FileOutcome::Earlier { current },
        Ok(Admission::Existing(status)) => outcome(status, &claim, false),
        Ok(Admission::First) => {
            after_first();
            outcome(
                file_claims::finish_with_access(root, &claim, access)?,
                &claim,
                false,
            )
        }
        Err(
            Error::ReviewUnavailable
            | Error::StaleEvidence
            | Error::StaleParent
            | Error::StaleRevision,
        ) => FileOutcome::Held,
        Err(other) => return Err(other),
    };
    access.recheck()?;
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome,
    })
}

#[cfg(test)]
mod local_body_tests;
