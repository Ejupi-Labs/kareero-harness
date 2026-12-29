//! Pure bounded comparison of followed companies under a single saved goal.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod wire;
pub(crate) use wire::{Change, Date};
use wire::{Direction, SourceInput};
use wire::{line, official_url, public_url, quotation};

#[cfg(test)]
mod tests;

pub(crate) const MAX_EVENT_BYTES: usize = 65_536;
const MAX_GOAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_EVENTS: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Invalid;
type Result<T> = std::result::Result<T, Invalid>;

fn require(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or(Invalid)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum OfficialOutcome {
    Confirmed,
    Unchanged,
    Changed,
    Unavailable,
    WrongPublisher,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct OfficialEvidence {
    pub observation: Uuid,
    pub digest: [u8; 32],
    pub publisher: String,
    pub excerpt: String,
    pub final_url: String,
    pub observed_at: i64,
    pub publisher_date: Option<String>,
    pub outcome: OfficialOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CompanyEvidence {
    pub association: Uuid,
    pub company: Uuid,
    pub follow_request: Uuid,
    pub label: String,
    pub authority_url: String,
    pub official: Option<OfficialEvidence>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Association {
    association: Uuid,
    company: Uuid,
    follow_request: Uuid,
}

impl From<&CompanyEvidence> for Association {
    fn from(value: &CompanyEvidence) -> Self {
        Self {
            association: value.association,
            company: value.company,
            follow_request: value.follow_request,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OfficialKey {
    observation: Uuid,
    digest: [u8; 32],
    observed_at: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FrozenOfficial {
    key: OfficialKey,
    outcome: OfficialOutcome,
}

impl FrozenOfficial {
    fn eligible(&self) -> bool {
        matches!(
            self.outcome,
            OfficialOutcome::Confirmed | OfficialOutcome::Unchanged
        )
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FrozenCompany {
    owner: Association,
    official: Option<FrozenOfficial>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Passage {
    pub description: String,
    pub source_type: String,
    pub url: String,
    pub quote: String,
    pub accessed: Date,
    pub published: Option<String>,
    pub team: Option<String>,
}

fn official_identity_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max_bytes && !value.chars().any(char::is_control)
}

impl Passage {
    fn valid(&self, today: Date, official: bool) -> bool {
        let citation = if official {
            official_identity_text(&self.description, 256)
                && official_url(&self.url)
                && self.quote.len() <= 16_384
                && !self.quote.trim().is_empty()
                && !self.quote.contains('\0')
                && self
                    .published
                    .as_deref()
                    .is_none_or(|value| official_identity_text(value, 128))
        } else {
            line(&self.description, 160)
                && public_url(&self.url)
                && quotation(&self.quote)
                && self
                    .published
                    .as_deref()
                    .is_none_or(|value| Date::parse(value).is_ok_and(|date| date <= self.accessed))
        };
        citation
            && line(&self.source_type, 80)
            && self.accessed <= today
            && self.team.as_deref().is_none_or(|team| line(team, 80))
    }
}

impl OfficialEvidence {
    fn frozen(&self) -> FrozenOfficial {
        FrozenOfficial {
            key: OfficialKey {
                observation: self.observation,
                digest: self.digest,
                observed_at: self.observed_at,
            },
            outcome: self.outcome,
        }
    }

    fn passage(&self) -> Result<Passage> {
        Ok(Passage {
            description: self.publisher.clone(),
            source_type: "Official company evidence".into(),
            url: self.final_url.clone(),
            quote: self.excerpt.clone(),
            accessed: Date::at(self.observed_at)?,
            published: self.publisher_date.clone(),
            team: None,
        })
    }

    pub(crate) fn project(&self) -> Result<OfficialView> {
        Ok(OfficialView {
            passage: self.passage()?,
            outcome: self.outcome,
            observed_at: self.observed_at,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OfficialView {
    pub passage: Passage,
    pub outcome: OfficialOutcome,
    pub observed_at: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Criterion {
    pub id: Uuid,
    pub text: String,
    pub team: Option<String>,
    pub importance: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Judgment {
    id: Uuid,
    criterion: Uuid,
    direction: Direction,
    #[serde(with = "stored_passage")]
    passage: Passage,
    official: Option<OfficialKey>,
    at: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Resolved {
    Criteria {
        criteria: Vec<Criterion>,
    },
    Add {
        judgment: Judgment,
    },
    Correct {
        predecessor: Uuid,
        judgment: Judgment,
    },
    Withdraw {
        predecessor: Uuid,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Event {
    format: u8,
    goal: Uuid,
    request: Uuid,
    at: i64,
    owner: Association,
    criteria_head: u32,
    company_head: u32,
    change: Resolved,
    #[serde(with = "frozen_wire")]
    frozen: Vec<FrozenCompany>,
}

impl Event {
    pub(crate) fn decode(raw: &[u8]) -> Result<Self> {
        require(raw.len() <= MAX_EVENT_BYTES)?;
        let event: Self = serde_json::from_slice(raw).map_err(|_| Invalid)?;
        require(serde_json::to_vec(&event).map_err(|_| Invalid)? == raw)?;
        Ok(event)
    }
    pub(crate) fn goal(&self) -> Uuid {
        self.goal
    }
    pub(crate) fn request(&self) -> Uuid {
        self.request
    }
    pub(crate) fn at(&self) -> i64 {
        self.at
    }
    pub(crate) fn association(&self) -> Option<Uuid> {
        (!matches!(self.change, Resolved::Criteria { .. })).then_some(self.owner.association)
    }
    pub(crate) fn owner_association(&self) -> Uuid {
        self.owner.association
    }

    pub(crate) fn verify_associations(
        &self,
        mut current: impl FnMut(Uuid, Uuid, Uuid) -> bool,
    ) -> Result<()> {
        require(
            self.frozen.iter().any(|row| row.owner == self.owner)
                && self.frozen.iter().all(|row| {
                    current(
                        row.owner.association,
                        row.owner.company,
                        row.owner.follow_request,
                    )
                }),
        )
    }

    pub(crate) fn verify_sources(
        &self,
        mut lookup: impl FnMut(Uuid, Uuid, Uuid, Uuid) -> Option<OfficialEvidence>,
    ) -> Result<()> {
        let cited = match &self.change {
            Resolved::Add { judgment } | Resolved::Correct { judgment, .. }
                if judgment.official.is_some() =>
            {
                Some(judgment)
            }
            _ => None,
        };
        let mut verified_citation = cited.is_none();
        for row in &self.frozen {
            if let Some(frozen) = &row.official {
                let owner = &row.owner;
                let evidence = lookup(
                    owner.association,
                    owner.company,
                    owner.follow_request,
                    frozen.key.observation,
                )
                .ok_or(Invalid)?;
                require(evidence.frozen().key == frozen.key)?;
                if *owner == self.owner
                    && let Some(judgment) = cited
                {
                    require(
                        judgment.official.as_ref() == Some(&frozen.key)
                            && judgment.passage == evidence.passage()?,
                    )?;
                    verified_citation = true;
                }
            }
        }
        require(verified_citation)
    }

    pub(crate) fn expected_heads(&self) -> (u32, u32) {
        (self.criteria_head, self.company_head)
    }
}

pub(crate) struct Draft {
    pub association: Uuid,
    pub request: Uuid,
    pub at: i64,
    pub today: Date,
    pub change: Change,
    pub first_save: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comparison {
    pub label: String,
    pub authority_url: String,
    pub attention: Option<i16>,
    pub components: Components,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Assessment {
    pub criteria_revision: u32,
    pub criteria_effective_at: Option<i64>,
    pub evidence_revision: u32,
    pub components: Components,
    pub attention: Option<i16>,
    pub criteria: Vec<CriterionResult>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Components {
    pub favorable: u16,
    pub contrary: u16,
    pub conflicting: u16,
    pub unknown: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Outcome {
    Favorable,
    Contrary,
    Conflicting,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum JudgmentStatus {
    Active,
    OfficialUnavailable,
    CriterionReplaced,
    Corrected,
    Withdrawn,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JudgmentView {
    pub id: Uuid,
    pub criterion: Uuid,
    pub direction: Direction,
    pub passage: Passage,
    pub official: bool,
    pub at: i64,
    pub status: JudgmentStatus,
    pub status_at: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CriterionResult {
    pub criterion: Criterion,
    pub outcome: Outcome,
    pub judgments: Vec<JudgmentView>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum HistoryKind {
    Criteria,
    Add,
    Correct,
    Withdraw,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryEntry {
    pub position: u32,
    pub at: i64,
    pub kind: HistoryKind,
    pub assessment: Assessment,
    pub evidence: Vec<JudgmentView>,
}

pub(crate) struct Preview {
    pub event: Event,
    pub assessment: Assessment,
    pub comparison: Vec<Comparison>,
    pub first_save: bool,
}

#[derive(Clone)]
struct StoredJudgment {
    judgment: Judgment,
    ended: Option<(JudgmentStatus, i64)>,
}

#[derive(Clone, Default)]
struct State {
    criteria: Vec<Criterion>,
    used: BTreeSet<Uuid>,
    owners: BTreeMap<Uuid, Association>,
    criteria_revision: u32,
    criteria_effective_at: Option<i64>,
    retired_criteria: BTreeMap<Uuid, i64>,
    judgment_index: BTreeMap<(Uuid, Uuid), usize>,
    evidence_revisions: BTreeMap<Uuid, u32>,
    judgments: BTreeMap<Uuid, Vec<StoredJudgment>>,
}

#[derive(Clone)]
pub(crate) struct GoalHistory {
    goal: Uuid,
    events: Vec<Event>,
    requests: BTreeSet<Uuid>,
    bytes: usize,
    state: State,
}

fn fold(value: &str) -> String {
    value
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn valid_criteria(criteria: &[Criterion]) -> bool {
    let mut ids = BTreeSet::new();
    let mut text = BTreeSet::new();
    criteria.len() <= 12
        && criteria.iter().all(|criterion| {
            !criterion.id.is_nil()
                && ids.insert(criterion.id)
                && line(&criterion.text, 160)
                && criterion.team.as_deref().is_none_or(|team| line(team, 80))
                && (1..=3).contains(&criterion.importance)
                && text.insert((criterion.team.as_deref().map(fold), fold(&criterion.text)))
        })
}

fn freeze(companies: &[CompanyEvidence], now: i64) -> Result<Vec<FrozenCompany>> {
    require(companies.len() <= 200)?;
    let mut result = Vec::with_capacity(companies.len());
    let mut seen = BTreeSet::new();
    for company in companies {
        let owner = Association::from(company);
        require(
            !owner.association.is_nil()
                && !owner.company.is_nil()
                && !owner.follow_request.is_nil()
                && seen.insert(owner.association)
                && official_identity_text(&company.label, 544)
                && official_url(&company.authority_url),
        )?;
        let official = company
            .official
            .as_ref()
            .map(|record| {
                require(!record.observation.is_nil() && record.observed_at <= now)?;
                if record.frozen().eligible() {
                    require(record.passage()?.valid(Date::at(now)?, true))?;
                }
                Ok::<_, Invalid>(record.frozen())
            })
            .transpose()?;
        result.push(FrozenCompany { owner, official });
    }
    Ok(result)
}

impl State {
    fn head(&self, association: Uuid) -> u32 {
        self.evidence_revisions
            .get(&association)
            .copied()
            .unwrap_or_default()
    }

    fn criterion(&self, id: Uuid) -> Result<&Criterion> {
        self.criteria
            .iter()
            .find(|criterion| criterion.id == id)
            .ok_or(Invalid)
    }

    fn active(&self, association: Uuid, id: Uuid) -> Result<&Judgment> {
        let index = *self.judgment_index.get(&(association, id)).ok_or(Invalid)?;
        let row = self
            .judgments
            .get(&association)
            .and_then(|rows| rows.get(index))
            .ok_or(Invalid)?;
        require(row.ended.is_none())?;
        self.criterion(row.judgment.criterion)?;
        Ok(&row.judgment)
    }

    fn validate(&self, event: &Event) -> Result<()> {
        let now = Date::at(event.at)?;
        require(
            event.criteria_head == self.criteria_revision
                && event.company_head == self.head(event.owner.association),
        )?;
        let mut keys = BTreeSet::new();
        for company in &event.frozen {
            let association = &company.owner;
            require(
                !association.association.is_nil()
                    && !association.company.is_nil()
                    && !association.follow_request.is_nil()
                    && keys.insert(association.association)
                    && self
                        .owners
                        .get(&association.association)
                        .is_none_or(|owner| owner == association),
            )?;
            if let Some(record) = &company.official {
                require(!record.key.observation.is_nil() && record.key.observed_at <= event.at)?;
            }
        }
        let company = event
            .frozen
            .iter()
            .find(|company| company.owner == event.owner)
            .ok_or(Invalid)?;
        let validate_judgment = |judgment: &Judgment| -> Result<()> {
            let criterion = self.criterion(judgment.criterion)?;
            require(
                judgment.id == event.request
                    && judgment.at == event.at
                    && judgment.passage.valid(now, judgment.official.is_some())
                    && judgment.passage.team == criterion.team,
            )?;
            if let Some(key) = &judgment.official {
                require(
                    criterion.team.is_none()
                        && company
                            .official
                            .as_ref()
                            .is_some_and(|record| record.eligible() && &record.key == key)
                        && judgment.passage.accessed == Date::at(key.observed_at)?
                        && judgment.passage.source_type == "Official company evidence",
                )?;
            }
            Ok(())
        };
        match &event.change {
            Resolved::Criteria { criteria } => {
                require(valid_criteria(criteria) && *criteria != self.criteria)?;
                for next in criteria {
                    if self.used.contains(&next.id) {
                        let current = self.criterion(next.id)?;
                        require(current.text == next.text && current.team == next.team)?;
                    }
                }
            }
            Resolved::Add { judgment } => validate_judgment(judgment)?,
            Resolved::Correct {
                predecessor,
                judgment,
            } => {
                require(
                    self.active(event.owner.association, *predecessor)?
                        .criterion
                        == judgment.criterion,
                )?;
                validate_judgment(judgment)?;
            }
            Resolved::Withdraw { predecessor } => {
                self.active(event.owner.association, *predecessor)?;
            }
        }
        Ok(())
    }

    fn apply(&mut self, event: &Event) {
        for company in &event.frozen {
            self.owners
                .entry(company.owner.association)
                .or_insert_with(|| company.owner.clone());
        }
        let association = event.owner.association;
        match &event.change {
            Resolved::Criteria { criteria } => {
                self.criteria_revision += 1;
                self.criteria_effective_at = Some(event.at);
                let current: BTreeSet<_> = criteria.iter().map(|criterion| criterion.id).collect();
                for prior in &self.criteria {
                    if !current.contains(&prior.id) {
                        self.retired_criteria.insert(prior.id, event.at);
                    }
                }
                self.used.extend(current);
                self.criteria.clone_from(criteria);
            }
            other => {
                *self.evidence_revisions.entry(association).or_default() += 1;
                let rows = self.judgments.entry(association).or_default();
                if let Resolved::Correct { predecessor, .. } | Resolved::Withdraw { predecessor } =
                    other
                {
                    let status = if matches!(other, Resolved::Correct { .. }) {
                        JudgmentStatus::Corrected
                    } else {
                        JudgmentStatus::Withdrawn
                    };
                    if let Some(index) = self.judgment_index.get(&(association, *predecessor)) {
                        rows[*index].ended = Some((status, event.at));
                    }
                }
                if let Resolved::Add { judgment } | Resolved::Correct { judgment, .. } = other {
                    self.judgment_index
                        .insert((association, judgment.id), rows.len());
                    rows.push(StoredJudgment {
                        judgment: judgment.clone(),
                        ended: None,
                    });
                }
            }
        }
    }

    fn evidence(&self, company: &FrozenCompany) -> Vec<JudgmentView> {
        self.judgments
            .get(&company.owner.association)
            .into_iter()
            .flatten()
            .map(|row| {
                let judgment = &row.judgment;
                let (status, status_at) = if let Some((status, at)) = row.ended {
                    (status, Some(at))
                } else if let Some(at) = self.retired_criteria.get(&judgment.criterion) {
                    (JudgmentStatus::CriterionReplaced, Some(*at))
                } else if judgment.official.as_ref().is_some_and(|key| {
                    company
                        .official
                        .as_ref()
                        .is_none_or(|current| &current.key != key || !current.eligible())
                }) {
                    (JudgmentStatus::OfficialUnavailable, None)
                } else {
                    (JudgmentStatus::Active, None)
                };
                JudgmentView {
                    id: judgment.id,
                    criterion: judgment.criterion,
                    direction: judgment.direction,
                    passage: judgment.passage.clone(),
                    official: judgment.official.is_some(),
                    at: judgment.at,
                    status,
                    status_at,
                }
            })
            .collect()
    }

    fn assess(&self, company: &FrozenCompany, evidence: &[JudgmentView]) -> Assessment {
        let mut components = Components::default();
        let mut assessed = false;
        let criteria = self
            .criteria
            .iter()
            .map(|criterion| {
                let judgments: Vec<_> = evidence
                    .iter()
                    .filter(|row| row.criterion == criterion.id)
                    .cloned()
                    .collect();
                let supports = judgments.iter().any(|row| {
                    row.status == JudgmentStatus::Active && row.direction == Direction::Supports
                });
                let opposes = judgments.iter().any(|row| {
                    row.status == JudgmentStatus::Active && row.direction == Direction::Opposes
                });
                assessed |= supports || opposes;
                let (outcome, total) = match (supports, opposes) {
                    (true, false) => (Outcome::Favorable, &mut components.favorable),
                    (false, true) => (Outcome::Contrary, &mut components.contrary),
                    (true, true) => (Outcome::Conflicting, &mut components.conflicting),
                    (false, false) => (Outcome::Unknown, &mut components.unknown),
                };
                *total += u16::from(criterion.importance);
                CriterionResult {
                    criterion: criterion.clone(),
                    outcome,
                    judgments,
                }
            })
            .collect();
        let attention = assessed.then(|| components.favorable as i16 - components.contrary as i16);
        Assessment {
            criteria_revision: self.criteria_revision,
            criteria_effective_at: self.criteria_effective_at,
            evidence_revision: self.head(company.owner.association),
            components,
            attention,
            criteria,
        }
    }
}

impl GoalHistory {
    pub(crate) fn replay(goal: Uuid, events: &[Event]) -> Result<Self> {
        require(!goal.is_nil() && events.len() <= MAX_EVENTS)?;
        let mut history = Self {
            goal,
            events: Vec::new(),
            requests: BTreeSet::new(),
            bytes: 0,
            state: State::default(),
        };
        for event in events {
            history.apply(event.clone())?;
        }
        Ok(history)
    }

    fn qualify(&self, event: &Event) -> Result<usize> {
        require(
            event.format == 1
                && event.goal == self.goal
                && !event.request.is_nil()
                && !self.requests.contains(&event.request)
                && self.events.len() < MAX_EVENTS
                && self
                    .events
                    .last()
                    .is_none_or(|previous| event.at >= previous.at)
                && event.frozen.len() <= 200,
        )?;
        let size = serde_json::to_vec(event).map_err(|_| Invalid)?.len();
        require(size <= MAX_EVENT_BYTES && self.bytes + size <= MAX_GOAL_BYTES)?;
        self.state.validate(event)?;
        Ok(size)
    }

    pub(crate) fn apply(&mut self, event: Event) -> Result<()> {
        let bytes = self.qualify(&event)?;
        self.state.apply(&event);
        self.bytes += bytes;
        self.requests.insert(event.request);
        self.events.push(event);
        Ok(())
    }

    pub(crate) fn check(&self, request: Uuid) -> Option<&Event> {
        self.events.iter().find(|event| event.request == request)
    }

    pub(crate) fn heads(&self, association: Uuid) -> (u32, u32) {
        (self.state.criteria_revision, self.state.head(association))
    }

    pub(crate) fn validate_review(
        &self,
        event: &Event,
        companies: &[CompanyEvidence],
    ) -> Result<()> {
        require(event.frozen == freeze(companies, event.at)?)?;
        self.qualify(event)?;
        if let Resolved::Add { judgment } | Resolved::Correct { judgment, .. } = &event.change
            && let Some(key) = &judgment.official
        {
            let company = companies
                .iter()
                .find(|company| Association::from(*company) == event.owner)
                .ok_or(Invalid)?;
            let source = company.official.as_ref().ok_or(Invalid)?;
            require(&source.frozen().key == key && judgment.passage == source.passage()?)?;
        }
        Ok(())
    }

    pub(crate) fn preview(&self, draft: Draft, companies: &[CompanyEvidence]) -> Result<Preview> {
        let Draft {
            association,
            request,
            at,
            today,
            change,
            first_save,
        } = draft;
        require(today == Date::at(at)?)?;
        let company = companies
            .iter()
            .find(|company| company.association == association)
            .ok_or(Invalid)?;
        let (criteria_head, company_head) = self.heads(association);
        let judgment = |criterion, direction, source| -> Result<Judgment> {
            let (passage, official) = match source {
                SourceInput::Official => {
                    let record = company.official.as_ref().ok_or(Invalid)?;
                    require(record.frozen().eligible())?;
                    (record.passage()?, Some(record.frozen().key))
                }
                SourceInput::Personal {
                    description,
                    source_type,
                    url,
                    quote,
                    accessed,
                    published,
                    team,
                } => (
                    Passage {
                        description,
                        source_type,
                        url,
                        quote,
                        accessed,
                        published: published.map(Date::text),
                        team,
                    },
                    None,
                ),
            };
            Ok(Judgment {
                id: request,
                criterion,
                direction,
                passage,
                official,
                at,
            })
        };
        let resolved = match change {
            Change::Criteria { criteria } => {
                require(criteria.len() <= 12)?;
                let criteria = criteria
                    .into_iter()
                    .map(|edit| {
                        let id = match edit.id {
                            Some(existing) => {
                                let old = self.state.criterion(existing)?;
                                if old.text == edit.text && old.team == edit.team {
                                    existing
                                } else {
                                    Uuid::new_v4()
                                }
                            }
                            None => Uuid::new_v4(),
                        };
                        Ok(Criterion {
                            id,
                            text: edit.text,
                            team: edit.team,
                            importance: edit.importance,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                Resolved::Criteria { criteria }
            }
            Change::Add {
                criterion,
                direction,
                source,
            } => Resolved::Add {
                judgment: judgment(criterion, direction, source)?,
            },
            Change::Correct {
                judgment: predecessor,
                direction,
                source,
            } => {
                let prior = self.state.active(association, predecessor)?;
                Resolved::Correct {
                    predecessor,
                    judgment: judgment(prior.criterion, direction, source)?,
                }
            }
            Change::Withdraw {
                judgment: predecessor,
            } => Resolved::Withdraw { predecessor },
        };
        let frozen = freeze(companies, at)?;
        let event = Event {
            format: 1,
            goal: self.goal,
            request,
            at,
            owner: Association::from(company),
            criteria_head,
            company_head,
            change: resolved,
            frozen,
        };
        self.validate_review(&event, companies)?;
        let mut proposed = self.state.clone();
        proposed.apply(&event);
        let assessment = assess_association(&proposed, association, &event.frozen)?;
        let comparison = compare(&proposed, companies, &event.frozen)?;
        Ok(Preview {
            event,
            assessment,
            comparison,
            first_save,
        })
    }

    pub(crate) fn assessment(
        &self,
        association: Uuid,
        companies: &[CompanyEvidence],
        now: i64,
    ) -> Result<Assessment> {
        assess_association(&self.state, association, &freeze(companies, now)?)
    }

    pub(crate) fn comparison(
        &self,
        companies: &[CompanyEvidence],
        now: i64,
    ) -> Result<Vec<Comparison>> {
        compare(&self.state, companies, &freeze(companies, now)?)
    }

    #[cfg(test)]
    pub(crate) fn historical(&self, association: Uuid, request: Uuid) -> Result<Assessment> {
        let index = self
            .events
            .iter()
            .position(|event| event.request == request)
            .ok_or(Invalid)?;
        let history = Self::replay(self.goal, &self.events[..=index])?;
        assess_association(&history.state, association, &self.events[index].frozen)
    }

    pub(crate) fn history(
        &self,
        association: Uuid,
        after: u32,
    ) -> Result<(Vec<HistoryEntry>, Option<u32>)> {
        require(!association.is_nil() && after as usize <= self.events.len())?;
        let mut state = State::default();
        let mut history = Vec::new();
        for (index, event) in self.events.iter().enumerate() {
            state.apply(event);
            let position = (index + 1) as u32;
            if position <= after {
                continue;
            }
            let kind = match &event.change {
                Resolved::Criteria { .. } => HistoryKind::Criteria,
                _ if event.owner.association != association => continue,
                Resolved::Add { .. } => HistoryKind::Add,
                Resolved::Correct { .. } => HistoryKind::Correct,
                Resolved::Withdraw { .. } => HistoryKind::Withdraw,
            };
            let fallback = FrozenCompany {
                owner: self
                    .state
                    .owners
                    .get(&association)
                    .cloned()
                    .unwrap_or(Association {
                        association,
                        company: Uuid::nil(),
                        follow_request: Uuid::nil(),
                    }),
                official: None,
            };
            let company = event
                .frozen
                .iter()
                .find(|row| row.owner.association == association)
                .unwrap_or(&fallback);
            if history.len() == 8 {
                let next = history.last().map(|entry: &HistoryEntry| entry.position);
                return Ok((history, next));
            }
            let evidence = state.evidence(company);
            let assessment = state.assess(company, &evidence);
            history.push(HistoryEntry {
                position,
                at: event.at,
                kind,
                assessment,
                evidence,
            });
        }
        Ok((history, None))
    }
}

fn assess_association(
    state: &State,
    association: Uuid,
    companies: &[FrozenCompany],
) -> Result<Assessment> {
    let company = companies
        .iter()
        .find(|row| row.owner.association == association)
        .ok_or(Invalid)?;
    require(
        state
            .owners
            .get(&association)
            .is_none_or(|owner| owner == &company.owner),
    )?;
    Ok(state.assess(company, &state.evidence(company)))
}

fn compare(
    state: &State,
    companies: &[CompanyEvidence],
    frozen: &[FrozenCompany],
) -> Result<Vec<Comparison>> {
    let mut list = companies
        .iter()
        .map(|company| {
            let assessment = assess_association(state, company.association, frozen)?;
            Ok(Comparison {
                label: company.label.clone(),
                authority_url: company.authority_url.clone(),
                attention: assessment.attention,
                components: assessment.components,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    list.sort_by_key(|row| std::cmp::Reverse(row.attention));
    Ok(list)
}

mod frozen_wire {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    use serde::{Deserializer, Serializer, de::Error};

    const WIDTH: usize = 105;
    const MAX: usize = 200;

    pub(super) fn serialize<S: Serializer>(
        companies: &[FrozenCompany],
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let mut bytes = Vec::with_capacity(companies.len() * WIDTH);
        for row in companies {
            bytes.extend(row.owner.association.as_bytes());
            bytes.extend(row.owner.company.as_bytes());
            bytes.extend(row.owner.follow_request.as_bytes());
            if let Some(record) = &row.official {
                bytes.push(match record.outcome {
                    OfficialOutcome::Confirmed => 1,
                    OfficialOutcome::Unchanged => 2,
                    OfficialOutcome::Changed => 3,
                    OfficialOutcome::Unavailable => 4,
                    OfficialOutcome::WrongPublisher => 5,
                });
                bytes.extend(record.key.observation.as_bytes());
                bytes.extend(record.key.digest);
                bytes.extend(record.key.observed_at.to_be_bytes());
            } else {
                bytes.extend([0; 57]);
            }
        }
        serializer.serialize_str(&STANDARD_NO_PAD.encode(bytes))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Vec<FrozenCompany>, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        let invalid = || D::Error::custom("invalid frozen company block");
        if encoded.len() > (WIDTH * MAX * 4).div_ceil(3) {
            return Err(invalid());
        }
        let bytes = STANDARD_NO_PAD.decode(encoded).map_err(|_| invalid())?;
        if bytes.len() > WIDTH * MAX || !bytes.len().is_multiple_of(WIDTH) {
            return Err(invalid());
        }
        bytes
            .chunks_exact(WIDTH)
            .map(|row| {
                let uuid =
                    |start: usize| Uuid::from_slice(&row[start..start + 16]).map_err(|_| invalid());
                let owner = Association {
                    association: uuid(0)?,
                    company: uuid(16)?,
                    follow_request: uuid(32)?,
                };
                let outcome = match row[48] {
                    0 if row[49..].iter().all(|byte| *byte == 0) => {
                        return Ok(FrozenCompany {
                            owner,
                            official: None,
                        });
                    }
                    1 => OfficialOutcome::Confirmed,
                    2 => OfficialOutcome::Unchanged,
                    3 => OfficialOutcome::Changed,
                    4 => OfficialOutcome::Unavailable,
                    5 => OfficialOutcome::WrongPublisher,
                    _ => return Err(invalid()),
                };
                let key = OfficialKey {
                    observation: uuid(49)?,
                    digest: row[65..97].try_into().map_err(|_| invalid())?,
                    observed_at: i64::from_be_bytes(
                        row[97..105].try_into().map_err(|_| invalid())?,
                    ),
                };
                Ok(FrozenCompany {
                    owner,
                    official: Some(FrozenOfficial { key, outcome }),
                })
            })
            .collect()
    }
}

mod stored_passage {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
    use serde::{Deserializer, Serializer, de::Error};

    pub(super) fn serialize<S: Serializer>(
        passage: &Passage,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        let mut stored = passage.clone();
        stored.quote = STANDARD_NO_PAD.encode(&passage.quote);
        stored.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Passage, D::Error> {
        let mut stored = Passage::deserialize(deserializer)?;
        let invalid = || D::Error::custom("invalid stored quotation");
        if stored.quote.len() > (16_384usize * 4).div_ceil(3) {
            return Err(invalid());
        }
        let quote = STANDARD_NO_PAD
            .decode(stored.quote)
            .map_err(|_| invalid())?;
        if quote.len() > 16_384 {
            return Err(invalid());
        }
        stored.quote = String::from_utf8(quote).map_err(|_| invalid())?;
        Ok(stored)
    }
}
