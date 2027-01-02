//! Resolve the local letter's exact source text without granting execution authority.
pub(super) mod generation_request;
pub(crate) mod input_budget;
pub(crate) mod native_counter;
mod provided_excerpt;
pub(crate) mod review;
pub(crate) mod reviewed_connection;

use super::{NarrativePage, valid_language};
use crate::{
    campaign::{self, Error},
    campaign_document_packet::{Scope, with_disclosure_source},
    career_documents::DocumentStore,
    profile_facts::ProfileFact,
    vacancy_assessment::{
        EvidenceSource, Selection,
        matching::ObservationVersion,
        official_observation::{OfficialIdentity, OfficialObservation},
    },
};
use generation_request::{FACT_BYTES, FACT_LIMIT, LITERAL_BYTES, VACANCY_BYTES};
pub(crate) use generation_request::{FrozenLetterRequest, SelectedText};
use provided_excerpt::ProvidedExcerpt;
use serde::Serialize;
use std::{
    collections::HashSet,
    net::SocketAddrV4,
    path::{Path, PathBuf},
    time::Instant,
};
use uuid::Uuid;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct VacancyBinding {
    pub scope: Scope,
    pub assessment: Uuid,
    pub selection: Selection,
    pub publication: ObservationVersion,
}

/// Supplied only by the native enrollment and active-selection owner. The root
/// must be the positively verified physical profile that owner holds.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ApplicantBinding {
    pub principal: String,
    /// A locally displayable name resolved for this same enrolled principal.
    pub display_name: String,
    pub root: PathBuf,
    pub enrollment_generation: Uuid,
    pub selection_generation: Uuid,
    pub vacancy: VacancyBinding,
}

/// The metadata inspection owner supplies this after proving its local worker.
/// A sampled address or model label alone cannot construct an ordinary proof.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ReviewedDestination {
    pub address: SocketAddrV4,
    pub model: String,
    /// Display name supplied by the same inspection as the reviewed address and model.
    pub receiving_program: String,
    pub inspection_id: Uuid,
    pub expires_at: Instant,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FactVersion {
    pub id: String,
    pub revision: String,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ByteSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ProvidedLiteral {
    pub version: String,
    pub digest: String,
    pub span: ByteSpan,
}

/// A display selection within one active native narrative part. Positions are
/// Unicode scalars in the normalized part, with a half-open interval.
#[derive(Clone, Copy)]
pub(crate) struct NarrativePassage<'a> {
    pub file_version_id: &'a str,
    pub content_digest: &'a str,
    pub page_offset: usize,
    pub start: usize,
    pub end: usize,
    pub selected_text: &'a str,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct DisclosureInput {
    pub expected_applicant: ApplicantBinding,
    pub expected_inspection: Uuid,
    pub language: String,
    pub facts: Vec<FactVersion>,
    pub literal: Option<ProvidedLiteral>,
    pub posting_span: Option<ByteSpan>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    EnrollmentUnavailable,
    ApplicantOrSelectionChanged,
    ModelUnavailable,
    InvalidInput,
    SourceChanged,
    SourceUnavailable,
    InputTooLarge,
    Vacancy(Error),
}

pub(crate) struct Disclosure {
    pub applicant: ApplicantBinding,
    pub destination: ReviewedDestination,
    pub source: EvidenceSource,
    pub fact_versions: Vec<FactVersion>,
    pub literal: Option<ProvidedLiteral>,
    pub posting_span: Option<ByteSpan>,
    pub selected: SelectedText,
    pub request: FrozenLetterRequest,
    provided_source: Option<ProvidedExcerpt>,
    source_expires_at: i64,
}

/// Display-only source identity stays outside the model request.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConsentReview<'a> {
    #[serde(flatten)]
    request: &'a generation_request::RequestReview,
    applicant: &'a str,
    receiving_program: &'a str,
    source: ConsentSource<'a>,
    destination: SocketAddrV4,
    provided_source: Option<&'a ProvidedExcerpt>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsentSource<'a> {
    route: &'static str,
    goal_title: &'a str,
    vacancy_title: &'a str,
    employer: &'a str,
    official_identity: &'a OfficialIdentity,
}

impl Disclosure {
    /// This passive projection carries neither a measured budget nor an approval.
    pub(crate) fn consent_review(&self) -> ConsentReview<'_> {
        let vacancy = &self.applicant.vacancy;
        let route = match vacancy.scope {
            Scope::Campaign(_) => "Campaign",
            Scope::Panta { .. } => "Panta",
        };
        ConsentReview {
            request: self.request.review(),
            applicant: &self.applicant.display_name,
            receiving_program: &self.destination.receiving_program,
            source: ConsentSource {
                route,
                goal_title: &self.source.goal_title,
                vacancy_title: &self.selected.vacancy_title,
                employer: &self.selected.employer,
                official_identity: &vacancy.publication.identity,
            },
            destination: self.destination.address,
            provided_source: self.provided_source.as_ref(),
        }
    }
}

/// Resolve an active selection independently against the original immutable
/// Provided version. The native caller must hold the active page and its owner.
/// The result is a source choice only; disclosure still rechecks the literal.
pub(crate) fn resolve_provided_passage(
    root: &Path,
    active: &NarrativePage,
    selection: &NarrativePassage<'_>,
) -> Result<ProvidedLiteral, Hold> {
    // Match the existing narrative reader's normalized scalar page size.
    const PART_SCALARS: usize = 2400;
    if selection.file_version_id != active.file_version_id
        || selection.content_digest != active.content_digest
        || selection.page_offset != active.offset
    {
        return Err(Hold::SourceChanged);
    }
    if selection.start >= selection.end
        || selection.end > PART_SCALARS
        || active.offset.checked_add(selection.end).is_none()
        || !super::text(selection.selected_text, PART_SCALARS)
    {
        return Err(Hold::InvalidInput);
    }
    let (_, source) = DocumentStore::new(root)
        .read_named_narrative_source(&active.file_version_id, &active.content_digest)
        .map_err(|_| Hold::SourceChanged)?;
    let mut scalars = normalized_scalars(&source).skip(active.offset);
    let mut part = String::new();
    let mut selected = String::new();
    let mut byte_start = None;
    let mut byte_end = None;
    let mut count = 0;
    for (position, (byte, end, scalar)) in scalars.by_ref().take(PART_SCALARS).enumerate() {
        part.push(scalar);
        if position == selection.start {
            byte_start = Some(byte);
        }
        if (selection.start..selection.end).contains(&position) {
            selected.push(scalar);
            byte_end = Some(end);
        }
        count += 1;
    }
    if selection.end > count {
        return Err(Hold::InvalidInput);
    }
    let part_end = active.offset.checked_add(count).ok_or(Hold::InvalidInput)?;
    let next_offset = scalars.next().map(|_| part_end);
    if part != active.text
        || next_offset != active.next_offset
        || selected != selection.selected_text
    {
        return Err(Hold::SourceChanged);
    }
    let span = ByteSpan {
        start: byte_start.ok_or(Hold::InvalidInput)?,
        end: byte_end.ok_or(Hold::InvalidInput)?,
    };
    // Apply the original-byte validation and the independent literal budget
    // used by disclosure, including both bytes of any selected CRLF.
    select_span(&source, &span, LITERAL_BYTES)?;
    Ok(ProvidedLiteral {
        version: active.file_version_id.clone(),
        digest: active.content_digest.clone(),
        span,
    })
}

/// Produce the same displayed scalars as narrative_page while retaining each
/// scalar's exact original UTF-8 byte interval, including full line endings.
fn normalized_scalars(source: &str) -> impl Iterator<Item = (usize, usize, char)> + '_ {
    let mut original = source.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, scalar) = original.next()?;
        let mut end = start + scalar.len_utf8();
        if scalar == '\r' {
            if original.peek().is_some_and(|(_, next)| *next == '\n') {
                let (line_feed, _) = original.next()?;
                end = line_feed + 1;
            }
            Some((start, end, '\n'))
        } else {
            Some((start, end, scalar))
        }
    })
}

fn select_span(text: &str, span: &ByteSpan, limit: usize) -> Result<String, Hold> {
    let length = span
        .end
        .checked_sub(span.start)
        .filter(|length| *length > 0)
        .ok_or(Hold::InvalidInput)?;
    if length > limit {
        return Err(Hold::InputTooLarge);
    }
    text.get(span.start..span.end)
        .map(str::to_owned)
        .ok_or(Hold::InvalidInput)
}

fn select_facts(choices: &[FactVersion], current: &[ProfileFact]) -> Result<Vec<String>, Hold> {
    if choices.len() > FACT_LIMIT {
        return Err(Hold::InputTooLarge);
    }
    let mut ids = HashSet::new();
    choices
        .iter()
        .map(|choice| {
            if !ids.insert(&choice.id) {
                return Err(Hold::InvalidInput);
            }
            let fact = current
                .iter()
                .find(|fact| fact.id == choice.id && fact.revision == choice.revision)
                .ok_or(Hold::SourceChanged)?;
            if fact.contribution.len() > FACT_BYTES {
                return Err(Hold::InputTooLarge);
            }
            Ok(fact.contribution.clone())
        })
        .collect()
}

fn select_text(
    root: &Path,
    input: &DisclosureInput,
    observation: &OfficialObservation,
    current_facts: &[ProfileFact],
) -> Result<(SelectedText, Option<ProvidedExcerpt>), Hold> {
    let employer = observation
        .organization
        .as_ref()
        .filter(|name| !name.trim().is_empty())
        .ok_or(Hold::SourceUnavailable)?;
    let posting_text = input
        .posting_span
        .as_ref()
        .map(|span| {
            if !observation.text_complete {
                return Err(Hold::SourceUnavailable);
            }
            select_span(&observation.text, span, VACANCY_BYTES)
        })
        .transpose()?;
    let vacancy_bytes =
        observation.title.len() + employer.len() + posting_text.as_ref().map_or(0, String::len);
    if vacancy_bytes > VACANCY_BYTES {
        return Err(Hold::InputTooLarge);
    }
    let facts = select_facts(&input.facts, current_facts)?;
    let provided_source = input
        .literal
        .as_ref()
        .map(|source| ProvidedExcerpt::read(root, source))
        .transpose()?;
    Ok((
        SelectedText {
            language: input.language.clone(),
            facts,
            literal: provided_source.as_ref().map(|source| source.text.clone()),
            vacancy_title: observation.title.clone(),
            employer: employer.clone(),
            posting_text,
        },
        provided_source,
    ))
}

/// Read from the same native root and currently reviewed scope. This boundary
/// reads sources only. A later separate confirmation must revalidate them.
pub(crate) fn disclose(
    root: &Path,
    applicant: Option<&ApplicantBinding>,
    destination: Option<&ReviewedDestination>,
    input: DisclosureInput,
) -> Result<Disclosure, Hold> {
    let applicant = applicant.ok_or(Hold::EnrollmentUnavailable)?;
    if applicant.principal.trim().is_empty() || applicant.display_name.trim().is_empty() {
        return Err(Hold::EnrollmentUnavailable);
    }
    if applicant.root != root || applicant != &input.expected_applicant {
        return Err(Hold::ApplicantOrSelectionChanged);
    }
    let destination = destination
        .filter(|target| {
            target.inspection_id == input.expected_inspection
                && target.address.ip().is_loopback()
                && target.address.port() != 0
                && !target.model.trim().is_empty()
                && !target.receiving_program.trim().is_empty()
                && target.expires_at > Instant::now()
        })
        .ok_or(Hold::ModelUnavailable)?;
    if !valid_language(&input.language) {
        return Err(Hold::InvalidInput);
    }
    let binding = &applicant.vacancy;
    with_disclosure_source(
        root,
        binding.scope,
        binding.assessment,
        &binding.selection,
        &binding.publication,
        input.facts.is_empty(),
        |snapshot| {
            let (selected, provided_source) =
                match select_text(root, &input, snapshot.observation, snapshot.facts) {
                    Ok(text) => text,
                    Err(hold) => return Ok(Err(hold)),
                };
            let Some(request) = FrozenLetterRequest::for_selected(&destination.model, &selected)
            else {
                return Ok(Err(Hold::InputTooLarge));
            };
            if snapshot.expires_at <= campaign::now() {
                return Ok(Err(Hold::Vacancy(Error::StaleEvidence)));
            }
            if destination.expires_at <= Instant::now() {
                return Ok(Err(Hold::ModelUnavailable));
            }
            Ok(Ok(Disclosure {
                applicant: applicant.clone(),
                destination: destination.clone(),
                source: snapshot.source,
                fact_versions: input.facts,
                literal: input.literal,
                posting_span: input.posting_span,
                selected,
                request,
                provided_source,
                source_expires_at: snapshot.expires_at,
            }))
        },
    )
    .map_err(Hold::Vacancy)?
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        career_documents::{self, DocumentStore},
        vacancy_assessment::official_observation::OfficialIdentity,
    };
    use std::{fs, time::Duration};

    pub(super) fn official_observation() -> OfficialObservation {
        OfficialObservation {
            version: 1,
            verification_id: Uuid::new_v4(),
            identity: OfficialIdentity {
                authority: "greenhouse".into(),
                tenant: "synthetic".into(),
                posting_id: "42".into(),
            },
            source_url: "https://example.test/unselected".into(),
            api_url: "https://example.test/api/unselected".into(),
            observed_at: 1,
            response_sha256: "a".repeat(64),
            content_sha256: "b".repeat(64),
            text_sha256: "c".repeat(64),
            text_complete: true,
            title: "Synthetic opportunity".into(),
            organization: Some("Synthetic employer".into()),
            location: None,
            text: "Unselected posting context".into(),
            heading_spans: Vec::new(),
            transport: None,
            application_email: None,
        }
    }

    pub(crate) fn input(root: &Path) -> DisclosureInput {
        let goal = Uuid::new_v4();
        DisclosureInput {
            expected_applicant: ApplicantBinding {
                principal: "Synthetic enrolled principal".into(),
                display_name: "Synthetic applicant".into(),
                root: root.into(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
                vacancy: VacancyBinding {
                    scope: Scope::Campaign(Uuid::new_v4()),
                    assessment: Uuid::new_v4(),
                    publication: ObservationVersion::from(&official_observation()),
                    selection: Selection {
                        goal_id: goal.to_string(),
                        vacancy_id: Uuid::new_v4().to_string(),
                        posting_index: None,
                        revision: "synthetic selection revision".into(),
                    },
                },
            },
            expected_inspection: Uuid::new_v4(),
            language: "fr-CH".into(),
            facts: Vec::new(),
            literal: None,
            posting_span: None,
        }
    }

    #[test]
    fn disclosure_holds_before_opening_sources_without_current_native_authority() {
        let root = tempfile::tempdir().unwrap();
        let mut proposal = input(root.path());
        let original = proposal.expected_applicant.clone();
        assert_eq!(
            disclose(root.path(), None, None, proposal).err(),
            Some(Hold::EnrollmentUnavailable)
        );
        proposal = input(root.path());
        proposal.expected_applicant = original.clone();
        let other_profile = tempfile::tempdir().unwrap();
        assert_eq!(
            disclose(other_profile.path(), Some(&original), None, proposal).err(),
            Some(Hold::ApplicantOrSelectionChanged)
        );
        for mutate in [
            |binding: &mut ApplicantBinding| binding.principal = "Other synthetic applicant".into(),
            |binding: &mut ApplicantBinding| binding.enrollment_generation = Uuid::new_v4(),
            |binding: &mut ApplicantBinding| binding.selection_generation = Uuid::new_v4(),
            |binding: &mut ApplicantBinding| binding.vacancy.assessment = Uuid::new_v4(),
        ] {
            let proposal = input(root.path());
            let mut changed = proposal.expected_applicant.clone();
            mutate(&mut changed);
            assert_eq!(
                disclose(root.path(), Some(&changed), None, proposal).err(),
                Some(Hold::ApplicantOrSelectionChanged)
            );
        }
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        assert_eq!(fs::read_dir(other_profile.path()).unwrap().count(), 0);
    }

    #[test]
    fn disclosure_requires_the_reviewed_unexpired_loopback_destination() {
        let root = tempfile::tempdir().unwrap();
        for failure in [
            "missing",
            "changed",
            "expired",
            "non-loopback",
            "unknown-program",
        ] {
            let proposal = input(root.path());
            let applicant = proposal.expected_applicant.clone();
            let mut destination = ReviewedDestination {
                address: "127.0.0.1:8080".parse().unwrap(),
                model: "Synthetic fixed model".into(),
                receiving_program: "llama.cpp".into(),
                inspection_id: proposal.expected_inspection,
                expires_at: Instant::now() + Duration::from_secs(2),
            };
            match failure {
                "changed" => destination.inspection_id = Uuid::new_v4(),
                "unknown-program" => destination.receiving_program.clear(),
                "expired" => destination.expires_at = Instant::now(),
                "non-loopback" => destination.address = "192.0.2.1:8080".parse().unwrap(),
                _ => {}
            }
            assert_eq!(
                disclose(
                    root.path(),
                    Some(&applicant),
                    (failure != "missing").then_some(&destination),
                    proposal,
                )
                .err(),
                Some(Hold::ModelUnavailable)
            );
        }
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn no_local_letter_request_holds_the_contact_details() {
        let root = tempfile::tempdir().unwrap();
        crate::contact_details::marker::save(root.path());
        let source = "Counted stock for the evening shift.";
        let item = career_documents::inspect("experience.txt", source.as_bytes().to_vec()).unwrap();
        let stored = DocumentStore::new(root.path())
            .import(
                &item,
                &item.metadata().token,
                &item.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mut proposal = input(root.path());
        proposal.literal = Some(ProvidedLiteral {
            version: stored.file_version_id.clone(),
            digest: stored.content_digest.clone(),
            span: ByteSpan {
                start: 0,
                end: source.len(),
            },
        });
        let (selected, _) =
            select_text(root.path(), &proposal, &official_observation(), &[]).unwrap();
        let request = FrozenLetterRequest::for_selected("local-model", &selected).unwrap();
        let shown = serde_json::to_string(request.review()).unwrap();
        crate::contact_details::marker::assert_absent(&shown);
        crate::contact_details::marker::assert_absent(&String::from_utf8_lossy(request.body()));
    }

    #[test]
    fn disclosed_literal_preserves_the_exact_saved_utf8_range() {
        let root = tempfile::tempdir().unwrap();
        let source = "Unselected start\r\nÉquipe de Genève\r\nUnselected end";
        let selected = "Équipe de Genève";
        let start = source.find(selected).unwrap();
        let item = career_documents::inspect("experience.txt", source.as_bytes().to_vec()).unwrap();
        let stored = DocumentStore::new(root.path())
            .import(
                &item,
                &item.metadata().token,
                &item.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let mut proposal = input(root.path());
        proposal.literal = Some(ProvidedLiteral {
            version: stored.file_version_id.clone(),
            digest: stored.content_digest.clone(),
            span: ByteSpan {
                start,
                end: start + selected.len(),
            },
        });
        let observation = official_observation();
        let file = root.path().join("career-documents.sqlite3");
        let before = fs::read(&file).unwrap();
        let (result, provided) = select_text(root.path(), &proposal, &observation, &[]).unwrap();
        let provided = serde_json::to_value(provided.unwrap()).unwrap();
        assert_eq!(provided["filename"], "experience.txt");
        assert_eq!(provided["fileVersionId"], stored.file_version_id);
        assert_eq!(provided["text"], selected);
        assert_eq!(provided["firstLine"], 2);
        assert_eq!(provided["lastLine"], 2);
        assert_eq!(
            provided["firstCharacter"],
            source[..start].chars().count() + 1
        );
        assert_eq!(
            provided["lastCharacter"],
            source[..start + selected.len()].chars().count()
        );
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "language": "fr-CH",
                "facts": [],
                "literal": selected,
                "vacancy_title": "Synthetic opportunity",
                "employer": "Synthetic employer",
                "posting_text": null
            })
        );
        let literal = proposal.literal.as_mut().unwrap();
        literal.span.start += 1;
        assert_eq!(
            select_text(root.path(), &proposal, &observation, &[]).err(),
            Some(Hold::InvalidInput)
        );
        let literal = proposal.literal.as_mut().unwrap();
        literal.span.start = start;
        literal.version = Uuid::new_v4().to_string();
        assert_eq!(
            select_text(root.path(), &proposal, &observation, &[]).err(),
            Some(Hold::SourceChanged)
        );
        assert_eq!(fs::read(file).unwrap(), before);
    }

    #[test]
    fn selected_fact_revisions_and_utf8_limits_are_exact() {
        let fact = ProfileFact {
            id: "original".into(),
            kind: "employment".into(),
            contribution: "Résolu".into(),
            source: "Unselected source note".into(),
            revision: "confirmed version".into(),
            confirmed_at: "synthetic time".into(),
        };
        let mut choice = FactVersion {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
        };
        assert_eq!(
            select_facts(std::slice::from_ref(&choice), std::slice::from_ref(&fact)).unwrap(),
            std::slice::from_ref(&fact.contribution)
        );
        assert_eq!(
            select_facts(
                &[choice.clone(), choice.clone()],
                std::slice::from_ref(&fact)
            ),
            Err(Hold::InvalidInput)
        );
        let mut over_limit = fact.clone();
        over_limit.contribution = "é".repeat(FACT_BYTES / 2 + 1);
        assert_eq!(
            select_facts(std::slice::from_ref(&choice), &[over_limit]),
            Err(Hold::InputTooLarge)
        );
        choice.revision = "equal wording from another version".into();
        assert_eq!(select_facts(&[choice], &[fact]), Err(Hold::SourceChanged));
    }
}
