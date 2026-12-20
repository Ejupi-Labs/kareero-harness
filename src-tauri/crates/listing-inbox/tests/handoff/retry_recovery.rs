use super::{id, listing, request, status, submit};
use listing_inbox::{Inbox, Listing, Outcome, Response, SavedListing, SlotState};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};
use tempfile::{TempDir, tempdir};

const FIREFOX: &str = "firefox-addon:listing-inbox@kareero.org";

#[derive(Clone, Debug, PartialEq, Eq)]
struct OperationRow {
    digest: String,
    first_seen: i64,
    retry: Option<String>,
    committed: Option<String>,
    receipt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExchangeRow {
    origin: String,
    operation: String,
    kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ListingRow {
    payload: Vec<u8>,
    goal: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    operations: BTreeMap<(String, String), OperationRow>,
    exchanges: BTreeMap<String, ExchangeRow>,
    listings: BTreeMap<String, ListingRow>,
}

impl Snapshot {
    fn read(directory: &Path) -> Self {
        // Each ordinary Inbox request has returned and closed its connection.
        // Observe the actual rows through a new read-only connection, never
        // repair or construct history with SQL.
        let path = directory.join("browser-listings.sqlite3");
        let bytes = fs::read(&path).unwrap();
        assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
        let connection =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let operations = {
            let mut query = connection
                .prepare("SELECT origin,operation,digest,first_seen,retry_exchange,committed_exchange,receipt FROM operations")
                .unwrap();
            query
                .query_map([], |row| {
                    Ok((
                        (row.get(0)?, row.get(1)?),
                        OperationRow {
                            digest: row.get(2)?,
                            first_seen: row.get(3)?,
                            retry: row.get(4)?,
                            committed: row.get(5)?,
                            receipt: row.get(6)?,
                        },
                    ))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let exchanges = {
            let mut query = connection
                .prepare("SELECT exchange,origin,operation,kind FROM exchanges")
                .unwrap();
            query
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        ExchangeRow {
                            origin: row.get(1)?,
                            operation: row.get(2)?,
                            kind: row.get(3)?,
                        },
                    ))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let listings = {
            let mut query = connection
                .prepare("SELECT receipt,payload,goal_id FROM listings")
                .unwrap();
            query
                .query_map([], |row| {
                    Ok((
                        row.get(0)?,
                        ListingRow {
                            payload: row.get(1)?,
                            goal: row.get(2)?,
                        },
                    ))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        drop(connection);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
        Self {
            operations,
            exchanges,
            listings,
        }
    }

    fn operation(&self, id: &str) -> &OperationRow {
        &self.operations[&(FIREFOX.to_owned(), id.to_owned())]
    }

    fn operation_mut(&mut self, id: &str) -> &mut OperationRow {
        self.operations
            .get_mut(&(FIREFOX.to_owned(), id.to_owned()))
            .unwrap()
    }

    fn add_exchange(&mut self, exchange: &str, operation: &str, kind: &str) {
        assert!(
            self.exchanges
                .insert(
                    exchange.to_owned(),
                    ExchangeRow {
                        origin: FIREFOX.to_owned(),
                        operation: operation.to_owned(),
                        kind: kind.to_owned(),
                    },
                )
                .is_none(),
            "a newly observed exchange must be distinct"
        );
    }
}

struct Observation {
    operation: String,
    value: Value,
    payload: Listing,
    digest: String,
}

impl Observation {
    fn new(title: &str) -> Self {
        let mut value = listing();
        value["title"] = title.into();
        let payload = serde_json::from_value::<Listing>(value.clone()).unwrap();
        let digest = payload.digest().unwrap();
        Self {
            operation: id(),
            value,
            payload,
            digest,
        }
    }

    fn submission(&self, exchange: &str) -> Value {
        submit(&self.operation, exchange, self.value.clone())
    }

    fn check(&self) -> Value {
        status(&self.operation, &self.digest)
    }

    fn saved(&self, receipt: &str) -> SavedListing {
        SavedListing {
            operation_id: self.operation.clone(),
            payload_sha256: self.digest.clone(),
            commit_receipt_id: receipt.to_owned(),
            payload: self.payload.clone(),
        }
    }
}

fn firefox(directory: &Path, message: &Value) -> Response {
    let reply = Inbox::new(directory).exchange(FIREFOX, &request(message));
    assert_eq!(reply.version, 1);
    assert_eq!(reply.operation_id, message["operationId"].as_str().unwrap());
    assert_eq!(reply.exchange_id, message["exchangeId"].as_str().unwrap());
    assert_eq!(
        reply.payload_sha256,
        message["payloadSha256"].as_str().unwrap()
    );
    if message["kind"] == "STATUS" {
        assert_eq!(reply.kind, "STATUS_RESULT");
        assert!(reply.current_slot.is_some());
    } else {
        assert_eq!(reply.kind, "SUBMIT_RESULT");
        assert!(reply.current_slot.is_none());
    }
    reply
}

fn no_commit(reply: &Response) {
    assert!(reply.commit_receipt_id.is_none());
    assert!(reply.committed_exchange_id.is_none());
}

fn checked_slot(reply: &Response, expected: SlotState) {
    let slot = reply.current_slot.as_ref().unwrap();
    assert_eq!(slot.state, expected);
    assert!(slot.checked_at.is_some());
}

struct History {
    directory: TempDir,
    original: Observation,
    retry: Observation,
    assigned: SavedListing,
    original_goal: String,
    snapshot: Snapshot,
    grant: String,
}

impl History {
    fn new() -> Self {
        let directory = tempdir().unwrap();
        let path = directory.path();
        let original = Observation::new("Synthetic assigned listing");
        let retry = Observation::new("Synthetic retry listing");
        assert_ne!(original.digest, retry.digest);
        let original_exchange = id();
        let first = firefox(path, &original.submission(&original_exchange));
        assert_eq!(first.outcome, Outcome::Committed);
        assert_eq!(
            first.committed_exchange_id.as_deref(),
            Some(original_exchange.as_str())
        );
        assert!(first.retry_exchange_id.is_none());
        let assigned = original.saved(&first.commit_receipt_id.unwrap());

        let retry_exchange = id();
        let blocked = firefox(path, &retry.submission(&retry_exchange));
        assert_eq!(blocked.outcome, Outcome::OccupiedDifferent);
        no_commit(&blocked);
        assert!(blocked.retry_exchange_id.is_none());
        let original_goal = id();
        Inbox::new(path)
            .assign(
                &assigned.commit_receipt_id,
                &original.operation,
                &original.digest,
                &original_goal,
            )
            .unwrap();

        let initial = Snapshot::read(path);
        let original_time = initial.operation(&original.operation).first_seen;
        let retry_time = initial.operation(&retry.operation).first_seen;
        assert!(original_time > 0 && retry_time > 0);
        let expected = Snapshot {
            operations: BTreeMap::from([
                (
                    (FIREFOX.to_owned(), original.operation.clone()),
                    OperationRow {
                        digest: original.digest.clone(),
                        first_seen: original_time,
                        retry: None,
                        committed: Some(original_exchange.clone()),
                        receipt: Some(assigned.commit_receipt_id.clone()),
                    },
                ),
                (
                    (FIREFOX.to_owned(), retry.operation.clone()),
                    OperationRow {
                        digest: retry.digest.clone(),
                        first_seen: retry_time,
                        retry: None,
                        committed: None,
                        receipt: None,
                    },
                ),
            ]),
            exchanges: BTreeMap::from([
                (
                    original_exchange,
                    ExchangeRow {
                        origin: FIREFOX.to_owned(),
                        operation: original.operation.clone(),
                        kind: "SUBMIT".to_owned(),
                    },
                ),
                (
                    retry_exchange,
                    ExchangeRow {
                        origin: FIREFOX.to_owned(),
                        operation: retry.operation.clone(),
                        kind: "SUBMIT".to_owned(),
                    },
                ),
            ]),
            listings: BTreeMap::from([(
                assigned.commit_receipt_id.clone(),
                ListingRow {
                    payload: original.payload.canonical_bytes().unwrap(),
                    goal: Some(original_goal.clone()),
                },
            )]),
        };
        assert_eq!(initial, expected);

        let mut history = Self {
            directory,
            original,
            retry,
            assigned,
            original_goal,
            snapshot: expected,
            grant: String::new(),
        };
        history.observe(None);
        history.rotate_grant();
        history
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn observe(&self, pending: Option<&SavedListing>) {
        assert_eq!(Snapshot::read(self.path()), self.snapshot);
        let reopened = Inbox::new(self.path());
        assert_eq!(reopened.pending().unwrap().as_ref(), pending);
        assert_eq!(
            reopened.for_goal(&self.original_goal).unwrap(),
            vec![self.assigned.clone()]
        );
        assert_eq!(
            reopened
                .attached(
                    &self.original_goal,
                    &self.assigned.commit_receipt_id,
                    &self.original.operation,
                    &self.original.digest,
                )
                .unwrap()
                .as_ref(),
            Some(&self.assigned)
        );
        drop(reopened);
        assert_eq!(Snapshot::read(self.path()), self.snapshot);
    }

    fn rotate_grant(&mut self) {
        self.observe(None);
        let message = self.retry.check();
        let checked = firefox(self.path(), &message);
        assert_eq!(checked.outcome, Outcome::VerifiedEmptyNotCommitted);
        checked_slot(&checked, SlotState::Empty);
        no_commit(&checked);
        let grant = checked.retry_exchange_id.unwrap();
        assert_ne!(grant, self.grant);
        self.snapshot.add_exchange(
            message["exchangeId"].as_str().unwrap(),
            &self.retry.operation,
            "STATUS",
        );
        self.snapshot
            .add_exchange(&grant, &self.retry.operation, "GRANT");
        self.snapshot.operation_mut(&self.retry.operation).retry = Some(grant.clone());
        self.grant = grant;
        self.observe(None);
    }

    fn refuse(&self, message: &Value, pending: Option<&SavedListing>) {
        self.observe(pending);
        let reply = firefox(self.path(), message);
        assert_eq!(reply.outcome, Outcome::Unavailable);
        no_commit(&reply);
        assert!(reply.retry_exchange_id.is_none());
        self.observe(pending);
    }
}

#[test]
fn firefox_check_rotates_an_unused_retry_without_sending_or_reassigning() {
    let mut history = History::new();
    let first_grant = history.grant.clone();

    history.rotate_grant();
    assert_eq!(history.snapshot.exchanges[&first_grant].kind, "GRANT");
    history.refuse(&history.retry.submission(&first_grant), None);

    let unrelated = Observation::new("Synthetic unrelated retry");
    assert_ne!(unrelated.digest, history.retry.digest);
    history.refuse(&unrelated.submission(&history.grant), None);
}

#[test]
fn firefox_check_recovers_a_committed_retry_whose_reply_was_not_observed() {
    let mut history = History::new();
    history.observe(None);
    let send = history.retry.submission(&history.grant);
    // Discard the ordinary successful response before inspecting it: this
    // models a caller that misses the reply, not an installed browser failure.
    drop(Inbox::new(history.path()).exchange(FIREFOX, &request(&send)));

    let committed = Snapshot::read(history.path());
    let receipt = committed
        .operation(&history.retry.operation)
        .receipt
        .clone()
        .expect("retry must have committed before Check");
    assert_ne!(receipt, history.assigned.commit_receipt_id);
    let operation = history.snapshot.operation_mut(&history.retry.operation);
    operation.retry = None;
    operation.committed = Some(history.grant.clone());
    operation.receipt = Some(receipt.clone());
    history
        .snapshot
        .exchanges
        .get_mut(&history.grant)
        .unwrap()
        .kind = "SUBMIT".to_owned();
    assert!(
        history
            .snapshot
            .listings
            .insert(
                receipt.clone(),
                ListingRow {
                    payload: history.retry.payload.canonical_bytes().unwrap(),
                    goal: None,
                },
            )
            .is_none()
    );
    assert_eq!(committed, history.snapshot);
    let pending = history.retry.saved(&receipt);
    history.observe(Some(&pending));

    let message = history.retry.check();
    let checked = firefox(history.path(), &message);
    assert_eq!(checked.outcome, Outcome::RecordedForThisSend);
    checked_slot(&checked, SlotState::MatchingCurrent);
    assert_eq!(checked.commit_receipt_id.as_deref(), Some(receipt.as_str()));
    assert_eq!(
        checked.committed_exchange_id.as_deref(),
        Some(history.grant.as_str())
    );
    assert!(checked.retry_exchange_id.is_none());
    history.snapshot.add_exchange(
        message["exchangeId"].as_str().unwrap(),
        &history.retry.operation,
        "STATUS",
    );
    history.observe(Some(&pending));
}

#[test]
fn firefox_check_after_retry_meets_another_listing_never_claims_or_displaces_it() {
    let mut history = History::new();
    let other = Observation::new("Synthetic unrelated occupant");
    assert_ne!(other.digest, history.original.digest);
    assert_ne!(other.digest, history.retry.digest);
    let other_exchange = id();
    let saved = firefox(history.path(), &other.submission(&other_exchange));
    assert_eq!(saved.outcome, Outcome::Committed);
    assert_eq!(
        saved.committed_exchange_id.as_deref(),
        Some(other_exchange.as_str())
    );
    assert!(saved.retry_exchange_id.is_none());
    let receipt = saved.commit_receipt_id.unwrap();
    let observed = Snapshot::read(history.path());
    let first_seen = observed.operation(&other.operation).first_seen;
    assert!(first_seen > 0);
    assert!(
        history
            .snapshot
            .operations
            .insert(
                (FIREFOX.to_owned(), other.operation.clone()),
                OperationRow {
                    digest: other.digest.clone(),
                    first_seen,
                    retry: None,
                    committed: Some(other_exchange.clone()),
                    receipt: Some(receipt.clone()),
                },
            )
            .is_none()
    );
    history
        .snapshot
        .add_exchange(&other_exchange, &other.operation, "SUBMIT");
    assert!(
        history
            .snapshot
            .listings
            .insert(
                receipt.clone(),
                ListingRow {
                    payload: other.payload.canonical_bytes().unwrap(),
                    goal: None,
                },
            )
            .is_none()
    );
    assert_eq!(observed, history.snapshot);
    let pending = other.saved(&receipt);
    history.observe(Some(&pending));

    let retry = firefox(history.path(), &history.retry.submission(&history.grant));
    assert_eq!(retry.outcome, Outcome::OccupiedDifferent);
    no_commit(&retry);
    assert!(retry.retry_exchange_id.is_none());
    history
        .snapshot
        .operation_mut(&history.retry.operation)
        .retry = None;
    history
        .snapshot
        .exchanges
        .get_mut(&history.grant)
        .unwrap()
        .kind = "SUBMIT".to_owned();
    history.observe(Some(&pending));

    let message = history.retry.check();
    let checked = firefox(history.path(), &message);
    assert_eq!(checked.outcome, Outcome::OccupiedDifferent);
    checked_slot(&checked, SlotState::Other);
    no_commit(&checked);
    assert!(checked.retry_exchange_id.is_none());
    history.snapshot.add_exchange(
        message["exchangeId"].as_str().unwrap(),
        &history.retry.operation,
        "STATUS",
    );
    history.observe(Some(&pending));

    let separate_goal = id();
    assert_ne!(separate_goal, history.original_goal);
    Inbox::new(history.path())
        .assign(&receipt, &other.operation, &other.digest, &separate_goal)
        .unwrap();
    history.snapshot.listings.get_mut(&receipt).unwrap().goal = Some(separate_goal.clone());
    history.observe(None);
    assert_eq!(
        Inbox::new(history.path()).for_goal(&separate_goal).unwrap(),
        vec![pending]
    );
    history.refuse(&history.retry.submission(&history.grant), None);
}
