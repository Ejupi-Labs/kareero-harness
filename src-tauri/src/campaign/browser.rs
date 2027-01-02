use super::*;
use crate::{
    application_packet::VersionId,
    career_documents::{DocumentFormat, DocumentMember, DocumentOrigin, DocumentStore},
    packet_export,
    vacancy_assessment::EvidenceSource,
};

const FILE_LIMIT: usize = 1_048_576;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub version: u8,
    pub campaign_id: Uuid,
    pub expected_revision: i64,
    pub operation_id: Uuid,
    pub verification_id: Uuid,
    pub vacancy_id: String,
    pub packet_operation_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplicationSelection {
    selection: Selection,
    assessment_id: Uuid,
    original_pdf: Option<OriginalPdf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OriginalPdf {
    file_version_id: String,
    filename: String,
    content_digest: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Posting {
    pub verification_id: Uuid,
    pub source_url: String,
    pub posting_id: String,
    pub tenant: String,
    pub title: String,
    pub organization: Option<String>,
    pub response_sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    name: String,
    sha256: String,
    bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_version_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Packet {
    operation_id: Uuid,
    version: u32,
    reviewed_digest: String,
    attachments: Vec<Member>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub campaign_id: Uuid,
    pub revision: i64,
    pub goal_id: Uuid,
    pub observation_id: Uuid,
    pub vacancy_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment_id: Option<Uuid>,
    pub posting: Posting,
    pub browser_origin: String,
    packet: Packet,
    pub review_digest: String,
}

fn source(root: &Path, selection: &Selection) -> Result<(Plan, Posting)> {
    let db = open(root, false)?.ok_or(Error::ReviewUnavailable)?;
    let (revision, plan): (i64, String) = db
        .query_row(
            "SELECT revision,plan FROM campaigns WHERE id=?1",
            [selection.campaign_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(database_error)?
        .ok_or(Error::ReviewUnavailable)?;
    if revision != selection.expected_revision {
        return Err(Error::StaleRevision);
    }
    let evidence: Option<String> = db
        .query_row(
            "SELECT evidence FROM attempts WHERE campaign=?1 AND id=?2 AND revision=?3 AND status='completed'",
            params![selection.campaign_id.to_string(), selection.operation_id.to_string(), revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(database_error)?;
    let evidence: Evidence = stored(&evidence.ok_or(Error::PostingUnavailable)?)?;
    let mut verified = evidence
        .postings
        .iter()
        .filter_map(|row| row.browser_posting(selection.verification_id));
    let posting = verified.next().ok_or(Error::PostingUnavailable)?;
    if verified.next().is_some()
        || !evidence
            .leads
            .iter()
            .any(|lead| lead.source_url == posting.source_url)
    {
        return Err(Error::PostingUnavailable);
    }
    Ok((stored(&plan)?, posting))
}

fn browser_origin(posting: &Posting) -> Result<String> {
    let url = reqwest::Url::parse(&posting.source_url).map_err(|_| Error::PostingUnavailable)?;
    if !matches!(
        url.host_str(),
        Some("boards.greenhouse.io" | "job-boards.greenhouse.io")
    ) || url.scheme() != "https"
        || url.as_str() != posting.source_url
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::PostingUnavailable);
    }
    let segments = url
        .path_segments()
        .ok_or(Error::PostingUnavailable)?
        .collect::<Vec<_>>();
    if segments != [posting.tenant.as_str(), "jobs", posting.posting_id.as_str()] {
        return Err(Error::PostingUnavailable);
    }
    Ok(url.origin().ascii_serialization())
}

fn member(name: &str, bytes: &[u8]) -> Member {
    Member {
        name: name.into(),
        sha256: format!("{:x}", Sha256::digest(bytes)),
        bytes: bytes.len(),
        file_version_id: None,
    }
}

/// The one PDF a person may add: a file they imported, never one Kareero made.
fn original_pdf(root: &Path, selected: &OriginalPdf) -> Result<Member> {
    let selection = DocumentMember {
        file_version_id: selected.file_version_id.clone(),
        filename: selected.filename.clone(),
        content_digest: selected.content_digest.clone(),
    };
    let mut verified = DocumentStore::new(root)
        .read_verified_members(&[selection])
        .map_err(|_| Error::PacketUnavailable)?;
    let original = verified.pop().ok_or(Error::PacketUnavailable)?;
    if original.origin != DocumentOrigin::Provided
        || original.file_format() != Some(DocumentFormat::Pdf)
        || original.bytes.len() > FILE_LIMIT
        || !original.bytes.starts_with(b"%PDF-")
    {
        return Err(Error::PacketUnavailable);
    }
    Ok(Member {
        file_version_id: Some(original.member.file_version_id),
        ..member(&original.member.filename, &original.bytes)
    })
}

fn validate_application(
    root: &Path,
    selection: &Selection,
    assessment_id: Uuid,
    plan: &Plan,
    posting: &Posting,
    evidence: &EvidenceSource,
) -> Result<()> {
    let adopted = evidence
        .official_source
        .as_ref()
        .ok_or(Error::PostingChanged)?;
    super::with_eligible_vacancy(
        root,
        selection.campaign_id,
        assessment_id,
        |eligibility, observation| {
            if eligibility.goal_id != plan.goal_id
                || eligibility.assessment_id != assessment_id
                || evidence.vacancy_id != selection.vacancy_id
                || observation.verification_id != posting.verification_id
                || observation.response_sha256 != posting.response_sha256
                || observation.source_url != posting.source_url
                || adopted.authority != observation.identity.authority
                || adopted.tenant != observation.identity.tenant
                || adopted.posting_id != observation.identity.posting_id
                || adopted.verification_id != observation.verification_id
                || adopted.response_sha256 != observation.response_sha256
                || adopted.content_sha256 != observation.content_sha256
                || adopted.text_sha256 != observation.text_sha256
            {
                return Err(Error::PostingChanged);
            }
            Ok(())
        },
    )
}

pub fn review(root: &Path, selection: Selection) -> Result<Review> {
    review_selected(root, selection, None, None)
}

pub fn review_application(root: &Path, request: ApplicationSelection) -> Result<Review> {
    review_selected(
        root,
        request.selection,
        Some(request.assessment_id),
        request.original_pdf.as_ref(),
    )
}

fn review_selected(
    root: &Path,
    selection: Selection,
    assessment_id: Option<Uuid>,
    selected_original: Option<&OriginalPdf>,
) -> Result<Review> {
    ids(
        selection.version,
        &[
            selection.campaign_id,
            selection.operation_id,
            selection.verification_id,
            selection.packet_operation_id,
        ],
    )?;
    if selection.expected_revision < 1
        || selection.vacancy_id.is_empty()
        || selection.vacancy_id.len() > 200
        || selection.vacancy_id.chars().any(char::is_control)
    {
        return Err(Error::InvalidRequest);
    }
    let (plan, posting) = source(root, &selection)?;
    let origin = browser_origin(&posting)?;
    let goal_id = plan.goal_id.to_string();
    GoalStore::new(root)
        .get_existing_goal(&goal_id)
        .map_err(|_| Error::GoalUnavailable)?;
    let exact = VersionId {
        goal_id,
        vacancy_id: selection.vacancy_id.clone(),
        operation_id: selection.packet_operation_id.to_string(),
    };
    let docs =
        packet_export::version_documents(root, &exact).map_err(|_| Error::PacketUnavailable)?;
    let evidence = &docs.version.reviewed.source;
    let source_url = evidence
        .browser_observation
        .as_ref()
        .map(|listing| listing.payload.source.original_url.as_str())
        .or_else(|| evidence.source.as_ref()?.source_url.as_deref());
    if source_url != Some(posting.source_url.as_str()) || evidence.listing_title != posting.title {
        return Err(Error::PostingChanged);
    }
    let mut attachments = vec![
        member("CV.docx", &docs.cv),
        member("Cover letter.docx", &docs.letter),
    ];
    if let Some(assessment_id) = assessment_id {
        validate_application(root, &selection, assessment_id, &plan, &posting, evidence)?;
        if let Some(selected) = selected_original {
            attachments.push(original_pdf(root, selected)?);
            validate_application(root, &selection, assessment_id, &plan, &posting, evidence)?;
        }
        if attachments
            .iter()
            .any(|file| file.bytes == 0 || file.bytes > FILE_LIMIT)
        {
            return Err(Error::PacketUnavailable);
        }
    }
    let (current_plan, current_posting) = source(root, &selection)?;
    if current_plan != plan || current_posting != posting {
        return Err(Error::StaleRevision);
    }
    let mut review = Review {
        campaign_id: selection.campaign_id,
        revision: selection.expected_revision,
        goal_id: plan.goal_id,
        observation_id: selection.operation_id,
        vacancy_id: selection.vacancy_id,
        assessment_id,
        posting,
        browser_origin: origin,
        packet: Packet {
            operation_id: selection.packet_operation_id,
            version: docs.version.version,
            reviewed_digest: docs.version.operation.digest,
            attachments,
        },
        review_digest: String::new(),
    };
    review.review_digest = digest(&review)?;
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviews_only_the_selected_original_pdf_version_and_exact_digest() {
        let directory = tempfile::tempdir().unwrap();
        let store = DocumentStore::new(directory.path());
        let bytes = b"%PDF-1.7\nSynthetic original for packet review.";
        let inspected = crate::career_documents::inspect("Original.pdf", bytes.to_vec()).unwrap();
        let metadata = inspected.metadata();
        let recorded = store
            .import(
                &inspected,
                &metadata.token,
                &metadata.content_digest,
                "document",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mut selected = OriginalPdf {
            file_version_id: recorded.file_version_id.clone(),
            filename: recorded.filename,
            content_digest: recorded.content_digest,
        };
        let projected = original_pdf(directory.path(), &selected).unwrap();
        assert_eq!(projected.name, "Original.pdf");
        assert_eq!(projected.bytes, bytes.len());
        assert_eq!(projected.sha256, selected.content_digest);
        assert_eq!(projected.file_version_id, Some(recorded.file_version_id));
        selected.content_digest = "0".repeat(64);
        assert!(original_pdf(directory.path(), &selected).is_err());
        selected.filename = "Wrong.docx".into();
        assert!(original_pdf(directory.path(), &selected).is_err());
    }

    #[test]
    fn a_prepared_pdf_is_never_accepted_as_an_original() {
        let directory = tempfile::tempdir().unwrap();
        let inspected = crate::career_documents::inspect(
            "Prepared.pdf",
            b"%PDF-1.7\nSynthetic prepared file.".to_vec(),
        )
        .unwrap();
        let metadata = inspected.metadata();
        let recorded = DocumentStore::new(directory.path())
            .import_generated(
                &inspected,
                &metadata.token,
                &metadata.content_digest,
                &Uuid::new_v4().to_string(),
                &"a".repeat(64),
                DocumentFormat::Pdf,
            )
            .unwrap();
        let selected = OriginalPdf {
            file_version_id: recorded.file_version_id,
            filename: recorded.filename,
            content_digest: recorded.content_digest,
        };
        assert!(matches!(
            original_pdf(directory.path(), &selected),
            Err(Error::PacketUnavailable)
        ));
    }

    #[test]
    fn refuses_changed_posting_path_and_session_bearing_queries() {
        let mut posting = Posting {
            verification_id: Uuid::new_v4(),
            source_url: "https://boards.greenhouse.io/example/jobs/42".into(),
            posting_id: "42".into(),
            tenant: "example".into(),
            title: "Synthetic role".into(),
            organization: None,
            response_sha256: "0".repeat(64),
        };
        assert_eq!(
            browser_origin(&posting).unwrap(),
            "https://boards.greenhouse.io"
        );
        posting.source_url.push_str("?private=1");
        assert_eq!(browser_origin(&posting), Err(Error::PostingUnavailable));
        posting.source_url = "https://boards.greenhouse.io/example/jobs/43".into();
        assert_eq!(browser_origin(&posting), Err(Error::PostingUnavailable));
    }
}
