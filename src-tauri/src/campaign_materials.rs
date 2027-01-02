//! Reviewed, locally drafted campaign documents. No transport or submission.
use crate::{
    application_packet::{Paragraph, ParagraphStyle, evidence_digest},
    campaign::Error,
    campaign_document_packet::{
        PacketUse, Scope, selection_source, with_scope, with_verified_draft_source,
    },
    career_document_db::{self, BoundDatabase, StoreKind},
    career_documents::{self, DocumentStore, StoredDocument},
    contact_details::{self, DocumentDetails},
    packet_export::{self, with_contact_details},
    profile_fact_store::ProfileFactStore,
    profile_facts::ProfileFact,
    vacancy_assessment::Selection,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

mod catalogue;
pub(crate) use catalogue::CataloguePage;
mod cv_wording;
pub(crate) mod draft_order;
pub(crate) mod historical_inspection;
pub(crate) mod letter_draft;
pub(crate) mod letter_input_check;
pub(crate) mod local_letter;
pub(crate) mod local_letter_preparation;
pub(crate) mod packet_saved_cv;
pub(crate) mod prepared_letter;

// The dedicated Cover letter entry will expose this after native verification.
#[allow(dead_code)]
pub(crate) mod local_letter_disclosure;

#[cfg(test)]
mod earlier_documents_tests;
#[cfg(test)]
mod kept_word_files;
#[cfg(test)]
mod plain_cv_comparison_tests;
#[cfg(test)]
mod saved_record_tests;
mod storage_schema;
// The standalone letter entry will expose this after the scoped lookup is verified.
#[allow(dead_code)]
pub(crate) mod standalone_letter;

pub(crate) const FILE: &str = "campaign-reviewed-materials.sqlite3";
pub(crate) const APP: i64 = 0x4b434d54;
/// The format versions of the catalogues this store recognizes.
pub(crate) const VERSIONS: &[i64] = &[1, 2, 3, 4, 5, 6, 7];
pub(crate) const SCHEMA: &str = "CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL CHECK(save_attempted IN (0,1))) STRICT";
const RECORD_LIMIT: usize = 128 * 1024;
const DOCX_LIMIT: usize = 512 * 1024;

fn valid_id(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

// A versioned extension is optional on earlier records. A present field must decode.
fn present_field<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

fn required_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    Option::<T>::deserialize(deserializer)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Letter,
    Cv,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FactChoice {
    pub id: String,
    pub revision: String,
    pub wording: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NarrativeChoice {
    pub file_version_id: String,
    pub content_digest: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panta_context_id: Option<Uuid>,
    pub assessment_id: Uuid,
    pub selection: Selection,
    pub kind: Kind,
    pub language: String,
    pub facts: Vec<FactChoice>,
    #[serde(deserialize_with = "required_option")]
    pub narrative: Option<NarrativeChoice>,
}

impl Request {
    fn scope(&self) -> Result<Scope, Error> {
        Scope::from_ids(self.campaign_id, self.panta_context_id, &self.selection)
            .ok_or(Error::ReviewUnavailable)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Provenance {
    Opportunity,
    Fact {
        id: String,
        revision: String,
    },
    Narrative {
        file_version_id: String,
        content_digest: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DraftParagraph {
    pub text: String,
    pub provenance: Provenance,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Draft {
    pub request: Request,
    pub eligibility: Value,
    pub source: crate::vacancy_assessment::EvidenceSource,
    pub facts: Vec<ProfileFact>,
    pub paragraphs: Vec<DraftParagraph>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "cv_wording::decode_authored"
    )]
    authored_wording: Option<cv_wording::AuthoredWording>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_field"
    )]
    section_membership: Option<draft_order::section_membership::SectionMembership>,
    /// The name and contact details of this document. They are not paragraphs,
    /// whose positions anchor the photo, the column break and history titles.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_field"
    )]
    contact_details: Option<DocumentDetails>,
}

impl Draft {
    pub(crate) fn contact_details(&self) -> Option<&DocumentDetails> {
        self.contact_details.as_ref()
    }

    fn requires_local_packet(&self) -> bool {
        self.authored_wording.is_some() || self.section_membership.is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Operation {
    pub operation_id: Uuid,
    pub review_digest: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    pub operation: Operation,
    pub draft: Draft,
    pub content_digest: String,
    pub state: State,
    pub document: Option<StoredDocument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letter_file_custody: Option<standalone_letter::LetterFileCustody>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_letter: Option<Box<prepared_letter::Projection>>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Reviewed,
    SavePending,
    Saved,
    FileUnavailable,
    FileUnconfirmed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewPage<T = Review> {
    pub reviews: Vec<T>,
    pub next_before: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NarrativePage {
    pub file_version_id: String,
    pub content_digest: String,
    pub offset: usize,
    pub text: String,
    pub next_offset: Option<usize>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Origin {
    Generated {
        review: Box<Review>,
    },
    GraphicalCv {
        review: Box<draft_order::graphical_file::GraphicalReview>,
    },
    Unattributed,
}

/// A saved letter drafted from a writing direction, or a file saved from a
/// personal edit of one, which Kareero cannot send.
pub(crate) fn is_personal_letter_document(
    root: &Path,
    file_version_id: &str,
    content_digest: &str,
) -> bool {
    let Ok((
        _,
        career_documents::DocumentOrigin::Generated {
            review_operation,
            review_digest,
        },
    )) = DocumentStore::new(root).document_operation(file_version_id, content_digest)
    else {
        return false;
    };
    Uuid::parse_str(&review_operation).is_ok_and(|operation_id| {
        prepared_letter::is_personal_letter(
            root,
            &Operation {
                operation_id,
                review_digest,
            },
        )
        .unwrap_or(false)
    })
}

/// A separate origin lookup never upgrades an unobserved record into an import claim.
pub(crate) fn document_origin(
    root: &Path,
    file_version_id: &str,
    content_digest: &str,
) -> Result<Origin, Error> {
    document_origin_with_applicant(None, root, file_version_id, content_digest)
}

pub(crate) fn document_origin_with_applicant(
    config: Option<&Path>,
    root: &Path,
    file_version_id: &str,
    content_digest: &str,
) -> Result<Origin, Error> {
    let (operation, origin) = DocumentStore::new(root)
        .document_operation(file_version_id, content_digest)
        .map_err(|_| Error::ReviewUnavailable)?;
    let review_digest = match origin {
        career_documents::DocumentOrigin::Provided => return Ok(Origin::Unattributed),
        career_documents::DocumentOrigin::Generated {
            review_operation,
            review_digest,
        } if review_operation == operation => review_digest,
        _ => return Err(Error::StoreUnavailable),
    };
    let key = Operation {
        operation_id: Uuid::parse_str(&operation).map_err(|_| Error::StoreUnavailable)?,
        review_digest,
    };
    validate_operation(&key)?;
    let graphical_goal = draft_order::read(root, |db| {
        if !storage_schema::recognize(db)?.has_graphical_cvs() {
            return Ok(None);
        }
        let goal: Option<String> = db
            .query_row(
                "SELECT CASE WHEN length(CAST(goal AS BLOB))=36 THEN goal END
             FROM graphical_cv_reviews WHERE operation=?",
                [&operation],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| Error::StoreUnavailable)?;
        goal.map(|value| {
            Uuid::parse_str(&value)
                .ok()
                .filter(|id| valid_id(*id) && id.to_string() == value)
                .ok_or(Error::StoreUnavailable)
        })
        .transpose()
    })?
    .flatten();
    if let Some(goal) = graphical_goal {
        let review = draft_order::graphical_file::check(
            root,
            goal,
            key.operation_id,
            Some(&key.review_digest),
        )?
        .ok_or(Error::StoreUnavailable)?;
        if review.operation != key
            || review.content_digest != content_digest
            || review
                .document
                .as_ref()
                .map(|file| file.file_version_id.as_str())
                != Some(file_version_id)
        {
            return Err(Error::StoreUnavailable);
        }
        return Ok(Origin::GraphicalCv {
            review: Box::new(review),
        });
    }
    prepared_letter::with_original(config, root, &key, |access| {
        let stored = access.lookup(root, &key)?.ok_or(Error::StoreUnavailable)?;
        if stored.digest != content_digest {
            return Err(Error::StoreUnavailable);
        }
        let review = project(root, key.clone(), stored)?;
        if review.document.as_ref().map(|d| d.file_version_id.as_str()) != Some(file_version_id) {
            return Err(Error::StoreUnavailable);
        }
        Ok(Origin::Generated {
            review: Box::new(review),
        })
    })
}

/// A deliberate, bounded read of one exact narrative; it sends nothing to a model.
pub(crate) fn narrative_page(
    root: &Path,
    file_version_id: &str,
    content_digest: &str,
    offset: usize,
) -> Result<NarrativePage, Error> {
    let text = DocumentStore::new(root)
        .read_narrative_source(file_version_id, content_digest)
        .map_err(|_| Error::ReviewUnavailable)?;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let count = text.chars().count();
    if offset > count {
        return Err(Error::ReviewUnavailable);
    }
    let page: String = text.chars().skip(offset).take(2400).collect();
    let end = offset + page.chars().count();
    Ok(NarrativePage {
        file_version_id: file_version_id.to_owned(),
        content_digest: content_digest.to_owned(),
        offset,
        text: page,
        next_offset: (end < count).then_some(end),
    })
}

#[derive(Default)]
pub(crate) struct Reviews {
    pub(crate) letter_files: letter_draft::file::presentation::Presentations,
    pub(crate) graphical_presented: draft_order::graphical_file::Presentations,
    pub(crate) photo_editor: draft_order::retained_photo::PhotoEditor,
    presented: Mutex<VecDeque<(PathBuf, Operation)>>,
    draft_presented: Mutex<VecDeque<(PathBuf, draft_order::ExportInput)>>,
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && value.chars().all(|c| {
            (c == '\n' || !c.is_control())
                && (c as u32 & 0xffff) != 0xfffe
                && (c as u32 & 0xffff) != 0xffff
        })
}

fn valid_language(value: &str) -> bool {
    let mut parts = value.split('-');
    let Some(first) = parts.next() else {
        return false;
    };
    (2..=8).contains(&first.len())
        && first.bytes().all(|c| c.is_ascii_alphabetic())
        && parts.clone().count() <= 3
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.bytes().all(|c| c.is_ascii_alphanumeric())
        })
}

fn materialize_current(
    root: &Path,
    request: &Request,
    eligibility: &crate::vacancy_assessment::matching::Eligibility,
    observation: &crate::vacancy_assessment::official_observation::OfficialObservation,
    contact_details: Option<&DocumentDetails>,
) -> Result<Draft, Error> {
    if !valid_language(&request.language)
        || request.facts.len() > 32
        || (request.facts.is_empty() && request.narrative.is_none())
    {
        return Err(Error::ReviewUnavailable);
    }
    let all = ProfileFactStore::new(root)
        .list()
        .map_err(|_| Error::StoreUnavailable)?;
    materialize_with_facts(
        root,
        request,
        eligibility,
        observation,
        &all,
        contact_details,
    )
}

fn materialize_with_facts(
    root: &Path,
    request: &Request,
    eligibility: &crate::vacancy_assessment::matching::Eligibility,
    observation: &crate::vacancy_assessment::official_observation::OfficialObservation,
    all: &[ProfileFact],
    contact_details: Option<&DocumentDetails>,
) -> Result<Draft, Error> {
    materialize_from_source(
        root,
        request,
        eligibility,
        all,
        Error::ReviewUnavailable,
        || selection_source(root, eligibility, observation, &request.selection),
        contact_details,
    )
}

fn materialize_from_source(
    root: &Path,
    request: &Request,
    eligibility: &crate::vacancy_assessment::matching::Eligibility,
    all: &[ProfileFact],
    changed: Error,
    source: impl FnOnce() -> Result<crate::vacancy_assessment::EvidenceSource, Error>,
    contact_details: Option<&DocumentDetails>,
) -> Result<Draft, Error> {
    if !valid_language(&request.language)
        || request.facts.len() > 32
        || (request.facts.is_empty() && request.narrative.is_none())
    {
        return Err(Error::ReviewUnavailable);
    }
    // The eligibility read precedes this snapshot. Rejoin every fact it used
    // while the snapshot is still held through the caller's commit.
    if !eligibility.selected_facts.iter().all(|selected| {
        all.iter()
            .any(|fact| fact.id == selected.id && fact.revision == selected.revision)
    }) {
        return Err(changed);
    }
    let source = source()?;
    if !text(&source.listing_title, 2000) {
        return Err(Error::ReviewUnavailable);
    }
    let mut seen = HashSet::new();
    let mut facts = Vec::new();
    if let Some(narrative) = &request.narrative {
        if !text(&narrative.excerpt, 2400) {
            return Err(Error::ReviewUnavailable);
        }
        let original = DocumentStore::new(root)
            .read_narrative_source(&narrative.file_version_id, &narrative.content_digest)
            .map_err(|error| {
                if changed == Error::StaleRevision && error.code != "document_conflict" {
                    Error::StoreUnavailable
                } else {
                    changed
                }
            })?;
        let normalized = original.replace("\r\n", "\n").replace('\r', "\n");
        if !normalized.contains(&narrative.excerpt) {
            return Err(changed);
        }
    }
    for choice in &request.facts {
        if !seen.insert(&choice.id) || !text(&choice.wording, 2000) {
            return Err(Error::ReviewUnavailable);
        }
        let fact = all
            .iter()
            .find(|f| f.id == choice.id && f.revision == choice.revision)
            .cloned()
            .ok_or(changed)?;
        if choice.wording != fact.contribution {
            return Err(changed);
        }
        facts.push(fact);
    }
    let paragraphs = deterministic_paragraphs(request, &source, &facts)?;
    Ok(Draft {
        request: request.clone(),
        eligibility: serde_json::to_value(eligibility).map_err(|_| Error::StoreUnavailable)?,
        source,
        facts,
        paragraphs,
        authored_wording: None,
        section_membership: None,
        contact_details: contact_details.cloned(),
    })
}

fn emitted_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|line| !line.trim().is_empty())
}

fn deterministic_paragraphs(
    request: &Request,
    source: &crate::vacancy_assessment::EvidenceSource,
    facts: &[ProfileFact],
) -> Result<Vec<DraftParagraph>, Error> {
    if !text(&source.listing_title, 2000) || request.facts.len() != facts.len() {
        return Err(Error::ReviewUnavailable);
    }
    let mut paragraphs = vec![DraftParagraph {
        text: source.listing_title.clone(),
        provenance: Provenance::Opportunity,
    }];
    if let Some(narrative) = &request.narrative {
        if !text(&narrative.excerpt, 2400) {
            return Err(Error::ReviewUnavailable);
        }
        let provenance = Provenance::Narrative {
            file_version_id: narrative.file_version_id.clone(),
            content_digest: narrative.content_digest.clone(),
        };
        paragraphs.extend(
            emitted_lines(&narrative.excerpt).map(|line| DraftParagraph {
                text: line.to_owned(),
                provenance: provenance.clone(),
            }),
        );
    }
    for (choice, fact) in request.facts.iter().zip(facts) {
        if choice.id != fact.id
            || choice.revision != fact.revision
            || choice.wording != fact.contribution
            || !text(&choice.wording, 2000)
        {
            return Err(Error::ReviewUnavailable);
        }
        let provenance = Provenance::Fact {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
        };
        paragraphs.extend(
            emitted_lines(&fact.contribution).map(|line| DraftParagraph {
                text: line.to_owned(),
                provenance: provenance.clone(),
            }),
        );
    }
    if paragraphs.len() > 64 {
        return Err(Error::ReviewUnavailable);
    }
    Ok(paragraphs)
}

/// The lines of a saved CV or ordinary letter in order, each with its style and
/// the paragraph it comes from, or none for a contact detail. The Word file is
/// written from them and its text is read back against them.
struct DocumentLines<'a> {
    sources: Vec<Option<&'a Provenance>>,
    lines: Vec<Paragraph>,
    /// Present when the document holds contact details: whether it stands on
    /// the right.
    right_to_left: Option<bool>,
}

fn document_lines(draft: &Draft) -> DocumentLines<'_> {
    let text: Vec<_> = draft
        .paragraphs
        .iter()
        .map(|p| Paragraph {
            style: if matches!(&p.provenance, Provenance::Opportunity) {
                ParagraphStyle::Title
            } else {
                ParagraphStyle::Body
            },
            text: p.text.clone(),
        })
        .collect();
    let sources = draft.paragraphs.iter().map(|p| Some(&p.provenance));
    let Some(block) = &draft.contact_details else {
        return DocumentLines {
            sources: sources.collect(),
            lines: text,
            right_to_left: None,
        };
    };
    let document = match draft.request.kind {
        Kind::Cv => with_contact_details::cv_lines(block.details(), &text),
        Kind::Letter => with_contact_details::letter_lines(block.details(), &text),
    };
    let details = std::iter::repeat_n(None, document.lines.len() - text.len());
    DocumentLines {
        // A CV starts with the details, and a letter ends with them.
        sources: match draft.request.kind {
            Kind::Cv => details.chain(sources).collect(),
            Kind::Letter => sources.chain(details).collect(),
        },
        lines: document.lines,
        right_to_left: Some(document.right_to_left),
    }
}

/// Project the retained review's original occurrences for both passive readers.
fn retained_cv_text(
    draft: &Draft,
    review: &Operation,
) -> crate::saved_cv_inspection::plain_content::RetainedReview {
    use crate::saved_cv_inspection::{
        contract::ReviewKey,
        plain_content::{
            Paragraph as ReviewParagraph, Provenance as Source, RetainedReview, ReviewGroup, Style,
        },
    };
    let mut groups: Vec<ReviewGroup> = Vec::new();
    let document = document_lines(draft);
    for (source, line) in document.sources.into_iter().zip(document.lines) {
        let provenance = match source {
            None => Source::ContactDetails,
            Some(Provenance::Opportunity) => Source::Opportunity,
            Some(Provenance::Fact { id, revision }) => Source::Fact {
                id: id.clone(),
                revision: revision.clone(),
            },
            Some(Provenance::Narrative {
                file_version_id,
                content_digest,
            }) => Source::Narrative {
                file_version_id: file_version_id.clone(),
                content_digest: content_digest.clone(),
            },
        };
        let paragraph = ReviewParagraph {
            style: match line.style {
                ParagraphStyle::Title => Style::Title,
                ParagraphStyle::Heading => Style::Heading,
                ParagraphStyle::Body => Style::Body,
            },
            text: line.text,
        };
        if let Some(group) = groups
            .last_mut()
            .filter(|group| group.provenance == provenance)
        {
            group.paragraphs.push(paragraph);
        } else {
            groups.push(ReviewGroup {
                provenance,
                paragraphs: vec![paragraph],
            });
        }
    }
    RetainedReview {
        key: ReviewKey {
            operation_id: review.operation_id.to_string(),
            review_digest: review.review_digest.clone(),
        },
        groups,
    }
}

fn with_fresh_material<T>(
    root: &Path,
    request: &Request,
    contact_details: Option<&DocumentDetails>,
    committing_file_claim: bool,
    use_draft: impl FnOnce(Draft, Option<i64>) -> Result<T, Error>,
) -> Result<T, Error> {
    let scope = request.scope()?;
    if let Scope::Panta { .. } = scope {
        return with_verified_draft_source(
            root,
            scope,
            request.assessment_id,
            &request.selection,
            None,
            |eligibility, source, facts, expires_at| {
                let draft = materialize_from_source(
                    root,
                    request,
                    eligibility,
                    facts,
                    Error::StaleRevision,
                    || Ok(source),
                    contact_details,
                )?;
                use_draft(draft, Some(expires_at))
            },
        );
    }
    with_scope(
        root,
        scope,
        request.assessment_id,
        |eligibility, observation| {
            if committing_file_claim {
                ProfileFactStore::new(root).with_stable_facts(
                    |facts| {
                        use_draft(
                            materialize_with_facts(
                                root,
                                request,
                                eligibility,
                                observation,
                                facts,
                                contact_details,
                            )?,
                            None,
                        )
                    },
                    |_| Error::StoreUnavailable,
                )
            } else {
                use_draft(
                    materialize_current(root, request, eligibility, observation, contact_details)?,
                    None,
                )
            }
        },
    )
}

fn require_current_authorization(expires_at: Option<i64>) -> Result<(), Error> {
    if expires_at.is_some_and(|expires_at| crate::campaign::now() >= expires_at) {
        return Err(Error::StaleRevision);
    }
    Ok(())
}

fn guard_material_commit(
    db: &rusqlite::Connection,
    expires_at: Option<i64>,
    clock: impl FnOnce() -> i64,
) -> Result<(), Error> {
    if let Some(expires_at) = expires_at {
        draft_order::commit_with_live_authority(db, expires_at, clock).map_err(|error| {
            if error == Error::StaleEvidence {
                Error::StaleRevision
            } else {
                error
            }
        })?;
    }
    Ok(())
}

fn stored_review_record(draft: &Draft) -> Result<String, Error> {
    let record = serde_json::to_string(draft).map_err(|_| Error::StoreUnavailable)?;
    if record.len() > RECORD_LIMIT {
        return Err(Error::ReviewUnavailable);
    }
    Ok(record)
}

fn docx(draft: &Draft) -> Result<Vec<u8>, Error> {
    let DocumentLines {
        lines,
        right_to_left,
        ..
    } = document_lines(draft);
    let bytes = match right_to_left {
        None => packet_export::doc_bytes(&lines),
        Some(right_to_left) => with_contact_details::doc_bytes(&with_contact_details::Document {
            lines,
            right_to_left,
        }),
    }
    .map_err(|_| Error::StoreUnavailable)?;
    #[cfg(test)]
    let bytes = kept_word_files::from_the_writer(bytes);
    if bytes.len() > DOCX_LIMIT {
        return Err(Error::ReviewUnavailable);
    }
    Ok(bytes)
}

/// Whether a saved Word file holds what is written for this draft today. The
/// caller proves with the recorded digest that the saved file is unchanged.
fn docx_holds(draft: &Draft, saved: &[u8]) -> Result<bool, Error> {
    Ok(packet_export::same_parts::holds_the_same_parts(
        saved,
        &docx(draft)?,
    ))
}

fn store(root: &Path, write: bool) -> Result<Option<BoundDatabase>, Error> {
    #[cfg(all(test, target_os = "linux"))]
    if write {
        draft_order::tests::reservation_writer_point(root, "store-open", None);
    }
    let Some(mut bound) = career_document_db::open(root, FILE, write, StoreKind::Materials)
        .map_err(|_| Error::StoreUnavailable)?
    else {
        return Ok(None);
    };
    #[cfg(all(test, target_os = "linux"))]
    if write {
        draft_order::tests::reservation_writer_point(root, "store-begin", None);
    }
    let tx = bound
        .db
        .transaction_with_behavior(if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })
        .map_err(|_| Error::StoreUnavailable)?;
    #[cfg(all(test, target_os = "linux"))]
    if write {
        draft_order::tests::reservation_writer_point(root, "store-begin", Some(&tx));
    }
    let (app, version, count) = schema_version(&tx)?;
    if write && (app, version, count) == (0, 0, 0) {
        initialize_materials(&tx)?;
    } else {
        storage_schema::recognize_with_header(&tx, (app, version, count))?;
    }
    career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
        .map_err(|_| Error::StoreUnavailable)?;
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(Some(bound))
}

fn initialize_materials(tx: &rusqlite::Transaction<'_>) -> Result<(), Error> {
    tx.execute(SCHEMA, [])
        .map_err(|_| Error::StoreUnavailable)?;
    tx.pragma_update(None, "application_id", APP)
        .map_err(|_| Error::StoreUnavailable)?;
    tx.pragma_update(None, "user_version", 1)
        .map_err(|_| Error::StoreUnavailable)?;
    Ok(())
}

fn schema_version(db: &rusqlite::Connection) -> Result<(i64, i64, i64), Error> {
    db.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .map_err(|_| Error::StoreUnavailable)
}

#[derive(Eq, PartialEq)]
struct Stored {
    draft: Draft,
    token: String,
    bytes: Vec<u8>,
    digest: String,
    save_attempted: bool,
    local_letter: Option<Box<prepared_letter::Projection>>,
}

fn saved_document(
    root: &Path,
    operation: &Operation,
    stored: &Stored,
) -> Result<Option<StoredDocument>, Error> {
    if (stored.draft.authored_wording.is_some() || stored.draft.section_membership.is_some())
        && !stored.save_attempted
    {
        return Ok(None);
    }
    let document = DocumentStore::new(root)
        .check_import(
            &operation.operation_id.to_string(),
            &stored.token,
            &stored.digest,
        )
        .map_err(|_| Error::StoreUnavailable)?;
    if let Some(item) = &document {
        let (_, document_origin) = DocumentStore::new(root)
            .document_operation(&item.file_version_id, &item.content_digest)
            .map_err(|_| Error::StoreUnavailable)?;
        if item.filename != filename(&stored.draft.request.kind)
            || item.format != "docx"
            || item.interpretation != "document"
            || item.content_digest != stored.digest
            || item.byte_length as usize != stored.bytes.len()
            || item.parent_version_id.is_some()
            || document_origin
                != (career_documents::DocumentOrigin::Generated {
                    review_operation: operation.operation_id.to_string(),
                    review_digest: operation.review_digest.clone(),
                })
        {
            return Err(Error::StoreUnavailable);
        }
    }
    Ok(document)
}

fn generated_packet_review(
    root: &Path,
    verified: &career_documents::VerifiedMember,
) -> Result<Option<(Operation, Stored)>, Error> {
    let career_documents::DocumentOrigin::Generated {
        review_operation,
        review_digest,
    } = &verified.origin
    else {
        return Ok(None);
    };
    let operation = Operation {
        operation_id: Uuid::parse_str(review_operation).map_err(|_| Error::ReviewUnavailable)?,
        review_digest: review_digest.clone(),
    };
    let stored = lookup(root, &operation)?.ok_or(Error::ReviewUnavailable)?;
    Ok(Some((operation, stored)))
}

pub(crate) fn packet_member_blocks_contact(
    root: &Path,
    verified: &career_documents::VerifiedMember,
) -> Result<bool, Error> {
    Ok(generated_packet_review(root, verified)?
        .is_some_and(|(_, stored)| stored.draft.requires_local_packet()))
}

/// A new packet use must rejoin the original review and all current source revisions.
/// Only local Campaign preparation can admit a verified edited CV.
pub(crate) fn verify_for_packet(
    root: &Path,
    packet_use: PacketUse,
    (eligibility, observation): (
        &crate::vacancy_assessment::matching::Eligibility,
        &crate::vacancy_assessment::official_observation::OfficialObservation,
    ),
    selection: &Selection,
    (member, verified): (
        &crate::campaign_document_packet::Member,
        &career_documents::VerifiedMember,
    ),
    facts: &[ProfileFact],
) -> Result<bool, Error> {
    let Some((operation, stored)) = generated_packet_review(root, verified)? else {
        return Ok(false);
    };
    let request = &stored.draft.request;
    let role_matches = matches!(
        (&request.kind, &member.role),
        (
            Kind::Letter,
            crate::campaign_document_packet::Role::CoverLetter
        ) | (Kind::Cv, crate::campaign_document_packet::Role::Cv)
    );
    let edited = stored.draft.requires_local_packet();
    if !role_matches
        || edited && (!packet_use.permits_edited_cv() || request.kind != Kind::Cv)
        || request.scope()? != packet_use.scope()
        || request.assessment_id != eligibility.assessment_id
        || request.selection != *selection
        || stored.bytes != verified.bytes
        || stored.digest != member.content_digest
    {
        return Err(Error::ReviewUnavailable);
    }

    if edited {
        let claim = draft_order::verify_packet_claim(root, &operation, &stored)?;
        if stored.draft.section_membership.is_some() {
            // The claim reconstructs this projection from the exact retained root.
            // Rejoin that complete root with the already-held facts, including omissions.
            let original = claim.original();
            let current = materialize_with_facts(
                root,
                &original.request,
                eligibility,
                observation,
                facts,
                original.contact_details.as_ref(),
            )?;
            if &current != original {
                return Err(Error::ReviewUnavailable);
            }
        } else {
            let wording = stored
                .draft
                .authored_wording
                .as_ref()
                .ok_or(Error::ReviewUnavailable)?;
            let current = materialize_with_facts(
                root,
                request,
                eligibility,
                observation,
                facts,
                stored.draft.contact_details.as_ref(),
            )?;
            if wording.apply(current)? != stored.draft {
                return Err(Error::ReviewUnavailable);
            }
        }
        packet_saved_cv::exact_file(root, &operation, member, &stored)
            .map_err(|_| Error::ReviewUnavailable)?;
        return Ok(true);
    }

    let current = materialize_with_facts(
        root,
        request,
        eligibility,
        observation,
        facts,
        stored.draft.contact_details.as_ref(),
    )?;
    if current != stored.draft {
        return Err(Error::ReviewUnavailable);
    }
    let document = saved_document(root, &operation, &stored)?.ok_or(Error::ReviewUnavailable)?;
    if document.file_version_id != member.file_version_id || document.filename != member.filename {
        return Err(Error::ReviewUnavailable);
    }
    Ok(false)
}

fn review_state(operation: Operation, stored: Stored, document: Option<StoredDocument>) -> Review {
    Review {
        operation,
        draft: stored.draft,
        content_digest: stored.digest,
        state: if document.is_some() {
            State::Saved
        } else if stored.save_attempted {
            State::SavePending
        } else {
            State::Reviewed
        },
        document,
        letter_file_custody: None,
        local_letter: stored.local_letter,
    }
}

fn project(root: &Path, operation: Operation, stored: Stored) -> Result<Review, Error> {
    let document = saved_document(root, &operation, &stored)?;
    Ok(review_state(operation, stored, document))
}

// lookup has already verified the retained review and DOCX. An import can only
// follow the durable intent; until custody confirms it, history shows it as pending.
fn history_view(root: &Path, operation: Operation, stored: Stored) -> Review {
    let document = if stored.save_attempted {
        saved_document(root, &operation, &stored).ok().flatten()
    } else {
        None
    };
    review_state(operation, stored, document)
}

fn lookup(root: &Path, operation: &Operation) -> Result<Option<Stored>, Error> {
    validate_operation(operation)?;
    let Some(mut bound) = store(root, false)? else {
        return Ok(None);
    };
    let tx = bound
        .db
        .transaction()
        .map_err(|_| Error::StoreUnavailable)?;
    let result = lookup_in(&tx, operation)?;
    tx.commit().map_err(|_| Error::StoreUnavailable)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    Ok(result)
}

fn validate_operation(operation: &Operation) -> Result<(), Error> {
    if !valid_id(operation.operation_id)
        || operation.review_digest.len() != 64
        || !operation
            .review_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(())
}

fn lookup_in(db: &rusqlite::Connection, operation: &Operation) -> Result<Option<Stored>, Error> {
    let Some(stored) = lookup_review_row(db, operation)? else {
        return Ok(None);
    };
    if let Some(membership) = &stored.draft.section_membership {
        membership.verify(db, operation, &stored)?;
    } else {
        verify_ordinary(db, operation, &stored)?;
    }
    Ok(Some(stored))
}

fn verify_ordinary(
    db: &rusqlite::Connection,
    operation: &Operation,
    stored: &Stored,
) -> Result<(), Error> {
    if let Some(wording) = &stored.draft.authored_wording {
        draft_order::verify_authored_material(db, operation, stored, wording)
    } else {
        draft_order::check_unauthored_material(db, operation, &stored.draft, None)
    }
}

type MaterialRow = (String, String, String, Vec<u8>, String, i64, String);

fn material_row(
    db: &rusqlite::Connection,
    operation: &Operation,
) -> Result<Option<MaterialRow>, Error> {
    let row: Option<MaterialRow> = db.query_row("SELECT goal,token,record,docx,content_digest,save_attempted,draft_digest FROM material_reviews WHERE operation=? AND review_digest=? AND length(CAST(goal AS BLOB))=36 AND length(CAST(token AS BLOB))=36 AND length(CAST(content_digest AS BLOB))=64 AND length(CAST(draft_digest AS BLOB))=64 AND length(CAST(record AS BLOB))<=? AND length(docx)<=?", params![operation.operation_id.to_string(),operation.review_digest,RECORD_LIMIT as u32,DOCX_LIMIT as u32], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional().map_err(|_| Error::StoreUnavailable)?;
    Ok(row)
}

fn lookup_review_row(
    db: &rusqlite::Connection,
    operation: &Operation,
) -> Result<Option<Stored>, Error> {
    validate_operation(operation)?;
    storage_schema::require_no_graphical_review(db, operation.operation_id)?;
    #[cfg(all(test, unix))]
    draft_order::historical_row_reads::material();
    let row = material_row(db, operation)?;
    let Some((goal, token, record, bytes, expected_digest, save_attempted, draft_digest)) = row
    else {
        return Ok(None);
    };
    let draft: Draft = serde_json::from_str(&record).map_err(|_| {
        if contact_details::from_later_version(&record, "") {
            Error::LaterVersion
        } else {
            Error::StoreUnavailable
        }
    })?;
    if (draft.authored_wording.is_some() || draft.contact_details.is_some())
        && serde_json::to_value(&draft).map_err(|_| Error::StoreUnavailable)?
            != serde_json::from_str::<Value>(&record).map_err(|_| Error::StoreUnavailable)?
    {
        return Err(Error::StoreUnavailable);
    }
    if goal != draft.request.selection.goal_id
        || draft
            .request
            .operation_id
            .is_some_and(|id| id != operation.operation_id)
        || evidence_digest(&draft).map_err(|_| Error::StoreUnavailable)? != draft_digest
        || evidence_digest(&(&draft, &expected_digest)).map_err(|_| Error::StoreUnavailable)?
            != operation.review_digest
        || Uuid::parse_str(&token).map_or(true, |v| !valid_id(v))
        || !(0..=1).contains(&save_attempted)
    {
        return Err(Error::StoreUnavailable);
    }
    let inspected = career_documents::inspect(filename(&draft.request.kind), bytes.clone())
        .map_err(|_| Error::StoreUnavailable)?;
    if inspected.metadata().content_digest != expected_digest {
        return Err(Error::StoreUnavailable);
    }
    Ok(Some(Stored {
        draft,
        token,
        bytes,
        digest: inspected.metadata().content_digest.clone(),
        save_attempted: save_attempted == 1,
        local_letter: None,
    }))
}

pub(crate) const CV_FILENAME: &str = "CV variant.docx";

fn filename(kind: &Kind) -> &'static str {
    match kind {
        Kind::Letter => "Cover letter.docx",
        Kind::Cv => CV_FILENAME,
    }
}

fn operation_in_goal(
    db: &rusqlite::Connection,
    goal: &str,
    operation_id: Uuid,
) -> Result<Option<Operation>, Error> {
    let digest: Option<String> = db.query_row(
        "SELECT CASE WHEN length(CAST(review_digest AS BLOB))=64 THEN review_digest END FROM material_reviews WHERE operation=? AND goal=?",
        params![operation_id.to_string(), goal],
        |row| row.get(0),
    ).optional().map_err(|_| Error::StoreUnavailable)?;
    Ok(digest.map(|review_digest| Operation {
        operation_id,
        review_digest,
    }))
}

/// A lost reply can be inspected without access to the current campaign or facts.
fn recorded_review(root: &Path, goal: Uuid, id: Uuid) -> Result<Option<Review>, Error> {
    recorded_review_with_applicant(None, root, goal, id)
}

fn recorded_review_with_applicant(
    config: Option<&Path>,
    root: &Path,
    goal: Uuid,
    id: Uuid,
) -> Result<Option<Review>, Error> {
    if !valid_id(goal) || !valid_id(id) {
        return Err(Error::ReviewUnavailable);
    }
    let Some(bound) = store(root, false)? else {
        return Ok(None);
    };
    let operation = operation_in_goal(&bound.db, &goal.to_string(), id)?;
    bound.recheck().map_err(|_| Error::StoreUnavailable)?;
    drop(bound);
    let Some(operation) = operation else {
        return Ok(None);
    };
    prepared_letter::with_original(config, root, &operation, |access| {
        let stored = access
            .lookup(root, &operation)?
            .ok_or(Error::StoreUnavailable)?;
        if stored.draft.request.selection.goal_id != goal.to_string() {
            return Err(Error::StoreUnavailable);
        }
        Ok(Some(history_view(root, operation.clone(), stored)))
    })
}

/// The answer of a preparation which is already recorded under this operation.
fn replayed(root: &Path, request: &Request) -> Result<Option<Review>, Error> {
    let Some(id) = request.operation_id else {
        return Ok(None);
    };
    let goal = Uuid::parse_str(&request.selection.goal_id).map_err(|_| Error::ReviewUnavailable)?;
    let Some(review) = recorded_review(root, goal, id)? else {
        return Ok(None);
    };
    (review.draft.request == *request)
        .then_some(Some(review))
        .ok_or(Error::ReviewUnavailable)
}

/// The block which a document prepared now holds. Details which cannot be read
/// are never left out silently.
fn saved_contact_details(root: &Path) -> Result<Option<DocumentDetails>, Error> {
    match contact_details::read(root) {
        contact_details::Stored::None => Ok(None),
        contact_details::Stored::Saved { record } => Ok(DocumentDetails::of(&record.details)),
        contact_details::Stored::Unreadable { .. } => Err(Error::ContactDetailsUnreadable),
    }
}

/// Writes something of a new draft. A draft which keeps within its limits only
/// without its contact details is told apart, because shorter details then help.
fn within_limits<T>(draft: &Draft, write: impl Fn(&Draft) -> Result<T, Error>) -> Result<T, Error> {
    write(draft).map_err(|refusal| {
        if draft.contact_details.is_none() {
            return refusal;
        }
        let mut without = draft.clone();
        without.contact_details = None;
        match write(&without) {
            Ok(_) => Error::TooLongWithContactDetails,
            Err(_) => refusal,
        }
    })
}

impl Reviews {
    fn remember(&self, root: &Path, operation: &Operation) -> Result<(), Error> {
        let mut queue = self.presented.lock().map_err(|_| Error::StoreUnavailable)?;
        let key = (root.to_owned(), operation.clone());
        if !queue.contains(&key) {
            if queue.len() == 16 {
                queue.pop_front();
            }
            queue.push_back(key);
        }
        Ok(())
    }
    /// Prepares a document with the contact details which are saved now.
    pub(crate) fn review(&self, root: &Path, request: Request) -> Result<Review, Error> {
        // A recorded preparation answers without reading the details again.
        if let Some(review) = replayed(root, &request)? {
            return Ok(review);
        }
        let details = saved_contact_details(root)?;
        self.review_at_commit(root, request, details.as_ref(), crate::campaign::now)
    }

    fn review_at_commit(
        &self,
        root: &Path,
        request: Request,
        contact_details: Option<&DocumentDetails>,
        clock: impl FnOnce() -> i64,
    ) -> Result<Review, Error> {
        if let Some(review) = replayed(root, &request)? {
            return Ok(review);
        }
        let result = with_fresh_material(
            root,
            &request,
            contact_details,
            false,
            |draft, expires_at| {
                let record = within_limits(&draft, stored_review_record)?;
                let draft_digest = evidence_digest(&draft).map_err(|_| Error::StoreUnavailable)?;
                let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
                let tx = bound
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|_| Error::StoreUnavailable)?;
                if let Some(id) = request.operation_id
                    && let Some(operation) = operation_in_goal(&tx, &request.selection.goal_id, id)?
                {
                    // A concurrent preparation won. Only the original request may read its result.
                    return Ok((operation, None));
                }
                let existing: Option<(String, String, String, String)> = tx.query_row(
                    "SELECT operation,review_digest,record,content_digest FROM material_reviews WHERE draft_digest=?",
                    params![draft_digest], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                ).optional().map_err(|_| Error::StoreUnavailable)?;
                let (operation, content_digest) = if let Some((
                    id,
                    review_digest,
                    existing_record,
                    content_digest,
                )) = existing
                {
                    if existing_record != record
                        || evidence_digest(&(&draft, &content_digest))
                            .map_err(|_| Error::StoreUnavailable)?
                            != review_digest
                    {
                        return Err(Error::StoreUnavailable);
                    }
                    (
                        Operation {
                            operation_id: Uuid::parse_str(&id)
                                .map_err(|_| Error::StoreUnavailable)?,
                            review_digest,
                        },
                        content_digest,
                    )
                } else {
                    let bytes = within_limits(&draft, docx)?;
                    let inspected =
                        career_documents::inspect(filename(&request.kind), bytes.clone())
                            .map_err(|_| Error::StoreUnavailable)?;
                    let token = inspected.metadata().token.clone();
                    let content_digest = inspected.metadata().content_digest.clone();
                    let operation = Operation {
                        operation_id: request.operation_id.unwrap_or_else(Uuid::new_v4),
                        review_digest: evidence_digest(&(&draft, &content_digest))
                            .map_err(|_| Error::StoreUnavailable)?,
                    };
                    draft_order::wording::reject_admitted_key(&tx, operation.operation_id)?;
                    letter_draft::file_claims::require_unused_request(&tx, operation.operation_id)?;
                    require_current_authorization(expires_at)?;
                    let inserted = tx.execute(
                            "INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,0) ON CONFLICT(operation) DO NOTHING",
                            params![
                                operation.operation_id.to_string(),
                                request.selection.goal_id,
                                operation.review_digest,
                                draft_digest,
                                token,
                                record,
                                bytes,
                                content_digest
                            ],
                        )
                        .map_err(|_| Error::StoreUnavailable)?;
                    if inserted != 1 {
                        return Err(Error::ReviewUnavailable);
                    }
                    (operation, content_digest)
                };
                career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                guard_material_commit(&tx, expires_at, clock)?;
                tx.commit().map_err(|_| Error::StoreUnavailable)?;
                bound.recheck().map_err(|_| Error::StoreUnavailable)?;
                drop(bound);
                Ok((operation, Some((draft, content_digest))))
            },
        )?;
        let stored = lookup(root, &result.0)?.ok_or(Error::StoreUnavailable)?;
        if stored.draft.request != request {
            return Err(Error::ReviewUnavailable);
        }
        let Some((draft, content_digest)) = result.1 else {
            return Ok(history_view(root, result.0, stored));
        };
        if stored.draft != draft || stored.digest != content_digest {
            return Err(Error::StoreUnavailable);
        }
        let review = project(root, result.0, stored)?;
        if matches!(review.state, State::Reviewed) {
            self.remember(root, &review.operation)?;
        }
        Ok(review)
    }
    pub(crate) fn present(&self, root: &Path, operation: &Operation) -> Result<Review, Error> {
        let stored = lookup(root, operation)?.ok_or(Error::ReviewUnavailable)?;
        let current = project(root, operation.clone(), stored)?;
        if matches!(current.state, State::Saved | State::SavePending) {
            return Ok(current);
        }
        let details = current.draft.contact_details.as_ref();
        with_fresh_material(
            root,
            &current.draft.request,
            details,
            false,
            |fresh, expires_at| {
                if fresh != current.draft {
                    return Err(Error::ReviewUnavailable);
                }
                let latest = lookup(root, operation)?.ok_or(Error::ReviewUnavailable)?;
                if latest.draft != current.draft {
                    return Err(Error::ReviewUnavailable);
                }
                let review = project(root, operation.clone(), latest)?;
                if matches!(review.state, State::Reviewed) {
                    require_current_authorization(expires_at)?;
                    self.remember(root, operation)?;
                }
                Ok(review)
            },
        )
    }
    /// Goal-scoped discovery only; this never grants a save or changes custody.
    #[cfg(test)]
    pub(crate) fn list_goal(
        &self,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
        operation_id: Option<Uuid>,
    ) -> Result<ReviewPage, Error> {
        self.list_goal_with_applicant(None, root, goal, before, operation_id)
    }

    pub(crate) fn list_goal_with_applicant(
        &self,
        config: Option<&Path>,
        root: &Path,
        goal: Uuid,
        before: Option<Uuid>,
        operation_id: Option<Uuid>,
    ) -> Result<ReviewPage, Error> {
        if let Some(id) = operation_id {
            if before.is_some() {
                return Err(Error::ReviewUnavailable);
            }
            return Ok(ReviewPage {
                reviews: recorded_review_with_applicant(config, root, goal, id)?
                    .into_iter()
                    .collect(),
                next_before: None,
            });
        }
        self.catalogue_with_applicant(config, root, goal, before)?
            .complete()
    }
    /// Read-only recovery; absence is not proof that no save is in flight.
    pub(crate) fn check(
        &self,
        root: &Path,
        operation: &Operation,
    ) -> Result<Option<StoredDocument>, Error> {
        let Some(stored) = lookup(root, operation)? else {
            return Ok(None);
        };
        saved_document(root, operation, &stored)
    }
    pub(crate) fn save(&self, root: &Path, operation: &Operation) -> Result<StoredDocument, Error> {
        self.save_at_commit(root, operation, crate::campaign::now)
    }

    fn save_at_commit(
        &self,
        root: &Path,
        operation: &Operation,
        clock: impl FnOnce() -> i64,
    ) -> Result<StoredDocument, Error> {
        let stored = lookup(root, operation)?.ok_or(Error::ReviewUnavailable)?;
        draft_order::guard_generic_file_save(root, operation)?;
        if let Some(saved) = saved_document(root, operation, &stored)? {
            return Ok(saved);
        }
        if stored.save_attempted {
            return Err(Error::ReviewUnavailable);
        }
        if !self
            .presented
            .lock()
            .map_err(|_| Error::StoreUnavailable)?
            .contains(&(root.to_owned(), operation.clone()))
        {
            return Err(Error::ReviewUnavailable);
        }
        let request = stored.draft.request.clone();
        let details = stored.draft.contact_details.clone();
        with_fresh_material(
            root,
            &request,
            details.as_ref(),
            true,
            |current, expires_at| {
                if current != stored.draft {
                    return Err(Error::ReviewUnavailable);
                }
                #[cfg(test)]
                draft_order::tests::pause_at(root, "before-legacy-file-marker");
                let mut marker = store(root, true)?.ok_or(Error::StoreUnavailable)?;
                let tx = marker
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|_| Error::StoreUnavailable)?;
                draft_order::require_legacy_file_claim(&tx, operation)?;
                require_current_authorization(expires_at)?;
                let changed = tx.execute("UPDATE material_reviews SET save_attempted=1 WHERE operation=? AND review_digest=? AND save_attempted=0", params![operation.operation_id.to_string(), operation.review_digest]).map_err(|_| Error::StoreUnavailable)?;
                if changed != 1 {
                    return Err(Error::ReviewUnavailable);
                }
                career_document_db::check_binding(&marker.witness, &marker.root, marker.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                guard_material_commit(&tx, expires_at, clock)?;
                tx.commit().map_err(|_| Error::StoreUnavailable)?;
                career_document_db::check_binding(&marker.witness, &marker.root, marker.leaf)
                    .map_err(|_| Error::StoreUnavailable)?;
                drop(marker);
                #[cfg(test)]
                draft_order::tests::pause_at(root, "after-legacy-file-marker");
                import_frozen(root, operation, stored)
            },
        )
    }
}

fn import_frozen(
    root: &Path,
    operation: &Operation,
    stored: Stored,
) -> Result<StoredDocument, Error> {
    let inspected = career_documents::inspect(filename(&stored.draft.request.kind), stored.bytes)
        .and_then(|v| v.bind_inspection(&stored.token, &stored.digest))
        .map_err(|_| Error::StoreUnavailable)?;
    DocumentStore::new(root)
        .import_generated(
            &inspected,
            &stored.token,
            &stored.digest,
            &operation.operation_id.to_string(),
            &operation.review_digest,
        )
        .map_err(|_| Error::StoreUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn synthetic(title: &str, narrative: &str, contribution: &str) -> Draft {
        let goal = Uuid::new_v4().to_string();
        let vacancy = Uuid::new_v4().to_string();
        let fact = Uuid::new_v4().to_string();
        let revision = Uuid::new_v4().to_string();
        let source_id = Uuid::new_v4().to_string();
        Draft {
            authored_wording: None,
            section_membership: None,
            contact_details: None,
            request: Request {
                operation_id: None,
                campaign_id: Some(Uuid::new_v4()),
                panta_context_id: None,
                assessment_id: Uuid::new_v4(),
                selection: Selection {
                    goal_id: goal.clone(),
                    vacancy_id: vacancy.clone(),
                    posting_index: None,
                    revision: "a".repeat(64),
                },
                kind: Kind::Letter,
                language: "en".into(),
                facts: vec![FactChoice {
                    id: fact.clone(),
                    revision: revision.clone(),
                    wording: contribution.into(),
                }],
                narrative: Some(NarrativeChoice {
                    file_version_id: source_id.clone(),
                    content_digest: "b".repeat(64),
                    excerpt: narrative.into(),
                }),
            },
            eligibility: serde_json::json!({}),
            source: crate::vacancy_assessment::EvidenceSource {
                goal_id: goal,
                goal_title: "Synthetic".into(),
                vacancy_id: vacancy,
                listing_id: "42".into(),
                listing_title: title.into(),
                provider: "official_campaign".into(),
                posting_index: None,
                source: None,
                observed_at: "2026-01-01T00:00:00Z".into(),
                last_checked_at: None,
                reference_state: "observed".into(),
                advertised_type: None,
                browser_observation: None,
                official_source: None,
                manual_observation: None,
            },
            facts: vec![],
            paragraphs: vec![
                DraftParagraph {
                    text: title.into(),
                    provenance: Provenance::Opportunity,
                },
                DraftParagraph {
                    text: narrative.into(),
                    provenance: Provenance::Narrative {
                        file_version_id: source_id,
                        content_digest: "b".repeat(64),
                    },
                },
                DraftParagraph {
                    text: contribution.into(),
                    provenance: Provenance::Fact { id: fact, revision },
                },
            ],
        }
    }

    #[test]
    fn same_renderer_preserves_distinct_synthetic_words_and_never_invents_missing_details() {
        for (title, narrative, fact) in [
            (
                "Bakery role",
                "I value careful early preparation.",
                "I prepared dough for a small team.",
            ),
            (
                "Operations role",
                "I value orderly shared work.",
                "I maintained a stock record.",
            ),
        ] {
            let draft = synthetic(title, narrative, fact);
            let bytes = docx(&draft).unwrap();
            assert_eq!(docx(&draft).unwrap(), bytes);
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            let mut xml = String::new();
            archive
                .by_name("word/document.xml")
                .unwrap()
                .read_to_string(&mut xml)
                .unwrap();
            assert!(xml.contains(title));
            assert!(xml.contains(narrative));
            assert!(xml.contains(fact));
            assert!(!xml.contains("Dear hiring team"));
        }
    }

    #[test]
    fn old_material_requests_round_trip_without_an_added_scope_field() {
        let request = synthetic("Inspector", "Workshop", "Checked stock").request;
        let old = serde_json::json!({
            "campaignId": request.campaign_id.unwrap(), "assessmentId": request.assessment_id,
            "selection": request.selection, "kind": request.kind, "language": request.language, "facts": request.facts,
            "narrative": request.narrative,
        });
        let parsed: Request = serde_json::from_value(old.clone()).unwrap();
        assert!(matches!(parsed.scope(), Ok(Scope::Campaign(_))));
        assert_eq!(serde_json::to_value(parsed).unwrap(), old);
    }

    #[test]
    fn draft_text_and_closed_input_refuse_invalid_controls_and_extra_authority() {
        assert!(text("A & B", 200));
        assert!(!text("A\u{0}B", 200));
        assert!(!text("  ", 200));
        assert!(valid_language("fr-CH"));
        assert!(!valid_language(""));
        assert!(!valid_language("fr CH"));
        let mut request =
            serde_json::to_value(synthetic("Role", "A narrative", "A fact").request).unwrap();
        request
            .as_object_mut()
            .unwrap()
            .insert("send".into(), serde_json::json!(true));
        assert!(serde_json::from_value::<Request>(request).is_err());
        let mut invented_approval =
            serde_json::to_value(synthetic("Role", "A narrative", "A fact").request).unwrap();
        invented_approval["facts"][0]["wordingApproved"] = serde_json::json!(true);
        assert!(serde_json::from_value::<Request>(invented_approval).is_err());
        let mut missing =
            serde_json::to_value(synthetic("Role", "A narrative", "A fact").request).unwrap();
        missing.as_object_mut().unwrap().remove("narrative");
        assert!(serde_json::from_value::<Request>(missing).is_err());
    }

    fn check_history_with_unreadable_documents(root: &Path, goal: Uuid, unacknowledged: Uuid) {
        let isolated = tempfile::tempdir().unwrap();
        let history = isolated.path().join(FILE);
        std::fs::copy(root.join(FILE), &history).unwrap();
        let before = std::fs::read(&history).unwrap();
        // A directory at the database leaf makes the normal document store return an error.
        std::fs::create_dir(isolated.path().join("career-documents.sqlite3")).unwrap();
        let reviews = Reviews::default();
        let page = reviews
            .list_goal(isolated.path(), goal, None, None)
            .unwrap();
        assert_eq!(page.reviews.len(), 2);
        for item in page.reviews {
            let id = item.operation.operation_id;
            let exact = reviews
                .list_goal(isolated.path(), goal, None, Some(id))
                .unwrap();
            assert_eq!(exact.reviews.len(), 1);
            assert_eq!(exact.reviews[0].draft, item.draft);
            assert_eq!(exact.reviews[0].content_digest, item.content_digest);
            assert_eq!(exact.reviews[0].operation, item.operation);
            assert!(item.document.is_none());
            assert!(exact.reviews[0].document.is_none());
            assert_eq!(item.draft.paragraphs[0].text, "Bakery role");
            if id == unacknowledged {
                assert!(matches!(item.state, State::Reviewed));
                let replay = reviews
                    .review(isolated.path(), item.draft.request.clone())
                    .unwrap();
                assert_eq!(replay.operation, item.operation);
                assert!(matches!(replay.state, State::Reviewed));
            } else {
                // This was actually saved in the writer, but its version cannot be attested here.
                assert!(matches!(item.state, State::SavePending));
                assert!(matches!(exact.reviews[0].state, State::SavePending));
            }
            assert!(reviews.check(isolated.path(), &item.operation).is_err());
            assert!(reviews.present(isolated.path(), &item.operation).is_err());
            assert!(reviews.save(isolated.path(), &item.operation).is_err());
        }
        assert!(reviews.presented.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(&history).unwrap(), before);

        // A damaged immutable review is unavailable even when current custody is also unreadable.
        let db = rusqlite::Connection::open(&history).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE material_reviews SET docx=X'00' WHERE operation=?",
                [unacknowledged.to_string()]
            )
            .unwrap(),
            1
        );
        drop(db);
        assert!(
            reviews
                .list_goal(isolated.path(), goal, None, Some(unacknowledged))
                .is_err()
        );
        assert!(
            reviews
                .list_goal(isolated.path(), goal, None, None)
                .is_err()
        );
    }

    #[test]
    fn cold_goal_reader_child() {
        let Some(root) = std::env::var_os("KAREERO_MATERIALS_READ_ROOT") else {
            return;
        };
        let root = Path::new(&root);
        let goal = Uuid::parse_str(&std::env::var("KAREERO_MATERIALS_READ_GOAL").unwrap()).unwrap();
        let materials_before = std::fs::read(root.join(FILE)).unwrap();
        let docs_before = std::fs::read(root.join("career-documents.sqlite3")).unwrap();
        let reviews = Reviews::default();
        let page = reviews.list_goal(root, goal, None, None).unwrap();
        let lost = std::env::var("KAREERO_MATERIALS_LOST_REVIEW")
            .ok()
            .map(|id| Uuid::parse_str(&id).unwrap());
        assert_eq!(page.reviews.len(), if lost.is_some() { 2 } else { 1 });
        if let Some(id) = lost {
            check_history_with_unreadable_documents(root, goal, id);
            let exact = reviews.list_goal(root, goal, None, Some(id)).unwrap();
            assert!(exact.next_before.is_none());
            assert_eq!(exact.reviews.len(), 1);
            let item = &exact.reviews[0];
            assert_eq!(item.operation.operation_id, id);
            assert_eq!(item.draft.request.operation_id, Some(id));
            assert!(matches!(item.state, State::Reviewed));
            assert!(item.document.is_none());
            let replay = reviews.review(root, item.draft.request.clone()).unwrap();
            assert_eq!(item.operation, replay.operation);
            assert_eq!(item.draft, replay.draft);
            assert!(reviews.presented.lock().unwrap().is_empty());
            assert!(
                reviews
                    .list_goal(root, Uuid::new_v4(), None, Some(id))
                    .unwrap()
                    .reviews
                    .is_empty()
            );
            assert!(
                reviews
                    .list_goal(root, goal, None, Some(Uuid::new_v4()))
                    .unwrap()
                    .reviews
                    .is_empty()
            );
            assert!(reviews.list_goal(root, goal, Some(id), Some(id)).is_err());
            assert!(!root.join("campaigns.sqlite3").exists());
            assert!(!root.join("career-profile.sqlite3").exists());
        }
        let review = page
            .reviews
            .iter()
            .find(|row| matches!(row.state, State::Saved))
            .unwrap();
        assert!(matches!(review.state, State::Saved));
        assert_eq!(review.draft.request.selection.goal_id, goal.to_string());
        assert_eq!(
            review
                .draft
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Bakery role",
                "I value careful early preparation.",
                "I prepared dough for a small team."
            ]
        );
        let document = review.document.as_ref().unwrap();
        assert_eq!(
            reviews.check(root, &review.operation).unwrap().as_ref(),
            Some(document)
        );
        assert!(matches!(
            document_origin(root, &document.file_version_id, &document.content_digest).unwrap(),
            Origin::Generated { .. }
        ));
        let member = crate::career_documents::DocumentMember {
            file_version_id: document.file_version_id.clone(),
            filename: document.filename.clone(),
            content_digest: document.content_digest.clone(),
        };
        let bytes = DocumentStore::new(root)
            .read_verified_members(&[member])
            .unwrap()
            .remove(0)
            .bytes;
        let retained = lookup(root, &review.operation).unwrap().unwrap();
        assert_eq!(bytes, retained.bytes);
        assert_eq!(
            career_documents::inspect("Cover letter.docx", bytes)
                .unwrap()
                .metadata()
                .content_digest,
            document.content_digest
        );
        assert_eq!(std::fs::read(root.join(FILE)).unwrap(), materials_before);
        assert_eq!(
            std::fs::read(root.join("career-documents.sqlite3")).unwrap(),
            docs_before
        );
        let db = rusqlite::Connection::open_with_flags(
            root.join("career-documents.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let generated_count: i64 = db
            .query_row(
                "SELECT count(*) FROM document_versions WHERE operation=?",
                [review.operation.operation_id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(generated_count, 1);
    }
}
