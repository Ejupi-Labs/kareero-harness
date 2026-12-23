//! Versioned local application-letter composition over selected, confirmed evidence.
use super::{FactChoice, NarrativeChoice};
use crate::{campaign::Error, profile_facts::ProfileFact};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Language {
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "fr-CH")]
    SwissFrench,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Direction<'a> {
    VerifiedEmpty,
    Withdrawn,
    Confirmed {
        instruction: &'a str,
        languages: &'a [Language],
    },
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WriterVersion {
    V1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Style {
    Regular,
    ShortSentences,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Applicability {
    VerifiedEmpty,
    Withdrawn,
    LanguageExcluded,
    UnsupportedDirection,
    Applied,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Slot {
    Application,
    Evidence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FactKind {
    Employment,
    Project,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Passage {
    Generated {
        slot: Slot,
        text: String,
    },
    Fact {
        id: String,
        revision: String,
        fact_kind: FactKind,
        source: String,
        text: String,
    },
    Narrative {
        file_version_id: String,
        content_digest: String,
        text: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalLetter {
    pub(crate) version: WriterVersion,
    pub(crate) language: Language,
    pub(crate) style: Style,
    pub(crate) applicability: Applicability,
    pub(crate) role: String,
    pub(crate) passages: Vec<Passage>,
}

pub(crate) fn compose(
    _language: &str,
    _role: &str,
    _choices: &[FactChoice],
    _facts: &[ProfileFact],
    _narrative: Option<&NarrativeChoice>,
    _direction: Direction<'_>,
) -> Result<LocalLetter, Error> {
    Err(Error::ReviewUnavailable)
}

#[cfg(test)]
mod tests;
