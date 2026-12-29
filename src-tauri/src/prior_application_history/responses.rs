//! A response entered by the applicant is private to one reported application.
//! It is never a channel result and cannot establish provider acceptance.
use super::*;
use std::sync::Mutex;

const RESPONSE_LIMIT: i64 = 512;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Reply,
    Interview,
    Offer,
    Rejection,
}

impl Answer {
    fn stored(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Interview => "interview",
            Self::Offer => "offer",
            Self::Rejection => "rejection",
        }
    }

    fn from_stored(value: &str) -> Result<Self, PrivateStoreUnavailable> {
        match value {
            "reply" => Ok(Self::Reply),
            "interview" => Ok(Self::Interview),
            "offer" => Ok(Self::Offer),
            "rejection" => Ok(Self::Rejection),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

fn received_day<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(input)
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportResponseRequest {
    report_id: Uuid,
    original_request_id: Uuid,
    request_id: Uuid,
    expected_revision: i64,
    expected_sequence: i64,
    response: Answer,
    #[serde(deserialize_with = "received_day")]
    received_on: Option<String>,
    note: String,
}

impl ReportResponseRequest {
    pub(crate) fn received_on(&self) -> Option<&str> {
        self.received_on.as_deref()
    }

    fn identity(&self) -> ReportIdentity {
        ReportIdentity {
            report_id: self.report_id,
            original_request_id: self.original_request_id,
        }
    }

    pub(crate) fn validate_input(&self) -> Result<(), PrivateStoreUnavailable> {
        self.identity().validate()?;
        if self.request_id.is_nil()
            || self.request_id == self.original_request_id
            || self.request_id == self.report_id
            || !(1..=256).contains(&self.expected_revision)
            || !(0..RESPONSE_LIMIT).contains(&self.expected_sequence)
            || self.note.len() > 8000
            || self.note.trim() != self.note
            || self.note.chars().count() > 2000
            || self
                .note
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return Err(PrivateStoreUnavailable);
        }
        validate_application_date(self.received_on.as_deref())
    }

    // Include the immutable wording, its exact position and the native clock
    // without saving another copy of the person's note.
    fn digest(
        &self,
        selection: &ReportSelection,
        recorded_at: i64,
    ) -> Result<[u8; 32], PrivateStoreUnavailable> {
        self.validate_input()?;
        let original = selection.frozen_intent(
            self.request_id,
            "response",
            Some((self.report_id, self.expected_revision)),
            None,
        )?;
        let bytes =
            serde_json::to_vec(&("kareero-personal-response-v1", original, self, recorded_at))
                .map_err(|_| PrivateStoreUnavailable)?;
        Ok(Sha256::digest(bytes).into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResponseEntry {
    request_id: Uuid,
    sequence: i64,
    report_revision: i64,
    response: Answer,
    received_on: Option<String>,
    note: String,
    #[serde(serialize_with = "serialize_record_time")]
    recorded_at: i64,
}

impl ResponseEntry {
    fn from_request(request: ReportResponseRequest, recorded_at: i64) -> Self {
        Self {
            request_id: request.request_id,
            sequence: request.expected_sequence + 1,
            report_revision: request.expected_revision,
            response: request.response,
            received_on: request.received_on,
            note: request.note,
            recorded_at,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportResponses {
    posting: PostingReference,
    report_id: Uuid,
    original_request_id: Uuid,
    current: ReportSummary,
    total: i64,
    entries: Vec<ResponseEntry>,
    continuation: Option<i64>,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[allow(
    clippy::large_enum_variant,
    reason = "A successful read retains the complete receipt and the selected posting"
)]
pub(crate) enum ReportResponseResult {
    CommittedResponse {
        posting: PostingReference,
        report_id: Uuid,
        original_request_id: Uuid,
        entry: ResponseEntry,
    },
    Unconfirmed,
    Unavailable,
    Stale,
}

struct StoredResponse {
    request: Vec<u8>,
    sequence: i64,
    revision: i64,
    response: String,
    received_on: Option<String>,
    note: String,
    recorded_at: i64,
    digest: Vec<u8>,
    belongs: bool,
}

impl StoredResponse {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            request: row.get(0)?,
            sequence: row.get(1)?,
            revision: row.get(2)?,
            response: row.get(3)?,
            received_on: row.get(4)?,
            note: row.get(5)?,
            recorded_at: row.get(6)?,
            digest: row.get(7)?,
            belongs: row.get(8)?,
        })
    }

    fn verify(
        self,
        selection: &ReportSelection,
        identity: ReportIdentity,
        chain: &Chain,
        previous: &Timeline,
    ) -> Result<ResponseEntry, PrivateStoreUnavailable> {
        if !self.belongs
            || self.sequence != previous.total + 1
            || self.sequence > RESPONSE_LIMIT
            || self.revision < previous.last_revision
            || self.recorded_at < previous.last_recorded_at
            || time::OffsetDateTime::from_unix_timestamp(self.recorded_at).is_err()
        {
            return Err(PrivateStoreUnavailable);
        }
        let source = chain
            .entries
            .iter()
            .find(|r| r.report.revision == self.revision)
            .ok_or(PrivateStoreUnavailable)?;
        if source.report.withdrawn || self.recorded_at < source.report.changed_at {
            return Err(PrivateStoreUnavailable);
        }
        let request = ReportResponseRequest {
            report_id: identity.report_id,
            original_request_id: identity.original_request_id,
            request_id: Uuid::from_slice(&self.request).map_err(|_| PrivateStoreUnavailable)?,
            expected_revision: self.revision,
            expected_sequence: previous.total,
            response: Answer::from_stored(&self.response)?,
            received_on: self.received_on,
            note: self.note,
        };
        if self.digest != request.digest(selection, self.recorded_at)? {
            return Err(PrivateStoreUnavailable);
        }
        Ok(ResponseEntry::from_request(request, self.recorded_at))
    }
}

enum Read<'a> {
    Page(i64),
    Exact(&'a ReportResponseRequest),
    Last,
}

struct Timeline {
    current: ReportSummary,
    ready: bool,
    total: i64,
    last_revision: i64,
    last_recorded_at: i64,
    entries: Vec<ResponseEntry>,
}

impl Timeline {
    fn may_append(&self, revision: i64) -> bool {
        self.ready && self.current.revision == revision && self.total < RESPONSE_LIMIT
    }

    fn record(
        &mut self,
        entry: ResponseEntry,
        read: &Read<'_>,
    ) -> Result<(), PrivateStoreUnavailable> {
        self.total = entry.sequence;
        self.last_revision = entry.report_revision;
        self.last_recorded_at = entry.recorded_at;
        match read {
            Read::Page(offset) if entry.sequence > *offset && self.entries.len() < PAGE_SIZE => {
                self.entries.push(entry)
            }
            Read::Exact(request) if entry.request_id == request.request_id => {
                if entry.report_revision != request.expected_revision
                    || entry.sequence != request.expected_sequence + 1
                    || entry.response != request.response
                    || entry.received_on != request.received_on
                    || entry.note != request.note
                {
                    return Err(PrivateStoreUnavailable);
                }
                self.entries.push(entry);
            }
            _ => {}
        }
        Ok(())
    }
}

/// Validate the complete chain in this borrowed snapshot. Retain at most one
/// page and never include other notes in a receipt, offer or summary.
fn timeline(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    identity: ReportIdentity,
    read: Read<'_>,
) -> Result<Timeline, PrivateStoreUnavailable> {
    let chain = chain_for(rows, selection, held, posting, identity)?;
    let mut result = Timeline {
        current: chain.current()?.clone(),
        ready: chain.response_allowed,
        total: 0,
        last_revision: 1,
        last_recorded_at: 0,
        entries: Vec::new(),
    };
    let installed = schema::has_responses(rows)?;
    if let Read::Exact(request) = &read {
        let used: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM report_operations WHERE request=?1)",
            [request.request_id.as_bytes()],
            |row| row.get(0),
        )?;
        if used {
            return Err(PrivateStoreUnavailable);
        }
        if installed {
            let elsewhere: bool = rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM report_responses WHERE request=?1 AND report<>?2)",
                params![request.request_id.as_bytes(), identity.report_id.as_bytes()],
                |row| row.get(0),
            )?;
            if elsewhere {
                return Err(PrivateStoreUnavailable);
            }
        }
    }
    if !installed {
        return Ok(result);
    }
    loop {
        let row = rows
            .query_row(
                "SELECT request,sequence,revision,response,received_on,
                CASE WHEN length(CAST(note AS BLOB))<=8000 THEN note END,recorded_at,intent_digest,
                first_revision=1 AND original_request=?3 AND NOT EXISTS
                  (SELECT 1 FROM report_operations o WHERE o.request=r.request)
             FROM report_responses r WHERE report=?1 AND sequence>?2 ORDER BY sequence LIMIT 1",
                params![
                    identity.report_id.as_bytes(),
                    result.total,
                    identity.original_request_id.as_bytes()
                ],
                StoredResponse::from_row,
            )
            .optional()?;
        let Some(row) = row else {
            break;
        };
        let verified = row.verify(selection, identity, &chain, &result)?;
        result.record(verified, &read)?;
    }
    Ok(result)
}

pub(crate) fn read_report_responses(
    pair: PreparedPair<'_>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    identity: &ReportIdentity,
    after_sequence: Option<i64>,
) -> Result<ReportResponses, PrivateStoreUnavailable> {
    let offset = match after_sequence {
        None => 0,
        Some(value) if (1..RESPONSE_LIMIT).contains(&value) => value,
        _ => return Err(PrivateStoreUnavailable),
    };
    let selection = ReportSelection::from_entry(held, posting)?;
    let physical = physical_scope(&pair, custody)?;
    check_owner(held, custody)?;
    let timeline = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        schema::validate(rows, selection.applicant, &physical)?;
        timeline(
            rows,
            &selection,
            held,
            posting,
            *identity,
            Read::Page(offset),
        )
    })?;
    check_owner(held, custody)?;
    if offset > 0 && offset >= timeline.total {
        return Err(PrivateStoreUnavailable);
    }
    let end =
        offset + i64::try_from(timeline.entries.len()).map_err(|_| PrivateStoreUnavailable)?;
    Ok(ReportResponses {
        posting: posting.reference(held.goal),
        report_id: identity.report_id,
        original_request_id: identity.original_request_id,
        current: timeline.current,
        total: timeline.total,
        entries: timeline.entries,
        continuation: (end < timeline.total).then_some(end),
    })
}

fn exact_response(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportResponseRequest,
) -> Result<ReportResponseResult, PrivateStoreUnavailable> {
    request.validate_input()?;
    let mut result = timeline(
        rows,
        selection,
        held,
        posting,
        request.identity(),
        Read::Exact(request),
    )?;
    let Some(entry) = result.entries.pop() else {
        return Ok(ReportResponseResult::Unconfirmed);
    };
    Ok(ReportResponseResult::CommittedResponse {
        posting: posting.reference(held.goal),
        report_id: request.report_id,
        original_request_id: request.original_request_id,
        entry,
    })
}

pub(crate) fn check_report_response(
    pair: PreparedPair<'_>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportResponseRequest,
) -> ReportResponseResult {
    let Ok(selection) = ReportSelection::from_entry(held, posting) else {
        return ReportResponseResult::Unavailable;
    };
    let Ok(physical) = physical_scope(&pair, custody) else {
        return ReportResponseResult::Unavailable;
    };
    if check_owner(held, custody).is_err() || request.validate_input().is_err() {
        return ReportResponseResult::Unavailable;
    }
    let result = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        Ok((|| {
            schema::validate(rows, selection.applicant, &physical)?;
            exact_response(rows, &selection, held, posting, request)
        })())
    });
    if check_owner(held, custody).is_err() {
        return ReportResponseResult::Unavailable;
    }
    match result {
        Ok(Ok(value)) => value,
        Ok(Err(_)) => ReportResponseResult::Unavailable,
        Err(_) => ReportResponseResult::Unconfirmed,
    }
}

struct Offer {
    scope: HistoryEntryScope,
    physical: [u8; 32],
    identity: ReportIdentity,
    revision: i64,
    sequence: i64,
    request_id: Uuid,
    submitted: Option<ReportResponseRequest>,
}

impl Offer {
    fn matches(&self, request: &ReportResponseRequest) -> bool {
        self.identity == request.identity()
            && self.request_id == request.request_id
            && self.revision == request.expected_revision
            && self.sequence == request.expected_sequence
            && self
                .submitted
                .as_ref()
                .is_none_or(|frozen| frozen == request)
    }
}

/// A ticket authorizes a single deliberate choice in the original child only.
/// Reading responses (including an exact Check) never mints a ticket.
#[derive(Default)]
pub(crate) struct ReportResponseForm {
    pending: Mutex<Option<Offer>>,
}

impl ReportResponseForm {
    pub(super) fn has_pending(&self) -> Result<bool, PrivateStoreUnavailable> {
        let state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        Ok(state
            .as_ref()
            .is_some_and(|offer| offer.submitted.is_some()))
    }

    pub(super) fn settled_in_snapshot(
        &self,
        snapshot: Option<(&PreparedRows<'_>, &[u8; 32])>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        let Some(offer) = state.as_ref() else {
            return Ok(true);
        };
        let Some(request) = &offer.submitted else {
            return Ok(true);
        };
        let Some((rows, physical)) = snapshot else {
            return Ok(false);
        };
        check_owner(held, custody)?;
        if *physical != offer.physical || offer.scope != HistoryEntryScope::current(held, posting)?
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(matches!(
            exact_response(rows, &offer.scope.selection, held, posting, request)?,
            ReportResponseResult::CommittedResponse { .. }
        ))
    }

    pub(super) fn settled(
        &self,
        pair: Option<PreparedPair<'_>>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<bool, PrivateStoreUnavailable> {
        if !self.has_pending()? {
            return Ok(true);
        }
        let Some(pair) = pair else {
            return Ok(false);
        };
        let physical = physical_scope(&pair, custody)?;
        let ready = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
            schema::validate(rows, held.applicant.applicant_id, &physical)?;
            self.settled_in_snapshot(Some((rows, &physical)), custody, held, posting)
        })?;
        check_owner(held, custody)?;
        Ok(ready)
    }

    pub(crate) fn offer(
        &self,
        pair: PreparedPair<'_>,
        custody: &dyn ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        identity: &ReportIdentity,
        expected_revision: i64,
    ) -> Result<(Uuid, i64), PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        let physical = physical_scope(&pair, custody)?;
        check_owner(held, custody)?;
        let mut state = self.pending.lock().map_err(|_| PrivateStoreUnavailable)?;
        let previous = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
            schema::validate(rows, scope.selection.applicant, &physical)?;
            if let Some(offer) = state.as_ref() {
                if offer.scope != scope || offer.physical != physical {
                    return Err(PrivateStoreUnavailable);
                }
                if let Some(request) = &offer.submitted
                    && !matches!(
                        exact_response(rows, &scope.selection, held, posting, request)?,
                        ReportResponseResult::CommittedResponse { .. }
                    )
                {
                    return Err(PrivateStoreUnavailable);
                }
            }
            timeline(rows, &scope.selection, held, posting, *identity, Read::Last)
        })?;
        check_owner(held, custody)?;
        if !previous.may_append(expected_revision) {
            return Err(PrivateStoreUnavailable);
        }
        let request_id = Uuid::new_v4();
        *state = Some(Offer {
            scope,
            physical,
            identity: *identity,
            revision: expected_revision,
            sequence: previous.total,
            request_id,
            submitted: None,
        });
        Ok((request_id, previous.total))
    }

    pub(crate) fn save(
        &self,
        request: &ReportResponseRequest,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        write_pair: PreparedPair<'_>,
        read_pair: PreparedPair<'_>,
    ) -> ReportResponseResult {
        let held = settlement.original;
        let posting = settlement.posting;
        let Ok(scope) = HistoryEntryScope::current(held, posting) else {
            return ReportResponseResult::Unavailable;
        };
        let Ok(physical) = physical_scope(&read_pair, custody) else {
            return ReportResponseResult::Unavailable;
        };
        if check_owner(held, custody).is_err()
            || request.validate_input().is_err()
            || !(settlement.current)(PreparedPairUse::OriginalObjects)
            || physical_scope(&write_pair, custody).ok() != Some(physical)
        {
            return ReportResponseResult::Unavailable;
        }
        {
            let Ok(mut state) = self.pending.lock() else {
                return ReportResponseResult::Unavailable;
            };
            if state.as_ref().is_some_and(|offer| {
                offer.scope != scope
                    || offer.physical != physical
                    || (offer.request_id == request.request_id && !offer.matches(request))
            }) {
                return ReportResponseResult::Unavailable;
            }
            // An acknowledged or lost Save is still the same response after a
            // correction, a later reply or a withdrawal. Never submit twice.
            let exact = check_report_response(
                admission::lend_report_pair(&read_pair),
                custody,
                held,
                posting,
                request,
            );
            if !matches!(exact, ReportResponseResult::Unconfirmed) {
                return exact;
            }
            let Some(offer) = state.as_mut().filter(|offer| offer.matches(request)) else {
                return ReportResponseResult::Unconfirmed;
            };
            if offer.submitted.is_some() {
                return ReportResponseResult::Unconfirmed;
            }
            offer.submitted = Some(request.clone());
        }
        let joined = admission::ReportCommitCustody {
            store: custody,
            settlement,
        };
        let mut stale = false;
        let outcome = write_prepared_pair(write_pair, &joined, |rows| {
            let selection = &scope.selection;
            check_owner(held, custody)?;
            schema::validate(rows, selection.applicant, &physical)?;
            let previous = timeline(
                rows,
                selection,
                held,
                posting,
                request.identity(),
                Read::Exact(request),
            )?;
            if !previous.entries.is_empty() {
                return Ok(());
            }
            if !previous.may_append(request.expected_revision)
                || previous.total != request.expected_sequence
            {
                stale = true;
                return Err(PrivateStoreUnavailable);
            }
            // A response cannot arrive before the reported application.
            if request
                .received_on
                .as_deref()
                .zip(previous.current.application_date.as_deref())
                .is_some_and(|(received, applied)| received < applied)
            {
                return Err(PrivateStoreUnavailable);
            }
            let recorded_at = time::OffsetDateTime::now_utc().unix_timestamp();
            if recorded_at < previous.current.changed_at || recorded_at < previous.last_recorded_at
            {
                return Err(PrivateStoreUnavailable);
            }
            let digest = request.digest(selection, recorded_at)?;
            schema::enable_responses(rows)?;
            rows.execute(
                "INSERT INTO report_responses(report,sequence,request,original_request,revision,response,received_on,note,recorded_at,intent_digest)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![request.report_id.as_bytes(),request.expected_sequence+1,request.request_id.as_bytes(),
                    request.original_request_id.as_bytes(),request.expected_revision,request.response.stored(),
                    request.received_on,request.note,recorded_at,digest])?;
            check_owner(held, custody)
        });
        if !(settlement.current)(PreparedPairUse::OriginalObjects)
            || check_owner(held, custody).is_err()
        {
            return ReportResponseResult::Unavailable;
        }
        let exact = check_report_response(read_pair, custody, held, posting, request);
        if outcome == PreparedPairResult::RolledBack
            && matches!(exact, ReportResponseResult::Unconfirmed)
        {
            let Ok(mut state) = self.pending.lock() else {
                return ReportResponseResult::Unavailable;
            };
            if state.as_ref().is_some_and(|offer| {
                offer.scope == scope
                    && offer.physical == physical
                    && offer.submitted.as_ref() == Some(request)
            }) {
                *state = None;
            }
            return if stale {
                ReportResponseResult::Stale
            } else {
                ReportResponseResult::Unavailable
            };
        }
        exact
    }
}
