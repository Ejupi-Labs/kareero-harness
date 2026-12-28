//! Versioned local application-letter composition over selected, confirmed evidence.
use super::{FactChoice, NarrativeChoice, RECORD_LIMIT, text, valid_id};
use crate::{campaign::Error, profile_facts::ProfileFact};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

mod complete_letter;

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
    #[cfg(test)]
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WriterVersion {
    V1,
    V2,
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
pub(crate) enum Segment {
    Generated {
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

impl Segment {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Generated { text } | Self::Fact { text, .. } | Self::Narrative { text, .. } => {
                text
            }
        }
    }
}

/// The two body slots have stable identities. Within the evidence slot every
/// local introduction is immediately followed by its one attributed source.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BodyPassage {
    pub(crate) slot: Slot,
    pub(crate) segments: Vec<Segment>,
}

impl BodyPassage {
    /// A derived reading of the body, without another stored copy of any source.
    #[cfg(test)]
    pub(crate) fn rendered_text(&self) -> String {
        self.segments
            .iter()
            .map(Segment::text)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalLetter {
    pub(crate) version: WriterVersion,
    pub(crate) language: Language,
    pub(crate) style: Style,
    pub(crate) applicability: Applicability,
    pub(crate) role: String,
    pub(crate) passages: [BodyPassage; 2],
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
    pub(crate) fn applicability(self, language: Language) -> Result<Applicability, Error> {
        match self {
            Self::VerifiedEmpty => Ok(Applicability::VerifiedEmpty),
            Self::Withdrawn => Ok(Applicability::Withdrawn),
            #[cfg(test)]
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
        && !source
            .chars()
            .any(|c| matches!(c, '\0' | '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}'))
}

impl FactKind {
    fn italian(self) -> &'static str {
        match self {
            Self::Employment => "attività professionale",
            Self::Project => "attività progettuale",
        }
    }

    fn swiss_french(self) -> &'static str {
        match self {
            Self::Employment => "activité professionnelle",
            Self::Project => "travail de projet",
        }
    }
}

// Composition connects the exact words to the application, without judging
// their relevance or claiming that the applicant originally authored them.
fn application(language: Language, style: Style, role: &str) -> String {
    match (language, style) {
        (Language::Italian, Style::Regular) => format!(
            "Vi sottopongo la mia candidatura per la posizione «{role}», affinché possiate prendere in esame il mio percorso e le attività che presento in questa lettera."
        ),
        (Language::Italian, Style::ShortSentences) => format!(
            "Mi candido per la posizione «{role}». Vi presento il mio percorso e le mie attività. Vi invito a esaminarli."
        ),
        (Language::SwissFrench, Style::Regular) => format!(
            "Je vous adresse ma candidature au poste « {role} » afin de soumettre à votre appréciation mon parcours et les activités dont je rends compte dans cette lettre."
        ),
        (Language::SwissFrench, Style::ShortSentences) => format!(
            "Je postule au poste « {role} ». Je vous présente mon parcours et mes activités. Je vous invite à les examiner."
        ),
    }
}

// Each contribution is part of the evidence body itself. Introductions express
// its confirmed kind, not an inferred skill, role, language or qualification.
fn contribution_introduction(
    language: Language,
    style: Style,
    role: &str,
    kind: FactKind,
    previous: Option<FactKind>,
) -> String {
    match language {
        Language::Italian => {
            let context = kind.italian();
            match (style, previous) {
                (Style::Regular, None) => format!(
                    "Per la posizione «{role}», vi propongo di valutare questo contributo, riguardante la mia {context}:"
                ),
                (Style::ShortSentences, None) => format!(
                    "Per «{role}», ecco un contributo da valutare. Riguarda la mia {context}:"
                ),
                (Style::Regular, Some(previous)) if previous == kind => format!(
                    "Vi sottopongo anche un altro contributo della mia {context}, che potete valutare insieme al precedente per questa candidatura:"
                ),
                (Style::Regular, Some(_)) => format!(
                    "A sostegno della stessa candidatura, vi sottopongo inoltre un contributo della mia {context}, da valutare insieme al precedente:"
                ),
                (Style::ShortSentences, Some(previous)) if previous == kind => format!(
                    "Per questa candidatura vi sottopongo un altro contributo. Riguarda la mia {context}. Potete valutarlo insieme al precedente:"
                ),
                (Style::ShortSentences, Some(_)) => format!(
                    "Per la stessa candidatura vi sottopongo anche questo contributo. Riguarda la mia {context}. Potete valutarlo insieme al precedente:"
                ),
            }
        }
        Language::SwissFrench => {
            let context = kind.swiss_french();
            match (style, previous) {
                (Style::Regular, None) => format!(
                    "Pour l’examen de ma candidature au poste « {role} », je vous soumets une contribution issue de mon {context} :"
                ),
                (Style::ShortSentences, None) => format!(
                    "Pour « {role} », voici une contribution à examiner. Elle relève de mon {context} :"
                ),
                (Style::Regular, Some(previous)) if previous == kind => format!(
                    "Je vous soumets également une autre contribution issue de mon {context}, à examiner avec la précédente pour cette candidature :"
                ),
                (Style::Regular, Some(_)) => format!(
                    "À l’appui de la même candidature, je vous soumets aussi une contribution issue de mon {context}, à examiner avec la précédente :"
                ),
                (Style::ShortSentences, Some(previous)) if previous == kind => format!(
                    "Voici une autre contribution pour cette candidature. Elle relève de mon {context}. Vous pouvez l’apprécier avec la précédente :"
                ),
                (Style::ShortSentences, Some(_)) => format!(
                    "Pour cette même candidature, je vous soumets aussi une contribution. Elle relève de mon {context}. Vous pouvez l’examiner avec la précédente :"
                ),
            }
        }
    }
}

fn literal_introduction(language: Language, style: Style) -> String {
    match (language, style) {
        (Language::Italian, Style::Regular) => "Per completare questi elementi, sottopongo alla vostra valutazione anche un passaggio della documentazione:",
        (Language::Italian, Style::ShortSentences) => "Aggiungo un passaggio della documentazione. Potete valutarlo insieme agli altri elementi:",
        (Language::SwissFrench, Style::Regular) => "Pour compléter ces éléments, je joins un passage de la documentation à l’examen de ma candidature :",
        (Language::SwissFrench, Style::ShortSentences) => "Voici aussi un passage de la documentation. Vous pouvez l’examiner avec les autres éléments :",
    }.into()
}

/// The caller must first qualify the original vacancy, applicant direction,
/// confirmed fact revisions and literal bytes. This bounded writer rechecks
/// the supplied structure and equality without acquiring or changing authority.
pub(crate) fn compose_version(
    version: WriterVersion,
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
    if let Some(literal) = narrative
        && (!canonical_identity(&literal.file_version_id)
            || literal.content_digest.len() != 64
            || !literal
                .content_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !text(&literal.excerpt, 2400))
    {
        return Err(Error::ReviewUnavailable);
    }
    let mut evidence = Vec::new();
    let mut seen = HashSet::new();
    let mut previous = None;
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
        evidence.push(Segment::Generated {
            text: match version {
                WriterVersion::V1 => {
                    contribution_introduction(language, style, role, kind, previous)
                }
                WriterVersion::V2 => {
                    complete_letter::contribution_introduction(language, style, kind, previous)
                }
            },
        });
        evidence.push(Segment::Fact {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
            fact_kind: kind,
            source: fact.source.clone(),
            text: fact.contribution.clone(),
        });
        previous = Some(kind);
    }
    if let Some(literal) = narrative {
        evidence.push(Segment::Generated {
            text: match version {
                WriterVersion::V1 => literal_introduction(language, style),
                WriterVersion::V2 => complete_letter::literal_introduction(language, style),
            },
        });
        evidence.push(Segment::Narrative {
            file_version_id: literal.file_version_id.clone(),
            content_digest: literal.content_digest.clone(),
            text: literal.excerpt.clone(),
        });
    }
    let application_segments = match version {
        WriterVersion::V1 => vec![Segment::Generated {
            text: application(language, style, role),
        }],
        WriterVersion::V2 => {
            evidence.push(Segment::Generated {
                text: complete_letter::closing(language).into(),
            });
            vec![
                Segment::Generated {
                    text: complete_letter::greeting(language).into(),
                },
                Segment::Generated {
                    text: complete_letter::application(language, style, role),
                },
            ]
        }
    };
    let passages = [
        BodyPassage {
            slot: Slot::Application,
            segments: application_segments,
        },
        BodyPassage {
            slot: Slot::Evidence,
            segments: evidence,
        },
    ];
    let paragraph_count = role.split('\n').count()
        + passages
            .iter()
            .flat_map(|passage| &passage.segments)
            .map(|segment| segment.text().split('\n').count())
            .sum::<usize>();
    // Include the original role heading and every retained line, even blank
    // lines, in the existing material paragraph budget.
    if paragraph_count > 64 {
        return Err(Error::ReviewUnavailable);
    }
    let letter = LocalLetter {
        version,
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
pub(crate) fn compose(
    language: &str,
    role: &str,
    choices: &[FactChoice],
    facts: &[ProfileFact],
    narrative: Option<&NarrativeChoice>,
    direction: Direction<'_>,
) -> Result<LocalLetter, Error> {
    compose_version(
        WriterVersion::V1,
        language,
        role,
        choices,
        facts,
        narrative,
        direction,
    )
}

#[cfg(test)]
mod tests;
