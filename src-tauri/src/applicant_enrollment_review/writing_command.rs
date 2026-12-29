//! Versioned application handoff for a single current applicant's writing
//! direction. The caller supplies only correlation and the reviewed change.
use super::{ApplicantSetupReviews, owner::WritingVisit};
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        HeldWritingOwner, PendingWritingOwner, WritingAccess,
        writing_store::{
            self, DirectionAction, DirectionContent, DirectionIntent, DirectionRevision,
            DirectionRevisionState, MissingStorage, PendingWritingStore, ReleasedWritingStore,
            WritingStoreObservation, WritingStorePoint, WritingStoreRequest, WritingStoreSnapshot,
            WritingStoreState,
        },
    },
    take_lock_contention,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{path::Path, sync::Arc};
use uuid::Uuid;

const VERSION: u8 = 1;
const MAX_WORDING_SCALARS: usize = 2000;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
struct WritingId(Uuid);

impl WritingId {
    fn parse(text: &str) -> Option<Self> {
        if text.len() != 36 {
            return None;
        }
        let id = Uuid::parse_str(text).ok()?;
        (!id.is_nil() && id.hyphenated().to_string() == text).then_some(Self(id))
    }
}

impl<'de> Deserialize<'de> for WritingId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("invalid writing identity"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Ordinal(u64);

impl Ordinal {
    fn parse(text: &str) -> Option<Self> {
        if text.is_empty()
            || text.len() > 20
            || text.starts_with('0')
            || !text.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        Some(Self(text.parse().ok()?))
    }
}

impl Serialize for Ordinal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for Ordinal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("invalid writing ordinal"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WritingAttempt {
    id: WritingId,
    sequence: Ordinal,
}

impl WritingAttempt {
    pub(crate) fn sequence(self) -> u64 {
        self.sequence.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RevisionReference {
    direction: WritingId,
    ordinal: Ordinal,
}

impl RevisionReference {
    fn from_revision(revision: &DirectionRevision) -> Self {
        Self {
            direction: WritingId(revision.direction),
            ordinal: Ordinal(revision.revision),
        }
    }
}

impl Serialize for RevisionReference {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{}:{}", self.direction.0, self.ordinal.0))
    }
}

impl<'de> Deserialize<'de> for RevisionReference {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let parse = || {
            let (direction, ordinal) = text.split_once(':')?;
            Some(Self {
                direction: WritingId::parse(direction)?,
                ordinal: Ordinal::parse(ordinal)?,
            })
        };
        parse().ok_or_else(|| D::Error::custom("invalid writing reference"))
    }
}

// Unlike an ordinary optional serde field, the nullable base must be present
// even at genesis. Missing and explicitly null are different wire requests.
fn required_base<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<RevisionReference>, D::Error> {
    Option::deserialize(deserializer)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum WritingLanguage {
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "fr-CH")]
    SwissFrench,
}

impl WritingLanguage {
    fn name(self) -> &'static str {
        match self {
            Self::Italian => "it",
            Self::SwissFrench => "fr-CH",
        }
    }

    fn from_name(name: &str) -> Result<Self, Unconfirmed> {
        match name {
            "it" => Ok(Self::Italian),
            "fr-CH" => Ok(Self::SwissFrench),
            _ => Err(Unconfirmed),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChangeAction {
    Create,
    Revise,
    Withdraw,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WritingChange {
    operation: WritingId,
    action: ChangeAction,
    #[serde(deserialize_with = "required_base")]
    base: Option<RevisionReference>,
    text: String,
    languages: Vec<WritingLanguage>,
}

fn valid_content(text: &str, languages: &[WritingLanguage]) -> bool {
    use WritingLanguage::{Italian, SwissFrench};
    !text.trim().is_empty()
        && text.chars().count() <= MAX_WORDING_SCALARS
        && !text
            .chars()
            .any(|character| character.is_control() && character != '\n')
        && matches!(
            languages,
            [Italian] | [SwissFrench] | [Italian, SwissFrench]
        )
}

impl WritingChange {
    fn valid(&self) -> bool {
        let valid_base = match (self.action, self.base) {
            (ChangeAction::Create, None) => true,
            (ChangeAction::Revise | ChangeAction::Withdraw, Some(base)) => {
                // Native revisions use SQLite's positive signed range. Keep
                // their exact decimal spelling on the wire and refuse an
                // operation that has no representable native successor.
                base.ordinal.0 < i64::MAX as u64
            }
            _ => false,
        };
        valid_base && valid_content(&self.text, &self.languages)
    }

    fn content(&self) -> DirectionContent {
        DirectionContent {
            wording: self.text.clone(),
            languages: self
                .languages
                .iter()
                .map(|language| language.name().to_owned())
                .collect(),
        }
    }

    // The entire original history is qualified under this same held writing
    // directory. A stale but exact historical base can produce a conflict;
    // an invented direction or incorrect withdrawal cannot create an intent.
    fn native_intent(&self, history: &History<'_>) -> Result<DirectionIntent, Unconfirmed> {
        let (expected_base, action) = match (self.action, self.base) {
            (ChangeAction::Create, None) => (0, DirectionAction::Save(self.content())),
            (ChangeAction::Revise, Some(reference)) => {
                let base = history.exact(reference)?;
                let action = match base.state {
                    DirectionRevisionState::Confirmed => DirectionAction::Revise {
                        direction: base.direction,
                        content: self.content(),
                    },
                    DirectionRevisionState::Withdrawn => DirectionAction::Save(self.content()),
                };
                (base.revision, action)
            }
            (ChangeAction::Withdraw, Some(reference)) => {
                let base = history.exact(reference)?;
                if base.state != DirectionRevisionState::Confirmed
                    || base.content.as_ref() != Some(&self.content())
                {
                    return Err(Unconfirmed);
                }
                (
                    base.revision,
                    DirectionAction::Withdraw {
                        direction: base.direction,
                    },
                )
            }
            _ => return Err(Unconfirmed),
        };
        Ok(DirectionIntent {
            operation: self.operation.0,
            expected_base,
            action,
        })
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum CommandAction {
    Document,
    Open,
    SetUp,
    FinishSave,
    Current,
    Source,
    Commit,
    Check,
    RetireAttempt,
    RetireVisit,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum CommandTarget {
    Document {},
    Open {
        document: WritingId,
        attempt: WritingAttempt,
    },
    SetUp {
        document: WritingId,
        attempt: WritingAttempt,
    },
    FinishSave {
        document: WritingId,
        attempt: WritingAttempt,
    },
    Current {
        document: WritingId,
        visit: WritingId,
    },
    Source {
        document: WritingId,
        visit: WritingId,
        revision: RevisionReference,
    },
    Commit {
        document: WritingId,
        visit: WritingId,
        change: WritingChange,
    },
    Check {
        document: WritingId,
        visit: WritingId,
        change: WritingChange,
    },
    RetireAttempt {
        document: WritingId,
        attempt: WritingAttempt,
    },
    RetireVisit {
        document: WritingId,
        visit: WritingId,
    },
}

impl CommandTarget {
    fn change(&self) -> Option<&WritingChange> {
        match self {
            Self::Commit { change, .. } | Self::Check { change, .. } => Some(change),
            _ => None,
        }
    }

    fn correlation(&self) -> (CommandAction, ReplyCorrelation) {
        match *self {
            Self::Document {} => (CommandAction::Document, ReplyCorrelation::None {}),
            Self::Open { document, attempt } => (
                CommandAction::Open,
                ReplyCorrelation::Attempt { document, attempt },
            ),
            Self::SetUp { document, attempt } => (
                CommandAction::SetUp,
                ReplyCorrelation::Attempt { document, attempt },
            ),
            Self::FinishSave { document, attempt } => (
                CommandAction::FinishSave,
                ReplyCorrelation::Attempt { document, attempt },
            ),
            Self::Current { document, visit } => (
                CommandAction::Current,
                ReplyCorrelation::Visit { document, visit },
            ),
            Self::Source {
                document, visit, ..
            } => (
                CommandAction::Source,
                ReplyCorrelation::Visit { document, visit },
            ),
            Self::Commit {
                document, visit, ..
            } => (
                CommandAction::Commit,
                ReplyCorrelation::Visit { document, visit },
            ),
            Self::Check {
                document, visit, ..
            } => (
                CommandAction::Check,
                ReplyCorrelation::Visit { document, visit },
            ),
            Self::RetireAttempt { document, attempt } => (
                CommandAction::RetireAttempt,
                ReplyCorrelation::Attempt { document, attempt },
            ),
            Self::RetireVisit { document, visit } => (
                CommandAction::RetireVisit,
                ReplyCorrelation::Visit { document, visit },
            ),
        }
    }

    fn valid(&self, request: WritingId) -> bool {
        let (_, correlation) = self.correlation();
        let valid_correlation = match correlation {
            ReplyCorrelation::None {} => true,
            ReplyCorrelation::Attempt { document, attempt } => {
                request != document && request != attempt.id
            }
            ReplyCorrelation::Visit { document, visit } => request != document && request != visit,
        };
        if !valid_correlation {
            return false;
        }
        if let Some(change) = self.change() {
            return self.visit().is_some_and(|(document, visit)| {
                change.operation != request
                    && change.operation.0 != document
                    && change.operation.0 != visit
                    && change.valid()
            });
        }
        match self {
            Self::Source { revision, .. } => revision.ordinal.0 <= i64::MAX as u64,
            _ => true,
        }
    }

    fn visit(&self) -> Option<(Uuid, Uuid)> {
        match *self {
            Self::Current { document, visit }
            | Self::Source {
                document, visit, ..
            }
            | Self::Commit {
                document, visit, ..
            }
            | Self::Check {
                document, visit, ..
            } => Some((document.0, visit.0)),
            _ => None,
        }
    }

    fn access(&self) -> WritingAccess {
        if matches!(
            self,
            Self::Commit { .. } | Self::SetUp { .. } | Self::FinishSave { .. }
        ) {
            WritingAccess::Write
        } else {
            WritingAccess::Read
        }
    }

    /// Only opening, setup and finishing explain a store that did not open. The
    /// two actions answer only a refusal: anything else is an unconfirmed attempt.
    fn missing_storage(&self, held: &HeldWritingOwner<'_>) -> Option<MissingStorage> {
        let opening = matches!(self, Self::Open { .. });
        if !opening && !matches!(self, Self::SetUp { .. } | Self::FinishSave { .. }) {
            return None;
        }
        writing_store::missing_storage(held)
            .ok()
            .filter(|found| opening || *found == MissingStorage::Refused)
    }

    fn prepare(
        &self,
        held: &HeldWritingOwner<'_>,
        mut observe: impl FnMut(WritingStorePoint) -> Result<(), Unconfirmed>,
    ) -> Result<PendingWritingStore, Unconfirmed> {
        let request = match self {
            Self::Open { .. } | Self::Current { .. } => WritingStoreRequest::Open,
            Self::SetUp { .. } => WritingStoreRequest::SetUp,
            Self::FinishSave { .. } => WritingStoreRequest::Finish,
            Self::Source { revision, .. } => WritingStoreRequest::Source {
                direction: revision.direction.0,
                revision: revision.ordinal.0,
            },
            Self::Commit { change, .. } | Self::Check { change, .. } => {
                // Both the preflight and the action retain this very same
                // account/registry/writing hold. No renderer snapshot can
                // qualify a direction or supply a withdrawal predecessor.
                let original =
                    writing_store::prepare(held, WritingStoreRequest::Open, &mut observe)?
                        .release(held)?
                        .outcome()?;
                let history = History(&original.snapshot);
                history.snapshot()?;
                let intent = change.native_intent(&history)?;
                if matches!(self, Self::Commit { .. }) {
                    WritingStoreRequest::Commit(intent)
                } else {
                    WritingStoreRequest::CheckIntent(intent)
                }
            }
            _ => return Err(Unconfirmed),
        };
        writing_store::prepare(held, request, &mut observe)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct WritingCommandInput {
    version: u8,
    request_id: WritingId,
    target: CommandTarget,
}

impl WritingCommandInput {
    fn valid(&self) -> bool {
        self.version == VERSION && self.target.valid(self.request_id)
    }

    fn unavailable(&self) -> ReplyOutcome {
        ReplyOutcome::Unavailable {
            change: self.target.change().cloned(),
        }
    }

    fn reply(self, outcome: ReplyOutcome) -> WritingCommandReply {
        let (action, correlation) = self.target.correlation();
        WritingCommandReply {
            version: VERSION,
            request_id: self.request_id,
            action,
            correlation,
            outcome: Box::new(outcome),
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum ReplyCorrelation {
    None {},
    Attempt {
        document: WritingId,
        attempt: WritingAttempt,
    },
    Visit {
        document: WritingId,
        visit: WritingId,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum RevisionState {
    Current,
    Withdrawn,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireRevisionReference {
    id: RevisionReference,
    state: RevisionState,
    languages: Vec<WritingLanguage>,
    confirmed_at: String,
}

#[derive(Serialize)]
struct WireRevision {
    #[serde(flatten)]
    reference: WireRevisionReference,
    text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WireSnapshot {
    current: Option<WireRevision>,
    previous: Vec<WireRevisionReference>,
    pending: Option<WritingChange>,
    recent_change: Option<WritingChange>,
}

#[derive(Serialize)]
struct WireReceipt {
    change: WritingChange,
    revision: WireRevision,
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum AvailableReply {
    Document {
        document: WritingId,
    },
    Open {
        visit: WritingId,
        applicant_label: String,
        snapshot: WireSnapshot,
    },
    Current {
        snapshot: WireSnapshot,
    },
    Source {
        revision: WireRevision,
    },
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ReplyOutcome {
    Available {
        #[serde(flatten)]
        data: AvailableReply,
    },
    Unavailable {
        #[serde(skip_serializing_if = "Option::is_none")]
        change: Option<WritingChange>,
    },
    /// Another operation holds the storage. Nothing was read or changed.
    Busy {
        #[serde(skip_serializing_if = "Option::is_none")]
        change: Option<WritingChange>,
    },
    Retired,
    /// Explicit setup can create the missing store.
    NotSetUp,
    /// Explicit finishing can complete a save that stopped.
    Interrupted,
    /// Existing storage cannot be used and was left unchanged.
    Refused,
    Settled {
        receipt: WireReceipt,
        snapshot: WireSnapshot,
    },
    Conflict {
        change: WritingChange,
    },
    Unconfirmed {
        change: WritingChange,
    },
    NotFound {
        change: WritingChange,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WritingCommandReply {
    version: u8,
    request_id: WritingId,
    action: CommandAction,
    #[serde(flatten)]
    correlation: ReplyCorrelation,
    #[serde(flatten)]
    outcome: Box<ReplyOutcome>,
}

// The native ledger is verified, contiguous and newest-first in its
// observation. Resolve all references against that same immutable history.
struct History<'a>(&'a WritingStoreSnapshot);

impl<'a> History<'a> {
    fn revision(&self, ordinal: u64) -> Result<&'a DirectionRevision, Unconfirmed> {
        let head = self.0.current.as_ref().ok_or(Unconfirmed)?;
        let distance = usize::try_from(head.revision.checked_sub(ordinal).ok_or(Unconfirmed)?)
            .map_err(|_| Unconfirmed)?;
        let revision = if distance == 0 {
            head
        } else {
            self.0.previous.get(distance - 1).ok_or(Unconfirmed)?
        };
        (revision.revision == ordinal && ordinal > 0)
            .then_some(revision)
            .ok_or(Unconfirmed)
    }

    fn exact(&self, reference: RevisionReference) -> Result<&'a DirectionRevision, Unconfirmed> {
        let revision = self.revision(reference.ordinal.0)?;
        (revision.direction == reference.direction.0)
            .then_some(revision)
            .ok_or(Unconfirmed)
    }

    fn confirmed(
        &self,
        ordinal: u64,
        direction: Uuid,
    ) -> Result<&'a DirectionRevision, Unconfirmed> {
        let revision = self.revision(ordinal)?;
        (revision.state == DirectionRevisionState::Confirmed && revision.direction == direction)
            .then_some(revision)
            .ok_or(Unconfirmed)
    }

    fn content(
        &self,
        revision: &'a DirectionRevision,
    ) -> Result<&'a DirectionContent, Unconfirmed> {
        let source = match revision.state {
            DirectionRevisionState::Confirmed => revision,
            DirectionRevisionState::Withdrawn => {
                if revision.content.is_some()
                    || revision.predecessor.checked_add(1) != Some(revision.revision)
                {
                    return Err(Unconfirmed);
                }
                self.confirmed(revision.predecessor, revision.direction)?
            }
        };
        source.content.as_ref().ok_or(Unconfirmed)
    }

    fn wire_content(content: &DirectionContent) -> Result<Vec<WritingLanguage>, Unconfirmed> {
        let languages = content
            .languages
            .iter()
            .map(|language| WritingLanguage::from_name(language))
            .collect::<Result<Vec<_>, _>>()?;
        valid_content(&content.wording, &languages)
            .then_some(languages)
            .ok_or(Unconfirmed)
    }

    fn reference(
        &self,
        revision: &'a DirectionRevision,
    ) -> Result<WireRevisionReference, Unconfirmed> {
        let languages = Self::wire_content(self.content(revision)?)?;
        let confirmed_at = time::OffsetDateTime::from_unix_timestamp(revision.confirmed_at)
            .map_err(|_| Unconfirmed)?
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|_| Unconfirmed)?;
        let state = match revision.state {
            DirectionRevisionState::Confirmed => RevisionState::Current,
            DirectionRevisionState::Withdrawn => RevisionState::Withdrawn,
        };
        Ok(WireRevisionReference {
            id: RevisionReference::from_revision(revision),
            state,
            languages,
            confirmed_at,
        })
    }

    fn wire_revision(&self, revision: &'a DirectionRevision) -> Result<WireRevision, Unconfirmed> {
        Ok(WireRevision {
            reference: self.reference(revision)?,
            text: self.content(revision)?.wording.clone(),
        })
    }

    fn change(&self, intent: &DirectionIntent) -> Result<WritingChange, Unconfirmed> {
        let (action, base, content) = match &intent.action {
            DirectionAction::Save(content) if intent.expected_base == 0 => {
                (ChangeAction::Create, None, content)
            }
            DirectionAction::Save(content) => {
                let base = self.revision(intent.expected_base)?;
                if base.state != DirectionRevisionState::Withdrawn {
                    return Err(Unconfirmed);
                }
                (ChangeAction::Revise, Some(base), content)
            }
            DirectionAction::Revise { direction, content } => {
                let base = self.confirmed(intent.expected_base, *direction)?;
                (ChangeAction::Revise, Some(base), content)
            }
            DirectionAction::Withdraw { direction } => {
                let base = self.confirmed(intent.expected_base, *direction)?;
                (ChangeAction::Withdraw, Some(base), self.content(base)?)
            }
        };
        let change = WritingChange {
            operation: WritingId(intent.operation),
            action,
            base: base.map(RevisionReference::from_revision),
            text: content.wording.clone(),
            languages: Self::wire_content(content)?,
        };
        // The reconstructed original must round-trip to the exact native
        // intent, including the distinction between Revise and Add.
        if !change.valid() || change.native_intent(self)? != *intent {
            return Err(Unconfirmed);
        }
        Ok(change)
    }

    fn snapshot(&self) -> Result<WireSnapshot, Unconfirmed> {
        let snapshot = self.0;
        if snapshot.pending.is_some() && snapshot.recent_change.is_some() {
            return Err(Unconfirmed);
        }
        if snapshot.current.is_none()
            && (!snapshot.previous.is_empty() || snapshot.recent_change.is_some())
        {
            return Err(Unconfirmed);
        }
        Ok(WireSnapshot {
            current: snapshot
                .current
                .as_ref()
                .map(|revision| self.wire_revision(revision))
                .transpose()?,
            previous: snapshot
                .previous
                .iter()
                .map(|revision| self.reference(revision))
                .collect::<Result<_, _>>()?,
            pending: snapshot
                .pending
                .as_ref()
                .map(|intent| self.change(intent))
                .transpose()?,
            recent_change: snapshot
                .recent_change
                .as_ref()
                .map(|intent| self.change(intent))
                .transpose()?,
        })
    }

    fn operation_outcome(
        &self,
        outcome: &WritingStoreState,
        requested: &WritingChange,
        check: bool,
        snapshot: WireSnapshot,
    ) -> Result<ReplyOutcome, Unconfirmed> {
        let response = match outcome {
            WritingStoreState::OperationUnconfirmed if check => ReplyOutcome::NotFound {
                change: requested.clone(),
            },
            WritingStoreState::Pending { intent, current }
            | WritingStoreState::Conflict { intent, current } => {
                if self.change(intent)? != *requested || current != &self.0.current {
                    return Err(Unconfirmed);
                }
                if matches!(outcome, WritingStoreState::Pending { .. }) {
                    if self.0.pending.as_ref() != Some(intent) {
                        return Err(Unconfirmed);
                    }
                    ReplyOutcome::Unconfirmed {
                        change: requested.clone(),
                    }
                } else {
                    ReplyOutcome::Conflict {
                        change: requested.clone(),
                    }
                }
            }
            WritingStoreState::Settled { receipt, current } => {
                let change = self.change(&receipt.intent)?;
                let revision = self.exact(RevisionReference::from_revision(&receipt.revision))?;
                if change != *requested
                    || self.0.current.as_ref() != Some(current)
                    || revision != &receipt.revision
                    || revision.operation != receipt.intent.operation
                    || revision.predecessor != receipt.intent.expected_base
                    || revision.predecessor.checked_add(1) != Some(revision.revision)
                    || self
                        .0
                        .pending
                        .as_ref()
                        .is_some_and(|pending| pending.operation == change.operation.0)
                {
                    return Err(Unconfirmed);
                }
                let expected_state = if change.action == ChangeAction::Withdraw {
                    DirectionRevisionState::Withdrawn
                } else {
                    DirectionRevisionState::Confirmed
                };
                if revision.state != expected_state {
                    return Err(Unconfirmed);
                }
                if let Some(base) = change.base {
                    let predecessor = self.exact(base)?;
                    let new_direction = matches!(receipt.intent.action, DirectionAction::Save(_));
                    if (revision.direction == predecessor.direction) == new_direction {
                        return Err(Unconfirmed);
                    }
                }
                let wire = self.wire_revision(revision)?;
                if wire.text != change.text || wire.reference.languages != change.languages {
                    return Err(Unconfirmed);
                }
                ReplyOutcome::Settled {
                    receipt: WireReceipt {
                        change,
                        revision: wire,
                    },
                    snapshot,
                }
            }
            _ => return Err(Unconfirmed),
        };
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn literal_wire_requests_and_correlated_denials_use_the_typed_command() {
        let corpus: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/writing-preferences/command-wire.json"
        )))
        .unwrap();
        for exchange in corpus["exchanges"].as_array().unwrap() {
            let input: WritingCommandInput =
                serde_json::from_value(exchange["request"].clone()).unwrap();
            assert!(input.valid(), "literal request {}", exchange["name"]);
            if exchange["reply"]["kind"] == "unavailable" {
                let outcome = input.unavailable();
                assert_eq!(
                    serde_json::to_value(input.reply(outcome)).unwrap(),
                    exchange["reply"],
                );
            }
        }
    }

    #[test]
    fn strict_input_refuses_missing_and_aliased_change_fields() {
        let document = Uuid::new_v4();
        let visit = Uuid::new_v4();
        let request = Uuid::new_v4();
        let valid = json!({
            "version": 1, "requestId": request,
            "target": {
                "action": "commit", "document": document, "visit": visit,
                "change": {
                    "operation": Uuid::new_v4(), "action": "create", "base": null,
                    "text": "Use clear language.\nRetain evidence.", "languages": ["it"],
                },
            }
        });
        let accepted = |value| {
            serde_json::from_value::<WritingCommandInput>(value).is_ok_and(|input| input.valid())
        };
        assert!(accepted(valid.clone()));
        for operation in [Uuid::nil(), document, visit, request] {
            let mut input = valid.clone();
            input["target"]["change"]["operation"] = json!(operation);
            assert!(!accepted(input));
        }
        let mut missing = valid.clone();
        missing["target"]["change"]
            .as_object_mut()
            .unwrap()
            .remove("base");
        assert!(!accepted(missing));
        let mut oversized = valid;
        oversized["target"]["change"]["text"] = json!("é".repeat(MAX_WORDING_SCALARS + 1));
        assert!(!accepted(oversized));
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum CommandPoint {
    Store(WritingStorePoint),
    BeforeRelease,
}

pub(crate) enum WritingAdmission {
    Reply(WritingCommandReply),
    Work(WritingWork),
}

enum Prepared {
    Store(Box<PendingWritingStore>),
    Missing(MissingStorage),
}

enum Released {
    Store(Box<ReleasedWritingStore>),
    Missing(MissingStorage),
}

pub(crate) struct WritingWork {
    input: WritingCommandInput,
    visit: WritingVisit,
    authority: Option<Arc<PendingWritingOwner>>,
}

// Main-window validation and ordered lifetime admission are synchronous.
// The worker can run off the UI thread after this step. Retirement and
// document identity are immediate and never acquire storage custody.
pub(crate) fn admit(
    window: &str,
    owner: &ApplicantSetupReviews,
    input: WritingCommandInput,
) -> Option<WritingAdmission> {
    if window != "main" || !input.valid() {
        return None;
    }
    let immediate = match input.target {
        CommandTarget::Document {} => {
            let document = owner
                .writing_document()
                .map(|document| WritingId(document.id()));
            document
                .filter(|id| *id != input.request_id)
                .map(|document| ReplyOutcome::Available {
                    data: AvailableReply::Document { document },
                })
        }
        CommandTarget::Open { document, attempt }
        | CommandTarget::SetUp { document, attempt }
        | CommandTarget::FinishSave { document, attempt }
            if document != attempt.id =>
        {
            if let Some(visit) = owner.begin_writing_pane(document.0, attempt) {
                return Some(WritingAdmission::Work(WritingWork {
                    input,
                    visit,
                    authority: None,
                }));
            }
            None
        }
        CommandTarget::RetireAttempt { document, attempt } => owner
            .retire_writing_attempt(document.0, attempt)
            .then_some(ReplyOutcome::Retired),
        CommandTarget::RetireVisit { document, visit } => owner
            .retire_writing_pane(document.0, visit.0)
            .then_some(ReplyOutcome::Retired),
        _ => {
            if let Some((document, pane)) = input.target.visit()
                && let Some((visit, authority)) = owner.begin_writing_pane_operation(document, pane)
            {
                if authority.continuity_lost() {
                    owner.leave_writing_visit(visit);
                } else {
                    return Some(WritingAdmission::Work(WritingWork {
                        input,
                        visit,
                        authority: Some(authority),
                    }));
                }
            }
            None
        }
    };
    let outcome = immediate.unwrap_or_else(|| input.unavailable());
    Some(WritingAdmission::Reply(input.reply(outcome)))
}

impl WritingWork {
    pub(crate) fn run(
        self,
        owner: &ApplicantSetupReviews,
        roots: Option<(&Path, &Path)>,
        mut observe: impl FnMut(CommandPoint) -> Result<(), Unconfirmed>,
    ) -> WritingCommandReply {
        let roots =
            roots.filter(|(config, workspace)| config.is_absolute() && workspace.is_absolute());
        let outcome = if let Some((config, workspace)) = roots {
            self.execute(owner, config, workspace, &mut observe).ok()
        } else {
            owner.leave_writing_visit(self.visit);
            None
        };
        if outcome.is_none() && self.authority.is_none() {
            owner.leave_writing_visit(self.visit);
        }
        let outcome = outcome.unwrap_or_else(|| self.input.unavailable());
        self.input.reply(outcome)
    }

    fn execute(
        &self,
        owner: &ApplicantSetupReviews,
        config: &Path,
        workspace: &Path,
        observe: &mut impl FnMut(CommandPoint) -> Result<(), Unconfirmed>,
    ) -> Result<ReplyOutcome, Unconfirmed> {
        if self
            .authority
            .as_ref()
            .is_some_and(|authority| authority.continuity_lost())
        {
            owner.leave_writing_visit(self.visit);
            return Err(Unconfirmed);
        }
        let mut authority_lost = false;
        let mut entered = false;
        take_lock_contention();
        let pending = owner.use_protected_writing(
            config,
            workspace,
            self.visit,
            self.input.target.access(),
            |held| {
                entered = true;
                let authority = self
                    .authority
                    .clone()
                    .unwrap_or_else(|| Arc::new(held.pending_owner()));
                if !authority.matches(held) {
                    authority_lost = true;
                    return Err(Unconfirmed);
                }
                let prepared = match self
                    .input
                    .target
                    .prepare(held, |point| observe(CommandPoint::Store(point)))
                {
                    Ok(pending) => Prepared::Store(Box::new(pending)),
                    Err(unconfirmed) => Prepared::Missing(
                        self.input.target.missing_storage(held).ok_or(unconfirmed)?,
                    ),
                };
                if !authority.matches(held) {
                    authority_lost = true;
                    return Err(Unconfirmed);
                }
                Ok((prepared, authority))
            },
        );
        // Only a lock declined before the store was opened proves that nothing
        // happened; every later failure stays unconfirmed or unavailable.
        let busy = take_lock_contention() && !entered;
        let before_release = observe(CommandPoint::BeforeRelease);
        let released = owner.deliver_protected_writing_with(
            config,
            workspace,
            pending,
            |held, (prepared, authority)| {
                before_release?;
                if !authority.matches(held) {
                    authority_lost = true;
                    return Err(Unconfirmed);
                }
                let released = match prepared {
                    Prepared::Store(pending) => Released::Store(Box::new(pending.release(held)?)),
                    Prepared::Missing(found) => {
                        if writing_store::missing_storage(held)? != found {
                            return Err(Unconfirmed);
                        }
                        Released::Missing(found)
                    }
                };
                if !authority.matches(held) {
                    authority_lost = true;
                    return Err(Unconfirmed);
                }
                Ok((released, authority))
            },
        );
        if authority_lost
            || self
                .authority
                .as_ref()
                .is_some_and(|authority| authority.continuity_lost())
        {
            owner.leave_writing_visit(self.visit);
            return Err(Unconfirmed);
        }
        if busy {
            if self.authority.is_none() {
                owner.leave_writing_visit(self.visit);
            }
            return Ok(ReplyOutcome::Busy {
                change: self.input.target.change().cloned(),
            });
        }
        let (released, authority) = released.ok_or(Unconfirmed)?;
        let observation = match released {
            Released::Store(released) => released.outcome()?,
            // No pane follows: there is nothing in this visit to operate on.
            Released::Missing(found) => {
                owner.leave_writing_visit(self.visit);
                return Ok(match found {
                    MissingStorage::NotSetUp => ReplyOutcome::NotSetUp,
                    MissingStorage::Interrupted => ReplyOutcome::Interrupted,
                    MissingStorage::Refused => ReplyOutcome::Refused,
                });
            }
        };
        self.project(owner, authority, observation)
    }

    fn project(
        &self,
        owner: &ApplicantSetupReviews,
        authority: Arc<PendingWritingOwner>,
        observation: WritingStoreObservation,
    ) -> Result<ReplyOutcome, Unconfirmed> {
        let history = History(&observation.snapshot);
        let snapshot = history.snapshot()?;
        let response = match (&self.input.target, &observation.outcome) {
            (
                CommandTarget::Open { .. }
                | CommandTarget::SetUp { .. }
                | CommandTarget::FinishSave { .. },
                WritingStoreState::Open,
            ) => {
                if authority.continuity_lost() {
                    return Err(Unconfirmed);
                }
                let visit = owner
                    .release_writing_pane(self.visit, authority)
                    .ok_or(Unconfirmed)?;
                return Ok(ReplyOutcome::Available {
                    data: AvailableReply::Open {
                        visit: WritingId(visit),
                        applicant_label: observation.applicant_label,
                        snapshot,
                    },
                });
            }
            (CommandTarget::Current { .. }, WritingStoreState::Open) => ReplyOutcome::Available {
                data: AvailableReply::Current { snapshot },
            },
            (CommandTarget::Source { revision, .. }, WritingStoreState::Source(source)) => {
                let recorded = history.exact(*revision)?;
                if recorded != source {
                    return Err(Unconfirmed);
                }
                ReplyOutcome::Available {
                    data: AvailableReply::Source {
                        revision: history.wire_revision(recorded)?,
                    },
                }
            }
            (CommandTarget::Commit { change, .. }, outcome) => {
                history.operation_outcome(outcome, change, false, snapshot)?
            }
            (CommandTarget::Check { change, .. }, outcome) => {
                history.operation_outcome(outcome, change, true, snapshot)?
            }
            _ => return Err(Unconfirmed),
        };
        if authority.continuity_lost() {
            owner.leave_writing_visit(self.visit);
            return Err(Unconfirmed);
        }
        owner
            .writing_pane_operation_delivered(self.visit)
            .then_some(response)
            .ok_or(Unconfirmed)
    }
}
