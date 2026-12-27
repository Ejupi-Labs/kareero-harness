//! Settlement on the original protected pair and passive local inspection.
use super::{
    ChargedSearchStart, CurrentRetainedGoal, HEADER_BYTES, Header, MAX_PROFILE_COLLECTIONS,
    PAGE_BYTES, RetainedSearchHeader, RetainedShelfOrigin, ShelfStore, UNAVAILABLE, operation_key,
    retained_outcome, start_origin, uuid,
};
use crate::{
    AccessError, PageRead, ProviderFailure, ReadFailure, ReadOperation, RetryDelay, ReviewedBrief,
    budget::{Rows, Settlement, retry_deadline, settle_rows},
};
use private_sqlite::{
    PantaFirstIdentity, PantaForget, PantaOutcomeWitness, PantaRemovedAccounting,
    PantaRemovedSettlement,
};
use retained_outcome::{Binding, decode, encode};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub use super::retained_outcome::{
    Failure as RetainedFirstFailure, Outcome as RetainedFirstOutcome,
};

/// Evidence from the native owner of the actual dispatch boundary. An unknown
/// handoff or result must keep its charge unresolved and never call settlement.
pub(crate) enum FirstSettlement {
    WithdrawnBeforeHandoff,
    RemovedBeforePoll(RemovedBeforePoll),
    DispatchedFailure(ReadFailure),
    ResponseFailure {
        failure: ProviderFailure,
        request_id: Option<String>,
    },
    Page {
        page: PageRead,
        request_id: Option<String>,
    },
}

/// A private proof bound to this exact charge by the protected snapshot.
pub(crate) struct RemovedBeforePoll {
    marker: [u8; 53],
}

pub(crate) enum FirstSendRead {
    Live,
    RemovedBeforePoll(RemovedBeforePoll),
}

/// A passive local answer. It carries no authority to dispatch or disclose.
pub enum RetainedFirstResult {
    InFlight,
    Settled {
        observed: i64,
        outcome: RetainedFirstOutcome,
    },
}

#[derive(Clone)]
pub(crate) struct FirstCharge {
    pub consent: Uuid,
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief_id: Uuid,
    pub started: i64,
    pub operation: ReadOperation,
    pub brief: ReviewedBrief,
}

impl ChargedSearchStart {
    /// Settle the one original debit, independently of the initiating entry.
    /// The detached native worker supplies only positively witnessed evidence.
    pub(super) fn verified_charge(&self) -> Result<&FirstCharge, AccessError> {
        let charge = &self.charge;
        if (self.consent, self.goal, self.collection, self.brief_id)
            != (
                charge.consent,
                charge.goal,
                charge.collection,
                charge.brief_id,
            )
            || charge.operation.first_brief() != Some(&charge.brief)
            || charge.operation.reviewed_identity()
                != (charge.brief_id, &charge.brief.first_page_url())
        {
            return Err(UNAVAILABLE);
        }
        Ok(charge)
    }

    pub(super) fn settle_first(
        &self,
        evidence: FirstSettlement,
        now: i64,
    ) -> Result<(), AccessError> {
        let charge = self.verified_charge()?;
        self.history.settle_first(charge, evidence, now)
    }
}

/// Native comparison evidence for one validated first link. The projection
/// may omit private operation information or normalize display fields.
#[derive(Clone, PartialEq, Eq)]
pub struct RetainedFirstWitness {
    store: [u8; 32],
    removal_supported: bool,
    goal: Uuid,
    collection: Uuid,
    consent: Uuid,
    brief: Uuid,
    header: Vec<u8>,
    operation: [u8; 32],
    origin: [u8; 32],
    started: i64,
    commit: Option<FirstCommit>,
}

/// Inert native request facts for the verified original selection. This is
/// comparison evidence only and must never authorize dispatch or serve as consent.
#[derive(PartialEq, Eq)]
pub struct RetainedNextCandidate {
    original: RetainedFirstWitness,
    url: url::Url,
    offset: u16,
}

impl RetainedNextCandidate {
    /// Canonical URL of the derived GET. The caller cannot supply a URL.
    pub fn url(&self) -> &url::Url {
        &self.url
    }

    pub fn offset(&self) -> u16 {
        self.offset
    }

    pub fn brief_id(&self) -> Uuid {
        self.original.brief
    }
}

/// A native, single-use review of the exact first result that was displayed.
pub struct RetainedForgetReview {
    witness: RetainedFirstWitness,
    operation: Uuid,
}

impl RetainedForgetReview {
    pub fn operation(&self) -> Uuid {
        self.operation
    }
    pub fn goal(&self) -> Uuid {
        self.witness.goal
    }
    pub fn collection(&self) -> Uuid {
        self.witness.collection
    }
    pub fn consent(&self) -> Uuid {
        self.witness.consent
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetainedForgetStatus {
    Confirmed,
    Uncertain,
}

impl RetainedFirstWitness {
    pub fn removal_supported(&self) -> bool {
        self.removal_supported
    }

    fn identity(&self) -> PantaFirstIdentity {
        PantaFirstIdentity {
            goal: self.goal,
            collection: self.collection,
            brief: self.brief,
            consent: self.consent,
            started: self.started,
            operation: self.operation,
            origin: self.origin,
        }
    }
}

impl CurrentRetainedGoal<'_> {
    pub fn review_forget(
        &self,
        origin: &RetainedShelfOrigin,
        witness: &RetainedFirstWitness,
    ) -> Result<RetainedForgetReview, AccessError> {
        self.with_forget_review(origin, witness, Ok)
    }

    pub fn with_forget_review<T>(
        &self,
        origin: &RetainedShelfOrigin,
        witness: &RetainedFirstWitness,
        project: impl FnOnce(RetainedForgetReview) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let history = self.original_forget_history(origin)?;
        if witness.goal != self.goal || witness.store != history.binding() {
            return Err(AccessError::NoCurrentReview);
        }
        history.read(|rows| {
            exact_forget_witness(rows, witness)?;
            project(RetainedForgetReview {
                witness: witness.clone(),
                operation: Uuid::new_v4(),
            })
        })
    }

    pub fn confirm_forget(
        &self,
        origin: &RetainedShelfOrigin,
        review: RetainedForgetReview,
    ) -> Result<RetainedForgetStatus, AccessError> {
        let history = self.original_forget_history(origin)?;
        if review.goal() != self.goal || review.witness.store != history.binding() {
            return Err(AccessError::NoCurrentReview);
        }
        history.forget_first(&review)
    }

    pub fn check_forget(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        operation: Uuid,
    ) -> Result<RetainedForgetStatus, AccessError> {
        self.with_checked_forget(origin, collection, consent, operation, Ok)
    }

    pub fn with_checked_forget<T>(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        operation: Uuid,
        project: impl FnOnce(RetainedForgetStatus) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let history = self.original_forget_history(origin)?;
        if operation.is_nil() {
            return Err(AccessError::NoCurrentReview);
        }
        history.read(|rows| {
            if !rows.has_removal_index() {
                return Err(AccessError::NoCurrentReview);
            }
            project(
                if removed_link(rows, history.binding(), self.goal, collection, consent)?
                    .is_some_and(|link| link.operation == operation)
                {
                    RetainedForgetStatus::Confirmed
                } else {
                    RetainedForgetStatus::Uncertain
                },
            )
        })
    }

    fn original_forget_history<'b>(
        &self,
        origin: &'b RetainedShelfOrigin,
    ) -> Result<&'b crate::budget::ProtectedBudget, AccessError> {
        if self.goal != origin.goal {
            return Err(AccessError::NoCurrentReview);
        }
        let ShelfStore::Protected(history) = &origin.original else {
            return Err(AccessError::NoCurrentReview);
        };
        history.verify_profile(&self.searches.profile)?;
        Ok(history)
    }

    /// Compute from the same pinned store and goal as the shelf. This is purely
    /// local; a final caller may repeat it under the current reply authority.
    pub fn with_original_first_result<T>(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        project: impl FnOnce(RetainedFirstResult) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.with_original_first_selection(origin, collection, consent, |_, result, _| {
            project(result)
        })
    }

    /// Derive passive continuation facts from the exact first page the native
    /// host displayed. The host must independently guard its current entry.
    /// A valid terminal first page returns no continuation.
    pub fn derive_original_next(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        shown: &RetainedFirstWitness,
    ) -> Result<Option<RetainedNextCandidate>, AccessError> {
        self.with_original_next(
            origin,
            collection,
            consent,
            shown,
            |original, offset, read| {
                Ok(RetainedNextCandidate {
                    original,
                    url: read.reviewed_identity().1.clone(),
                    offset,
                })
            },
        )
    }

    fn with_original_next<T>(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        shown: &RetainedFirstWitness,
        project: impl FnOnce(RetainedFirstWitness, u16, ReadOperation) -> Result<T, AccessError>,
    ) -> Result<Option<T>, AccessError> {
        self.with_original_first_selection(origin, collection, consent, |_, result, witness| {
            if &witness != shown {
                return Err(AccessError::NoCurrentReview);
            }
            let RetainedFirstResult::Settled {
                outcome: RetainedFirstOutcome::Page { page, .. },
                ..
            } = result
            else {
                return Err(AccessError::NoCurrentReview);
            };
            if page.offset != 0 {
                return Err(AccessError::LocalStateUnavailable);
            }
            let Some(offset) = page.next_offset else {
                return Ok(None);
            };
            let operation = PageRead::next_from_retained_first(witness.brief, *page)
                .ok_or(AccessError::LocalStateUnavailable)?;
            project(witness, offset, operation).map(Some)
        })
    }

    #[cfg(test)]
    pub(crate) fn decode_original_next_fixture(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        shown: &RetainedFirstWitness,
        reply: &crate::transport::Reply,
    ) -> Result<crate::SearchPage, AccessError> {
        self.with_original_next(origin, collection, consent, shown, |_, _, read| match read
            .decode(reply)
        {
            Ok(crate::ReadData::Page(page)) => Ok(page.page().clone()),
            _ => Err(AccessError::LocalStateUnavailable),
        })?
        .ok_or(AccessError::NoCurrentReview)
    }

    /// Read the header, outcome and comparison evidence from the very same
    /// validated row in the original protected snapshot.
    pub fn with_original_first_selection<T>(
        &self,
        origin: &RetainedShelfOrigin,
        collection: Uuid,
        consent: Uuid,
        project: impl FnOnce(
            RetainedSearchHeader,
            RetainedFirstResult,
            RetainedFirstWitness,
        ) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        if self.goal != origin.goal {
            return Err(AccessError::NoCurrentReview);
        }
        let ShelfStore::Protected(history) = &origin.original else {
            return Err(AccessError::NoCurrentReview);
        };
        history.verify_profile(&self.searches.profile)?;
        history.read(|rows| {
            let first = first_link(
                rows,
                history.binding(),
                consent,
                Some((self.goal, collection)),
            )?
            .ok_or(AccessError::NoCurrentReview)?;
            let header = RetainedSearchHeader {
                collection: first.collection,
                goal: first.goal,
                brief_id: first.brief_id,
                start_consent: consent,
                created: first.started,
                brief: first.brief.clone(),
            };
            let witness = first.witness(history.binding(), consent, rows.has_removal_index());
            project(header, first.result, witness)
        })
    }
}

struct FirstLink {
    goal: Uuid,
    collection: Uuid,
    brief_id: Uuid,
    brief: ReviewedBrief,
    header: Vec<u8>,
    operation: [u8; 32],
    origin: [u8; 32],
    started: i64,
    last_clock: i64,
    provider_hold: i64,
    result: RetainedFirstResult,
    commit: Option<FirstCommit>,
}

impl FirstLink {
    fn witness(
        &self,
        store: [u8; 32],
        consent: Uuid,
        removal_supported: bool,
    ) -> RetainedFirstWitness {
        RetainedFirstWitness {
            store,
            removal_supported,
            goal: self.goal,
            collection: self.collection,
            consent,
            brief: self.brief_id,
            header: self.header.clone(),
            operation: self.operation,
            origin: self.origin,
            started: self.started,
            commit: self.commit,
        }
    }
}

const SELECT_FIRST: &str = "SELECT
    CASE WHEN length(CAST(c.goal AS BLOB))=36 THEN c.goal END,
    CASE WHEN length(CAST(c.collection AS BLOB))=36 THEN c.collection END,
    CASE WHEN length(CAST(c.brief AS BLOB))=36 THEN c.brief END,
    CASE WHEN length(CAST(a.brief AS BLOB))=36 THEN a.brief END,
    c.created,c.provider='Panta',
    CASE WHEN length(c.header) BETWEEN 1 AND 4096 THEN c.header END,
    CASE WHEN length(a.operation)=32 THEN a.operation END,
    CASE WHEN length(l.origin)=32 THEN l.origin END,
    a.started,l.ordinal,a.admission_version,
    CASE WHEN length(CAST(a.state AS BLOB)) BETWEEN 1 AND 9 THEN a.state END,
    a.retry_at,p.last_clock,p.hold_until,o.consent IS NOT NULL,o.format,o.observed,
    CASE WHEN length(o.outcome) BETWEEN 1 AND 65536 THEN o.outcome END,
    CASE WHEN length(o.digest)=32 THEN o.digest END
    FROM collection_attempts l JOIN retained_collections c ON c.collection=l.collection
    JOIN attempts a ON a.consent=l.consent JOIN provider p ON p.singleton=1
    LEFT JOIN retained_outcomes o ON o.consent=l.consent WHERE l.consent=?1
      AND (?2 IS NULL OR (c.goal=?2 AND c.collection=?3))";

fn first_link(
    rows: &Rows<'_>,
    store: [u8; 32],
    consent: Uuid,
    scope: Option<(Uuid, Uuid)>,
) -> Result<Option<FirstLink>, AccessError> {
    let (goal, collection) = scope.map_or((None, None), |(goal, collection)| {
        (Some(goal.to_string()), Some(collection.to_string()))
    });
    let query = if rows.has_removal_index() {
        format!("{SELECT_FIRST} AND c.removed=0")
    } else {
        SELECT_FIRST.to_owned()
    };
    rows.query_row(
        &query,
        params![consent.to_string(), goal, collection],
        |row| Ok(read_link(row, store, consent)),
    )
    .optional()?
    .transpose()
}

fn exact_forget_witness(
    rows: &Rows<'_>,
    witness: &RetainedFirstWitness,
) -> Result<(), AccessError> {
    if !rows.has_removal_index() {
        return Err(AccessError::NoCurrentReview);
    }
    let live = first_link(
        rows,
        witness.store,
        witness.consent,
        Some((witness.goal, witness.collection)),
    )?
    .ok_or(AccessError::NoCurrentReview)?;
    if live.witness(witness.store, witness.consent, true) != *witness {
        return Err(AccessError::NoCurrentReview);
    }
    Ok(())
}

pub(crate) fn prepare_forget(
    rows: &Rows<'_>,
    store: [u8; 32],
    review: &RetainedForgetReview,
) -> Result<PantaForget, AccessError> {
    let witness = &review.witness;
    if witness.store != store {
        return Err(AccessError::NoCurrentReview);
    }
    exact_forget_witness(rows, witness)?;
    let first = witness.identity();
    Ok(PantaForget {
        marker: removal_marker(witness.store, &first, review.operation),
        first,
        header: witness.header.clone(),
        outcome: witness.commit.map(|commit| PantaOutcomeWitness {
            observed: commit.observed,
            digest: commit.digest,
        }),
    })
}

const REMOVAL_TAG: [u8; 5] = [0, b'K', b'R', b'F', 1];

fn removal_marker(store: [u8; 32], first: &PantaFirstIdentity, operation: Uuid) -> [u8; 53] {
    let digest = Sha256::new()
        .chain_update(b"Panta retained removal v1")
        .chain_update(store)
        .chain_update(first.goal.as_bytes())
        .chain_update(first.collection.as_bytes())
        .chain_update(first.brief.as_bytes())
        .chain_update(first.consent.as_bytes())
        .chain_update([1])
        .chain_update(first.started.to_be_bytes())
        .chain_update(first.operation)
        .chain_update(first.origin)
        .chain_update(operation.as_bytes())
        .chain_update([1])
        .finalize();
    let mut marker = [0; 53];
    marker[..5].copy_from_slice(&REMOVAL_TAG);
    marker[5..21].copy_from_slice(operation.as_bytes());
    marker[21..].copy_from_slice(&digest);
    marker
}

struct RemovedLink {
    first: PantaFirstIdentity,
    marker: [u8; 53],
    operation: Uuid,
    in_flight: bool,
    retry_at: i64,
    last_clock: i64,
    provider_hold: i64,
}

fn removed_link(
    rows: &Rows<'_>,
    store: [u8; 32],
    goal: Uuid,
    collection: Uuid,
    consent: Uuid,
) -> Result<Option<RemovedLink>, AccessError> {
    if !rows.has_removal_index() {
        return Ok(None);
    }
    rows.query_row(
        &format!("{SELECT_FIRST} AND c.removed=1"),
        params![
            consent.to_string(),
            goal.to_string(),
            collection.to_string()
        ],
        |row| Ok(read_removed_link(row, store, consent)),
    )
    .optional()?
    .transpose()
}

fn read_removed_link(
    row: &rusqlite::Row<'_>,
    store: [u8; 32],
    consent: Uuid,
) -> Result<RemovedLink, AccessError> {
    let id = |column| uuid(row.get_ref(column)?.as_str().map_err(|_| UNAVAILABLE)?);
    let blob = |column| row.get_ref(column)?.as_blob().map_err(|_| UNAVAILABLE);
    let first = PantaFirstIdentity {
        goal: id(0usize)?,
        collection: id(1usize)?,
        brief: id(2usize)?,
        consent,
        started: row.get(9)?,
        operation: blob(7usize)?.try_into().map_err(|_| UNAVAILABLE)?,
        origin: blob(8usize)?.try_into().map_err(|_| UNAVAILABLE)?,
    };
    let marker: [u8; 53] = blob(6usize)?.try_into().map_err(|_| UNAVAILABLE)?;
    let operation = Uuid::from_slice(&marker[5..21]).map_err(|_| UNAVAILABLE)?;
    let last_clock = row.get(14)?;
    let provider_hold = row.get(15)?;
    let state: String = row.get(12)?;
    let retry_at: i64 = row.get(13)?;
    if first.brief != id(3usize)?
        || first.started != row.get::<_, i64>(4)?
        || !row.get::<_, bool>(5)?
        || first.started < 0
        || last_clock < first.started
        || row.get::<_, i64>(10)? != 1
        || row.get::<_, i64>(11)? != 3
        || row.get::<_, bool>(16)?
        || operation.is_nil()
        || marker != removal_marker(store, &first, operation)
        || !match state.as_str() {
            "in_flight" | "finished" => retry_at == 0,
            "retryable" => retry_at > first.started || retry_at == i64::MAX,
            _ => false,
        }
    {
        return Err(UNAVAILABLE);
    }
    Ok(RemovedLink {
        first,
        marker,
        operation,
        in_flight: state == "in_flight",
        retry_at,
        last_clock,
        provider_hold,
    })
}

pub(crate) fn verify_forgotten(
    rows: &Rows<'_>,
    store: [u8; 32],
    review: &RetainedForgetReview,
) -> Result<(), AccessError> {
    let removed = removed_link(
        rows,
        store,
        review.goal(),
        review.collection(),
        review.consent(),
    )?
    .ok_or(UNAVAILABLE)?;
    if removed.marker != removal_marker(store, &review.witness.identity(), review.operation) {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

fn read_link(
    row: &rusqlite::Row<'_>,
    store: [u8; 32],
    consent: Uuid,
) -> Result<FirstLink, AccessError> {
    let identity = |column: usize| uuid(row.get_ref(column)?.as_str().map_err(|_| UNAVAILABLE)?);
    let blob = |column: usize| row.get_ref(column)?.as_blob().map_err(|_| UNAVAILABLE);
    let goal = identity(0)?;
    let collection = identity(1)?;
    let brief_id = identity(2)?;
    let started: i64 = row.get(9)?;
    let last_clock: i64 = row.get(14)?;
    if brief_id != identity(3)?
        || row.get::<_, i64>(4)? != started
        || !row.get::<_, bool>(5)?
        || started < 0
        || last_clock < started
        || row.get::<_, i64>(10)? != 1
        || row.get::<_, i64>(11)? != 3
    {
        return Err(UNAVAILABLE);
    }
    let header = blob(6)?;
    if !(1..=HEADER_BYTES).contains(&header.len()) {
        return Err(UNAVAILABLE);
    }
    let operation: [u8; 32] = blob(7)?.try_into().map_err(|_| UNAVAILABLE)?;
    let origin: [u8; 32] = blob(8)?.try_into().map_err(|_| UNAVAILABLE)?;
    let brief = serde_json::from_slice::<Header>(header)
        .map_err(|_| UNAVAILABLE)?
        .brief()?;
    if operation_key(&brief) != operation
        || start_origin(collection, goal, brief_id, consent, started, header) != origin
        || serde_json::to_vec(&Header::from_brief(&brief)).map_err(|_| UNAVAILABLE)? != header
    {
        return Err(UNAVAILABLE);
    }

    let state = row.get_ref(12)?.as_str().map_err(|_| UNAVAILABLE)?;
    let retry_at: i64 = row.get(13)?;
    let hold: i64 = row.get(15)?;
    let has_outcome: bool = row.get(16)?;
    let (result, commit) = if state == "in_flight" && !has_outcome && retry_at == 0 {
        (RetainedFirstResult::InFlight, None)
    } else {
        if !has_outcome || row.get::<_, i64>(17)? != 1 {
            return Err(UNAVAILABLE);
        }
        let observed: i64 = row.get(18)?;
        if !(started..=last_clock).contains(&observed) {
            return Err(UNAVAILABLE);
        }
        let bytes = blob(19)?;
        if !(1..=PAGE_BYTES).contains(&bytes.len()) {
            return Err(UNAVAILABLE);
        }
        let digest: [u8; 32] = blob(20)?.try_into().map_err(|_| UNAVAILABLE)?;
        let binding = Binding {
            store,
            goal,
            collection,
            brief_id,
            consent,
            brief: &brief,
            header,
            operation,
            origin,
            started,
            observed,
            ordinal: 1,
            format: 1,
        };
        let outcome = decode(&binding, bytes, &digest)?;
        let (expected_state, deadline, provider_wide) = match &outcome {
            RetainedFirstOutcome::Failure { failure, .. } => match failure {
                RetainedFirstFailure::Dispatched {
                    retry_at: Some(deadline),
                    ..
                } => ("retryable", *deadline, false),
                RetainedFirstFailure::Response {
                    retry_at: Some(deadline),
                    ..
                } => ("retryable", *deadline, true),
                _ => ("finished", 0, false),
            },
            RetainedFirstOutcome::Page { .. } => ("finished", 0, false),
        };
        if state != expected_state || retry_at != deadline || (provider_wide && hold < deadline) {
            return Err(UNAVAILABLE);
        }
        (
            RetainedFirstResult::Settled { observed, outcome },
            Some(FirstCommit { observed, digest }),
        )
    };
    Ok(FirstLink {
        goal,
        collection,
        brief_id,
        brief,
        header: header.to_vec(),
        operation,
        origin,
        started,
        last_clock,
        provider_hold: hold,
        result,
        commit,
    })
}

/// Check the first-only state layout without reading any outcome payload.
pub(crate) fn validate_first_structure(rows: &Rows<'_>) -> Result<(), AccessError> {
    let condition = if rows.has_removal_index() {
        "(c.removed=0 AND (a.state='in_flight')<>(o.consent IS NULL))
          OR (c.removed=1 AND (o.consent IS NOT NULL OR length(c.header)<>53
                              OR substr(c.header,1,5)<>x'004b524601'))"
    } else {
        "(a.state='in_flight')<>(o.consent IS NULL)"
    };
    let invalid: bool = rows.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM collection_attempts l
         JOIN retained_collections c ON c.collection=l.collection
         JOIN attempts a ON a.consent=l.consent
         LEFT JOIN retained_outcomes o ON o.consent=l.consent
         WHERE l.ordinal<>1 OR {condition})"
        ),
        [],
        |row| row.get(0),
    )?;
    if invalid {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

/// Validate every retained link under an ordinary or retained protected access.
/// The first-only format permits exactly one link per live collection.
pub(crate) fn validate_links(rows: &Rows<'_>, store: [u8; 32]) -> Result<(), AccessError> {
    if rows.has_removal_index() {
        validate_first_structure(rows)?;
        for offset in 0..=MAX_PROFILE_COLLECTIONS {
            let next = rows
                .query_row(
                    "SELECT CASE WHEN length(CAST(l.consent AS BLOB))=36 THEN l.consent END
                 FROM retained_collections c INDEXED BY active_collections_by_goal
                 LEFT JOIN collection_attempts l ON l.collection=c.collection
                 WHERE c.removed=0 ORDER BY c.goal,c.created,c.collection LIMIT 1 OFFSET ?1",
                    [offset],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let Some(consent) = next else { return Ok(()) };
            if offset == MAX_PROFILE_COLLECTIONS {
                return Err(UNAVAILABLE);
            }
            first_link(rows, store, uuid(&consent)?, None)?.ok_or(UNAVAILABLE)?;
        }
        return Err(UNAVAILABLE);
    }
    let mut previous = None;
    for count in 0..=MAX_PROFILE_COLLECTIONS {
        let next = rows.query_row(
            "SELECT CASE WHEN length(CAST(consent AS BLOB))=36 THEN consent END FROM collection_attempts WHERE (?1 IS NULL OR consent>?1) ORDER BY consent LIMIT 1",
            [&previous], |row| row.get::<_, String>(0),
        ).optional()?;
        let Some(consent) = next else { return Ok(()) };
        if count == MAX_PROFILE_COLLECTIONS {
            return Err(UNAVAILABLE);
        }
        first_link(rows, store, uuid(&consent)?, None)?.ok_or(UNAVAILABLE)?;
        previous = Some(consent);
    }
    Ok(())
}

const INSERT_FIRST: &str = "INSERT INTO retained_outcomes(consent,format,observed,outcome,digest) SELECT ?1,1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM attempts a JOIN collection_attempts l ON a.consent=l.consent WHERE a.consent=?1 AND a.state='in_flight' AND a.started<=?2 AND l.ordinal=1)";

fn settled_outcome(
    evidence: FirstSettlement,
    observed: i64,
    operation: &ReadOperation,
) -> Result<(RetainedFirstOutcome, Settlement), AccessError> {
    use RetainedFirstFailure as Failure;
    use RetainedFirstOutcome as Outcome;
    let (failure, request_id, settlement) = match evidence {
        FirstSettlement::WithdrawnBeforeHandoff => (Failure::Withdrawn, None, Settlement::Finished),
        FirstSettlement::RemovedBeforePoll(_) => return Err(UNAVAILABLE),
        FirstSettlement::DispatchedFailure(failure) => {
            let delay = RetryDelay::Seconds(10);
            (
                Failure::Dispatched {
                    failure,
                    retry_at: Some(retry_deadline(delay, observed)),
                },
                None,
                Settlement::Retry {
                    delay,
                    provider_wide: false,
                },
            )
        }
        FirstSettlement::ResponseFailure {
            failure,
            request_id,
        } => {
            let (retry_at, settlement) = match failure {
                ProviderFailure::RateLimited(delay) | ProviderFailure::Unavailable(delay) => (
                    Some(retry_deadline(delay, observed)),
                    Settlement::Retry {
                        delay,
                        provider_wide: true,
                    },
                ),
                _ => (None, Settlement::Finished),
            };
            (
                Failure::Response { failure, retry_at },
                request_id,
                settlement,
            )
        }
        FirstSettlement::Page { page, request_id } => {
            let page = Box::new(page.into_original_first(operation)?);
            return Ok((Outcome::Page { page, request_id }, Settlement::Finished));
        }
    };
    Ok((
        Outcome::Failure {
            failure,
            request_id,
        },
        settlement,
    ))
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct FirstCommit {
    pub observed: i64,
    pub digest: [u8; 32],
}

fn in_flight_link(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
) -> Result<FirstLink, AccessError> {
    let first = first_link(
        rows,
        store,
        charge.consent,
        Some((charge.goal, charge.collection)),
    )?
    .ok_or(UNAVAILABLE)?;
    let exact = charge.operation.reviewed_identity();
    if !matches!(first.result, RetainedFirstResult::InFlight)
        || (first.goal, first.collection, first.brief_id, first.started)
            != (
                charge.goal,
                charge.collection,
                charge.brief_id,
                charge.started,
            )
        || first.brief != charge.brief
        || charge.operation.first_brief() != Some(&charge.brief)
        || exact.0 != charge.brief_id
        || exact.1 != &charge.brief.first_page_url()
    {
        return Err(UNAVAILABLE);
    }
    Ok(first)
}

pub(crate) fn checked_first_send(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
    now: i64,
) -> Result<FirstSendRead, AccessError> {
    if let Some(removed) =
        removed_link(rows, store, charge.goal, charge.collection, charge.consent)?
    {
        verify_removed_charge(&removed, charge)?;
        if !removed.in_flight || now < removed.last_clock || now < removed.provider_hold {
            return Err(UNAVAILABLE);
        }
        return Ok(FirstSendRead::RemovedBeforePoll(RemovedBeforePoll {
            marker: removed.marker,
        }));
    }
    let first = in_flight_link(rows, store, charge)?;
    if now < first.last_clock || now < first.provider_hold {
        return Err(UNAVAILABLE);
    }
    Ok(FirstSendRead::Live)
}

fn verify_page_receipt(
    outcome: &RetainedFirstOutcome,
    started: i64,
    observed: i64,
) -> Result<(), AccessError> {
    if let RetainedFirstOutcome::Page { page, request_id } = outcome {
        let receipt_ms = page
            .received_at
            .unix_timestamp_nanos()
            .div_euclid(1_000_000);
        if !(i128::from(started)..=i128::from(observed)).contains(&receipt_ms)
            || request_id
                .as_deref()
                .is_some_and(|id| !crate::transport::valid_request_id(id))
        {
            return Err(UNAVAILABLE);
        }
    }
    Ok(())
}

pub(crate) fn has_removed_charge(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
) -> Result<bool, AccessError> {
    Ok(removed_link(rows, store, charge.goal, charge.collection, charge.consent)?.is_some())
}

fn exact_removed_charge(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
) -> Result<RemovedLink, AccessError> {
    let removed = removed_link(rows, store, charge.goal, charge.collection, charge.consent)?
        .ok_or(UNAVAILABLE)?;
    verify_removed_charge(&removed, charge)?;
    Ok(removed)
}

fn verify_removed_charge(removed: &RemovedLink, charge: &FirstCharge) -> Result<(), AccessError> {
    let brief = serde_json::to_vec(&Header::from_brief(&charge.brief)).map_err(|_| UNAVAILABLE)?;
    let checked_origin = start_origin(
        charge.collection,
        charge.goal,
        charge.brief_id,
        charge.consent,
        charge.started,
        &brief,
    );
    if removed.first.brief != charge.brief_id
        || removed.first.started != charge.started
        || removed.first.operation != operation_key(&charge.brief)
        || removed.first.origin != checked_origin
        || charge.operation.first_brief() != Some(&charge.brief)
        || charge.operation.reviewed_identity() != (charge.brief_id, &charge.brief.first_page_url())
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub(crate) fn prepare_removed_settlement(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
    evidence: FirstSettlement,
    observed: i64,
) -> Result<(PantaRemovedSettlement, RemovedSettlementWitness), AccessError> {
    let removed = exact_removed_charge(rows, store, charge)?;
    if !removed.in_flight || observed < removed.last_clock {
        return Err(UNAVAILABLE);
    }
    let evidence = match evidence {
        FirstSettlement::RemovedBeforePoll(proof) if proof.marker == removed.marker => {
            FirstSettlement::WithdrawnBeforeHandoff
        }
        FirstSettlement::RemovedBeforePoll(_) | FirstSettlement::WithdrawnBeforeHandoff => {
            return Err(UNAVAILABLE);
        }
        evidence => evidence,
    };
    let (outcome, settlement) = settled_outcome(evidence, observed, &charge.operation)?;
    verify_page_receipt(&outcome, charge.started, observed)?;
    let (retry_at, hold_until, accounting) = match settlement {
        Settlement::Finished => (0, 0, PantaRemovedAccounting::Finished { hold_until: 0 }),
        Settlement::Retry {
            delay,
            provider_wide,
        } => {
            let retry_at = retry_deadline(delay, observed);
            let hold_until = if provider_wide { retry_at } else { 0 };
            (
                retry_at,
                hold_until,
                PantaRemovedAccounting::Retryable {
                    retry_at,
                    hold_until,
                },
            )
        }
    };
    Ok((
        PantaRemovedSettlement {
            first: removed.first,
            marker: removed.marker,
            observed,
            accounting,
        },
        RemovedSettlementWitness {
            marker: removed.marker,
            observed,
            retry_at,
            hold_until: hold_until.max(removed.provider_hold),
        },
    ))
}

#[derive(Clone, Copy)]
pub(crate) struct RemovedSettlementWitness {
    marker: [u8; 53],
    observed: i64,
    retry_at: i64,
    hold_until: i64,
}

pub(crate) fn verify_removed_settlement(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
    expected: RemovedSettlementWitness,
) -> Result<(), AccessError> {
    let removed = exact_removed_charge(rows, store, charge)?;
    if removed.in_flight
        || removed.marker != expected.marker
        || removed.last_clock < expected.observed
        || removed.retry_at != expected.retry_at
        || removed.provider_hold < expected.hold_until
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub(crate) fn settle_first_rows(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
    evidence: FirstSettlement,
    now: i64,
) -> Result<FirstCommit, AccessError> {
    let first = in_flight_link(rows, store, charge)?;
    if now < first.last_clock {
        return Err(UNAVAILABLE);
    }
    let observed = now;
    let binding = Binding {
        store,
        goal: first.goal,
        collection: first.collection,
        brief_id: first.brief_id,
        consent: charge.consent,
        brief: &first.brief,
        header: &first.header,
        operation: first.operation,
        origin: first.origin,
        started: first.started,
        observed,
        ordinal: 1,
        format: 1,
    };
    let (outcome, settlement) = settled_outcome(evidence, observed, &charge.operation)?;
    verify_page_receipt(&outcome, first.started, observed)?;
    let encoded = match encode(&binding, &outcome) {
        Err(_) if matches!(outcome, RetainedFirstOutcome::Page { .. }) => {
            let RetainedFirstOutcome::Page { request_id, .. } = outcome else {
                unreachable!()
            };
            encode(
                &binding,
                &RetainedFirstOutcome::Failure {
                    failure: RetainedFirstFailure::Response {
                        failure: ProviderFailure::InvalidResponse,
                        retry_at: None,
                    },
                    request_id,
                },
            )?
        }
        encoded => encoded?,
    };
    if rows.execute(
        INSERT_FIRST,
        params![
            charge.consent.to_string(),
            observed,
            encoded.bytes,
            &encoded.digest[..]
        ],
    )? != 1
    {
        return Err(UNAVAILABLE);
    }
    settle_rows(rows, charge.consent, settlement, observed)?;
    Ok(FirstCommit {
        observed,
        digest: encoded.digest,
    })
}

/// The completed transaction must also be readable after the writer closed.
pub(crate) fn verify_first_settled(
    rows: &Rows<'_>,
    store: [u8; 32],
    charge: &FirstCharge,
    expected: FirstCommit,
) -> Result<(), AccessError> {
    let first = first_link(
        rows,
        store,
        charge.consent,
        Some((charge.goal, charge.collection)),
    )?
    .ok_or(UNAVAILABLE)?;
    if (first.goal, first.collection, first.brief_id, first.started)
        != (
            charge.goal,
            charge.collection,
            charge.brief_id,
            charge.started,
        )
        || first.brief != charge.brief
        || first.commit != Some(expected)
    {
        return Err(UNAVAILABLE);
    }
    Ok(())
}
