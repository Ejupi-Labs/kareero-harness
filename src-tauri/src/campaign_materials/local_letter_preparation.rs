//! Protected native direction binding for a deliberately composed Campaign letter.
use super::{Request, local_letter::{Language, LocalLetter}};
use crate::{campaign::Error, profile_facts::ProfileFact, vacancy_assessment::EvidenceSource};
use serde::{Deserialize, Serialize};
use std::{marker::PhantomData, path::Path};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Version { V1 }

/// The renderer may echo this request-specific opaque expectation. It does
/// not identify an applicant, establish authority or contain preference text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Intent {
    version: Version,
    expected: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RevisionIdentity {
    direction: Uuid,
    revision: u64,
    predecessor: u64,
    operation: Uuid,
    confirmed_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
enum DirectionEvidence {
    VerifiedEmpty,
    Confirmed { identity: RevisionIdentity, instruction: String, languages: Vec<Language> },
    Withdrawn { identity: RevisionIdentity },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
pub(crate) enum PublicDirection {
    VerifiedEmpty,
    Withdrawn { source_reference: String },
    LanguageExcluded { source_reference: String, languages: Vec<Language> },
    UnsupportedDirection { source_reference: String, languages: Vec<Language> },
    Applied { source_reference: String, languages: Vec<Language> },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Expected {
    pub(crate) intent: Intent,
    pub(crate) direction: PublicDirection,
}

/// Private persisted evidence. A caller must verify it under the historical
/// owner before projecting any personal direction data or composed body.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Proof {
    intent: Intent,
    direction: DirectionEvidence,
    letter: LocalLetter,
}

impl Proof {
    pub(crate) fn intent(&self) -> &Intent { &self.intent }
    pub(crate) fn letter(&self) -> &LocalLetter { &self.letter }
}

#[derive(Clone, Copy)]
pub(crate) struct Inputs<'a> {
    pub(crate) request: &'a Request,
    pub(crate) source: &'a EvidenceSource,
    pub(crate) facts: &'a [ProfileFact],
}

pub(crate) struct Guard<'a> { _held: PhantomData<&'a ()> }

impl Guard<'_> {
    pub(crate) fn expect(&self, _inputs: Inputs<'_>) -> Result<Expected, Error> { Err(Error::ReviewUnavailable) }
    pub(crate) fn admit(&self, _intent: &Intent, _inputs: Inputs<'_>) -> Result<Proof, Error> { Err(Error::ReviewUnavailable) }
    pub(crate) fn recheck(&self) -> Result<(), Error> { Err(Error::ReviewUnavailable) }
}

pub(crate) fn with_current<T>(
    _config: &Path,
    _root: &Path,
    _action: impl FnOnce(&Guard<'_>) -> Result<T, Error>,
) -> Result<T, Error> { Err(Error::ReviewUnavailable) }

pub(crate) fn with_historical<T>(
    _config: &Path,
    _root: &Path,
    _proof: &Proof,
    _inputs: Inputs<'_>,
    _action: impl FnOnce(&Guard<'_>, &PublicDirection) -> Result<T, Error>,
) -> Result<T, Error> { Err(Error::ReviewUnavailable) }
