//! What a person answered about an attempt whose outcome Kareero cannot know.
//! A report changes no application, attempt, reservation or delivery claim.
//! Versions of Kareero which do not know reports never read them.
use super::{
    store::sha_hex,
    types::{Result, now, unavailable},
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

/// Which kind of application the answers are about. It decides what they mean.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Route {
    /// A browser form which Kareero filled in and never submitted itself.
    FilledForm,
}

/// Whether the person submitted the filled form in the browser themselves.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    NotSubmitted,
    Submitted,
    NotSure,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    pub answer: Answer,
    pub at: String,
}

/// The job of an attempt, by the keys under which it is reserved.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Job {
    pub posting: String,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Report {
    goal: String,
    attempt: String,
    route: Route,
    answers: Vec<Entry>,
    /// Set once the application may have been sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job: Option<Job>,
}

/// What is saved about one attempt.
pub(crate) enum Saved {
    None,
    /// The kind of application and the answer which counts, the last one.
    Answered(Route, Entry),
    Unreadable,
}

fn key(attempt: &str) -> String {
    format!("application-report:{attempt}")
}

/// `None`, `Some(None)` for a saved report which cannot be read, or the report.
fn load(conn: &Connection, goal: &str, attempt: &str) -> Result<Option<Option<Report>>> {
    // A value of another type is unreadable, not a failed read.
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT CASE WHEN typeof(digest)='text' THEN digest END,
                    CASE WHEN typeof(receipt)='text' THEN receipt END
             FROM history_requests WHERE operation=?1",
            [key(attempt)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(row.map(|(digest, wire)| {
        let wire = wire?;
        if digest? != sha_hex(wire.as_bytes()) {
            return None;
        }
        serde_json::from_str::<Report>(&wire)
            .ok()
            .filter(|report| report.goal == goal && report.attempt == attempt)
    }))
}

/// The history must have the tables of saved reservations.
pub(crate) fn read(conn: &Connection, goal: &str, attempt: &str) -> Result<Saved> {
    Ok(match load(conn, goal, attempt)? {
        None => Saved::None,
        Some(Some(mut report)) => match report.answers.pop() {
            Some(last) => Saved::Answered(report.route, last),
            None => Saved::Unreadable,
        },
        Some(None) => Saved::Unreadable,
    })
}

/// Keep the person's answer. The same answer as the last one adds nothing. A
/// report which cannot be read holds no answer and is written anew.
pub(super) fn add(
    tx: &Transaction<'_>,
    goal: &str,
    attempt: &str,
    route: Route,
    answer: Answer,
    job: Option<Job>,
) -> Result<()> {
    let mut report = load(tx, goal, attempt)?
        .flatten()
        .unwrap_or_else(|| Report {
            goal: goal.into(),
            attempt: attempt.into(),
            route,
            answers: Vec::new(),
            job: None,
        });
    if report
        .answers
        .last()
        .is_some_and(|last| last.answer == answer)
    {
        return Ok(());
    }
    report.answers.push(Entry { answer, at: now()? });
    report.job = report.job.take().or(job);
    let wire = serde_json::to_string(&report).map_err(|_| unavailable())?;
    tx.execute(
        "INSERT OR REPLACE INTO history_requests VALUES (?1,?2,?3)",
        params![key(attempt), sha_hex(wire.as_bytes()), wire],
    )?;
    Ok(())
}

/// The filled forms which the person may have submitted for this job, each as
/// its goal and attempt. They refuse another application also while another
/// attempt holds the reservation, and after that one gave it back. A report
/// whose digest does not match still refuses the job which it names. The history
/// must have the tables of saved reservations.
pub(super) fn sent_forms(
    conn: &Connection,
    posting: Option<&str>,
    addresses: &[Option<String>; 2],
) -> Result<Vec<(String, String)>> {
    // Reports are found by a range of their names: the reader of the history
    // allows only a few SQL functions, and pattern matching is not one of them.
    let mut query = conn.prepare(
        "SELECT CASE WHEN typeof(digest)='text' THEN digest END,
                CASE WHEN typeof(receipt)='text' THEN receipt END
         FROM history_requests
         WHERE operation >= 'application-report:' AND operation < 'application-report;'",
    )?;
    let rows = query.query_map([], |row| {
        Ok((
            row.get::<_, Option<String>>(0)?,
            row.get::<_, Option<String>>(1)?,
        ))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (digest, Some(wire)) = row? else {
            continue;
        };
        let Ok(report) = serde_json::from_str::<Report>(&wire) else {
            continue;
        };
        let same = report.job.as_ref().is_some_and(|job| {
            posting == Some(job.posting.as_str())
                || job
                    .url
                    .as_ref()
                    .is_some_and(|url| addresses.iter().flatten().any(|own| own == url))
        });
        let not_sent = digest == Some(sha_hex(wire.as_bytes()))
            && report
                .answers
                .last()
                .is_some_and(|last| last.answer == Answer::NotSubmitted);
        if same && report.route == Route::FilledForm && !not_sent {
            found.push((report.goal, report.attempt));
        }
    }
    Ok(found)
}
