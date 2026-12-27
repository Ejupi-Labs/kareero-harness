//! A separate document review over one immutable, person-authored letter revision.
use super::*;
pub(crate) mod presentation;
mod presentation_custody;
use super::file_claims::{self, Admission, FileRequest, FileStatus, PreparedFile};
use crate::career_documents::{DocumentStore, StoredDocument};
use crate::store_file::{StoreFile, Witness};
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::{FactChoice, NarrativeChoice, draft_order},
    packet_export,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    anchor: ActiveAnchor,
    revision_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Contents {
    title: String,
    revision: Revision,
    narrative: Option<NarrativeChoice>,
    facts: Vec<FactChoice>,
}

impl Contents {
    fn new(original: &Draft, revision: Revision) -> Self {
        Self {
            title: original.source.listing_title.clone(),
            revision,
            narrative: original.request.narrative.clone(),
            facts: original.request.facts.clone(),
        }
    }

    fn document(&self) -> Result<Vec<u8>, Error> {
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
        let wording = &self.revision.wording;
        append(&wording.opening);
        append(&wording.motivation);
        if let Some(narrative) = &self.narrative {
            append(&narrative.excerpt);
        }
        for fact in &self.facts {
            append(&fact.wording);
        }
        append(&wording.closing);
        let bytes = packet_export::doc_bytes(&paragraphs).map_err(|_| Error::StoreUnavailable)?;
        if bytes.len() > crate::campaign_materials::DOCX_LIMIT {
            return Err(Error::StoreUnavailable);
        }
        Ok(bytes)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewedFile {
    input: ReviewInput,
    contents: Contents,
    filename: String,
    byte_length: usize,
    content_digest: String,
    review_digest: String,
}

fn prepare(
    input: &ReviewInput,
    original: &Draft,
    revision: Revision,
) -> Result<(ReviewedFile, Vec<u8>), Error> {
    let contents = Contents::new(original, revision);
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

/// Reconstruct only the read-only projection of an independently verified claim.
pub(super) fn retained_projection(
    request: &FileRequest,
    original: &Draft,
    revision: Revision,
    byte_length: usize,
    content_digest: &str,
) -> Result<ReviewedFile, Error> {
    let input = ReviewInput {
        anchor: request.anchor.clone(),
        revision_id: request.revision_id,
    };
    let contents = Contents::new(original, revision);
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

fn original(root: &Path, input: &ReviewInput) -> Result<Draft, Error> {
    validate_operation(&input.anchor.original)?;
    if !valid_id(input.revision_id) {
        return Err(Error::InvalidRequest);
    }
    let stored = lookup(root, &input.anchor.original)?.ok_or(Error::ReviewUnavailable)?;
    if stored.draft.request.kind != Kind::Letter || !input.anchor.matches(&stored.draft) {
        return Err(Error::ReviewUnavailable);
    }
    Ok(stored.draft)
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
    original: Draft,
    file: ReviewedFile,
    materials: StoreFile,
    destination: Result<Option<Witness>, Error>,
}

impl RetainedReview {
    pub(super) fn read(root: &Path, input: ReviewInput) -> Result<Self, Error> {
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
            let original = lookup_in(db, &input.anchor.original)?
                .ok_or(Error::ReviewUnavailable)?
                .draft;
            if original.request.kind != Kind::Letter || !input.anchor.matches(&original) {
                return Err(Error::ReviewUnavailable);
            }
            Ok((original, exact_revision(db, &input)?, materials))
        })?
        .ok_or(Error::ReviewUnavailable)?;
        let (file, bytes) = prepare(&input, &original, selected)?;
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
        Ok(Self {
            original,
            file,
            materials,
            destination,
        })
    }

    #[cfg(test)]
    pub(super) fn qualify(self, root: &Path) -> ReviewResult {
        self.qualification(root).0
    }

    fn qualification(self, root: &Path) -> (ReviewResult, Option<i64>) {
        let input = &self.file.input;
        let current = with_current(root, &self.original, |expiry| {
            let owner = self
                .materials
                .witness()
                .map_err(|_| Error::StoreUnavailable)?;
            let current = draft_order::read_with_store(root, |db, source| {
                if source.witness().map_err(|_| Error::StoreUnavailable)? != owner {
                    return Err(Error::StoreUnavailable);
                }
                if lookup_in(db, &input.anchor.original)?
                    .is_none_or(|stored| stored.draft != self.original)
                    || exact_revision(db, input)? != self.file.contents.revision
                {
                    return Err(Error::ReviewUnavailable);
                }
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
            Ok((current, can_save, expiry))
        });
        match current {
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
        }
    }
}

pub(crate) fn review(root: &Path, input: ReviewInput) -> Result<ReviewResult, Error> {
    let mut result = RetainedReview::read(root, input)?.qualification(root).0;
    // Keep the ordinary action held until the complete first-claim path has
    // qualified for the product. Passive eligibility itself grants no claim.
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
    fn claim(&self) -> FileRequest {
        FileRequest {
            anchor: self.review.anchor.clone(),
            revision_id: self.review.revision_id,
            request_id: self.request_id,
            review_digest: self.review_digest.clone(),
        }
    }

    /// A frozen claim can be checked even after a later draft or lost live
    /// opportunity. Resolve only the retained original and the selected revision.
    pub(super) fn reviewed_file(&self, root: &Path) -> Result<ReviewedFile, Error> {
        validate_operation(&self.claim().origin())?;
        let original = original(root, &self.review)?;
        let revision = draft_order::read(root, |db| exact_revision(db, &self.review))?
            .ok_or(Error::ReviewUnavailable)?;
        let (file, _) = prepare(&self.review, &original, revision)?;
        if file.review_digest != self.review_digest {
            return Err(Error::RequestConflict);
        }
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

pub(crate) fn check(root: &Path, request: FileSaveInput) -> Result<FileReply, Error> {
    let file = request.reviewed_file(root)?;
    let claim = request.claim();
    let observed = file_claims::check(root, &claim)?;
    let outcome = observed.map_or(FileOutcome::NotObserved, |status| {
        outcome(status, &claim, true)
    });
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome,
    })
}

pub(crate) fn finish(root: &Path, request: FileSaveInput) -> Result<FileReply, Error> {
    let file = request.reviewed_file(root)?;
    let claim = request.claim();
    let status = file_claims::finish(root, &claim)?;
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome: outcome(status, &claim, false),
    })
}

pub(crate) fn save_presented(
    root: &Path,
    views: &presentation::Presentations,
    window: &str,
    token: Option<Uuid>,
    request: FileSaveInput,
    continuing: bool,
) -> Result<FileReply, Error> {
    let file = request.reviewed_file(root)?;
    let claim = request.claim();
    if let Some(recorded) = file_claims::check(root, &claim)? {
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
        |shown_bytes, guard| {
            file_claims::admit_guarded(
                root,
                &claim,
                |original, revision| {
                    let (reviewed, bytes) = prepare(&request.review, original, revision.clone())?;
                    if reviewed != file || shown_bytes != bytes {
                        return Err(Error::RequestConflict);
                    }
                    Ok(PreparedFile {
                        review_digest: reviewed.review_digest,
                        bytes,
                    })
                },
                guard,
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
            outcome(file_claims::finish(root, &claim)?, &claim, false)
        }
        Ok(Admission::Earlier(current)) => FileOutcome::Earlier { current },
        Ok(Admission::Existing(recorded)) => outcome(recorded, &claim, false),
        Err(
            Error::ReviewUnavailable
            | Error::StaleEvidence
            | Error::StaleParent
            | Error::StaleRevision,
        ) => file_claims::check(root, &claim)?.map_or(FileOutcome::Held, |recorded| {
            outcome(recorded, &claim, false)
        }),
        Err(other) => return Err(other),
    };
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
pub(super) fn save_with_hooks(
    root: &Path,
    request: FileSaveInput,
    before_claim: impl FnOnce(),
    after_first: impl FnOnce(),
) -> Result<FileReply, Error> {
    let file = request.reviewed_file(root)?;
    let claim = request.claim();
    before_claim();
    let admission = file_claims::admit(root, &claim, |original, revision| {
        let (reviewed, bytes) = prepare(&request.review, original, revision.clone())?;
        Ok(PreparedFile {
            review_digest: reviewed.review_digest,
            bytes,
        })
    });
    let outcome = match admission {
        Ok(Admission::Earlier(current)) => FileOutcome::Earlier { current },
        Ok(Admission::Existing(status)) => outcome(status, &claim, false),
        Ok(Admission::First) => {
            after_first();
            outcome(file_claims::finish(root, &claim)?, &claim, false)
        }
        Err(
            Error::ReviewUnavailable
            | Error::StaleEvidence
            | Error::StaleParent
            | Error::StaleRevision,
        ) => FileOutcome::Held,
        Err(other) => return Err(other),
    };
    Ok(FileReply {
        request_id: request.request_id,
        file,
        outcome,
    })
}
