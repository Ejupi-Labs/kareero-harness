use super::{
    Finding,
    official_observation::{OfficialIdentity, OfficialObservation, TextSpan},
};
use crate::profile_facts::{ProfileFact, ProfileField, validate_uuid};
use rules::{Value, clean, intersects, meets_minimum};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

mod rules;
pub(crate) mod semantic;
#[cfg(test)]
mod tests;

pub(crate) use rules::{ClausePattern, ValueKind, bounded_number};

const MAX_CRITERIA: usize = 24;
const MAX_FACTS: usize = 32;
const MAX_PROPOSALS: usize = 24;
const MAX_QUOTE: usize = 800;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FactRef {
    pub id: String,
    pub revision: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Required,
    Preferred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UnknownEvidence {
    Ask,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Metadata {
    Title,
    Organization,
    Location,
}

impl Metadata {
    fn get(self, source: &OfficialObservation) -> Option<&str> {
        match self {
            Self::Title => Some(&source.title),
            Self::Organization => source.organization.as_deref(),
            Self::Location => source.location.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Force {
    Required,
    Preferred,
    Waived,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EmployerClause {
    pub force: Force,
    pub phrase: ClausePattern,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Rule {
    Metadata {
        field: Metadata,
        accepted: String,
        values: ValueKind,
    },
    Offer {
        phrases: Vec<ClausePattern>,
        accepted: String,
        values: ValueKind,
    },
    Employer {
        clauses: Vec<EmployerClause>,
        fact_phrases: Vec<ClausePattern>,
        fact_exhaustive: bool,
        values: ValueKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Criterion {
    pub key: String,
    pub label: String,
    pub mode: Mode,
    pub rule: Rule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Coverage {
    /// An empty list means the entire posting is the requirements section.
    pub headings: Vec<String>,
    pub obligation_markers: Vec<String>,
    pub context_sentences: Vec<String>,
    pub no_requirements_sentences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MatchingPlan {
    pub criteria: Vec<Criterion>,
    pub selected_facts: Vec<FactRef>,
    pub unknown_evidence: UnknownEvidence,
    pub coverage: Coverage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic: Option<semantic::Policy>,
}

fn phrases_valid(phrases: &[ClausePattern]) -> bool {
    (1..=12).contains(&phrases.len()) && phrases.iter().all(|pattern| pattern.valid(true))
}

impl MatchingPlan {
    pub(crate) fn validate(&self) -> bool {
        let unique_keys = self
            .criteria
            .iter()
            .map(|criterion| &criterion.key)
            .collect::<BTreeSet<_>>();
        let unique_facts = self
            .selected_facts
            .iter()
            .map(|fact| &fact.id)
            .collect::<BTreeSet<_>>();
        (1..=MAX_CRITERIA).contains(&self.criteria.len())
            && unique_keys.len() == self.criteria.len()
            && self.selected_facts.len() <= MAX_FACTS
            && unique_facts.len() == self.selected_facts.len()
            && self.selected_facts.iter().all(|fact| {
                validate_uuid(&fact.id, ProfileField::FactId).is_ok()
                    && validate_uuid(&fact.revision, ProfileField::ExpectedRevision).is_ok()
            })
            && self.criteria.iter().all(Criterion::valid)
            && self.coverage.valid()
            && self
                .semantic
                .as_ref()
                .is_none_or(|policy| policy.validate(self))
    }

    fn has_all_facts(&self, facts: &[ProfileFact]) -> bool {
        self.selected_facts.iter().all(|selected| {
            facts
                .iter()
                .any(|fact| selected.id == fact.id && selected.revision == fact.revision)
        })
    }
}

impl Criterion {
    fn valid(&self) -> bool {
        clean(&self.key, 64)
            && self
                .key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && clean(&self.label, 120)
            && match &self.rule {
                Rule::Metadata {
                    accepted, values, ..
                } => {
                    matches!(values, ValueKind::Choice { .. })
                        && values.valid()
                        && values.parse(accepted).is_some()
                }
                Rule::Offer {
                    phrases,
                    accepted,
                    values,
                } => phrases_valid(phrases) && values.valid() && values.parse(accepted).is_some(),
                Rule::Employer {
                    clauses,
                    fact_phrases,
                    values,
                    ..
                } => {
                    (1..=12).contains(&clauses.len())
                        && clauses
                            .iter()
                            .all(|clause| clause.phrase.valid(clause.force != Force::Waived))
                        && phrases_valid(fact_phrases)
                        && values.valid()
                }
            }
    }
}

impl Coverage {
    fn valid(&self) -> bool {
        self.headings.len() <= 12
            && !self.obligation_markers.is_empty()
            && self.obligation_markers.len() <= 16
            && self.context_sentences.len() <= 16
            && self.no_requirements_sentences.len() <= 8
            && self
                .headings
                .iter()
                .chain(&self.obligation_markers)
                .all(|s| clean(s, 100))
            && self
                .context_sentences
                .iter()
                .chain(&self.no_requirements_sentences)
                .all(|s| clean(s, 400))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AssessmentBinding {
    pub campaign_id: Uuid,
    pub revision: i64,
    pub goal_id: Uuid,
    pub operation_id: Uuid,
    pub verification_id: Uuid,
}

/// A local evaluation context is not a search campaign or discovery attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalAssessmentBinding {
    pub goal_id: Uuid,
    pub context_id: Uuid,
    pub context_revision: i64,
    pub operation_id: Uuid,
    pub verification_id: Uuid,
}

pub(crate) trait MatchingBinding {
    fn verification_id(&self) -> Uuid;
}
impl MatchingBinding for AssessmentBinding {
    fn verification_id(&self) -> Uuid {
        self.verification_id
    }
}
impl MatchingBinding for LocalAssessmentBinding {
    fn verification_id(&self) -> Uuid {
        self.verification_id
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Eligible,
    NeedsReview,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Match,
    Gap,
    MissingEvidence,
    MissingObservation,
    ConflictingEvidence,
    UnsupportedEvidence,
    Waived,
    UncoveredRequirements,
    ChangedProfile,
    SemanticInterpretation,
    SemanticReview,
    SemanticEvidenceUnverified,
    UnverifiedPublicationIdentity,
}

impl Reason {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Match => "The confirmed evidence satisfies the criterion.",
            Self::Gap => "The confirmed evidence establishes a gap.",
            Self::MissingEvidence => "Comparable evidence is missing.",
            Self::MissingObservation => "The verified receipt has no saved posting text.",
            Self::ConflictingEvidence => "The available evidence gives conflicting answers.",
            Self::UnsupportedEvidence => {
                "The available wording does not establish a comparable value."
            }
            Self::Waived => "The posting explicitly waives this requirement.",
            Self::UncoveredRequirements => {
                "Part of the employer's requirements remains unresolved."
            }
            Self::ChangedProfile => "A selected profile fact revision is unavailable.",
            Self::SemanticInterpretation => {
                "The configured model proposed a supported interpretation."
            }
            Self::SemanticReview => "The proposed interpretation needs your review.",
            Self::SemanticEvidenceUnverified => {
                "The cited evidence does not establish this condition and comparison."
            }
            Self::UnverifiedPublicationIdentity => {
                "The observed publication has an unverified identity."
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ObservationVersion {
    pub identity: OfficialIdentity,
    pub verification_id: Uuid,
    pub source_url: String,
    pub api_url: String,
    pub observed_at: i64,
    pub response_sha256: String,
    pub content_sha256: String,
    pub text_sha256: String,
    pub title: String,
    pub organization: Option<String>,
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<super::official_observation::EvidenceTransport>,
}

impl From<&OfficialObservation> for ObservationVersion {
    fn from(source: &OfficialObservation) -> Self {
        Self {
            identity: source.identity.clone(),
            verification_id: source.verification_id,
            source_url: source.source_url.clone(),
            api_url: source.api_url.clone(),
            observed_at: source.observed_at,
            response_sha256: source.response_sha256.clone(),
            content_sha256: source.content_sha256.clone(),
            text_sha256: source.text_sha256.clone(),
            title: source.title.clone(),
            organization: source.organization.clone(),
            location: source.location.clone(),
            transport: source.transport,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Citation {
    SourceText {
        verification_id: Uuid,
        text_sha256: String,
        span: TextSpan,
        quote: String,
    },
    SourceField {
        verification_id: Uuid,
        text_sha256: String,
        field: Metadata,
        quote: String,
    },
    Profile {
        fact: FactRef,
        quote: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CriterionFinding {
    pub key: String,
    pub mode: Mode,
    pub reason: Reason,
    pub finding: Finding,
    pub citations: Vec<Citation>,
}

impl CriterionFinding {
    fn new(criterion: &Criterion, mode: Mode, reason: Reason, citations: Vec<Citation>) -> Self {
        let label = &criterion.label;
        let expected = match &criterion.rule {
            Rule::Metadata { accepted, .. } | Rule::Offer { accepted, .. } => accepted.clone(),
            Rule::Employer { .. } => "The advertised qualification".into(),
        };
        let mut finding =
            Finding::unknown(label, expected, &format!("What evidence confirms {label}?"));
        match reason {
            Reason::Match | Reason::Waived => finding.decide(true, reason.text()),
            Reason::Gap => finding.decide(false, reason.text()),
            _ => finding.reason = reason.text().into(),
        }
        if let Some(quote) = citations.iter().find_map(|citation| match citation {
            Citation::SourceText { quote, .. } | Citation::SourceField { quote, .. } => Some(quote),
            Citation::Profile { .. } => None,
        }) {
            finding.origin = "Verified official observation".into();
            finding.quote = Some(quote.clone());
            finding.observed = Some(quote.clone());
        }
        Self {
            key: criterion.key.clone(),
            mode,
            reason,
            finding,
            citations,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Decision<B = AssessmentBinding> {
    pub assessment_id: Uuid,
    pub binding: B,
    pub observation: Option<ObservationVersion>,
    pub plan: MatchingPlan,
    pub status: Status,
    pub rank: u8,
    pub findings: Vec<CriterionFinding>,
    pub holds: Vec<Reason>,
    pub unresolved_citations: Vec<Citation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interpretation: Option<semantic::AttributedProposal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Eligibility {
    pub goal_id: Uuid,
    pub assessment_id: Uuid,
    pub vacancy_source_identity: OfficialIdentity,
    pub observation_revision: ObservationVersion,
    pub selected_facts: Vec<FactRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpretation_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EvaluationError {
    InvalidPlan,
    InvalidObservation,
    RejectedProposal,
}

impl Decision {
    /// The caller loads the active campaign and latest official version inside its native guard.
    pub(crate) fn eligible(
        &self,
        active: &AssessmentBinding,
        expires_at: i64,
        now: i64,
        plan: &MatchingPlan,
        latest: &OfficialObservation,
        facts: &[ProfileFact],
    ) -> Option<Eligibility> {
        if self.status != Status::Eligible
            || &self.binding != active
            || expires_at <= now
            || &self.plan != plan
            || !latest.validate()
            || !latest.has_adoptable_identity()
            || !plan.has_all_facts(facts)
        {
            return None;
        }
        let version = self.observation.as_ref()?;
        if version != &ObservationVersion::from(latest) {
            return None;
        }
        let baseline = evaluate(
            self.assessment_id,
            self.binding.clone(),
            plan,
            Some(latest),
            facts,
            &[],
        )
        .ok()?;
        let current = if let Some(proposal) = &self.interpretation {
            let input = semantic::ReviewInput::new(plan, latest, facts)?;
            if !input.rechecks(proposal, self.assessment_id) {
                return None;
            }
            semantic::merge(baseline, proposal.clone(), plan.semantic.as_ref()?)
        } else {
            baseline
        };
        if current.status != Status::Eligible {
            return None;
        }
        Some(Eligibility {
            goal_id: self.binding.goal_id,
            assessment_id: self.assessment_id,
            vacancy_source_identity: version.identity.clone(),
            observation_revision: version.clone(),
            selected_facts: plan.selected_facts.clone(),
            interpretation_id: self
                .interpretation
                .as_ref()
                .map(|proposal| proposal.operation_id),
        })
    }
}

impl Decision<LocalAssessmentBinding> {
    /// Re-evaluate the exact reviewed local criteria and current official
    /// observation. Local evaluation does not authorize a semantic model.
    pub(crate) fn eligible_local(
        &self,
        active: &LocalAssessmentBinding,
        expires_at: i64,
        now: i64,
        plan: &MatchingPlan,
        latest: &OfficialObservation,
        facts: &[ProfileFact],
    ) -> Option<Eligibility> {
        if self.status != Status::Eligible
            || &self.binding != active
            || expires_at <= now
            || &self.plan != plan
            || self.interpretation.is_some()
            || plan.semantic.is_some()
            || !latest.validate()
            || !latest.has_adoptable_identity()
            || !plan.has_all_facts(facts)
        {
            return None;
        }
        let version = self.observation.as_ref()?;
        if version != &ObservationVersion::from(latest) {
            return None;
        }
        let current = evaluate(
            self.assessment_id,
            self.binding.clone(),
            plan,
            Some(latest),
            facts,
            &[],
        )
        .ok()?;
        if current.status != Status::Eligible {
            return None;
        }
        Some(Eligibility {
            goal_id: self.binding.goal_id,
            assessment_id: self.assessment_id,
            vacancy_source_identity: version.identity.clone(),
            observation_revision: version.clone(),
            selected_facts: plan.selected_facts.clone(),
            interpretation_id: None,
        })
    }
}

struct Sentence<'a> {
    quote: &'a str,
    span: TextSpan,
    in_requirements: bool,
}

fn sentences<'a>(
    source: &'a OfficialObservation,
    coverage: &Coverage,
) -> (Vec<Sentence<'a>>, bool) {
    let mut offset = 0;
    let each_section = coverage.headings.is_empty();
    let mut in_requirements = each_section;
    let mut found = BTreeSet::new();
    let mut repeated = false;
    let mut output = Vec::new();
    for line in source.text.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let start = offset;
        offset += line.len();
        if source.heading_spans.iter().any(|span| span.start == start) {
            if !each_section {
                in_requirements = coverage.headings.iter().any(|heading| heading == text);
                if in_requirements && !found.insert(text) {
                    repeated = true;
                }
            }
            continue;
        }
        let mut begin = 0;
        for (end, mark) in text.char_indices() {
            if matches!(mark, '.' | '?' | '!')
                && text
                    .as_bytes()
                    .get(end + 1)
                    .is_none_or(|next| *next == b' ')
            {
                let end = end + 1;
                push_sentence(&mut output, text, start, begin, end, in_requirements);
                begin = end;
            }
        }
        push_sentence(&mut output, text, start, begin, text.len(), in_requirements);
    }
    (output, each_section || !found.is_empty() && !repeated)
}

fn push_sentence<'a>(
    output: &mut Vec<Sentence<'a>>,
    text: &'a str,
    offset: usize,
    begin: usize,
    end: usize,
    in_requirements: bool,
) {
    let raw = &text[begin..end];
    let quote = raw.trim();
    if !quote.is_empty() {
        let start = offset + begin + raw.len() - raw.trim_start().len();
        output.push(Sentence {
            quote,
            span: TextSpan {
                start,
                end: start + quote.len(),
            },
            in_requirements,
        });
    }
}

impl Sentence<'_> {
    fn cite(&self, source: &OfficialObservation) -> Citation {
        Citation::SourceText {
            verification_id: source.verification_id,
            text_sha256: source.text_sha256.clone(),
            span: self.span,
            quote: self.quote.into(),
        }
    }
}

fn comparison(matches: bool) -> Reason {
    if matches { Reason::Match } else { Reason::Gap }
}

fn match_value(values: &ValueKind, expected: &str, observed: Option<&Value>) -> Reason {
    match (values.parse(expected), observed) {
        (Some(expected), Some(observed)) => comparison(intersects(&expected, observed)),
        _ => Reason::UnsupportedEvidence,
    }
}

fn metadata(
    source: &OfficialObservation,
    criterion: &Criterion,
    field: Metadata,
    expected: &str,
    values: &ValueKind,
) -> CriterionFinding {
    let Some(quote) = field.get(source) else {
        return CriterionFinding::new(
            criterion,
            criterion.mode,
            Reason::MissingEvidence,
            Vec::new(),
        );
    };
    let citation = Citation::SourceField {
        verification_id: source.verification_id,
        text_sha256: source.text_sha256.clone(),
        field,
        quote: quote.into(),
    };
    let outcome = match_value(values, expected, values.parse(quote).as_ref());
    CriterionFinding::new(criterion, criterion.mode, outcome, vec![citation])
}

fn offer(
    source: &OfficialObservation,
    criterion: &Criterion,
    phrases: &[ClausePattern],
    expected: &str,
    values: &ValueKind,
    sentences: &[Sentence<'_>],
) -> CriterionFinding {
    let claims = sentences
        .iter()
        .flat_map(|sentence| {
            phrases.iter().filter_map(move |phrase| {
                let raw = phrase.capture(sentence.quote)?;
                Some((sentence, raw.and_then(|value| values.parse(value))))
            })
        })
        .collect::<Vec<_>>();
    let outcome = match claims.first() {
        None => Reason::MissingEvidence,
        Some((_, None)) => Reason::UnsupportedEvidence,
        Some((_, value)) if claims.iter().any(|(_, other)| other != value) => {
            Reason::ConflictingEvidence
        }
        Some((_, value)) => match_value(values, expected, value.as_ref()),
    };
    let citations = claims
        .iter()
        .take(4)
        .map(|(sentence, _)| sentence.cite(source))
        .collect();
    CriterionFinding::new(criterion, criterion.mode, outcome, citations)
}

#[derive(PartialEq, Eq)]
enum Requirement {
    Waived,
    Value(Force, Value),
    Unsupported(Force),
}

fn requirement(clause: &EmployerClause, values: &ValueKind, sentence: &str) -> Option<Requirement> {
    let captured = clause.phrase.capture(sentence)?;
    Some(match clause.force {
        Force::Waived => Requirement::Waived,
        force => match captured.and_then(|value| values.parse(value)) {
            Some(value) => Requirement::Value(force, value),
            None => Requirement::Unsupported(force),
        },
    })
}

fn fact_citation(fact: &ProfileFact, quote: &str) -> Citation {
    Citation::Profile {
        fact: FactRef {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
        },
        quote: quote.into(),
    }
}

fn compare_facts(
    required: &Value,
    kind: &ValueKind,
    phrases: &[ClausePattern],
    exhaustive: bool,
    facts: &[&ProfileFact],
    uses_line: impl Fn(&ProfileFact, &str) -> bool,
) -> (Reason, Vec<Citation>) {
    let mut answers = Vec::new();
    for fact in facts {
        for line in fact
            .contribution
            .lines()
            .filter(|line| line.len() <= MAX_QUOTE && uses_line(fact, line))
        {
            for phrase in phrases {
                if let Some(raw) = phrase.capture(line) {
                    let value = raw.and_then(|raw| kind.parse(raw));
                    answers.push((value, fact_citation(fact, line)));
                }
            }
        }
    }
    let supported = answers
        .iter()
        .filter_map(|(value, _)| value.as_ref())
        .collect::<Vec<_>>();
    let conflicting = (exhaustive || matches!(kind, ValueKind::Number { .. }))
        && supported
            .first()
            .is_some_and(|first| supported.iter().any(|other| other != first));
    let outcome = if conflicting {
        Reason::ConflictingEvidence
    } else if supported.len() != answers.len() {
        Reason::UnsupportedEvidence
    } else if supported.is_empty() {
        Reason::MissingEvidence
    } else {
        match required {
            Value::Choice(_)
                if supported.iter().any(|known| {
                    matches!(known, Value::Choice(terms) if terms.len() == 1)
                        && intersects(required, known)
                }) =>
            {
                Reason::Match
            }
            Value::Choice(_)
                if exhaustive && supported.iter().all(|known| !intersects(required, known)) =>
            {
                Reason::Gap
            }
            Value::Number { .. } => match meets_minimum(required, supported[0]) {
                Some(true) => Reason::Match,
                Some(false) if exhaustive => Reason::Gap,
                _ => Reason::MissingEvidence,
            },
            Value::Choice(_) => Reason::MissingEvidence,
        }
    };
    if outcome == Reason::Match {
        answers.sort_by_key(|(known, _)| {
            !known.as_ref().is_some_and(|known| match known {
                Value::Choice(terms) => terms.len() == 1 && intersects(required, known),
                Value::Number { .. } => meets_minimum(required, known) == Some(true),
            })
        });
    }
    let citations = answers
        .into_iter()
        .map(|(_, citation)| citation)
        .take(4)
        .collect();
    (outcome, citations)
}

fn employer(
    source: &OfficialObservation,
    criterion: &Criterion,
    sentences: &[Sentence<'_>],
    facts: &[&ProfileFact],
) -> CriterionFinding {
    let Rule::Employer {
        clauses,
        fact_phrases,
        fact_exhaustive,
        values,
    } = &criterion.rule
    else {
        unreachable!("employer rules are selected by evaluate");
    };
    let observed = sentences
        .iter()
        .flat_map(|sentence| {
            clauses.iter().filter_map(move |clause| {
                requirement(clause, values, sentence.quote)
                    .map(|reading| (sentence, reading, clause.force))
            })
        })
        .collect::<Vec<_>>();
    let mut citations = observed
        .iter()
        .take(4)
        .map(|(sentence, _, _)| sentence.cite(source))
        .collect::<Vec<_>>();
    let mode = if criterion.mode == Mode::Required
        || observed
            .iter()
            .any(|(_, _, force)| *force == Force::Required)
    {
        Mode::Required
    } else {
        Mode::Preferred
    };
    let outcome = match observed.first() {
        None => Reason::MissingEvidence,
        Some((_, Requirement::Unsupported(_), _)) => Reason::UnsupportedEvidence,
        Some((_, first, _)) if observed.iter().any(|(_, other, _)| first != other) => {
            Reason::ConflictingEvidence
        }
        Some((_, Requirement::Waived, _)) => Reason::Waived,
        Some((_, Requirement::Value(_, required), _)) => {
            let (outcome, proofs) = compare_facts(
                required,
                values,
                fact_phrases,
                *fact_exhaustive,
                facts,
                |_, _| true,
            );
            citations.extend(proofs);
            outcome
        }
    };
    CriterionFinding::new(criterion, mode, outcome, citations)
}

fn contains_marker(sentence: &str, marker: &str) -> bool {
    let text = sentence.to_lowercase();
    let marker = marker.to_lowercase();
    text.match_indices(&marker).any(|(start, _)| {
        let end = start + marker.len();
        text[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_alphanumeric())
            && text[end..]
                .chars()
                .next()
                .is_none_or(|ch| !ch.is_alphanumeric())
    })
}

fn coverage<'a, 'b>(
    source: &OfficialObservation,
    plan: &MatchingPlan,
    sentences: &'a [Sentence<'b>],
    found_section: bool,
) -> (bool, Vec<&'a Sentence<'b>>) {
    let mut complete = source.text_complete && found_section;
    let mut substantive = false;
    let mut explicitly_empty = false;
    let mut mandatory = false;
    let mut unresolved = Vec::new();
    for sentence in sentences {
        let declared_none = plan
            .coverage
            .no_requirements_sentences
            .iter()
            .any(|line| line == sentence.quote);
        explicitly_empty |= declared_none && sentence.in_requirements;
        if declared_none
            || plan
                .coverage
                .context_sentences
                .iter()
                .any(|line| line == sentence.quote)
        {
            continue;
        }
        let marker = plan
            .coverage
            .obligation_markers
            .iter()
            .any(|marker| contains_marker(sentence.quote, marker));
        let matches = plan
            .criteria
            .iter()
            .map(|criterion| match &criterion.rule {
                Rule::Employer {
                    clauses, values, ..
                } => clauses
                    .iter()
                    .filter_map(|clause| {
                        let claim = requirement(clause, values, sentence.quote)?;
                        if matches!(claim, Requirement::Unsupported(_)) {
                            let value = clause.phrase.capture(sentence.quote).flatten()?;
                            if !clean(value, 200)
                                || plan
                                    .coverage
                                    .obligation_markers
                                    .iter()
                                    .any(|marker| contains_marker(value, marker))
                            {
                                return None;
                            }
                        }
                        Some(claim)
                    })
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .filter(|matches| !matches.is_empty())
            .collect::<Vec<_>>();
        if let [entry] = matches.as_slice()
            && let [reading] = entry.as_slice()
        {
            substantive |= sentence.in_requirements;
            mandatory |= matches!(
                reading,
                Requirement::Value(Force::Required, _) | Requirement::Unsupported(Force::Required)
            );
            continue;
        }
        let known_offer = !marker
            && plan.criteria.iter().any(|criterion| match &criterion.rule {
                Rule::Offer {
                    phrases, values, ..
                } => phrases.iter().any(|phrase| {
                    phrase
                        .capture(sentence.quote)
                        .flatten()
                        .is_some_and(|raw| values.parse(raw).is_some())
                }),
                _ => false,
            });
        if marker || sentence.in_requirements && !known_offer || !matches.is_empty() {
            complete = false;
            unresolved.push(sentence);
        }
    }
    (
        complete && (substantive || explicitly_empty) && !(explicitly_empty && mandatory),
        unresolved,
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ProposedQuote {
    pub verification_id: Uuid,
    pub text_sha256: String,
    pub span: TextSpan,
    pub quote: String,
}

impl ProposedQuote {
    fn validates(&self, source: &OfficialObservation) -> bool {
        self.verification_id == source.verification_id
            && self.text_sha256 == source.text_sha256
            && self.quote.len() <= MAX_QUOTE
            && source.quote(self.span) == Some(self.quote.as_str())
    }

    fn citation(&self) -> Citation {
        Citation::SourceText {
            verification_id: self.verification_id,
            text_sha256: self.text_sha256.clone(),
            span: self.span,
            quote: self.quote.clone(),
        }
    }
}

fn coverage_citations(
    source: &OfficialObservation,
    unresolved: Vec<&Sentence<'_>>,
) -> Vec<Citation> {
    unresolved
        .into_iter()
        .filter(|sentence| sentence.quote.len() <= MAX_QUOTE)
        .take(4)
        .map(|sentence| sentence.cite(source))
        .collect()
}

/// The ordinary evaluator appends visible, distinct proposed quotes after its own coverage
/// citations on a noneligible decision. This projection is only a candidate for verifying the
/// original request digest. Duplication, truncation or an eligible decision can erase input.
pub(crate) fn retained_quote_candidate(
    decision: &Decision,
    source: &OfficialObservation,
) -> Option<Vec<ProposedQuote>> {
    if decision.status == Status::Eligible
        || decision.observation.as_ref() != Some(&ObservationVersion::from(source))
    {
        return None;
    }
    let (sentences, found_section) = sentences(source, &decision.plan.coverage);
    let (_, unresolved) = coverage(source, &decision.plan, &sentences, found_section);
    let generated = coverage_citations(source, unresolved);
    let tail = decision
        .unresolved_citations
        .strip_prefix(generated.as_slice())?;
    if tail.is_empty() || decision.unresolved_citations.len() > 8 {
        return None;
    }
    tail.iter()
        .map(|citation| {
            let Citation::SourceText {
                verification_id,
                text_sha256,
                span,
                quote,
            } = citation
            else {
                return None;
            };
            let proposal = ProposedQuote {
                verification_id: *verification_id,
                text_sha256: text_sha256.clone(),
                span: *span,
                quote: quote.clone(),
            };
            proposal.validates(source).then_some(proposal)
        })
        .collect()
}

pub(crate) fn evaluate<B: MatchingBinding>(
    assessment_id: Uuid,
    binding: B,
    plan: &MatchingPlan,
    observation: Option<&OfficialObservation>,
    facts: &[ProfileFact],
    proposals: &[ProposedQuote],
) -> Result<Decision<B>, EvaluationError> {
    if !plan.validate() {
        return Err(EvaluationError::InvalidPlan);
    }
    if observation.is_some_and(|source| {
        source.verification_id != binding.verification_id() || !source.validate()
    }) {
        return Err(EvaluationError::InvalidObservation);
    }
    if proposals.len() > MAX_PROPOSALS
        || proposals
            .iter()
            .any(|proposal| observation.is_none_or(|source| !proposal.validates(source)))
    {
        return Err(EvaluationError::RejectedProposal);
    }
    let mut holds = Vec::new();
    if observation.is_some_and(|source| !source.has_adoptable_identity()) {
        holds.push(Reason::UnverifiedPublicationIdentity);
    }
    if !plan.has_all_facts(facts) {
        holds.push(Reason::ChangedProfile);
    }
    let (findings, mut unresolved_citations) = if let Some(source) = observation {
        let selected = facts
            .iter()
            .filter(|fact| {
                plan.selected_facts
                    .iter()
                    .any(|selected| fact.id == selected.id && fact.revision == selected.revision)
            })
            .collect::<Vec<_>>();
        let (sentences, found_section) = sentences(source, &plan.coverage);
        let (complete, unresolved) = coverage(source, plan, &sentences, found_section);
        let unresolved = coverage_citations(source, unresolved);
        if !complete {
            holds.push(Reason::UncoveredRequirements);
        }
        let mut findings = plan
            .criteria
            .iter()
            .map(|criterion| match &criterion.rule {
                Rule::Metadata {
                    field,
                    accepted,
                    values,
                } => metadata(source, criterion, *field, accepted, values),
                Rule::Offer {
                    phrases,
                    accepted,
                    values,
                } => offer(source, criterion, phrases, accepted, values, &sentences),
                Rule::Employer { .. } => employer(source, criterion, &sentences, &selected),
            })
            .collect::<Vec<_>>();
        if source.transport.is_some() {
            for item in &mut findings {
                if item.finding.quote.is_some() {
                    item.finding.origin = "Observed in the paired browser".into();
                }
            }
        }
        (findings, unresolved)
    } else {
        holds.push(Reason::MissingObservation);
        let findings = plan
            .criteria
            .iter()
            .map(|criterion| {
                CriterionFinding::new(
                    criterion,
                    criterion.mode,
                    Reason::MissingObservation,
                    Vec::new(),
                )
            })
            .collect();
        (findings, Vec::new())
    };
    let required = || {
        findings
            .iter()
            .filter(|finding| finding.mode == Mode::Required)
    };
    let status = if required().any(|finding| finding.reason == Reason::Gap) {
        Status::Skipped
    } else if !holds.is_empty()
        || required().any(|finding| !matches!(finding.reason, Reason::Match | Reason::Waived))
    {
        match plan.unknown_evidence {
            UnknownEvidence::Ask => Status::NeedsReview,
            UnknownEvidence::Skip => Status::Skipped,
        }
    } else {
        Status::Eligible
    };
    let rank = if status == Status::Eligible {
        findings
            .iter()
            .filter(|finding| finding.mode == Mode::Preferred && finding.reason == Reason::Match)
            .count() as u8
    } else {
        for proposal in proposals {
            let citation = proposal.citation();
            if unresolved_citations.len() < 8 && !unresolved_citations.contains(&citation) {
                unresolved_citations.push(citation);
            }
        }
        0
    };
    Ok(Decision {
        assessment_id,
        binding,
        observation: observation.map(ObservationVersion::from),
        plan: plan.clone(),
        status,
        rank,
        findings,
        holds,
        unresolved_citations,
        interpretation: None,
    })
}
