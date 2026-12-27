//! Run the native retained decoder and worker through the real fourth-layout pair.
use super::{
    Header, RetainedAdmission, UNAVAILABLE, operation_key,
    retained_outcome::{self, Binding, Failure, Outcome, followup},
    retained_progression::{
        AdmittedRead, CompletedRead, Continuation, History, IssuedRead, Receipt,
    },
    retained_settlement::{FirstCharge, FirstSendRead, checked_first_send, removal_marker},
    start_origin, uuid,
};
use crate::{
    AccessError, ProviderFailure, ReadFailure, ReadOperation, Response, RetryDelay, ReviewedBrief,
    SwissLocation,
    budget::{Rows, history_owner::HistoryOwner, retry_deadline},
};
use private_sqlite::{
    PantaFirstIdentity, PantaFollowupAttempt, PantaFollowupCharge, PantaFollowupForget,
    PantaLateSettlement, PantaLiveAttempt, PantaLiveSettlement, PantaOutcomeWitness,
    PantaRemovedAccounting, PantaReviewedDisposition, PantaReviewedLink,
};
use rusqlite::{OptionalExtension, params};
use serde_json::json;
use std::{
    cell::RefCell,
    fs,
    future::{Future, ready},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    pin::pin,
    task::{Context, Poll, Waker},
};
use time::OffsetDateTime;
use uuid::Uuid;

const PROVIDER_DIRECTORY: &str = "swiss-listing-access";
const MAIN: &str = "request-budget-v3.sqlite3";
const JOURNAL: &str = "request-budget-v3.sqlite3-journal";
const MAX_LINKS: i64 = 4;
const MAX_BODY_BYTES: i64 = 65_536;

struct Domain {
    profile: PathBuf,
    physical: [(u64, u64); 4],
    store: [u8; 32],
    first: FirstCharge,
    identity: PantaFirstIdentity,
    header: Vec<u8>,
}

struct Pending {
    link: Continuation,
    worker: AdmittedRead,
}

struct Issued {
    link: Continuation,
    worker: IssuedRead,
}

struct Completion {
    link: Continuation,
    observed: i64,
    native: CompletedRead,
    withdrawal: Option<[u8; 53]>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Debit {
    consent: Uuid,
    operation: [u8; 32],
    origin: [u8; 32],
    started: i64,
    state: String,
    retry_at: i64,
}

#[derive(Debug, Eq, PartialEq)]
struct SavedReceipt {
    format: u8,
    observed: i64,
    bytes: Vec<u8>,
    digest: [u8; 32],
}

impl SavedReceipt {
    fn view(&self) -> Receipt<'_> {
        Receipt {
            format: self.format,
            observed: self.observed,
            bytes: &self.bytes,
            digest: self.digest,
        }
    }

    fn witness(&self) -> PantaOutcomeWitness {
        PantaOutcomeWitness {
            observed: self.observed,
            digest: self.digest,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Inspection {
    clock: i64,
    hold: i64,
    debits: Vec<Debit>,
    receipts: Vec<SavedReceipt>,
    header: Vec<u8>,
    removed: bool,
    metadata: usize,
    links: usize,
    page_summary: Option<(usize, usize, usize)>,
}

struct Selected<'a> {
    snapshot: Inspection,
    history: Option<History<'a>>,
    continuations: Vec<Continuation>,
    reviewed: Vec<PantaReviewedLink>,
}

impl<'a> Selected<'a> {
    fn history(&self) -> Result<&History<'a>, AccessError> {
        self.history.as_ref().ok_or(UNAVAILABLE)
    }

    fn exact_pending(&self, link: &Continuation) -> Result<(), AccessError> {
        if self.snapshot.removed || self.continuations.last() != Some(link) {
            return Err(UNAVAILABLE);
        }
        let debit = self.snapshot.debits.last().ok_or(UNAVAILABLE)?;
        exact_opaque(debit, link)?;
        require(debit.state == "in_flight")
    }
}

fn require(condition: bool) -> Result<(), AccessError> {
    if condition { Ok(()) } else { Err(UNAVAILABLE) }
}

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn millis(time: i64) -> Result<OffsetDateTime, AccessError> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(time) * 1_000_000).map_err(|_| UNAVAILABLE)
}

fn exact_opaque(debit: &Debit, link: &Continuation) -> Result<(), AccessError> {
    require(
        (debit.consent, debit.operation, debit.origin, debit.started)
            == (link.consent, link.operation, link.origin, link.started),
    )
}

fn typed(link: Continuation) -> PantaFollowupAttempt {
    PantaFollowupAttempt {
        consent: link.consent,
        ordinal: link.ordinal,
        started: link.started,
        operation: link.operation,
        origin: link.origin,
        predecessor: link.predecessor,
        predecessor_digest: link.predecessor_digest,
        page: link.page,
        requested_offset: link.offset,
        retry: link.retry,
    }
}

fn accounting(outcome: &Outcome, observed: i64) -> Result<PantaRemovedAccounting, AccessError> {
    let (retry_at, hold_until) = match outcome {
        Outcome::Failure {
            failure: Failure::Dispatched { retry_at, .. },
            ..
        } => (
            retry_at.filter(|at| *at == retry_deadline(RetryDelay::Seconds(10), observed)),
            0,
        ),
        Outcome::Failure {
            failure:
                Failure::Response {
                    failure:
                        ProviderFailure::RateLimited(delay) | ProviderFailure::Unavailable(delay),
                    retry_at,
                },
            ..
        } => {
            let at = retry_deadline(*delay, observed);
            (retry_at.filter(|declared| *declared == at), at)
        }
        _ => return Ok(PantaRemovedAccounting::Finished { hold_until: 0 }),
    };
    Ok(PantaRemovedAccounting::Retryable {
        retry_at: retry_at.ok_or(UNAVAILABLE)?,
        hold_until,
    })
}

fn account_matches(
    debit: &Debit,
    accounting: PantaRemovedAccounting,
    hold: i64,
) -> Result<(), AccessError> {
    match accounting {
        PantaRemovedAccounting::Finished { hold_until } => {
            require(debit.state == "finished" && debit.retry_at == 0 && hold >= hold_until)
        }
        PantaRemovedAccounting::Retryable {
            retry_at,
            hold_until,
        } => {
            require(debit.state == "retryable" && debit.retry_at == retry_at && hold >= hold_until)
        }
    }
}

fn projection(
    debit: &Debit,
    attempt: PantaLiveAttempt,
    receipt: Option<&SavedReceipt>,
) -> Result<PantaReviewedLink, AccessError> {
    let disposition = match (debit.state.as_str(), receipt) {
        ("in_flight", None) => PantaReviewedDisposition::InFlight,
        ("finished", Some(receipt)) => PantaReviewedDisposition::Finished(receipt.witness()),
        ("retryable", Some(receipt)) => PantaReviewedDisposition::Retryable {
            outcome: receipt.witness(),
            retry_at: debit.retry_at,
        },
        _ => return Err(UNAVAILABLE),
    };
    Ok(PantaReviewedLink {
        attempt,
        disposition,
    })
}

fn files(profile: &Path) -> Result<[(u64, u64); 4], AccessError> {
    let provider = profile.join(PROVIDER_DIRECTORY);
    let paths = [
        profile.to_owned(),
        provider.clone(),
        provider.join(MAIN),
        provider.join(JOURNAL),
    ];
    let mut identities = [(0, 0); 4];
    for (index, path) in paths.into_iter().enumerate() {
        let metadata = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
        require(if index < 2 {
            metadata.is_dir()
        } else {
            metadata.is_file()
        })?;
        identities[index] = (metadata.dev(), metadata.ino());
    }
    Ok(identities)
}

impl Domain {
    fn create(profile: &Path, started: i64) -> Result<Self, AccessError> {
        let brief = ReviewedBrief::new(
            "synthetic engineer",
            Some("ZH"),
            Some(SwissLocation::Physical),
            true,
        )
        .map_err(|_| UNAVAILABLE)?;
        let operation = ReadOperation::first(brief.clone());
        let brief_id = operation.reviewed_identity().0;
        let goal = id(101);
        let collection = id(102);
        let consent = id(1);
        let header = serde_json::to_vec(&Header::from_brief(&brief)).map_err(|_| UNAVAILABLE)?;
        let digest = operation_key(&brief);
        let identity = PantaFirstIdentity {
            goal,
            collection,
            brief: brief_id,
            consent,
            started,
            operation: digest,
            origin: start_origin(collection, goal, brief_id, consent, started, &header),
        };
        let store = HistoryOwner::create(
            profile,
            consent,
            brief_id,
            &digest,
            started,
            &RetainedAdmission {
                collection,
                goal,
                brief: brief.clone(),
            },
        )?
        .binding();
        let domain = Self {
            profile: profile.to_owned(),
            store,
            physical: files(profile)?,
            identity,
            header,
            first: FirstCharge {
                consent,
                goal,
                collection,
                brief_id,
                started,
                operation,
                brief,
            },
        };
        let cold = domain.inspect()?;
        require(cold.debits.len() == 1 && cold.receipts.is_empty() && cold.clock == started)?;
        Ok(domain)
    }

    fn physical_current(&self) -> Result<bool, AccessError> {
        Ok(files(&self.profile)? == self.physical)
    }

    fn owner(&self, writable: bool) -> Result<HistoryOwner, AccessError> {
        require(self.physical_current()?)?;
        HistoryOwner::open(&self.profile, self.store, writable)
    }

    fn binding(&self, observed: i64) -> Binding<'_> {
        Binding {
            store: self.store,
            goal: self.identity.goal,
            collection: self.identity.collection,
            brief_id: self.identity.brief,
            consent: self.identity.consent,
            brief: &self.first.brief,
            header: &self.header,
            operation: self.identity.operation,
            origin: self.identity.origin,
            started: self.identity.started,
            observed,
            ordinal: 1,
            format: 1,
        }
    }

    fn selected(&self, rows: &Rows<'_>) -> Result<Selected<'_>, AccessError> {
        // This fixture owns one original collection. Read and verify that
        // complete set on every decision rather than skipping unrelated rows.
        let collections: i64 =
            rows.query_row("SELECT count(*) FROM retained_collections", [], |row| {
                row.get(0)
            })?;
        require(collections == 1)?;
        let (header, removed): (Vec<u8>, bool) = rows.query_row(
            "SELECT CASE WHEN length(header) BETWEEN 1 AND 4096 THEN header END, removed
             FROM retained_collections WHERE collection=?1 AND goal=?2 AND brief=?3 AND provider='Panta' AND created=?4",
            params![self.identity.collection.to_string(), self.identity.goal.to_string(),
                self.identity.brief.to_string(), self.identity.started],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (clock, hold): (i64, i64) = rows.query_row(
            "SELECT last_clock,hold_until FROM provider WHERE singleton=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let links: i64 = rows.query_row(
            "SELECT count(*) FROM collection_attempts WHERE collection=?1",
            [self.identity.collection.to_string()],
            |row| row.get(0),
        )?;
        require((1..=MAX_LINKS).contains(&links))?;
        let links = usize::try_from(links).map_err(|_| UNAVAILABLE)?;
        if removed {
            let operation =
                Uuid::from_slice(header.get(5..21).ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE)?;
            require(
                !operation.is_nil()
                    && header == removal_marker(self.store, &self.identity, operation),
            )?;
        } else {
            let brief = serde_json::from_slice::<Header>(&header)
                .map_err(|_| UNAVAILABLE)?
                .brief()?;
            require(
                brief == self.first.brief
                    && header == self.header
                    && operation_key(&brief) == self.identity.operation
                    && start_origin(
                        self.identity.collection,
                        self.identity.goal,
                        self.identity.brief,
                        self.identity.consent,
                        self.identity.started,
                        &header,
                    ) == self.identity.origin,
            )?;
        }

        let mut history: Option<History<'_>> = None;
        let mut continuations = Vec::new();
        let mut reviewed = Vec::new();
        let mut debits = Vec::new();
        let mut receipts = Vec::new();
        for ordinal in 1..=links as u8 {
            let debit = self.debit(rows, ordinal)?;
            require(debit.started <= clock)?;
            let receipt = stored_receipt(rows, &debit, ordinal)?;
            if removed {
                require(receipt.is_none())?;
            } else if ordinal == 1 {
                if let Some(record) = &receipt {
                    let original = self.binding(record.observed);
                    require(record.format == original.format && record.observed <= clock)?;
                    let outcome =
                        retained_outcome::decode(&original, &record.bytes, &record.digest)?;
                    account_matches(&debit, accounting(&outcome, record.observed)?, hold)?;
                    history = Some(History::open(original, &record.bytes, record.digest)?);
                }
                reviewed.push(projection(
                    &debit,
                    PantaLiveAttempt::First,
                    receipt.as_ref(),
                )?);
            } else {
                let current = history.as_mut().ok_or(UNAVAILABLE)?;
                let link = link_metadata(rows, &debit, ordinal)?;
                require(current.derive(debit.consent, debit.started)? == link)?;
                if let Some(record) = &receipt {
                    let binding = Binding {
                        consent: link.consent,
                        operation: link.operation,
                        origin: link.origin,
                        format: 2,
                        ordinal,
                        started: link.started,
                        ..self.binding(record.observed)
                    };
                    require(record.observed <= clock)?;
                    let result = followup::decode(&binding, current.first_page(), &record.bytes)?;
                    account_matches(&debit, accounting(&result.outcome, record.observed)?, hold)?;
                    current.reopen(&link, record.view())?;
                }
                reviewed.push(projection(
                    &debit,
                    PantaLiveAttempt::Followup(typed(link)),
                    receipt.as_ref(),
                )?);
                continuations.push(link);
            }
            debits.push(debit);
            if let Some(record) = receipt {
                receipts.push(record);
            }
        }
        let (metadata, first_count, later_count): (i64, i64, i64) = rows.query_row(
            "SELECT (SELECT count(*) FROM retained_followups),(SELECT count(*) FROM retained_outcomes),
                    (SELECT count(*) FROM retained_followup_outcomes)", [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        require(if removed {
            metadata == 0 && first_count == 0 && later_count == 0
        } else {
            metadata == links as i64 - 1 && first_count + later_count == receipts.len() as i64
        })?;
        let metadata = usize::try_from(metadata).map_err(|_| UNAVAILABLE)?;
        let page_summary = history.as_ref().and_then(|current| {
            let first = current.first_page()?;
            let (second, repeats) = current.second_page()?;
            Some((first.leads.len(), second.leads.len(), repeats.len()))
        });
        Ok(Selected {
            snapshot: Inspection {
                clock,
                hold,
                debits,
                receipts,
                header,
                removed,
                metadata,
                links,
                page_summary,
            },
            history,
            continuations,
            reviewed,
        })
    }

    fn debit(&self, rows: &Rows<'_>, ordinal: u8) -> Result<Debit, AccessError> {
        let (consent, operation, origin, started, state, retry_at): (String, Vec<u8>, Vec<u8>, i64, String, i64) =
            rows.query_row(
                "SELECT a.consent,a.operation,l.origin,a.started,a.state,a.retry_at FROM collection_attempts l
                 JOIN attempts a ON a.consent=l.consent
                 WHERE l.collection=?1 AND a.brief=?2 AND l.ordinal=?3 AND a.admission_version=3",
                params![self.identity.collection.to_string(), self.identity.brief.to_string(), ordinal],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            )?;
        let debit = Debit {
            consent: uuid(&consent)?,
            started,
            state,
            retry_at,
            operation: operation.try_into().map_err(|_| UNAVAILABLE)?,
            origin: origin.try_into().map_err(|_| UNAVAILABLE)?,
        };
        if ordinal == 1 {
            require(
                (debit.consent, debit.operation, debit.origin, debit.started)
                    == (
                        self.identity.consent,
                        self.identity.operation,
                        self.identity.origin,
                        self.identity.started,
                    ),
            )?;
        }
        Ok(debit)
    }

    fn inspect(&self) -> Result<Inspection, AccessError> {
        self.owner(false)?
            .read(|rows| Ok(self.selected(rows)?.snapshot))
    }

    fn poll_first(&self) -> Result<ReadOperation, AccessError> {
        self.owner(false)?.first_poll(
            |rows| {
                self.selected(rows)?;
                require(matches!(
                    checked_first_send(rows, self.store, &self.first, self.first.started)?,
                    FirstSendRead::Live
                ))
            },
            || immediate(self.first.operation.clone()),
        )
    }

    fn first_response(&self, body: &[u8], observed: i64) -> Result<(), AccessError> {
        let operation = self.poll_first()?;
        let first = operation.first_brief().ok_or(UNAVAILABLE)?;
        let page = first
            .read_first_page(&response(200, body, observed, None)?)
            .map_err(|_| UNAVAILABLE)?;
        self.finish_first(
            Outcome::Page {
                page: Box::new(page),
                request_id: None,
            },
            observed,
        )
    }

    fn first_error(&self, failure: ReadFailure, observed: i64) -> Result<(), AccessError> {
        self.poll_first()?;
        require(failure == ReadFailure::Timeout)?;
        self.finish_first(
            Outcome::Failure {
                failure: Failure::Dispatched {
                    failure,
                    retry_at: Some(retry_deadline(RetryDelay::Seconds(10), observed)),
                },
                request_id: None,
            },
            observed,
        )
    }

    fn finish_first(&self, outcome: Outcome, observed: i64) -> Result<(), AccessError> {
        let original = self.binding(observed);
        let encoded = retained_outcome::encode(&original, &outcome)?;
        let expected = encoded.digest;
        let accounting = accounting(&outcome, observed)?;
        self.owner(true)?.settle(
            |rows| {
                let original = self.selected(rows)?;
                require(
                    !original.snapshot.removed
                        && original.snapshot.debits.len() == 1
                        && original.snapshot.debits[0].state == "in_flight"
                        && observed >= original.snapshot.clock,
                )?;
                Ok(PantaLiveSettlement {
                    first: self.identity.clone(),
                    attempt: PantaLiveAttempt::First,
                    observed,
                    accounting,
                    outcome: encoded.bytes,
                    digest: expected,
                })
            },
            |rows| {
                let current = self.selected(rows)?;
                require(
                    current.snapshot.receipts.len() == 1
                        && current.snapshot.receipts[0].digest == expected,
                )
            },
        )
    }

    fn propose(&self, consent: Uuid, now: i64) -> Result<Continuation, AccessError> {
        self.owner(false)?.read(|rows| {
            let current = self.selected(rows)?;
            require(
                now >= current.snapshot.clock
                    && now >= current.snapshot.hold
                    && current
                        .snapshot
                        .debits
                        .iter()
                        .all(|debit| debit.state != "in_flight"),
            )?;
            current.history()?.derive(consent, now)
        })
    }

    fn charge(&self, link: Continuation) -> Result<Pending, AccessError> {
        self.owner(true)?.charge(
            |rows| {
                let current = self.selected(rows)?;
                require(
                    current
                        .snapshot
                        .debits
                        .iter()
                        .all(|debit| debit.state != "in_flight")
                        && current.history()?.derive(link.consent, link.started)? == link,
                )?;
                Ok(PantaFollowupCharge {
                    first: self.identity.clone(),
                    attempt: typed(link),
                })
            },
            |rows| {
                let current = self.selected(rows)?;
                current.exact_pending(&link)?;
                let worker = current.history()?.admit(&link)?;
                Ok(Pending { worker, link })
            },
        )
    }

    fn poll(&self, pending: Pending) -> Result<Issued, AccessError> {
        let original = RefCell::new(None);
        let link = pending.link;
        self.owner(false)?.first_poll(
            |rows| {
                let mut selected = self.selected(rows)?;
                selected.exact_pending(&link)?;
                *original.borrow_mut() = selected.history.take();
                Ok(())
            },
            || {
                let current = original.borrow_mut().take().ok_or(UNAVAILABLE)?;
                let worker = pending.worker.poll(&current, &link)?;
                require(worker.operation().reviewed_identity().0 == self.identity.brief)?;
                immediate(Issued { worker, link })
            },
        )
    }

    fn finish(
        &self,
        data: &Completion,
        now: i64,
        refuse_readback: bool,
    ) -> Result<(), AccessError> {
        require(data.withdrawal.is_none() && data.observed <= now)?;
        self.owner(true)?.settle(
            |rows| {
                let current = self.selected(rows)?;
                current.exact_pending(&data.link)?;
                require(data.observed >= current.snapshot.clock)?;
                let sealed = current
                    .history()?
                    .seal(&data.link, data.observed, &data.native)?;
                let outcome = &data
                    .native
                    .verified(&self.store, &data.link, data.observed)?
                    .outcome;
                Ok(PantaLiveSettlement {
                    first: self.identity.clone(),
                    attempt: PantaLiveAttempt::Followup(typed(data.link)),
                    observed: data.observed,
                    accounting: accounting(outcome, data.observed)?,
                    outcome: sealed.bytes,
                    digest: sealed.digest,
                })
            },
            |rows| {
                let current = self.selected(rows)?;
                let last = current.snapshot.receipts.last().ok_or(UNAVAILABLE)?;
                require(
                    current.continuations.last() == Some(&data.link)
                        && last.observed == data.observed
                        && !refuse_readback,
                )
            },
        )
    }

    fn review_removal(&self, operation: Uuid) -> Result<PantaFollowupForget, AccessError> {
        require(!operation.is_nil())?;
        self.owner(false)?.read(|rows| {
            let current = self.selected(rows)?;
            require(!current.snapshot.removed)?;
            Ok(PantaFollowupForget {
                first: self.identity.clone(),
                header: current.snapshot.header,
                links: current.reviewed,
                marker: removal_marker(self.store, &self.identity, operation),
            })
        })
    }

    fn forget(&self, review: &PantaFollowupForget) -> Result<(), AccessError> {
        self.owner(true)?.forget(
            |rows| {
                let current = self.selected(rows)?;
                require(
                    !current.snapshot.removed
                        && current.snapshot.header == review.header
                        && current.snapshot.links == review.links.len(),
                )?;
                Ok(review.clone())
            },
            |rows| {
                let current = self.selected(rows)?;
                require(current.snapshot.removed && current.snapshot.header == review.marker)
            },
        )
    }

    fn removed_before_poll(
        &self,
        pending: Pending,
        operation: Uuid,
        observed: i64,
    ) -> Result<Completion, AccessError> {
        let marker = self
            .owner(false)?
            .read(|rows| self.removed_pending(rows, &pending.link, operation, observed))?;
        let native = pending.worker.withdraw(observed)?;
        Ok(Completion {
            link: pending.link,
            observed,
            native,
            withdrawal: Some(marker),
        })
    }

    fn removed_pending(
        &self,
        rows: &Rows<'_>,
        link: &Continuation,
        operation: Uuid,
        observed: i64,
    ) -> Result<[u8; 53], AccessError> {
        let current = self.selected(rows)?;
        let marker = removal_marker(self.store, &self.identity, operation);
        let tail = current.snapshot.debits.last().ok_or(UNAVAILABLE)?;
        require(
            current.snapshot.removed
                && current.snapshot.header == marker
                && current.snapshot.links == usize::from(link.ordinal)
                && observed >= current.snapshot.clock
                && tail.state == "in_flight",
        )?;
        exact_opaque(tail, link)?;
        Ok(marker)
    }

    fn finish_removed(
        &self,
        data: &Completion,
        operation: Uuid,
        now: i64,
    ) -> Result<(), AccessError> {
        require(data.observed <= now)?;
        self.owner(true)?.settle_removed(
            |rows| {
                let marker = self.removed_pending(rows, &data.link, operation, data.observed)?;
                let outcome = &data
                    .native
                    .verified(&self.store, &data.link, data.observed)?
                    .outcome;
                let withdrawn = matches!(
                    outcome,
                    Outcome::Failure {
                        failure: Failure::Withdrawn,
                        ..
                    }
                );
                require(if withdrawn {
                    data.withdrawal == Some(marker)
                } else {
                    data.withdrawal.is_none()
                })?;
                Ok(PantaLateSettlement {
                    first: self.identity.clone(),
                    attempt: PantaLiveAttempt::Followup(typed(data.link)),
                    marker,
                    observed: data.observed,
                    accounting: accounting(outcome, data.observed)?,
                })
            },
            |rows| {
                let cold = self.selected(rows)?.snapshot;
                require(
                    cold.removed
                        && cold.header == removal_marker(self.store, &self.identity, operation)
                        && cold.clock == data.observed,
                )?;
                let tail = cold.debits.last().ok_or(UNAVAILABLE)?;
                exact_opaque(tail, &data.link)?;
                let outcome = &data
                    .native
                    .verified(&self.store, &data.link, data.observed)?
                    .outcome;
                account_matches(tail, accounting(outcome, data.observed)?, cold.hold)
            },
        )
    }
}

fn stored_receipt(
    rows: &Rows<'_>,
    debit: &Debit,
    ordinal: u8,
) -> Result<Option<SavedReceipt>, AccessError> {
    let statement = if ordinal == 1 {
        "SELECT format,observed,CASE WHEN length(outcome) BETWEEN 1 AND ?2 THEN outcome END,digest
         FROM retained_outcomes WHERE consent=?1"
    } else {
        "SELECT format,observed,CASE WHEN length(outcome) BETWEEN 1 AND ?2 THEN outcome END,digest
         FROM retained_followup_outcomes WHERE consent=?1"
    };
    rows.query_row(
        statement,
        params![debit.consent.to_string(), MAX_BODY_BYTES],
        |row| {
            let digest: Vec<u8> = row.get(3)?;
            Ok(SavedReceipt {
                format: row.get(0)?,
                observed: row.get(1)?,
                bytes: row.get(2)?,
                digest: digest
                    .try_into()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
            })
        },
    )
    .optional()
    .map_err(Into::into)
}

fn link_metadata(rows: &Rows<'_>, debit: &Debit, ordinal: u8) -> Result<Continuation, AccessError> {
    let (id, fingerprint, page, offset, retry): (String, Vec<u8>, u8, u16, bool) = rows.query_row(
        "SELECT predecessor,predecessor_digest,page,requested_offset,retry FROM retained_followups WHERE consent=?1",
        [debit.consent.to_string()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )?;
    Ok(Continuation {
        consent: debit.consent,
        predecessor: uuid(&id)?,
        predecessor_digest: fingerprint.try_into().map_err(|_| UNAVAILABLE)?,
        ordinal,
        page,
        offset,
        retry,
        operation: debit.operation,
        started: debit.started,
        origin: debit.origin,
    })
}

fn immediate<T>(value: T) -> Result<T, AccessError> {
    let mut transport = pin!(ready(value));
    match transport
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => Ok(value),
        Poll::Pending => Err(UNAVAILABLE),
    }
}

fn response<'a>(
    status: u16,
    body: &'a [u8],
    observed: i64,
    retry_after: Option<&'a str>,
) -> Result<Response<'a>, AccessError> {
    Ok(Response {
        status,
        content_type: Some("application/json"),
        retry_after,
        received_at: millis(observed)?,
        body,
    })
}

impl Issued {
    fn response(self, body: &[u8], observed: i64) -> Result<Completion, AccessError> {
        self.complete(response(200, body, observed, None)?, observed)
    }

    fn rate_limited(self, observed: i64) -> Result<Completion, AccessError> {
        self.complete(response(429, &[], observed, Some("10"))?, observed)
    }

    fn complete(self, response: Response<'_>, observed: i64) -> Result<Completion, AccessError> {
        Ok(Completion {
            link: self.link,
            observed,
            native: self.worker.response(&response, None)?,
            withdrawal: None,
        })
    }
}

fn page(offset: u16, next: Option<u16>, ids: &[&str]) -> Vec<u8> {
    let jobs: Vec<_> = ids
        .iter()
        .map(|listing| {
            json!({
                "id": listing, "title": "Synthetic role", "location_class": "physical_ch",
                "source_enabled": true, "source_url": "https://example.invalid/original",
                "employment_type": "internship",
                "matched_location": {
                    "canton": "ZH", "basis": "observation", "source_id": "synthetic",
                    "source_job_id": listing, "source_url": "https://example.invalid/original",
                },
            })
        })
        .collect();
    json!({
        "count": null, "page_count": jobs.len(), "limit": 5, "offset": offset,
        "has_more": next.is_some(), "next_offset": next, "snapshot_at": "2026-11-30T12:15:12Z",
        "query": "synthetic engineer", "interpreted_terms": ["synthetic", "engineer"],
        "query_truncated": false, "jobs": jobs,
    })
    .to_string()
    .into_bytes()
}

#[path = "history_scenarios.rs"]
mod tests;
