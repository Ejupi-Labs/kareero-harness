use std::fs::{self, DirBuilder, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use uuid::Uuid;

use crate::{AccessError, AttemptKind, RetryDelay};

const APPLICATION_ID: i64 = 0x4b504e54;
const MINUTE_MS: i64 = 60_000;
const SCHEMA: &str = "
    CREATE TABLE provider (
        singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
        hold_until INTEGER NOT NULL CHECK(hold_until >= 0),
        last_clock INTEGER NOT NULL CHECK(last_clock >= 0)
    ) STRICT;
    INSERT INTO provider VALUES (1, 0, 0);
    CREATE TABLE attempts (
        consent TEXT PRIMARY KEY NOT NULL,
        brief TEXT NOT NULL,
        operation BLOB NOT NULL CHECK(length(operation) = 32),
        started INTEGER NOT NULL CHECK(started >= 0),
        state TEXT NOT NULL CHECK(state IN ('in_flight', 'finished', 'retryable')),
        retry_at INTEGER NOT NULL CHECK(retry_at >= 0)
    ) STRICT;
    CREATE UNIQUE INDEX one_in_flight ON attempts(state) WHERE state = 'in_flight';
    CREATE INDEX brief_operations ON attempts(brief, operation);
    CREATE INDEX recent_attempts ON attempts(started);
";

impl From<rusqlite::Error> for AccessError {
    fn from(_: rusqlite::Error) -> Self {
        Self::LocalStateUnavailable
    }
}

pub(crate) enum Settlement {
    Finished,
    Retry {
        delay: RetryDelay,
        provider_wide: bool,
    },
}

pub(crate) struct Budget(Connection);

impl Budget {
    /// Use a directory as the first-use marker. An existing directory with a missing,
    /// unreadable or unrecognized database cannot establish that a previous hold expired.
    pub(crate) fn open(profile: &Path) -> Result<Self, AccessError> {
        let directory = profile.join("swiss-listing-access");
        let builder = DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        let fresh = match builder.create(&directory) {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
            Err(_) => return Err(AccessError::LocalStateUnavailable),
        };
        let metadata =
            fs::symlink_metadata(&directory).map_err(|_| AccessError::LocalStateUnavailable)?;
        if !metadata.file_type().is_dir() {
            return Err(AccessError::LocalStateUnavailable);
        }
        let path = directory.join("request-budget.sqlite3");
        if fresh {
            let mut file = OpenOptions::new();
            file.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                file.mode(0o600);
            }
            file.open(&path)
                .map_err(|_| AccessError::LocalStateUnavailable)?;
        }
        let metadata =
            fs::symlink_metadata(&path).map_err(|_| AccessError::LocalStateUnavailable)?;
        if !metadata.file_type().is_file() {
            return Err(AccessError::LocalStateUnavailable);
        }
        let mut db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_millis(300))?;
        db.pragma_update(None, "synchronous", "EXTRA")?;
        let journal: String = db.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        let sync: i64 = db.query_row("PRAGMA synchronous", [], |row| row.get(0))?;
        if !journal.eq_ignore_ascii_case("delete") || sync != 3 {
            return Err(AccessError::LocalStateUnavailable);
        }
        if fresh {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA)?;
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        let version: i64 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let application: i64 = db.query_row("PRAGMA application_id", [], |row| row.get(0))?;
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if version != 1 || application != APPLICATION_ID || integrity != "ok" {
            return Err(AccessError::LocalStateUnavailable);
        }
        db.query_row(
            "SELECT last_clock,hold_until FROM provider WHERE singleton=1",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?;
        Ok(Self(db))
    }

    /// Charge the exact attempt before handing it to the transport. If the process
    /// dies before settlement, the response (including a possible 429) is unknown.
    pub(crate) fn reserve(
        &mut self,
        consent: Uuid,
        brief: Uuid,
        operation: &[u8; 32],
        kind: AttemptKind,
        now: i64,
    ) -> Result<(), AccessError> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (last, hold): (i64, i64) = tx.query_row(
            "SELECT last_clock,hold_until FROM provider WHERE singleton=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if now < last {
            return Err(AccessError::ClockChanged);
        }
        if now < hold {
            return Err(AccessError::WaitUntil(hold));
        }
        let unsettled: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM attempts WHERE state='in_flight')",
            [],
            |r| r.get(0),
        )?;
        if unsettled {
            return Err(AccessError::UnsettledAttempt);
        }
        let cutoff = now.saturating_sub(MINUTE_MS);
        let (recent, oldest): (i64, Option<i64>) = tx.query_row(
            "SELECT count(*),min(started) FROM attempts WHERE started>=?1",
            [cutoff],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if recent >= 6 {
            return Err(AccessError::WaitUntil(
                oldest
                    .ok_or(AccessError::LocalStateUnavailable)?
                    .saturating_add(MINUTE_MS + 1),
            ));
        }
        let brief = brief.to_string();
        let (operations, total): (i64, i64) = tx.query_row(
            "SELECT count(DISTINCT operation),count(*) FROM attempts WHERE brief=?1",
            [&brief],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if total >= 4 {
            return Err(AccessError::BriefBudgetExhausted);
        }
        let attempts: i64 = tx.query_row(
            "SELECT count(*) FROM attempts WHERE brief=?1 AND operation=?2",
            params![brief, &operation[..]],
            |r| r.get(0),
        )?;
        match (kind, attempts) {
            (AttemptKind::Initial, 0) if operations < 2 => {}
            (AttemptKind::Initial, 0) => return Err(AccessError::BriefBudgetExhausted),
            (AttemptKind::Initial, _) => return Err(AccessError::AlreadyAttempted),
            (AttemptKind::Retry, 1) => {
                let retry_at: Option<i64> = tx
                    .query_row(
                        "SELECT retry_at FROM attempts
                     WHERE brief = ?1 AND operation = ?2 AND state = 'retryable'",
                        params![brief, &operation[..]],
                        |row| row.get(0),
                    )
                    .optional()?;
                let deadline = retry_at.ok_or(AccessError::RetryNotEligible)?;
                if now < deadline {
                    return Err(AccessError::WaitUntil(deadline));
                }
            }
            (AttemptKind::Retry, _) => return Err(AccessError::RetryNotEligible),
        }
        tx.execute(
            "INSERT INTO attempts(consent, brief, operation, started, state, retry_at)
             VALUES (?1, ?2, ?3, ?4, 'in_flight', 0)",
            params![consent.to_string(), brief, &operation[..], now],
        )?;
        tx.execute("UPDATE provider SET last_clock=?1 WHERE singleton=1", [now])?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn settle(
        &mut self,
        consent: Uuid,
        settlement: Settlement,
        now: i64,
    ) -> Result<(), AccessError> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let last: i64 = tx.query_row(
            "SELECT last_clock FROM provider WHERE singleton=1",
            [],
            |r| r.get(0),
        )?;
        let now = now.max(last);
        let (state, retry_at, provider_hold) = match settlement {
            Settlement::Finished => ("finished", 0, 0),
            Settlement::Retry {
                delay,
                provider_wide,
            } => {
                let until = match delay {
                    RetryDelay::Seconds(n) => i64::try_from(n)
                        .ok()
                        .and_then(|s| s.checked_mul(1000))
                        // The stored timestamp is rounded down to milliseconds.
                        // Round the hold outward so a request never goes early.
                        .and_then(|ms| now.checked_add(ms)?.checked_add(1))
                        .unwrap_or(i64::MAX),
                    RetryDelay::Indefinite => i64::MAX,
                };
                ("retryable", until, if provider_wide { until } else { 0 })
            }
        };
        let changed = tx.execute(
            "UPDATE attempts SET state=?1,retry_at=?2 WHERE consent=?3 AND state='in_flight'",
            params![state, retry_at, consent.to_string()],
        )?;
        if changed != 1 {
            return Err(AccessError::LocalStateUnavailable);
        }
        tx.execute(
            "UPDATE provider SET last_clock=?1,hold_until=max(hold_until,?2) WHERE singleton=1",
            params![now, provider_hold],
        )?;
        tx.commit()?;
        Ok(())
    }
}
