//! Versioned local application-letter composition over selected, confirmed evidence.
use super::{FactChoice, NarrativeChoice, RECORD_LIMIT, text, valid_id};
use crate::{campaign::Error, profile_facts::ProfileFact};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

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

impl Language {
    pub(crate) fn from_tag(tag: &str) -> Result<Self, Error> {
        match tag {
            "it" => Ok(Self::Italian),
            "fr-CH" => Ok(Self::SwissFrench),
            _ => Err(Error::ReviewUnavailable),
        }
    }
}

impl Direction<'_> {
    fn applicability(self, language: Language) -> Result<Applicability, Error> {
        match self {
            Self::VerifiedEmpty => Ok(Applicability::VerifiedEmpty),
            Self::Withdrawn => Ok(Applicability::Withdrawn),
            Self::Unconfirmed => Err(Error::ReviewUnavailable),
            Self::Confirmed {
                instruction,
                languages,
            } => {
                // Match the protected store's canonical direction shape. The
                // words are only ever compared with the supported instructions.
                if instruction.trim().is_empty()
                    || instruction.chars().count() > 2000
                    || instruction.chars().any(|c| c.is_control() && c != '\n')
                    || !matches!(
                        languages,
                        [Language::Italian]
                            | [Language::SwissFrench]
                            | [Language::Italian, Language::SwissFrench]
                    )
                {
                    return Err(Error::ReviewUnavailable);
                }
                if !languages.contains(&language) {
                    return Ok(Applicability::LanguageExcluded);
                }
                if matches!(
                    instruction,
                    "Use short sentences."
                        | "Use short sentences"
                        | "Usa frasi brevi."
                        | "Usa frasi brevi"
                        | "Utilisez des phrases courtes."
                        | "Utilisez des phrases courtes"
                ) {
                    Ok(Applicability::Applied)
                } else {
                    Ok(Applicability::UnsupportedDirection)
                }
            }
        }
    }
}

impl FactKind {
    fn from_tag(tag: &str) -> Result<Self, Error> {
        match tag {
            "employment" => Ok(Self::Employment),
            "project" => Ok(Self::Project),
            _ => Err(Error::ReviewUnavailable),
        }
    }
}

fn canonical_identity(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| valid_id(id) && id.to_string() == value)
}

fn valid_source_label(source: &str) -> bool {
    !source.is_empty()
        && source == source.trim()
        && source.chars().count() <= 200
        && !source.chars().any(|c| {
            matches!(c, '\0' | '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}')
        })
}

#[derive(Clone, Copy)]
enum EvidenceContext {
    Employment,
    Project,
    Both,
}

impl EvidenceContext {
    fn italian(self) -> &'static str {
        match self {
            Self::Employment => "in ambito professionale",
            Self::Project => "in ambito progettuale",
            Self::Both => "in ambito professionale e progettuale",
        }
    }

    fn swiss_french(self) -> &'static str {
        match self {
            Self::Employment => "dans un cadre professionnel",
            Self::Project => "dans un cadre de projet",
            Self::Both => "dans des contextes professionnels et de projet",
        }
    }
}

// The generated body introduces the exact role and the applicant's selected
// work. Fact sentences and the literal passage never enter these templates.
// Both styles express the same acts of application, presentation and review.
fn application(language: Language, style: Style, role: &str, single: bool) -> String {
    match language {
        Language::Italian => {
            let (contribution, pronoun) = if single {
                ("un contributo", "lo")
            } else {
                ("alcuni contributi", "li")
            };
            match style {
                Style::Regular => format!(
                    "Vi sottopongo la mia candidatura per la posizione «{role}» e desidero presentarvi {contribution} del mio percorso che ho scelto a sostegno della candidatura."
                ),
                Style::ShortSentences => format!(
                    "Mi candido per la posizione «{role}». Ho scelto {contribution} del mio percorso. Desidero presentar{pronoun} a sostegno della candidatura."
                ),
            }
        }
        Language::SwissFrench => {
            let (contribution, chosen, pronoun) = if single {
                ("une contribution", "choisie", "la")
            } else {
                ("des contributions", "choisies", "les")
            };
            match style {
                Style::Regular => format!(
                    "Je vous adresse ma candidature au poste « {role} » et souhaite vous présenter {contribution} de mon parcours que j’ai {chosen} pour appuyer ma démarche."
                ),
                Style::ShortSentences => format!(
                    "Je postule au poste « {role} ». J’ai choisi {contribution} de mon parcours. Je souhaite vous {pronoun} présenter pour appuyer ma démarche."
                ),
            }
        }
    }
}

fn evidence(
    language: Language,
    style: Style,
    context: EvidenceContext,
    single: bool,
    has_excerpt: bool,
) -> String {
    let (mut passage, excerpt) = match language {
        Language::Italian => {
            let contribution = if single {
                "il contributo selezionato"
            } else {
                "i contributi selezionati"
            };
            let context = context.italian();
            match style {
                Style::Regular => (
                    format!("Per consentirvi di valutare il mio lavoro in relazione alla posizione, riporto {contribution} {context}, conservando le parole con cui ho descritto il mio apporto."),
                    " Aggiungo inoltre l’estratto che ho scelto da un documento, conservandone il testo.",
                ),
                Style::ShortSentences => (
                    format!("Potete valutare il mio lavoro in relazione alla posizione. Riporto {contribution} {context}. Conservo le parole con cui ho descritto il mio apporto."),
                    " Aggiungo l’estratto che ho scelto da un documento. Ne conservo il testo.",
                ),
            }
        }
        Language::SwissFrench => {
            let contribution = if single {
                "la contribution sélectionnée"
            } else {
                "les contributions sélectionnées"
            };
            let context = context.swiss_french();
            match style {
                Style::Regular => (
                    format!("Pour vous permettre d’apprécier mon travail au regard du poste, je reprends {contribution} {context}, en conservant les termes de ma description."),
                    " J’y joins également l’extrait que j’ai choisi dans un document, dont je conserve le texte.",
                ),
                Style::ShortSentences => (
                    format!("Vous pourrez apprécier mon travail au regard du poste. Je reprends {contribution} {context}. Je conserve les termes de ma description."),
                    " J’y joins l’extrait que j’ai choisi dans un document. J’en conserve le texte.",
                ),
            }
        }
    };
    if has_excerpt {
        passage.push_str(excerpt);
    }
    passage
}

/// The caller must first qualify the original vacancy, applicant direction,
/// confirmed fact revisions and literal bytes. This bounded writer rechecks
/// the supplied structure and equality without acquiring or changing authority.
pub(crate) fn compose(
    language: &str,
    role: &str,
    choices: &[FactChoice],
    facts: &[ProfileFact],
    narrative: Option<&NarrativeChoice>,
    direction: Direction<'_>,
) -> Result<LocalLetter, Error> {
    let language = Language::from_tag(language)?;
    let applicability = direction.applicability(language)?;
    let style = match applicability {
        Applicability::Applied => Style::ShortSentences,
        _ => Style::Regular,
    };
    if !text(role, 2000) || facts.is_empty() || facts.len() > 32 || facts.len() != choices.len() {
        return Err(Error::ReviewUnavailable);
    }
    let mut retained = Vec::new();
    if let Some(literal) = narrative {
        if !canonical_identity(&literal.file_version_id)
            || literal.content_digest.len() != 64
            || !literal
                .content_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !text(&literal.excerpt, 2400)
        {
            return Err(Error::ReviewUnavailable);
        }
        retained.push(Passage::Narrative {
            file_version_id: literal.file_version_id.clone(),
            content_digest: literal.content_digest.clone(),
            text: literal.excerpt.clone(),
        });
    }
    let mut seen = HashSet::new();
    let mut employment = false;
    let mut project = false;
    for (choice, fact) in choices.iter().zip(facts) {
        if !seen.insert(&fact.id)
            || !canonical_identity(&fact.id)
            || !canonical_identity(&fact.revision)
            || choice.id != fact.id
            || choice.revision != fact.revision
            || choice.wording != fact.contribution
            || !text(&fact.contribution, 2000)
            || !valid_source_label(&fact.source)
        {
            return Err(Error::ReviewUnavailable);
        }
        let kind = FactKind::from_tag(&fact.kind)?;
        match kind {
            FactKind::Employment => employment = true,
            FactKind::Project => project = true,
        }
        retained.push(Passage::Fact {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
            fact_kind: kind,
            source: fact.source.clone(),
            text: fact.contribution.clone(),
        });
    }
    let context = match (employment, project) {
        (true, false) => EvidenceContext::Employment,
        (false, true) => EvidenceContext::Project,
        (true, true) => EvidenceContext::Both,
        (false, false) => return Err(Error::ReviewUnavailable),
    };
    let single = facts.len() == 1;
    let mut passages = vec![
        Passage::Generated {
            slot: Slot::Application,
            text: application(language, style, role, single),
        },
        Passage::Generated {
            slot: Slot::Evidence,
            text: evidence(language, style, context, single, narrative.is_some()),
        },
    ];
    passages.extend(retained);
    let letter = LocalLetter {
        version: WriterVersion::V1,
        language,
        style,
        applicability,
        role: role.to_owned(),
        passages,
    };
    // The full material store also checks its complete record and exact Word
    // bytes. Reject a local output that on its own exceeds the record budget.
    if serde_json::to_vec(&letter)
        .map_err(|_| Error::StoreUnavailable)?
        .len()
        > RECORD_LIMIT
    {
        return Err(Error::ReviewUnavailable);
    }
    Ok(letter)
}

#[cfg(test)]
mod tests;
