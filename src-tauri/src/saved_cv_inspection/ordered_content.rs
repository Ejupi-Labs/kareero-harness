//! Ordered comparison for the independently decoded output of a supported generated DOCX.
use super::{
    contract::{
        Hash, PageKey, PageSet, ReviewKey, Reviewer, SavedBinding, VerifiedSavedVersion, sha256,
        valid_hash, valid_id,
    },
    plain_content::{self, ContentError, TextIssue, canonical},
};
use serde::Serialize;
use std::{collections::HashSet, ops::Range};

pub use super::plain_content::{Provenance, RetainedReview};

const DOCUMENT_LIMIT: usize = 512 * 1024;
const PAGE_LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComparisonIssue {
    BindingUnconfirmed,
    UnsupportedDocument,
    MissingOccurrence,
    UnexpectedOccurrence,
    ChangedOccurrence,
    PageEvidenceUnconfirmed,
    BlankPage,
    AmbiguousBoundary,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Difference {
    pub issue: ComparisonIssue,
    pub occurrence: Option<usize>,
    pub page: Option<PageKey>,
}

fn difference(issue: ComparisonIssue) -> Difference {
    Difference {
        issue,
        occurrence: None,
        page: None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Occurrence {
    pub group: usize,
    pub paragraph: usize,
    pub text: String,
    pub provenance: Provenance,
    pub canonical_equivalence: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderedDocument {
    review: ReviewKey,
    binding_digest: Hash,
    input_digest: Hash,
    occurrences: Vec<Occurrence>,
}

impl OrderedDocument {
    pub fn occurrences(&self) -> &[Occurrence] {
        &self.occurrences
    }
    pub fn input_digest(&self) -> &str {
        &self.input_digest
    }

    pub fn expected_passages(&self, discrepancy: &Difference) -> Vec<&str> {
        if let Some(item) = discrepancy
            .occurrence
            .and_then(|index| self.occurrences.get(index))
        {
            return vec![&item.text];
        }
        self.occurrences
            .iter()
            .map(|item| item.text.as_str())
            .collect()
    }
}

pub fn compare_docx(
    saved: &VerifiedSavedVersion,
    bytes: &[u8],
    review: &RetainedReview,
) -> Result<OrderedDocument, Difference> {
    let binding = saved.binding();
    let parsed = plain_content::compare(saved, bytes, review).map_err(|error| match error {
        ContentError::BindingUnconfirmed => difference(ComparisonIssue::BindingUnconfirmed),
        ContentError::UnsupportedDocument | ContentError::UnreadableDocument => {
            difference(ComparisonIssue::UnsupportedDocument)
        }
        ContentError::Different { issue, index } => Difference {
            issue: match issue {
                TextIssue::Missing => ComparisonIssue::MissingOccurrence,
                TextIssue::Unexpected => ComparisonIssue::UnexpectedOccurrence,
                TextIssue::Changed => ComparisonIssue::ChangedOccurrence,
            },
            occurrence: Some(index),
            page: None,
        },
    })?;
    let expected = review.groups.iter().enumerate().flat_map(|(group, item)| {
        item.paragraphs
            .iter()
            .enumerate()
            .map(move |(index, paragraph)| (group, index, item, paragraph))
    });
    let occurrences = expected
        .zip(parsed)
        .map(
            |((group, paragraph, source, expected), actual)| Occurrence {
                group,
                paragraph,
                text: expected.text.clone(),
                provenance: source.provenance.clone(),
                canonical_equivalence: expected.text != actual.text,
            },
        )
        .collect();
    Ok(OrderedDocument {
        review: review.key.clone(),
        binding_digest: evidence_digest(binding),
        input_digest: binding.content_digest.clone(),
        occurrences,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Boundary {
    Start,
    Paragraph,
    NaturalSpace,
    NaturalJoin,
    Unverified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Segment {
    pub bytes: Range<usize>,
    /// Independently attested boundary preceding this exact decoded span.
    pub before: Boundary,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedPage {
    pub key: PageKey,
    pub raw_text: String,
    pub segments: Vec<Segment>,
    pub terminal_line_ending: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedOutput {
    pub attempt_id: String,
    pub output_digest: Hash,
    pub actual_page_count: usize,
    pub pages: Vec<DecodedPage>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BoundaryAccount {
    pub occurrence: usize,
    pub page: PageKey,
    pub raw_offset: usize,
    pub across_pages: bool,
    pub boundary: Boundary,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PageOccurrence {
    pub occurrence: usize,
    pub pages: Vec<PageKey>,
    pub canonical_equivalence: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedComparison {
    review: ReviewKey,
    binding_digest: Hash,
    input_digest: Hash,
    attempt_id: String,
    output_digest: Hash,
    pages: Vec<PageKey>,
    occurrences: Vec<PageOccurrence>,
    boundaries: Vec<BoundaryAccount>,
    digest: Hash,
}

impl DecodedComparison {
    pub fn occurrences(&self) -> &[PageOccurrence] {
        &self.occurrences
    }

    pub fn boundaries(&self) -> &[BoundaryAccount] {
        &self.boundaries
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    fn account_digest(&self) -> Hash {
        evidence_digest(&(
            &self.review,
            &self.binding_digest,
            &self.input_digest,
            &self.attempt_id,
            &self.output_digest,
            &self.pages,
            &self.occurrences,
            &self.boundaries,
        ))
    }
}

fn evidence_digest(value: &impl Serialize) -> Hash {
    sha256(&serde_json::to_vec(value).expect("closed inspection evidence serializes"))
}

fn line_ending(value: &str) -> bool {
    matches!(value, "\n" | "\r" | "\r\n")
}

/// Compare every ordered decoded paragraph. Only boundaries explicitly attested by the decoder
/// or layout seam can introduce a source space, join fragments, or end a paragraph.
pub fn compare_pages(
    document: &OrderedDocument,
    attempt: &str,
    output: &str,
    actual: &DecodedOutput,
) -> Result<DecodedComparison, Difference> {
    if !valid_id(attempt)
        || !valid_hash(output)
        || actual.attempt_id != attempt
        || actual.output_digest != output
        || actual.actual_page_count != actual.pages.len()
        || !(1..=PAGE_LIMIT).contains(&actual.pages.len())
    {
        return Err(difference(ComparisonIssue::PageEvidenceUnconfirmed));
    }
    let mut result = DecodedComparison {
        review: document.review.clone(),
        binding_digest: document.binding_digest.clone(),
        input_digest: document.input_digest.clone(),
        attempt_id: attempt.into(),
        output_digest: output.into(),
        pages: actual.pages.iter().map(|page| page.key.clone()).collect(),
        occurrences: Vec::new(),
        boundaries: Vec::new(),
        digest: String::new(),
    };
    let mut text = String::new();
    let mut locations = Vec::new();
    let mut previous_page = None;
    let mut total_bytes = 0;
    for (i, page) in actual.pages.iter().enumerate() {
        let fail = |issue, occurrence| Difference {
            issue,
            occurrence,
            page: Some(page.key.clone()),
        };
        total_bytes += page.raw_text.len();
        if page.key.ordinal as usize != i + 1
            || !valid_hash(&page.key.image_digest)
            || total_bytes > DOCUMENT_LIMIT
            || sha256(page.raw_text.as_bytes()) != page.key.text_digest
        {
            return Err(difference(ComparisonIssue::PageEvidenceUnconfirmed));
        }
        if page.raw_text.trim().is_empty() {
            return Err(fail(ComparisonIssue::BlankPage, None));
        }
        let mut end = 0;
        for (index, segment) in page.segments.iter().enumerate() {
            let gap = page.raw_text.get(end..segment.bytes.start);
            let value = page
                .raw_text
                .get(segment.bytes.clone())
                .filter(|s| !s.is_empty() && !s.contains(['\n', '\r']));
            let Some(value) = value.filter(|_| {
                if index == 0 {
                    gap == Some("")
                } else {
                    gap.is_some_and(line_ending)
                }
            }) else {
                return Err(fail(ComparisonIssue::PageEvidenceUnconfirmed, None));
            };
            let first = i == 0 && index == 0;
            match segment.before {
                Boundary::Start if first => (),
                Boundary::Start => {
                    return Err(fail(ComparisonIssue::PageEvidenceUnconfirmed, None));
                }
                Boundary::Unverified => return Err(fail(ComparisonIssue::AmbiguousBoundary, None)),
                _ if first => return Err(fail(ComparisonIssue::PageEvidenceUnconfirmed, None)),
                Boundary::Paragraph => {
                    complete_occurrence(document, &mut result, &mut text, &mut locations)?
                }
                Boundary::NaturalSpace => text.push(' '),
                Boundary::NaturalJoin => (),
            }
            if !first {
                result.boundaries.push(BoundaryAccount {
                    occurrence: result.occurrences.len(),
                    page: page.key.clone(),
                    raw_offset: segment.bytes.start,
                    across_pages: previous_page != Some(page.key.ordinal),
                    boundary: segment.before,
                });
            }
            text.push_str(value);
            if locations.last() != Some(&page.key) {
                locations.push(page.key.clone());
            }
            previous_page = Some(page.key.ordinal);
            end = segment.bytes.end;
        }
        let tail = page.raw_text.get(end..);
        if page.segments.is_empty()
            || if page.terminal_line_ending {
                !tail.is_some_and(line_ending)
            } else {
                tail != Some("")
            }
        {
            return Err(fail(ComparisonIssue::PageEvidenceUnconfirmed, None));
        }
    }
    complete_occurrence(document, &mut result, &mut text, &mut locations)?;
    if result.occurrences.len() != document.occurrences.len() {
        return Err(Difference {
            issue: ComparisonIssue::MissingOccurrence,
            occurrence: Some(result.occurrences.len()),
            page: None,
        });
    }
    result.digest = result.account_digest();
    Ok(result)
}

fn complete_occurrence(
    document: &OrderedDocument,
    result: &mut DecodedComparison,
    text: &mut String,
    locations: &mut Vec<PageKey>,
) -> Result<(), Difference> {
    let index = result.occurrences.len();
    let page = || (locations.len() == 1).then(|| locations[0].clone());
    let expected = document.occurrences.get(index).ok_or_else(|| Difference {
        issue: ComparisonIssue::UnexpectedOccurrence,
        occurrence: Some(index),
        page: page(),
    })?;
    if canonical(text) != canonical(&expected.text) {
        return Err(Difference {
            issue: ComparisonIssue::ChangedOccurrence,
            occurrence: Some(index),
            page: page(),
        });
    }
    result.occurrences.push(PageOccurrence {
        occurrence: index,
        pages: std::mem::take(locations),
        canonical_equivalence: *text != expected.text,
    });
    text.clear();
    Ok(())
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
pub enum Role {
    ApprovedName,
    ApprovedContact,
    EssentialSection(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum ApprovedSpan {
    Occurrences(Range<usize>),
    Omitted { approved_passage: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleMapping {
    pub role: Role,
    pub span: ApprovedSpan,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum RoleAuthority {
    IdentifiedSource,
    ExplicitConfirmation(Reviewer),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RoleEvidence {
    pub review: ReviewKey,
    /// The bound source or explicit confirmation vouches for the complete required set.
    pub authority: RoleAuthority,
    pub roles: Vec<RoleMapping>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CoveredRole {
    pub role: Role,
    pub passages: Vec<String>,
    pub pages: Vec<PageKey>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Coverage {
    Unverified,
    Omitted(Vec<RoleMapping>),
    Complete(Vec<CoveredRole>),
}

pub fn coverage(
    document: &OrderedDocument,
    comparison: &DecodedComparison,
    roles: Option<&RoleEvidence>,
) -> Coverage {
    let Some(roles) = roles.filter(|roles| roles.review == document.review) else {
        return Coverage::Unverified;
    };
    if matches!(&roles.authority, RoleAuthority::ExplicitConfirmation(reviewer) if !reviewer.valid())
        || comparison.review != document.review
        || comparison.binding_digest != document.binding_digest
        || comparison.input_digest != document.input_digest
        || comparison.occurrences.len() != document.occurrences.len()
        || comparison.digest != comparison.account_digest()
    {
        return Coverage::Unverified;
    }
    let mut name = 0;
    let mut contacts = 0;
    let mut sections = HashSet::new();
    let mut missing = Vec::new();
    let mut covered = Vec::new();
    let mut spans = HashSet::new();
    for mapping in &roles.roles {
        match &mapping.role {
            Role::ApprovedName => name += 1,
            Role::ApprovedContact => contacts += 1,
            Role::EssentialSection(section)
                if !section.trim().is_empty() && sections.insert(section) => {}
            Role::EssentialSection(_) => return Coverage::Unverified,
        }
        let range = match &mapping.span {
            ApprovedSpan::Omitted { approved_passage }
                if !approved_passage.trim().is_empty()
                    && roles.authority == RoleAuthority::IdentifiedSource =>
            {
                missing.push(mapping.clone());
                continue;
            }
            ApprovedSpan::Occurrences(range)
                if !range.is_empty() && spans.insert((&mapping.role, range.clone())) =>
            {
                range
            }
            _ => return Coverage::Unverified,
        };
        let Some(expected) = document.occurrences.get(range.clone()) else {
            return Coverage::Unverified;
        };
        let Some(observed) = comparison.occurrences.get(range.clone()) else {
            return Coverage::Unverified;
        };
        let mut pages = Vec::new();
        for entry in observed {
            for page in &entry.pages {
                if pages.last() != Some(page) {
                    pages.push(page.clone());
                }
            }
        }
        covered.push(CoveredRole {
            role: mapping.role.clone(),
            passages: expected.iter().map(|item| item.text.clone()).collect(),
            pages,
        });
    }
    if name != 1 || contacts == 0 || sections.is_empty() {
        return Coverage::Unverified;
    }
    if missing.is_empty() {
        Coverage::Complete(covered)
    } else {
        Coverage::Omitted(missing)
    }
}

/// A durable commitment to the page set that was reconciled with the retained review.
/// Only the ordered comparison and bound role evidence produce a new proof.
pub struct VerifiedPageCoverage(Hash);

impl VerifiedPageCoverage {
    pub fn confirms(&self, binding: &SavedBinding, pages: &PageSet) -> bool {
        self.0 == coverage_commitment(binding, pages)
    }
}

pub(super) fn coverage_commitment(binding: &SavedBinding, pages: &PageSet) -> Hash {
    evidence_digest(&(evidence_digest(binding), pages))
}

pub fn page_manifest_digest(pages: &PageSet) -> Hash {
    evidence_digest(&(
        &pages.key.attempt_id,
        &pages.key.output_digest,
        &pages.render,
        &pages.pages,
    ))
}

pub fn verified_page_coverage(
    document: &OrderedDocument,
    comparison: &DecodedComparison,
    roles: &RoleEvidence,
    pages: &mut PageSet,
) -> Option<VerifiedPageCoverage> {
    if pages.key.attempt_id != comparison.attempt_id
        || pages.key.output_digest != comparison.output_digest
        || !pages.text_matches
        || !comparison
            .pages
            .iter()
            .eq(pages.pages.iter().map(|page| &page.key))
        || pages.key.comparison_digest != comparison.digest
        || pages.key.page_set_digest != page_manifest_digest(pages)
    {
        return None;
    }
    let Coverage::Complete(covered) = coverage(document, comparison, Some(roles)) else {
        return None;
    };
    let coverage_digest = evidence_digest(&(
        &pages.key.page_set_digest,
        &comparison.digest,
        roles,
        covered,
    ));
    let mut verified = pages.clone();
    verified.key.coverage_digest = coverage_digest;
    verified.coverage_complete = true;
    if !verified.valid() {
        return None;
    }
    let proof = VerifiedPageCoverage(evidence_digest(&(&document.binding_digest, &verified)));
    *pages = verified;
    Some(proof)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fault_controls::binding;
    use crate::plain_content::{Paragraph, ReviewGroup, Style};
    use std::{
        io::{Cursor, Write},
        sync::OnceLock,
    };
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    const LINES: [&str; 6] = [
        "Orchard archive assistant",
        "Casey Example",
        "casey@example.test",
        "Filed café receipts & tags.",
        "Filed café receipts & tags.",
        "Last check: shelf 7.",
    ];
    const ATTEMPT: &str = "sample-attempt";

    fn package(paragraphs: &[&str], extra_part: bool) -> Vec<u8> {
        let mut document = String::from(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        );
        for (i, text) in paragraphs.iter().enumerate() {
            let style = if i == 0 { "Title" } else { "Normal" };
            let text = text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            document.push_str(&format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#));
        }
        document.push_str(r#"<w:sectPr><w:pgSz w:w="10000" w:h="15000"/><w:pgMar w:top="1200" w:right="1200" w:bottom="1200" w:left="1200"/></w:sectPr></w:body></w:document>"#);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, value) in [
            ("word/document.xml", document.as_str()),
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
            ),
            (
                "word/styles.xml",
                r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:styleId="Normal"/></w:styles>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
            ),
            (
                "word/_rels/document.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
            ),
        ] {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(value.as_bytes()).unwrap();
        }
        if extra_part {
            zip.start_file(
                "word/media/image.png",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(b"unexpected part").unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn custody(bytes: &[u8]) -> VerifiedSavedVersion {
        let mut fixture = binding();
        fixture.byte_length = bytes.len() as u64;
        fixture.content_digest = sha256(bytes);
        VerifiedSavedVersion::from_custody(fixture, bytes, bytes).unwrap()
    }

    fn review() -> RetainedReview {
        let paragraph = |i: usize| Paragraph {
            style: if i == 0 { Style::Title } else { Style::Body },
            text: LINES[i].into(),
        };
        RetainedReview {
            key: binding().review,
            groups: vec![
                ReviewGroup {
                    provenance: Provenance::Opportunity,
                    paragraphs: vec![paragraph(0)],
                },
                ReviewGroup {
                    provenance: Provenance::Narrative {
                        file_version_id: "approved-profile".into(),
                        content_digest: "5".repeat(64),
                    },
                    paragraphs: vec![paragraph(1), paragraph(2)],
                },
                ReviewGroup {
                    provenance: Provenance::Fact {
                        id: "archive-work".into(),
                        revision: "approved".into(),
                    },
                    paragraphs: vec![paragraph(3), paragraph(4), paragraph(5)],
                },
            ],
        }
    }

    fn ordered() -> OrderedDocument {
        let bytes = package(&LINES, false);
        compare_docx(&custody(&bytes), &bytes, &review()).unwrap()
    }

    pub(crate) fn original_bytes() -> &'static [u8] {
        static ORIGINAL: OnceLock<Vec<u8>> = OnceLock::new();
        ORIGINAL.get_or_init(|| package(&LINES, false))
    }

    pub(crate) fn compared_pages(
        saved: &VerifiedSavedVersion,
        attempt: &str,
    ) -> (
        OrderedDocument,
        DecodedOutput,
        DecodedComparison,
        RoleEvidence,
    ) {
        compared_fixture(saved, attempt, wrapped_pages())
    }

    pub(crate) fn position_pages(
        saved: &VerifiedSavedVersion,
        attempt: &str,
    ) -> (
        OrderedDocument,
        DecodedOutput,
        DecodedComparison,
        RoleEvidence,
    ) {
        use Boundary::*;
        let mut pages = wrapped_pages().pages;
        pages.truncate(1);
        pages.push(page(
            2,
            &[
                ("receipts & tags.", NaturalSpace),
                ("Filed café", Paragraph),
            ],
        ));
        pages.push(page(
            3,
            &[("receipts & tags.", NaturalSpace), (LINES[5], Paragraph)],
        ));
        compared_fixture(saved, attempt, output(pages))
    }

    fn compared_fixture(
        saved: &VerifiedSavedVersion,
        attempt: &str,
        mut decoded: DecodedOutput,
    ) -> (
        OrderedDocument,
        DecodedOutput,
        DecodedComparison,
        RoleEvidence,
    ) {
        let document = compare_docx(saved, original_bytes(), &review()).unwrap();
        decoded.attempt_id = attempt.into();
        let comparison =
            compare_pages(&document, attempt, &decoded.output_digest, &decoded).unwrap();
        let roles = identified_roles(&document);
        (document, decoded, comparison, roles)
    }

    fn page(ordinal: u32, parts: &[(&str, Boundary)]) -> DecodedPage {
        let mut raw = String::new();
        let mut segments = Vec::new();
        for (value, before) in parts {
            if !raw.is_empty() {
                raw.push_str("\r\n");
            }
            let start = raw.len();
            raw.push_str(value);
            segments.push(Segment {
                bytes: start..raw.len(),
                before: *before,
            });
        }
        DecodedPage {
            key: PageKey {
                ordinal,
                image_digest: sha256(format!("image-{ordinal}").as_bytes()),
                text_digest: sha256(raw.as_bytes()),
            },
            raw_text: raw,
            segments,
            terminal_line_ending: false,
        }
    }

    fn output(pages: Vec<DecodedPage>) -> DecodedOutput {
        DecodedOutput {
            attempt_id: ATTEMPT.into(),
            output_digest: "f".repeat(64),
            actual_page_count: pages.len(),
            pages,
        }
    }

    fn wrapped_pages() -> DecodedOutput {
        use Boundary::*;
        output(vec![
            page(
                1,
                &[
                    (LINES[0], Start),
                    (LINES[1], Paragraph),
                    (LINES[2], Paragraph),
                    ("Filed cafe\u{301}", Paragraph),
                ],
            ),
            page(
                2,
                &[
                    ("receipts & tags.", NaturalSpace),
                    ("Filed café", Paragraph),
                    ("receipts & tags.", NaturalSpace),
                    (LINES[5], Paragraph),
                ],
            ),
        ])
    }

    #[test]
    fn compares_repeated_occurrences_in_order_with_exact_group_attribution_and_terminal_text() {
        let bytes = package(&LINES, false);
        let result = compare_docx(&custody(&bytes), &bytes, &review()).unwrap();
        assert_eq!(result.input_digest(), sha256(&bytes));
        assert_eq!(
            result
                .occurrences()
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<_>>(),
            LINES
        );
        assert_eq!(
            (
                result.occurrences()[3].group,
                result.occurrences()[3].paragraph
            ),
            (2, 0)
        );
        assert_eq!(
            (
                result.occurrences()[4].group,
                result.occurrences()[4].paragraph
            ),
            (2, 1)
        );
        assert!(matches!(
            result.occurrences()[4].provenance,
            Provenance::Fact { .. }
        ));
    }

    #[test]
    fn refuses_reordered_missing_extra_and_unsupported_document_content() {
        for (lines, issue, at) in [
            (
                vec![LINES[0], LINES[1], LINES[2], LINES[3], LINES[5], LINES[4]],
                ComparisonIssue::ChangedOccurrence,
                4,
            ),
            (LINES[..5].to_vec(), ComparisonIssue::MissingOccurrence, 5),
            (
                [LINES.as_slice(), &["Extra note."]].concat(),
                ComparisonIssue::UnexpectedOccurrence,
                6,
            ),
            (
                vec![
                    LINES[0],
                    LINES[1],
                    LINES[2],
                    "Filed cafe receipts & tags.",
                    LINES[4],
                    LINES[5],
                ],
                ComparisonIssue::ChangedOccurrence,
                3,
            ),
            (
                vec![
                    LINES[0],
                    LINES[1],
                    LINES[2],
                    LINES[3],
                    LINES[4],
                    "Last check; shelf 7.",
                ],
                ComparisonIssue::ChangedOccurrence,
                5,
            ),
        ] {
            let bytes = package(&lines, false);
            let mismatch = compare_docx(&custody(&bytes), &bytes, &review()).unwrap_err();
            assert_eq!((mismatch.issue, mismatch.occurrence), (issue, Some(at)));
        }
        let unsupported = package(&LINES, true);
        assert_eq!(
            compare_docx(&custody(&unsupported), &unsupported, &review())
                .unwrap_err()
                .issue,
            ComparisonIssue::UnsupportedDocument
        );
        let bytes = package(&LINES, false);
        let mut foreign = review();
        foreign.key.operation_id = "another-review".into();
        assert_eq!(
            compare_docx(&custody(&bytes), &bytes, &foreign)
                .unwrap_err()
                .issue,
            ComparisonIssue::BindingUnconfirmed
        );
    }

    #[test]
    fn saved_text_comparison_preserves_decoded_spelling_and_internal_breaks() {
        let mut lines = LINES;
        let expected = "قائمة café\nالسطر الثاني & shelf";
        let decoded = "قائمة cafe\u{301}\nالسطر الثاني & shelf";
        lines[5] = decoded;
        let bytes = package(&lines, false);
        let saved = custody(&bytes);
        let mut review = review();
        review.groups[2].paragraphs[2].text = expected.into();
        let actual = plain_content::compare(&saved, &bytes, &review).unwrap();
        assert_eq!(
            actual.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(),
            lines
        );
        assert_ne!(actual[5].text, expected);
        // Page comparison keeps the retained passage for its distinct boundary checks.
        assert_eq!(
            compare_docx(&saved, &bytes, &review).unwrap().occurrences()[5].text,
            expected
        );
    }

    #[test]
    fn saved_text_comparison_checks_styles_and_refuses_unsupported_documents_first() {
        let mut review = review();
        review.groups[2].paragraphs[2].style = Style::Heading;
        let bytes = package(&LINES, false);
        assert!(matches!(
            plain_content::compare(&custody(&bytes), &bytes, &review),
            Err(ContentError::Different {
                issue: TextIssue::Changed,
                index: 5
            })
        ));
        let long = "é".repeat(4097);
        let many = vec![LINES[0]; 65];
        for lines in [&[][..], &["   "], &[&long], many.as_slice()] {
            let bytes = package(lines, false);
            assert!(matches!(
                plain_content::compare(&custody(&bytes), &bytes, &review),
                Err(ContentError::UnsupportedDocument)
            ));
        }
        let damaged = b"incomplete archive";
        assert!(matches!(
            plain_content::compare(&custody(damaged), damaged, &review),
            Err(ContentError::UnreadableDocument)
        ));
    }

    #[test]
    fn equal_paragraphs_split_across_different_pages_keep_their_own_references() {
        let saved = custody(original_bytes());
        let (document, decoded, comparison, _) = position_pages(&saved, ATTEMPT);
        assert_eq!(decoded.actual_page_count, 3);
        assert_eq!(comparison.occurrences.len(), LINES.len());
        assert_eq!(
            document.occurrences()[3].text,
            document.occurrences()[4].text
        );
        let ordinals = |index: usize| {
            comparison.occurrences[index]
                .pages
                .iter()
                .map(|page| page.ordinal)
                .collect::<Vec<_>>()
        };
        assert_eq!(ordinals(3), [1, 2]);
        assert_eq!(ordinals(4), [2, 3]);
        assert_eq!(ordinals(5), [3]);
    }

    #[test]
    fn decodes_canonical_accents_wrapped_words_and_page_transitions_with_an_exact_account() {
        let decoded = wrapped_pages();
        let compared =
            compare_pages(&ordered(), ATTEMPT, &decoded.output_digest, &decoded).unwrap();
        assert_eq!(compared.occurrences.len(), LINES.len());
        assert_eq!(
            compared.occurrences[3]
                .pages
                .iter()
                .map(|key| key.ordinal)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(compared.occurrences[3].canonical_equivalence);
        assert!(compared.boundaries.iter().any(|entry| entry.occurrence == 3
            && entry.across_pages
            && entry.boundary == Boundary::NaturalSpace));
        assert!(compared.boundaries.iter().any(|entry| entry.occurrence == 4
            && !entry.across_pages
            && entry.boundary == Boundary::NaturalSpace));
        assert_eq!(canonical("a\u{301}\u{323}"), canonical("ạ\u{301}"));
        assert_eq!(canonical("한"), canonical("한"));
        assert_ne!(canonical("①"), canonical("1"));
        assert_ne!(canonical("café"), canonical("cafe"));

        let mut joined = wrapped_pages();
        joined.pages[0] = page(
            1,
            &[
                ("Orchard arch", Boundary::Start),
                ("ive assistant", Boundary::NaturalJoin),
                (LINES[1], Boundary::Paragraph),
                (LINES[2], Boundary::Paragraph),
                ("Filed cafe", Boundary::Paragraph),
            ],
        );
        joined.pages[1] = page(
            2,
            &[
                ("\u{301} receipts & tags.", Boundary::NaturalJoin),
                (LINES[4], Boundary::Paragraph),
                (LINES[5], Boundary::Paragraph),
            ],
        );
        let comparison =
            compare_pages(&ordered(), ATTEMPT, &joined.output_digest, &joined).unwrap();
        assert!(
            comparison
                .boundaries
                .iter()
                .any(|entry| entry.occurrence == 3
                    && entry.across_pages
                    && entry.boundary == Boundary::NaturalJoin)
        );
        assert!(comparison.occurrences[3].canonical_equivalence);
    }

    #[test]
    fn holds_ambiguous_blank_partial_wrong_and_truncated_decoded_pages() {
        let document = ordered();
        let mut ambiguous = wrapped_pages();
        ambiguous.pages[1].segments[0].before = Boundary::Unverified;
        let discrepancy =
            compare_pages(&document, ATTEMPT, &ambiguous.output_digest, &ambiguous).unwrap_err();
        assert_eq!(discrepancy.issue, ComparisonIssue::AmbiguousBoundary);
        assert_eq!(document.expected_passages(&discrepancy), LINES);
        let mut blank = wrapped_pages();
        blank.pages.push(page(3, &[]));
        blank.actual_page_count = 3;
        assert_eq!(
            compare_pages(&document, ATTEMPT, &blank.output_digest, &blank)
                .unwrap_err()
                .issue,
            ComparisonIssue::BlankPage
        );
        let mut partial = wrapped_pages();
        partial.pages.pop();
        assert_eq!(
            compare_pages(&document, ATTEMPT, &partial.output_digest, &partial)
                .unwrap_err()
                .issue,
            ComparisonIssue::PageEvidenceUnconfirmed
        );
        let bytes = wrapped_pages();
        assert_eq!(
            compare_pages(&document, "other-attempt", &bytes.output_digest, &bytes)
                .unwrap_err()
                .issue,
            ComparisonIssue::PageEvidenceUnconfirmed
        );
        let mut missing = wrapped_pages();
        missing.pages[1] = page(
            2,
            &[
                ("receipts & tags.", Boundary::NaturalSpace),
                (LINES[4], Boundary::Paragraph),
            ],
        );
        let mismatch =
            compare_pages(&document, ATTEMPT, &missing.output_digest, &missing).unwrap_err();
        assert_eq!(
            (mismatch.issue, mismatch.occurrence),
            (ComparisonIssue::MissingOccurrence, Some(5))
        );
    }

    fn identified_roles(document: &OrderedDocument) -> RoleEvidence {
        RoleEvidence {
            review: document.review.clone(),
            authority: RoleAuthority::IdentifiedSource,
            roles: vec![
                RoleMapping {
                    role: Role::ApprovedName,
                    span: ApprovedSpan::Occurrences(1..2),
                },
                RoleMapping {
                    role: Role::ApprovedContact,
                    span: ApprovedSpan::Occurrences(2..3),
                },
                RoleMapping {
                    role: Role::EssentialSection("Archive work".into()),
                    span: ApprovedSpan::Occurrences(3..6),
                },
            ],
        }
    }

    fn assert_substituted_occurrence_is_unverified(
        substitute: impl FnOnce(&mut DecodedComparison, &DecodedOutput),
    ) {
        let document = ordered();
        let decoded = wrapped_pages();
        let mut compared =
            compare_pages(&document, ATTEMPT, &decoded.output_digest, &decoded).unwrap();
        let roles = identified_roles(&document);
        assert!(matches!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Complete(_)
        ));
        assert_eq!(
            compared.occurrences[3].pages,
            [decoded.pages[0].key.clone(), decoded.pages[1].key.clone()]
        );
        assert_eq!(
            compared.occurrences[4].pages,
            [decoded.pages[1].key.clone()]
        );
        substitute(&mut compared, &decoded);
        assert_eq!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Unverified
        );
    }

    #[test]
    fn compared_name_without_page_attribution_cannot_prove_coverage() {
        assert_substituted_occurrence_is_unverified(|compared, _| {
            compared.occurrences[1].pages.clear()
        });
    }

    #[test]
    fn compared_name_on_a_foreign_out_of_range_page_cannot_prove_coverage() {
        assert_substituted_occurrence_is_unverified(|compared, _| {
            compared.occurrences[1].pages[0].ordinal = 99
        });
    }

    #[test]
    fn compared_occurrence_cannot_be_substituted_with_another_verified_page_in_range() {
        assert_substituted_occurrence_is_unverified(|compared, decoded| {
            compared.occurrences[1].pages[0] = decoded.pages[1].key.clone();
        });
    }

    #[test]
    fn compared_occurrence_cannot_cite_an_altered_artifact_at_the_same_ordinal() {
        assert_substituted_occurrence_is_unverified(|compared, _| {
            compared.occurrences[1].pages[0].image_digest = sha256(b"substituted image");
        });
    }

    #[test]
    fn compared_occurrence_index_cannot_be_replaced_by_a_different_occurrence() {
        assert_substituted_occurrence_is_unverified(|compared, _| {
            compared.occurrences[1].occurrence = 2
        });
    }

    #[test]
    fn traces_named_roles_and_complete_passages_and_distinguishes_omission_from_uncertainty() {
        let document = ordered();
        let decoded = wrapped_pages();
        let compared = compare_pages(&document, ATTEMPT, &decoded.output_digest, &decoded).unwrap();
        assert_eq!(coverage(&document, &compared, None), Coverage::Unverified);
        let mut roles = identified_roles(&document);
        let Coverage::Complete(covered) = coverage(&document, &compared, Some(&roles)) else {
            panic!("bound coverage expected")
        };
        assert_eq!(covered[2].passages, LINES[3..]);
        assert_eq!(
            covered[2]
                .pages
                .iter()
                .map(|page| page.ordinal)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        roles.authority = RoleAuthority::ExplicitConfirmation(crate::fault_controls::reviewer());
        assert_eq!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Complete(covered)
        );
        roles.roles[1].span = ApprovedSpan::Omitted {
            approved_passage: "An approved additional contact.".into(),
        };
        assert_eq!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Unverified
        );
        roles.authority = RoleAuthority::IdentifiedSource;
        assert_eq!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Omitted(vec![roles.roles[1].clone()])
        );
        roles.review.operation_id = "unrelated-review".into();
        assert_eq!(
            coverage(&document, &compared, Some(&roles)),
            Coverage::Unverified
        );
    }
}
