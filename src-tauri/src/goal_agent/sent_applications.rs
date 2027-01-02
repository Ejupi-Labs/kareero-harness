//! The applications of every goal which may have reached an employer, as
//! Applications under Today lists them. It reads the saved histories and writes
//! nothing.
use super::{
    companion_application::State as FormState,
    delivery_reports::{self, Answer, Saved},
    store::Store,
    types::{DeliveryStatus, Result, Session},
};
use crate::{
    campaign_document_packet::{self as documents, Operation},
    goal_store::GoalStore,
};
use rusqlite::{Connection, types::Value as Stored};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

/// How an application was sent, which is also where its record is opened.
#[derive(Debug, PartialEq, Serialize)]
#[serde(
    tag = "listed",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Record {
    /// An email the person reviewed, under Applications of its goal.
    GoalApplications { application_id: String },
    /// An email an automatic approval sent, under Manage Gmail approvals.
    GmailApprovals,
    /// A browser form which was submitted, or which the person reported on, on
    /// the page of its saved documents.
    FormPage {
        packet: Operation,
        /// Absent for a submission which Kareero made itself.
        #[serde(skip_serializing_if = "Option::is_none")]
        reported: Option<Reported>,
    },
}

/// What the person answered about a filled form which Kareero did not submit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reported {
    Submitted,
    NotSure,
    Unreadable,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SentApplication {
    pub goal_id: String,
    pub goal_title: Option<String>,
    /// The job title saved with the application, when it can still be read.
    pub role: Option<String>,
    pub confirmed: bool,
    #[serde(flatten)]
    pub record: Record,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SentApplications {
    pub applications: Vec<SentApplication>,
    /// The goals whose history cannot be read, named where that is possible.
    pub unreadable_goals: Vec<Option<String>>,
    /// An imported application history names at least one application.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub imported_history: bool,
    /// The person has reported applications of their own, which stay with their
    /// owner and are not read here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub own_reports: bool,
}

struct Row {
    role: Option<String>,
    confirmed: bool,
    record: Record,
}

#[derive(Default)]
struct GoalRows {
    reviewed: Vec<Row>,
    automatic: Vec<Row>,
    forms: Vec<Row>,
    unreadable: bool,
}

pub(crate) fn read(root: &Path) -> Result<SentApplications> {
    let mut found = Vec::new();
    let mut imported = false;
    Store::new(root).read_any_history(|db| {
        found = Vec::new();
        imported = imports_applications(db)?;
        read_history(db, &mut found)
    })?;
    let goals = GoalStore::new(root);
    let mut found: Vec<_> = found
        .into_iter()
        .map(|(id, rows)| (goals.get_existing_goal(&id).ok(), id, rows))
        .collect();
    // The newest goal first.
    found.sort_by(|a, b| {
        let created =
            |goal: &Option<crate::goals::Goal>| goal.as_ref().map(|g| g.created_at.clone());
        created(&b.0).cmp(&created(&a.0))
    });
    let mut read = SentApplications {
        applications: Vec::new(),
        unreadable_goals: Vec::new(),
        imported_history: imported,
        own_reports: has_own_reports(root),
    };
    for (goal, id, rows) in found {
        let title = goal.map(|goal| goal.title);
        if rows.unreadable {
            read.unreadable_goals.push(title);
            continue;
        }
        let GoalRows {
            reviewed,
            automatic,
            mut forms,
            ..
        } = rows;
        for form in &mut forms {
            if let Record::FormPage { packet, .. } = &form.record {
                form.role = documents::check(root, packet)
                    .ok()
                    .flatten()
                    .map(|receipt| receipt.source().listing_title.clone());
            }
        }
        read.applications.extend(
            reviewed
                .into_iter()
                .chain(automatic)
                .chain(forms)
                .map(|row| SentApplication {
                    goal_id: id.clone(),
                    goal_title: title.clone(),
                    role: row.role,
                    confirmed: row.confirmed,
                    record: row.record,
                }),
        );
    }
    Ok(read)
}

/// A contact alone is no application.
fn imports_applications(db: &Connection) -> Result<bool> {
    let kept: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='history_rows')",
        [],
        |row| row.get(0),
    )?;
    Ok(kept
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM history_rows WHERE state!='contact')",
            [],
            |row| row.get(0),
        )?)
}

/// Whether a report file of the person's own applications is there. Only the
/// names are asked: what it holds is read by its owner alone.
fn has_own_reports(root: &Path) -> bool {
    let named = |folder: &Path, prefix: &str| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path())
            .collect::<Vec<_>>()
    };
    named(root, "applicant-registry-").iter().any(|registry| {
        named(registry, "applicant-writing-")
            .iter()
            .any(|writing| writing.join("prior-application-reports.sqlite3").is_file())
    })
}

fn rows_of<'a>(found: &'a mut Vec<(String, GoalRows)>, goal: &str) -> &'a mut GoalRows {
    let at = found
        .iter()
        .position(|(id, _)| id == goal)
        .unwrap_or_else(|| {
            found.push((goal.to_owned(), GoalRows::default()));
            found.len() - 1
        });
    &mut found[at].1
}

/// A form which the person reported on was not submitted by Kareero. Histories
/// from before reports have no place for one.
fn reported(db: &Connection, goal: &str, attempt: &str) -> Result<Option<Reported>> {
    if db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
        return Ok(None);
    }
    Ok(match delivery_reports::read(db, goal, attempt)? {
        Saved::None => None,
        Saved::Answered(_, last) => Some(match last.answer {
            Answer::Submitted => Reported::Submitted,
            Answer::NotSure => Reported::NotSure,
            // Such an answer stops the form, which is then not listed here.
            Answer::NotSubmitted => Reported::Unreadable,
        }),
        Saved::Unreadable => Some(Reported::Unreadable),
    })
}

/// Each kind is read latest first. A record which cannot be read marks its goal.
fn read_history(db: &Connection, found: &mut Vec<(String, GoalRows)>) -> Result<()> {
    let mut query = db.prepare("SELECT goal_id,state FROM sessions ORDER BY rowid DESC")?;
    let mut sessions = query.query([])?;
    while let Some(row) = sessions.next()? {
        let goal: String = row.get(0)?;
        let rows = rows_of(found, &goal);
        let session = match row.get::<_, Stored>(1)? {
            Stored::Text(state) => serde_json::from_str::<Session>(&state).ok(),
            _ => None,
        };
        let Some(session) = session else {
            rows.unreadable = true;
            continue;
        };
        for application in session.applications.into_iter().rev() {
            if matches!(
                application.status,
                DeliveryStatus::Sending | DeliveryStatus::Sent | DeliveryStatus::Uncertain
            ) {
                rows.reviewed.push(Row {
                    role: Some(application.review.vacancy_title),
                    confirmed: application.status == DeliveryStatus::Sent,
                    record: Record::GoalApplications {
                        application_id: application.id,
                    },
                });
            }
        }
        for form in session.companion_applications.into_iter().rev() {
            if matches!(form.state, FormState::Uncertain | FormState::Confirmed) {
                let reported = match form.state {
                    FormState::Uncertain => reported(db, &goal, &form.attempt_id.to_string())?,
                    _ => None,
                };
                rows.forms.push(Row {
                    role: None,
                    confirmed: form.state == FormState::Confirmed,
                    record: Record::FormPage {
                        packet: form.binding.packet,
                        reported,
                    },
                });
            }
        }
    }
    let approvals: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='gmail_mandate_attempts')",
        [],
        |row| row.get(0),
    )?;
    if !approvals {
        return Ok(());
    }
    let mut query = db.prepare(
        "SELECT m.goal,a.record FROM gmail_mandate_attempts a
         JOIN gmail_mandates m ON m.id=a.mandate ORDER BY a.rowid DESC",
    )?;
    let mut attempts = query.query([])?;
    while let Some(row) = attempts.next()? {
        let goal: String = row.get(0)?;
        let rows = rows_of(found, &goal);
        let record = match row.get::<_, Stored>(1)? {
            Stored::Text(record) => serde_json::from_str::<Value>(&record).ok(),
            _ => None,
        };
        let status = record.as_ref().and_then(|record| record["status"].as_str());
        match status {
            Some("not_sent") => {}
            Some(status @ ("uncertain" | "connector_accepted")) => rows.automatic.push(Row {
                role: record
                    .as_ref()
                    .and_then(|record| record["snapshot"]["title"].as_str())
                    .map(str::to_owned),
                confirmed: status == "connector_accepted",
                record: Record::GmailApprovals,
            }),
            _ => rows.unreadable = true,
        }
    }
    Ok(())
}
