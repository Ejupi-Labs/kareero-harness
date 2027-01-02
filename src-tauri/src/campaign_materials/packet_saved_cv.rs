//! Original generated material and the exact document it saved.
use super::{draft_order::section_membership::SectionMembership, *};
use crate::{
    campaign_document_packet::{Member, saved_cv::Reason},
    career_documents::{DocumentFormat, DocumentOrigin, GeneratedFileBinding},
    contact_details::DocumentDetails,
    profile_facts::{ConfirmationInput, normalize},
    saved_cv_inspection::plain_content::RetainedReview,
    vacancy_assessment::EvidenceSource,
};

#[derive(Clone, Copy)]
pub(crate) struct FrozenScope<'a> {
    pub campaign_id: Uuid,
    pub assessment_id: Uuid,
    pub selection: &'a Selection,
    pub eligibility: &'a Value,
    pub source: &'a EvidenceSource,
    pub permits_edited_cv: bool,
}

pub(crate) struct Original {
    pub review: Review,
    claim: Option<draft_order::PacketClaim>,
    token: String,
    pub bytes: Vec<u8>,
}

impl Original {
    pub(crate) fn edited(&self) -> bool {
        self.review.draft.requires_local_packet()
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        self.review.operation == other.review.operation
            && self.review.draft == other.review.draft
            && self.review.document == other.review.document
            && self.review.content_digest == other.review.content_digest
            && self.claim == other.claim
            && self.token == other.token
            && self.bytes == other.bytes
    }

    pub(crate) fn retained_text(&self) -> RetainedReview {
        retained_cv_text(&self.review.draft, &self.review.operation)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PacketSections<'a> {
    draft_id: &'a Uuid,
    root: &'a Operation,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PacketSectionDraft<'a> {
    request: &'a Request,
    eligibility: &'a Value,
    source: &'a EvidenceSource,
    facts: &'a [ProfileFact],
    paragraphs: &'a [DraftParagraph],
    #[serde(skip_serializing_if = "Option::is_none")]
    authored_wording: Option<cv_wording::AuthoredWording>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contact_details: Option<&'a DocumentDetails>,
    packet_sections: PacketSections<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PacketSectionReview<'a> {
    operation: &'a Operation,
    draft: PacketSectionDraft<'a>,
    content_digest: &'a str,
    state: State,
    document: &'a Option<StoredDocument>,
}

/// Applied only to saved-packet replies. The review retained by the
/// observation still contains the complete membership and authored overlay.
pub(crate) fn serialize_review<S: serde::Serializer>(
    review: &Review,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let draft = &review.draft;
    let Some(SectionMembership::RootedSections { draft_id, root, .. }) = &draft.section_membership
    else {
        return review.serialize(serializer);
    };
    PacketSectionReview {
        operation: &review.operation,
        draft: PacketSectionDraft {
            request: &draft.request,
            eligibility: &draft.eligibility,
            source: &draft.source,
            facts: &draft.facts,
            paragraphs: &draft.paragraphs,
            authored_wording: draft
                .authored_wording
                .as_ref()
                .and_then(|wording| wording.for_included_facts(&draft.facts)),
            contact_details: draft.contact_details.as_ref(),
            packet_sections: PacketSections { draft_id, root },
        },
        content_digest: &review.content_digest,
        state: review.state,
        document: &review.document,
    }
    .serialize(serializer)
}

fn valid_fact(fact: &ProfileFact) -> bool {
    career_documents::valid_uuid(&fact.id)
        && normalize(ConfirmationInput {
            request_id: fact.revision.clone(),
            fact_id: None,
            expected_revision: None,
            kind: fact.kind.clone(),
            contribution: fact.contribution.clone(),
            source: fact.source.clone(),
        })
        .is_ok_and(|normalized| {
            normalized.contribution == fact.contribution && normalized.source == fact.source
        })
        && time::OffsetDateTime::parse(
            &fact.confirmed_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_ok()
}

fn check_original_paragraphs(documents: &DocumentStore, draft: &Draft) -> Result<(), Reason> {
    let request = &draft.request;
    let mut ids = HashSet::new();
    if !valid_language(&request.language)
        || request.facts.len() > 32
        || (request.facts.is_empty() && request.narrative.is_none())
        || !draft
            .facts
            .iter()
            .all(|fact| valid_fact(fact) && ids.insert(&fact.id))
    {
        return Err(Reason::ReviewUnconfirmed);
    }
    let deterministic = deterministic_paragraphs(request, &draft.source, &draft.facts)
        .map_err(|_| Reason::ReviewUnconfirmed)?;
    if let Some(wording) = &draft.authored_wording {
        let baseline = Draft {
            paragraphs: deterministic,
            authored_wording: None,
            ..draft.clone()
        };
        if wording
            .apply(baseline)
            .map_err(|_| Reason::ReviewUnconfirmed)?
            != *draft
        {
            return Err(Reason::ReviewUnconfirmed);
        }
    } else if deterministic != draft.paragraphs {
        return Err(Reason::ReviewUnconfirmed);
    }
    if let Some(narrative) = &request.narrative {
        let text = documents
            .read_narrative_source(&narrative.file_version_id, &narrative.content_digest)
            .map_err(|_| Reason::ReviewUnconfirmed)?;
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if !normalized.contains(&narrative.excerpt) {
            return Err(Reason::ReviewUnconfirmed);
        }
    }
    Ok(())
}

pub(crate) fn read(
    root: &Path,
    scope: FrozenScope<'_>,
    member: &Member,
) -> Result<Original, Reason> {
    read_original(root, scope, member, Kind::Cv)
}

#[cfg(target_os = "linux")]
pub(crate) fn read_letter(
    root: &Path,
    scope: FrozenScope<'_>,
    member: &Member,
) -> Result<Original, Reason> {
    if member.role != crate::campaign_document_packet::Role::CoverLetter {
        return Err(Reason::UnsupportedOriginal);
    }
    read_original(root, scope, member, Kind::Letter)
}

fn read_original(
    root: &Path,
    scope: FrozenScope<'_>,
    member: &Member,
    kind: Kind,
) -> Result<Original, Reason> {
    let documents = DocumentStore::new(root);
    let (operation_id, origin) = documents
        .document_operation(&member.file_version_id, &member.content_digest)
        .map_err(|_| Reason::FileUnconfirmed)?;
    let DocumentOrigin::Generated {
        review_operation,
        review_digest,
    } = origin
    else {
        return Err(Reason::UnsupportedOriginal);
    };
    if operation_id != review_operation {
        return Err(Reason::FileUnconfirmed);
    }
    let operation = Operation {
        operation_id: Uuid::parse_str(&operation_id).map_err(|_| Reason::ReviewUnconfirmed)?,
        review_digest,
    };
    let stored = lookup(root, &operation)
        .map_err(|_| Reason::ReviewUnconfirmed)?
        .ok_or(Reason::ReviewUnconfirmed)?;
    let draft = &stored.draft;
    let request = &draft.request;
    let edited = draft.requires_local_packet();
    if request.kind != kind || (edited && (kind != Kind::Cv || !scope.permits_edited_cv)) {
        return Err(Reason::UnsupportedOriginal);
    }
    if !stored.save_attempted
        || request.scope().ok() != Some(Scope::Campaign(scope.campaign_id))
        || request.assessment_id != scope.assessment_id
        || &request.selection != scope.selection
        || &draft.eligibility != scope.eligibility
        || &draft.source != scope.source
        || stored.digest != member.content_digest
    {
        return Err(Reason::ReviewUnconfirmed);
    }
    let claim = edited
        .then(|| draft_order::verify_packet_claim(root, &operation, &stored))
        .transpose()
        .map_err(|_| Reason::ReviewUnconfirmed)?;
    let original = if draft.section_membership.is_some() {
        claim.as_ref().ok_or(Reason::ReviewUnconfirmed)?.original()
    } else {
        draft
    };
    check_original_paragraphs(&documents, original)?;

    let (saved, bytes) = exact_word(root, &operation, member, &stored, filename(&kind))?;
    let token = stored.token.clone();
    Ok(Original {
        review: review_state(operation, stored, Some(saved)),
        claim,
        token,
        bytes,
    })
}

pub(super) fn exact_file(
    root: &Path,
    operation: &Operation,
    member: &Member,
    stored: &Stored,
) -> Result<(StoredDocument, Vec<u8>), Reason> {
    if stored.draft.request.kind != Kind::Cv {
        return Err(Reason::UnsupportedOriginal);
    }
    exact_word(root, operation, member, stored, CV_FILENAME)
}

fn exact_word(
    root: &Path,
    operation: &Operation,
    member: &Member,
    stored: &Stored,
    expected_filename: &str,
) -> Result<(StoredDocument, Vec<u8>), Reason> {
    let saved = saved_document(root, operation, stored)
        .map_err(|_| Reason::FileUnconfirmed)?
        .ok_or(Reason::FileUnconfirmed)?;
    let (actual, bytes) = DocumentStore::new(root)
        .read_saved_campaign_cv(GeneratedFileBinding {
            format: DocumentFormat::Word,
            operation: &operation.operation_id.to_string(),
            review_digest: &operation.review_digest,
            token: &stored.token,
            filename: expected_filename,
            content_digest: &stored.digest,
            bytes: &stored.bytes,
        })
        .map_err(|_| Reason::FileUnconfirmed)?;
    if actual != saved
        || actual.file_version_id != member.file_version_id
        || actual.filename != member.filename
        || actual.content_digest != member.content_digest
        || bytes != stored.bytes
    {
        return Err(Reason::FileUnconfirmed);
    }
    Ok((saved, bytes))
}
