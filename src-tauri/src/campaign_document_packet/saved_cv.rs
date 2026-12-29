//! Passive identification and text comparison of one saved packet CV.
use super::*;
use crate::{
    campaign_materials::{
        self, Operation as MaterialOperation, Review,
        packet_saved_cv::{self, FrozenScope, Original},
    },
    career_documents::{self, StoredDocument, valid_digest, valid_filename, valid_uuid},
    saved_cv_inspection::plain_content::{self, ContentError, Provenance, Style, TextIssue},
    store_file::StoreFile,
};
use serde::de::DeserializeOwned;
use std::collections::HashSet;

#[cfg(target_os = "linux")]
#[path = "word_copy.rs"]
pub(crate) mod word_copy;

const REQUEST_LIMIT: usize = 512 * 1024;
const RESPONSE_LIMIT: usize = 1024 * 1024;
const SOURCES: [&str; 3] = [FILE, campaign_materials::FILE, career_documents::FILE];

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    ReferenceUnavailable,
    PacketUnconfirmed,
    UnsupportedOriginal,
    ReviewUnconfirmed,
    FileUnconfirmed,
    UnsupportedDocument,
    WorkspaceUnavailable,
}

#[derive(Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    goal_id: Uuid,
    campaign_id: Uuid,
    vacancy_id: String,
}

#[derive(Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reference {
    packet: Receipt,
    member_index: usize,
    entry: Entry,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MaterialPin {
    operation: MaterialOperation,
    document: StoredDocument,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CompareInput {
    reference: Reference,
    material: MaterialPin,
}

#[derive(Serialize)]
pub(crate) struct ComparedParagraph {
    style: Style,
    text: String,
    source: Provenance,
    equivalent: bool,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Reply {
    Confirmed {
        reference: Box<Reference>,
        #[serde(serialize_with = "packet_saved_cv::serialize_review")]
        review: Box<Review>,
    },
    Matches {
        reference: Box<Reference>,
        #[serde(serialize_with = "packet_saved_cv::serialize_review")]
        review: Box<Review>,
        paragraphs: Vec<ComparedParagraph>,
    },
    Different {
        reference: Box<Reference>,
        #[serde(serialize_with = "packet_saved_cv::serialize_review")]
        review: Box<Review>,
        issue: TextIssue,
        paragraph: usize,
    },
    Unavailable {
        reason: Reason,
    },
}

pub(super) fn fits(value: &impl Serialize, limit: usize) -> bool {
    let mut buffer = vec![0; limit];
    serde_json::to_writer(buffer.as_mut_slice(), value).is_ok()
}

impl Reply {
    pub(crate) fn unavailable(reason: Reason) -> Self {
        Self::Unavailable { reason }
    }

    pub(crate) fn bounded(self) -> Self {
        if fits(&self, RESPONSE_LIMIT) {
            self
        } else {
            Self::unavailable(Reason::WorkspaceUnavailable)
        }
    }
}

pub(super) fn input<T: DeserializeOwned + Serialize>(
    window: &str,
    envelope: &Value,
) -> Result<T, Reason> {
    if window != "main" {
        return Err(Reason::WorkspaceUnavailable);
    }
    let object = envelope.as_object().ok_or(Reason::ReferenceUnavailable)?;
    if object.len() != 1 || !fits(envelope, REQUEST_LIMIT) {
        return Err(Reason::ReferenceUnavailable);
    }
    let input = object.get("input").ok_or(Reason::ReferenceUnavailable)?;
    let decoded: T =
        serde_json::from_value(input.clone()).map_err(|_| Reason::ReferenceUnavailable)?;
    if serde_json::to_value(&decoded).map_err(|_| Reason::ReferenceUnavailable)? != *input {
        return Err(Reason::ReferenceUnavailable);
    }
    Ok(decoded)
}

fn valid_id(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

impl Reference {
    fn validate(&self) -> Result<(), Reason> {
        if !self.packet.operation.valid()
            || !valid_id(self.entry.goal_id)
            || !valid_id(self.entry.campaign_id)
            || !valid_digest(&self.entry.vacancy_id)
        {
            return Err(Reason::ReferenceUnavailable);
        }
        Ok(())
    }

    pub(super) fn single_cv_packet(&self, root: &Path) -> Result<&Receipt, Reason> {
        self.validate()?;
        let packet = self.resolve_packet(root)?;
        match packet.members() {
            [member] if self.member_index == 0 && member.role == Role::Cv => {}
            _ => return Err(Reason::UnsupportedOriginal),
        }
        let members =
            verified_members(root, packet.members()).map_err(|_| Reason::FileUnconfirmed)?;
        if packet.binding.local_preparation.is_some()
            || !matches!(members.as_slice(), [file] if file.origin == career_documents::DocumentOrigin::Provided)
        {
            self.resolve(root)?;
        }
        Ok(packet)
    }

    fn resolve_packet(&self, root: &Path) -> Result<&Receipt, Reason> {
        let packet = check(root, &self.packet.operation)
            .map_err(|_| Reason::PacketUnconfirmed)?
            .ok_or(Reason::PacketUnconfirmed)?;
        if packet != self.packet || packet.state != State::Saved {
            return Err(Reason::PacketUnconfirmed);
        }
        let binding = &packet.binding;
        if binding.campaign_id != Some(self.entry.campaign_id)
            || binding.panta_context_id.is_some()
            || binding.selection.goal_id != self.entry.goal_id.to_string()
            || binding.selection.vacancy_id != self.entry.vacancy_id
            || !valid_frozen_binding(binding)
        {
            return Err(Reason::PacketUnconfirmed);
        }
        Ok(&self.packet)
    }

    fn resolve(&self, root: &Path) -> Result<Original, Reason> {
        let binding = &self.resolve_packet(root)?.binding;
        let member = binding
            .members
            .get(self.member_index)
            .ok_or(Reason::PacketUnconfirmed)?;
        if member.role != Role::Cv {
            return Err(Reason::UnsupportedOriginal);
        }
        let scope = FrozenScope {
            campaign_id: self.entry.campaign_id,
            assessment_id: binding.assessment_id,
            selection: &binding.selection,
            eligibility: &binding.eligibility,
            source: &binding.source,
            permits_edited_cv: binding.local_preparation.is_some(),
        };
        let original = packet_saved_cv::read(root, scope, member)?;
        if scope.permits_edited_cv
            && !original.edited()
            && !binding.members.iter().any(|other| {
                other != member
                    && other.could_be_edited_cv()
                    && packet_saved_cv::read(root, scope, other)
                        .is_ok_and(|candidate| candidate.edited())
            })
        {
            return Err(Reason::PacketUnconfirmed);
        }
        Ok(original)
    }
}

fn valid_frozen_binding(binding: &Binding) -> bool {
    let selection = &binding.selection;
    let source = &binding.source;
    let mut member_ids = HashSet::new();
    if !valid_id(binding.assessment_id)
        || !valid_uuid(&selection.goal_id)
        || !valid_digest(&selection.vacancy_id)
        || !valid_digest(&selection.revision)
        || source.goal_id != selection.goal_id
        || source.vacancy_id != selection.vacancy_id
        || source.posting_index != selection.posting_index
        || assessment_store::evidence_revision(source).ok().as_deref()
            != Some(selection.revision.as_str())
        || binding.members.is_empty()
        || binding.members.len() > 32
        || !binding.members.iter().all(|member| {
            valid_uuid(&member.file_version_id)
                && valid_filename(&member.filename)
                && valid_digest(&member.content_digest)
                && member_ids.insert(&member.file_version_id)
        })
    {
        return false;
    }
    let Ok(eligibility) = serde_json::from_value::<Eligibility>(binding.eligibility.clone()) else {
        return false;
    };
    if serde_json::to_value(&eligibility).ok().as_ref() != Some(&binding.eligibility)
        || eligibility.goal_id.to_string() != selection.goal_id
        || eligibility.assessment_id != binding.assessment_id
        || eligibility
            .interpretation_id
            .is_some_and(|id| !valid_id(id))
        || eligibility.selected_facts.len() > 32
    {
        return false;
    }
    let mut fact_ids = HashSet::new();
    if !eligibility
        .selected_facts
        .iter()
        .all(|fact| valid_uuid(&fact.id) && valid_uuid(&fact.revision) && fact_ids.insert(&fact.id))
    {
        return false;
    }
    let publication = &eligibility.observation_revision;
    let official = OfficialVacancySource {
        authority: publication.identity.authority.clone(),
        tenant: publication.identity.tenant.clone(),
        posting_id: publication.identity.posting_id.clone(),
        verification_id: publication.verification_id,
        response_sha256: publication.response_sha256.clone(),
        content_sha256: publication.content_sha256.clone(),
        text_sha256: publication.text_sha256.clone(),
    };
    eligibility.vacancy_source_identity == publication.identity
        && valid_id(publication.verification_id)
        && valid_digest(&publication.response_sha256)
        && valid_digest(&publication.content_sha256)
        && valid_digest(&publication.text_sha256)
        && source.official_source.as_ref() == Some(&official)
        && source.listing_title == publication.title
        && source.source.as_ref().is_some_and(|posting| {
            posting.posting_id.as_ref() == Some(&publication.identity.posting_id)
                && posting.source_id.as_ref() == Some(&publication.identity.tenant)
                && posting.source_name.as_ref() == Some(&publication.identity.authority)
                && posting.source_url.as_ref() == Some(&publication.source_url)
        })
}

impl MaterialPin {
    fn validate(&self) -> Result<(), Reason> {
        let document = &self.document;
        if !valid_id(self.operation.operation_id)
            || !valid_digest(&self.operation.review_digest)
            || !valid_uuid(&document.file_version_id)
            || !valid_filename(&document.filename)
            || !valid_digest(&document.content_digest)
            || document.format != "docx"
            || document.interpretation != "document"
            || document.parent_version_id.is_some()
            || document.byte_length == 0
            || document.byte_length > 512 * 1024
            || document
                .duplicate_of
                .as_ref()
                .is_some_and(|id| !valid_uuid(id) || id == &document.file_version_id)
        {
            return Err(Reason::ReferenceUnavailable);
        }
        Ok(())
    }

    fn confirm(&self, original: &Original) -> Result<(), Reason> {
        if original.review.operation != self.operation {
            return Err(Reason::ReviewUnconfirmed);
        }
        if original.review.document.as_ref() != Some(&self.document) {
            return Err(Reason::FileUnconfirmed);
        }
        Ok(())
    }
}

struct Observation<'a> {
    root: &'a Path,
    sources: Vec<StoreFile>,
    reference: Reference,
    original: Original,
}

fn check_sources(root: &Path, sources: &[StoreFile]) -> Result<(), Reason> {
    for (leaf, witness) in SOURCES.into_iter().zip(sources) {
        career_document_db::check_read_snapshot(witness, root, leaf)
            .map_err(|_| Reason::WorkspaceUnavailable)?;
    }
    Ok(())
}

impl<'a> Observation<'a> {
    fn new(root: &'a Path, reference: Reference) -> Result<Self, Reason> {
        let sources = SOURCES
            .into_iter()
            .map(|leaf| StoreFile::bind(root, leaf, true).map_err(|_| Reason::WorkspaceUnavailable))
            .collect::<Result<Vec<_>, _>>()?;
        check_sources(root, &sources)?;
        let original = reference.resolve(root)?;
        Ok(Self {
            root,
            sources,
            reference,
            original,
        })
    }

    fn recheck(&self) -> Result<(), Reason> {
        check_sources(self.root, &self.sources)?;
        let current = self.reference.resolve(self.root)?;
        if !self.original.same(&current) {
            return Err(Reason::ReviewUnconfirmed);
        }
        check_sources(self.root, &self.sources)
    }
}

pub(crate) struct Lookup(Reference);

impl Lookup {
    pub(crate) fn parse(window: &str, envelope: &Value) -> Result<Self, Reason> {
        let reference: Reference = input(window, envelope)?;
        reference.validate()?;
        Ok(Self(reference))
    }

    pub(crate) fn read(self, root: &Path) -> Reply {
        let result = Observation::new(root, self.0).and_then(|observation| {
            observation.recheck()?;
            Ok(Reply::Confirmed {
                reference: Box::new(observation.reference),
                review: Box::new(observation.original.review),
            })
        });
        result.unwrap_or_else(Reply::unavailable).bounded()
    }
}

pub(crate) struct CompareLookup(CompareInput);

impl CompareLookup {
    pub(crate) fn parse(window: &str, envelope: &Value) -> Result<Self, Reason> {
        let request: CompareInput = input(window, envelope)?;
        request.reference.validate()?;
        request.material.validate()?;
        Ok(Self(request))
    }

    pub(crate) fn read(self, root: &Path) -> Reply {
        self.compare(root)
            .unwrap_or_else(Reply::unavailable)
            .bounded()
    }

    fn compare(self, root: &Path) -> Result<Reply, Reason> {
        let request = self.0;
        let observation = Observation::new(root, request.reference)?;
        request.material.confirm(&observation.original)?;
        let retained = observation.original.retained_text();
        let compared = plain_content::compare_retained_text(&observation.original.bytes, &retained);
        observation.recheck()?;
        let reference = Box::new(observation.reference);
        let review = Box::new(observation.original.review);
        match compared {
            Ok(paragraphs) => Ok(Reply::Matches {
                reference,
                review,
                paragraphs: paragraphs
                    .into_iter()
                    .zip(retained.paragraphs())
                    .map(|(actual, (source, expected))| ComparedParagraph {
                        style: actual.style,
                        equivalent: actual.text != expected.text,
                        text: actual.text,
                        source: source.clone(),
                    })
                    .collect(),
            }),
            Err(ContentError::Different { issue, index }) => Ok(Reply::Different {
                reference,
                review,
                issue,
                paragraph: index + 1,
            }),
            Err(ContentError::BindingUnconfirmed) => Err(Reason::ReviewUnconfirmed),
            Err(ContentError::UnreadableDocument | ContentError::UnsupportedDocument) => {
                Err(Reason::UnsupportedDocument)
            }
        }
    }
}
