//! A change belongs to one admitted original report, and its own committed
//! revision is the receipt. Offers are transient on the original History child.
use super::*;
use std::sync::Mutex;

#[path = "responses.rs"]
mod responses;
pub(crate) use responses::*;

const MAX_REVISIONS: usize = 256;
const REVISION_PAGE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportIdentity {
    pub(crate) report_id: Uuid,
    pub(crate) original_request_id: Uuid,
}

impl ReportIdentity {
    pub(crate) fn validate(self) -> Result<(), PrivateStoreUnavailable> {
        if self.report_id.is_nil() || self.original_request_id.is_nil() {
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReportChangeKind {
    Correct,
    Withdraw,
}

impl ReportChangeKind {
    fn stored(self) -> &'static str {
        match self {
            Self::Correct => "corrected",
            Self::Withdraw => "withdrawn",
        }
    }
}

// A correction explicitly carries the date, even when it is cleared. A
// withdrawal has no replacement fields and keeps the previous values.
#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ReportChangeRequest {
    Correct {
        request_id: Uuid,
        report_id: Uuid,
        original_request_id: Uuid,
        expected_revision: i64,
        reported_channel: ReportedChannel,
        #[serde(deserialize_with = "required_date")]
        application_date: Option<String>,
    },
    Withdraw {
        request_id: Uuid,
        report_id: Uuid,
        original_request_id: Uuid,
        expected_revision: i64,
    },
}

fn required_date<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(input)
}

impl ReportChangeRequest {
    pub(crate) fn application_date(&self) -> Option<&str> {
        match self {
            Self::Correct {
                application_date, ..
            } => application_date.as_deref(),
            Self::Withdraw { .. } => None,
        }
    }

    fn key(&self) -> ChangeKey {
        let (request_id, report_id, original_request_id, expected_revision, action) = match self {
            Self::Correct {
                request_id,
                report_id,
                original_request_id,
                expected_revision,
                ..
            } => (
                *request_id,
                *report_id,
                *original_request_id,
                *expected_revision,
                ReportChangeKind::Correct,
            ),
            Self::Withdraw {
                request_id,
                report_id,
                original_request_id,
                expected_revision,
            } => (
                *request_id,
                *report_id,
                *original_request_id,
                *expected_revision,
                ReportChangeKind::Withdraw,
            ),
        };
        ChangeKey {
            request_id,
            identity: ReportIdentity {
                report_id,
                original_request_id,
            },
            expected_revision,
            action,
        }
    }

    pub(crate) fn validate_input(&self) -> Result<(), PrivateStoreUnavailable> {
        let key = self.key();
        key.identity.validate()?;
        if key.request_id.is_nil()
            || key.request_id == key.identity.original_request_id
            || !(1..=9_007_199_254_740_991).contains(&key.expected_revision)
        {
            return Err(PrivateStoreUnavailable);
        }
        if let Self::Correct {
            application_date, ..
        } = self
        {
            validate_application_date(application_date.as_deref())?;
        }
        Ok(())
    }

    fn intent(&self, selection: &ReportSelection) -> Result<Vec<u8>, PrivateStoreUnavailable> {
        self.validate_input()?;
        let key = self.key();
        let fields = match self {
            Self::Correct {
                reported_channel,
                application_date,
                ..
            } => Some((reported_channel, application_date.as_deref())),
            Self::Withdraw { .. } => None,
        };
        selection.frozen_intent(
            key.request_id,
            key.action.stored(),
            Some((key.identity.report_id, key.expected_revision)),
            fields,
        )
    }

    fn next_fields<'a>(
        &'a self,
        previous: &'a ReportSummary,
    ) -> Result<(ReportedChannel, Option<&'a str>), PrivateStoreUnavailable> {
        match self {
            Self::Correct {
                reported_channel,
                application_date,
                ..
            } => {
                if previous.channel == *reported_channel
                    && previous.application_date == *application_date
                {
                    return Err(PrivateStoreUnavailable);
                }
                Ok((*reported_channel, application_date.as_deref()))
            }
            Self::Withdraw { .. } => Ok((previous.channel, previous.application_date.as_deref())),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ChangeKey {
    request_id: Uuid,
    identity: ReportIdentity,
    expected_revision: i64,
    action: ReportChangeKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReportRevisionAction {
    Recorded,
    Corrected,
    Withdrawn,
}

impl ReportRevisionAction {
    fn from_stored(value: &str) -> Result<Self, PrivateStoreUnavailable> {
        match value {
            "recorded" => Ok(Self::Recorded),
            "corrected" => Ok(Self::Corrected),
            "withdrawn" => Ok(Self::Withdrawn),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportRevisionEntry {
    request_id: Uuid,
    action: ReportRevisionAction,
    report: ReportSummary,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportChangeHistory {
    posting: PostingReference,
    report_id: Uuid,
    original_request_id: Uuid,
    current: ReportSummary,
    entries: Vec<ReportRevisionEntry>,
    continuation: Option<i64>,
    change_allowed: bool,
}

impl ReportChangeHistory {
    pub(crate) fn withhold_changes(&mut self) {
        self.change_allowed = false;
    }
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[allow(
    clippy::large_enum_variant,
    reason = "The complete immutable receipt is the common result"
)]
pub(crate) enum ReportChangeResult {
    CommittedChange {
        request_id: Uuid,
        original_request_id: Uuid,
        posting: PostingReference,
        action: ReportChangeKind,
        report: ReportSummary,
    },
    Unconfirmed,
    Unavailable,
}

struct Chain {
    entries: Vec<ReportRevisionEntry>,
    response_allowed: bool,
    change_allowed: bool,
}

impl Chain {
    fn current(&self) -> Result<&ReportSummary, PrivateStoreUnavailable> {
        self.entries
            .last()
            .map(|entry| &entry.report)
            .ok_or(PrivateStoreUnavailable)
    }
}

/// Independently validate the admitted original, every revision and every
/// matching operation in one snapshot, including the predecessor's exact values.
fn chain_for(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    identity: ReportIdentity,
) -> Result<Chain, PrivateStoreUnavailable> {
    identity.validate()?;
    if previous_saves::find_owned_original(rows, selection, held, identity.original_request_id)?
        .is_none()
    {
        return Err(PrivateStoreUnavailable);
    }
    let ReportResult::CommittedOriginal {
        report: original, ..
    } = admission::committed_original_receipt(
        rows,
        selection,
        held,
        posting,
        identity.original_request_id,
    )?
    else {
        return Err(PrivateStoreUnavailable);
    };
    if original.report_id != identity.report_id {
        return Err(PrivateStoreUnavailable);
    }
    let mut entries: Vec<ReportRevisionEntry> = Vec::new();
    loop {
        let after = entries.last().map_or(0, |entry| entry.report.revision);
        let record = rows
            .query_row(
                "SELECT v.revision,v.request,v.recorded_at,v.change,v.channel,v.application_date,
                o.frozen_intent, o.action=v.change AND o.outcome='committed_original'
                AND o.report=v.report AND o.revision=v.revision AND o.goal=?3 AND o.occurrence=?4
                AND o.invocation<>?5
             FROM report_revisions v LEFT JOIN report_operations o ON o.request=v.request
             WHERE v.report=?1 AND v.revision>?2 ORDER BY v.revision LIMIT 1",
                params![
                    identity.report_id.as_bytes(),
                    after,
                    selection.goal.as_bytes(),
                    selection.occurrence,
                    Uuid::nil().as_bytes()
                ],
                |row| StoredRevision::from_row(row, 0),
            )
            .optional()?;
        let Some(record) = record else {
            break;
        };
        if entries.len() == MAX_REVISIONS || record.revision != after + 1 {
            return Err(PrivateStoreUnavailable);
        }
        let request_id = Uuid::from_slice(&record.request).map_err(|_| PrivateStoreUnavailable)?;
        let channel = record.validate(selection, identity.report_id)?;
        let action = ReportRevisionAction::from_stored(&record.change)?;
        let report = ReportSummary {
            report_id: identity.report_id,
            origin: ReportOrigin::ApplicantReported,
            revision: record.revision,
            saved_at: original.saved_at,
            changed_at: record.recorded_at,
            channel,
            application_date: record.application_date,
            withdrawn: action == ReportRevisionAction::Withdrawn,
        };
        if let Some(previous) = entries.last().map(|entry| &entry.report) {
            let same = previous.channel == report.channel
                && previous.application_date == report.application_date;
            if previous.withdrawn
                || previous.changed_at > report.changed_at
                || (action == ReportRevisionAction::Corrected && same)
                || (action == ReportRevisionAction::Withdrawn && !same)
            {
                return Err(PrivateStoreUnavailable);
            }
        } else if request_id != identity.original_request_id || report != original {
            return Err(PrivateStoreUnavailable);
        }
        entries.push(ReportRevisionEntry {
            request_id,
            action,
            report,
        });
    }
    let current = entries.last().ok_or(PrivateStoreUnavailable)?;
    let originals_settled = previous_saves::editing_ready(rows, selection, held, posting)?;
    let room = schema::operation_append_available(rows)?;
    let ambiguous: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM report_operations WHERE goal=?1 AND occurrence=?2
            AND action IN ('corrected','withdrawn') AND outcome<>'committed_original')",
        params![selection.goal.as_bytes(), selection.occurrence],
        |row| row.get(0),
    )?;
    let response_allowed = !current.report.withdrawn && originals_settled && !ambiguous;
    Ok(Chain {
        response_allowed,
        change_allowed: response_allowed && entries.len() < MAX_REVISIONS && room,
        entries,
    })
}

pub(crate) fn read_report_changes(
    pair: PreparedPair<'_>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    identity: &ReportIdentity,
    after_revision: Option<i64>,
) -> Result<ReportChangeHistory, PrivateStoreUnavailable> {
    let selection = ReportSelection::from_entry(held, posting)?;
    let physical = physical_scope(&pair, custody)?;
    check_owner(held, custody)?;
    let chain = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        schema::validate(rows, selection.applicant, &physical)?;
        chain_for(rows, &selection, held, posting, *identity)
    })?;
    check_owner(held, custody)?;
    let current = chain.current()?.clone();
    let offset = match after_revision {
        Some(after) if after > 0 && after < current.revision => {
            usize::try_from(after).map_err(|_| PrivateStoreUnavailable)?
        }
        Some(_) => return Err(PrivateStoreUnavailable),
        None => 0,
    };
    let end = offset
        .saturating_add(REVISION_PAGE)
        .min(chain.entries.len());
    let continuation = (end < chain.entries.len())
        .then_some(i64::try_from(end).map_err(|_| PrivateStoreUnavailable)?);
    Ok(ReportChangeHistory {
        posting: posting.reference(held.goal),
        report_id: identity.report_id,
        original_request_id: identity.original_request_id,
        current,
        entries: chain
            .entries
            .into_iter()
            .skip(offset)
            .take(REVISION_PAGE)
            .collect(),
        continuation,
        change_allowed: chain.change_allowed,
    })
}

fn exact_change(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    key: ChangeKey,
    intent: &[u8],
    chain: &Chain,
) -> Result<ReportChangeResult, PrivateStoreUnavailable> {
    let row = rows
        .query_row(
            "SELECT revision, action=?2 AND goal=?3 AND occurrence=?4 AND frozen_intent=?5
          AND outcome='committed_original' AND report=?6
         FROM report_operations WHERE request=?1",
            params![
                key.request_id.as_bytes(),
                key.action.stored(),
                selection.goal.as_bytes(),
                selection.occurrence,
                intent,
                key.identity.report_id.as_bytes()
            ],
            |row| {
                Ok((
                    row.get::<_, Option<i64>>(0)?,
                    row.get::<_, Option<bool>>(1)?,
                ))
            },
        )
        .optional()?;
    let Some((revision, Some(true))) = row else {
        return if row.is_none() {
            Ok(ReportChangeResult::Unconfirmed)
        } else {
            Err(PrivateStoreUnavailable)
        };
    };
    let expected = key
        .expected_revision
        .checked_add(1)
        .ok_or(PrivateStoreUnavailable)?;
    if revision != Some(expected) {
        return Err(PrivateStoreUnavailable);
    }
    let entry = chain
        .entries
        .iter()
        .find(|entry| entry.request_id == key.request_id && entry.report.revision == expected)
        .ok_or(PrivateStoreUnavailable)?;
    Ok(ReportChangeResult::CommittedChange {
        request_id: key.request_id,
        original_request_id: key.identity.original_request_id,
        posting: posting.reference(held.goal),
        action: key.action,
        report: entry.report.clone(),
    })
}

fn read_exact_change(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportChangeRequest,
    intent: &[u8],
) -> Result<ReportChangeResult, PrivateStoreUnavailable> {
    let key = request.key();
    let chain = chain_for(rows, selection, held, posting, key.identity)?;
    exact_change(rows, selection, held, posting, key, intent, &chain)
}

pub(crate) fn check_report_change(
    pair: PreparedPair<'_>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportChangeRequest,
) -> ReportChangeResult {
    let Ok(selection) = ReportSelection::from_entry(held, posting) else {
        return ReportChangeResult::Unavailable;
    };
    let Ok(intent) = request.intent(&selection) else {
        return ReportChangeResult::Unavailable;
    };
    let Ok(physical) = physical_scope(&pair, custody) else {
        return ReportChangeResult::Unavailable;
    };
    if check_owner(held, custody).is_err() {
        return ReportChangeResult::Unavailable;
    }
    let result = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        Ok((|| {
            schema::validate(rows, selection.applicant, &physical)?;
            read_exact_change(rows, &selection, held, posting, request, &intent)
        })())
    });
    if check_owner(held, custody).is_err() {
        return ReportChangeResult::Unavailable;
    }
    match result {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => ReportChangeResult::Unavailable,
        Err(_) => ReportChangeResult::Unconfirmed,
    }
}

struct PendingChange {
    scope: HistoryEntryScope,
    physical: [u8; 32],
    key: ChangeKey,
    prepared: Option<ReportChangeRequest>,
}

/// The ordinary Direct History child has its own independent change form.
/// Neither an arbitrary request nor a receipt can construct a writing offer.
#[derive(Default)]
pub(crate) struct ReportChangeForm {
    pending: Mutex<Option<PendingChange>>,
    pub(crate) responses: ReportResponseForm,
}

impl ReportChangeForm {
    pub(crate) fn has_prepared_change(&self) -> Result<bool, PrivateStoreUnavailable> {
        let state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        Ok(state.as_ref().is_some_and(|offer| offer.prepared.is_some())
            || self.responses.has_pending()?)
    }

    pub(crate) fn settled(
        &self,
        pair: Option<PreparedPair<'_>>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<bool, PrivateStoreUnavailable> {
        if !self.responses.settled(
            pair.as_ref().map(admission::lend_report_pair),
            custody,
            held,
            posting,
        )? {
            return Ok(false);
        }
        self.check_settlement(custody, held, posting, |offer| {
            Self::settled_offer(offer, pair, custody, held, posting)
        })
    }

    /// Check the exact change in the already validated personal snapshot.
    pub(super) fn settled_in_snapshot(
        &self,
        snapshot: Option<(&PreparedRows<'_>, &[u8; 32])>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<bool, PrivateStoreUnavailable> {
        if !self
            .responses
            .settled_in_snapshot(snapshot, custody, held, posting)?
        {
            return Ok(false);
        }
        self.check_settlement(custody, held, posting, |offer| {
            let Some(request) = &offer.prepared else {
                return Ok(true);
            };
            let Some((rows, physical)) = snapshot else {
                return Ok(false);
            };
            if physical != &offer.physical {
                return Err(PrivateStoreUnavailable);
            }
            let selection = &offer.scope.selection;
            let intent = request.intent(selection)?;
            Ok(matches!(
                read_exact_change(rows, selection, held, posting, request, &intent)?,
                ReportChangeResult::CommittedChange { .. }
            ))
        })
    }

    fn check_settlement(
        &self,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        inspect: impl FnOnce(&PendingChange) -> Result<bool, PrivateStoreUnavailable>,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        check_owner(held, custody)?;
        let state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        match state.as_ref() {
            None => Ok(true),
            Some(offer) if offer.scope != scope => Err(PrivateStoreUnavailable),
            Some(offer) => inspect(offer),
        }
    }

    fn settled_offer(
        offer: &PendingChange,
        pair: Option<PreparedPair<'_>>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let Some(request) = &offer.prepared else {
            return Ok(true);
        };
        let Some(pair) = pair else {
            return Ok(false);
        };
        if physical_scope(&pair, custody)? != offer.physical {
            return Err(PrivateStoreUnavailable);
        }
        Ok(matches!(
            check_report_change(pair, custody, held, posting, request),
            ReportChangeResult::CommittedChange { .. }
        ))
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Each identity and custody input comes from the held native boundary"
    )]
    pub(crate) fn offer(
        &self,
        pair: PreparedPair<'_>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        identity: &ReportIdentity,
        expected_revision: i64,
        action: ReportChangeKind,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        let physical = physical_scope(&pair, custody)?;
        check_owner(held, custody)?;
        if !self.responses.settled(
            Some(admission::lend_report_pair(&pair)),
            custody,
            held,
            posting,
        )? {
            return Err(PrivateStoreUnavailable);
        }
        let history = read_report_changes(
            admission::lend_report_pair(&pair),
            custody,
            held,
            posting,
            identity,
            None,
        )?;
        if !history.change_allowed || history.current.revision != expected_revision {
            return Err(PrivateStoreUnavailable);
        }
        let mut state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        if let Some(offer) = state.as_ref() {
            if offer.scope != scope || offer.physical != physical {
                return Err(PrivateStoreUnavailable);
            }
            if offer.prepared.is_none()
                && offer.key.identity == *identity
                && offer.key.expected_revision == expected_revision
                && offer.key.action == action
            {
                return Ok(offer.key.request_id);
            }
            if !Self::settled_offer(offer, Some(pair), custody, held, posting)? {
                return Err(PrivateStoreUnavailable);
            }
        }
        let request_id = Uuid::new_v4();
        *state = Some(PendingChange {
            scope,
            physical,
            key: ChangeKey {
                request_id,
                identity: *identity,
                expected_revision,
                action,
            },
            prepared: None,
        });
        Ok(request_id)
    }

    pub(crate) fn save(
        &self,
        request: &ReportChangeRequest,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        write_pair: PreparedPair<'_>,
        read_pair: PreparedPair<'_>,
    ) -> ReportChangeResult {
        let held = settlement.original;
        let posting = settlement.posting;
        let Ok(scope) = HistoryEntryScope::current(held, posting) else {
            return ReportChangeResult::Unavailable;
        };
        let selection = &scope.selection;
        let Ok(intent) = request.intent(selection) else {
            return ReportChangeResult::Unavailable;
        };
        let Ok(physical) = physical_scope(&read_pair, custody) else {
            return ReportChangeResult::Unavailable;
        };
        if check_owner(held, custody).is_err()
            || !(settlement.current)(PreparedPairUse::OriginalObjects)
            || physical_scope(&write_pair, custody).ok() != Some(physical)
        {
            return ReportChangeResult::Unavailable;
        }
        let key = request.key();
        {
            let Ok(mut state) = self.pending.lock() else {
                return ReportChangeResult::Unavailable;
            };
            if let Some(offer) = state.as_ref()
                && (offer.scope != scope
                    || offer.physical != physical
                    || (offer.key.request_id == key.request_id
                        && (offer.key != key
                            || offer
                                .prepared
                                .as_ref()
                                .is_some_and(|frozen| frozen != request))))
            {
                return ReportChangeResult::Unavailable;
            }
            // Resolve an already committed exact request independently of current
            // revision or offer state. An ordinary replay never enters a writer.
            let exact = check_report_change(
                admission::lend_report_pair(&read_pair),
                custody,
                held,
                posting,
                request,
            );
            if !matches!(exact, ReportChangeResult::Unconfirmed) {
                return exact;
            }
            if !matches!(
                self.responses.settled(
                    Some(admission::lend_report_pair(&read_pair)),
                    custody,
                    held,
                    posting
                ),
                Ok(true)
            ) {
                return ReportChangeResult::Unconfirmed;
            }
            let Some(offer) = state.as_mut().filter(|offer| offer.key == key) else {
                return ReportChangeResult::Unconfirmed;
            };
            if offer.prepared.is_some() {
                return ReportChangeResult::Unconfirmed;
            }
            // Consume only this offer before any physical write, including a
            // transaction whose reply or settlement may later become uncertain.
            offer.prepared = Some(request.clone());
        }
        let joined = admission::ReportCommitCustody {
            store: custody,
            settlement,
        };
        let outcome = write_prepared_pair(write_pair, &joined, |rows| {
            check_owner(held, custody)?;
            schema::validate(rows, selection.applicant, &physical)?;
            let chain = chain_for(rows, selection, held, posting, key.identity)?;
            if matches!(
                exact_change(rows, selection, held, posting, key, &intent, &chain)?,
                ReportChangeResult::CommittedChange { .. }
            ) {
                return Ok(());
            }
            let previous = chain.current()?;
            if !chain.change_allowed || previous.revision != key.expected_revision {
                return Err(PrivateStoreUnavailable);
            }
            let (channel, date) = request.next_fields(previous)?;
            let revision = previous.revision + 1;
            let recorded_at = time::OffsetDateTime::now_utc().unix_timestamp();
            if recorded_at < previous.changed_at {
                return Err(PrivateStoreUnavailable);
            }
            rows.execute(
                "INSERT INTO report_operations(request,invocation,action,goal,occurrence,frozen_intent,outcome,report,revision)
                 VALUES(?1,?2,?3,?4,?5,?6,'committed_original',?7,?8)",
                params![key.request_id.as_bytes(),Uuid::new_v4().as_bytes(),key.action.stored(),selection.goal.as_bytes(),selection.occurrence,intent,key.identity.report_id.as_bytes(),revision],
            )?;
            rows.execute(
                "INSERT INTO report_revisions(report,revision,previous_revision,request,change,channel,application_date,recorded_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                params![key.identity.report_id.as_bytes(),revision,previous.revision,key.request_id.as_bytes(),key.action.stored(),channel.stored(),date,recorded_at],
            )?;
            check_owner(held, custody)
        });
        if !(settlement.current)(PreparedPairUse::OriginalObjects)
            || check_owner(held, custody).is_err()
        {
            return ReportChangeResult::Unavailable;
        }
        let exact = check_report_change(read_pair, custody, held, posting, request);
        if outcome == PreparedPairResult::RolledBack
            && matches!(exact, ReportChangeResult::Unconfirmed)
        {
            // A proved rollback may retire the rejected form. The next write
            // still requires a newly reviewed state and a new deliberate offer.
            let Ok(mut state) = self.pending.lock() else {
                return ReportChangeResult::Unavailable;
            };
            if state.as_ref().is_some_and(|offer| {
                offer.scope == scope
                    && offer.physical == physical
                    && offer.key == key
                    && offer.prepared.as_ref() == Some(request)
            }) {
                *state = None;
            }
            return ReportChangeResult::Unavailable;
        }
        exact
    }
}
