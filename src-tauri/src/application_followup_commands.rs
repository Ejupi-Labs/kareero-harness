use crate::{
    application_actions::{ApplicationSummary, application_history},
    application_followup::{
        ApplicationFollowup, ApplicationReminder, FollowupError, FollowupReceipt, FollowupRequest,
        FollowupStore, OriginalApplication,
    },
    controlled_portal,
    goal_agent::sent_applications::{self, SentApplications},
    goal_store::GoalStore,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};
use tauri::{AppHandle, Manager};

type Result<T> = std::result::Result<T, FollowupError>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Attempt {
    attempt_id: String,
    preview_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Mutation {
    attempt_id: String,
    preview_id: String,
    request: FollowupRequest,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryApplication {
    #[serde(flatten)]
    original: ApplicationSummary,
    goal_title: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct History {
    /// Attempts at the test portal.
    applications: Vec<HistoryApplication>,
    /// Their history cannot be read, so none of them is in the list above.
    #[serde(
        rename = "testPortalUnreadable",
        skip_serializing_if = "std::ops::Not::not"
    )]
    test_portal_unreadable: bool,
    reminders: Option<BTreeMap<String, ApplicationReminder>>,
    /// Gmail and browser applications, or nothing when they cannot be read.
    sent: Option<SentApplications>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttemptFollowup {
    attempt_id: String,
    preview_id: String,
    followup: ApplicationFollowup,
}

fn original_binding(application: &ApplicationSummary) -> OriginalApplication<'_> {
    OriginalApplication {
        attempt_id: &application.attempt_id,
        preview_id: &application.preview_id,
    }
}

fn lookup(dir: &Path, attempt_id: &str, preview_id: &str) -> Result<ApplicationSummary> {
    application_history(dir)
        .map_err(|_| FollowupError::StoreUnavailable)?
        .into_iter()
        .find(|entry| entry.attempt_id == attempt_id && entry.preview_id == preview_id)
        .ok_or(FollowupError::AttemptUnavailable)
}

async fn local<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&Path) -> Result<T> + Send + 'static,
) -> Result<T> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| FollowupError::StoreUnavailable)?;
    tauri::async_runtime::spawn_blocking(move || work(&dir))
        .await
        .map_err(|_| FollowupError::StoreUnavailable)?
}

pub(crate) fn history(dir: &Path) -> Result<History> {
    let listed = if controlled_portal::lists_attempts(dir) {
        application_history(dir).ok()
    } else {
        Some(Vec::new())
    };
    let test_portal_unreadable = listed.is_none();
    let rows = listed.unwrap_or_default();
    let store = FollowupStore::new(dir);
    let reminders = store.reminders(rows.iter().map(original_binding)).ok();
    let goals = GoalStore::new(dir);
    let mut titles = HashMap::new();
    let applications = rows
        .into_iter()
        .map(|original| {
            let goal_title = titles
                .entry(original.goal_id.clone())
                .or_insert_with(|| {
                    goals
                        .get_existing_goal(&original.goal_id)
                        .ok()
                        .map(|goal| goal.title)
                })
                .clone();
            HistoryApplication {
                original,
                goal_title,
            }
        })
        .collect();
    Ok(History {
        applications,
        test_portal_unreadable,
        reminders,
        sent: sent_applications::read(dir).ok(),
    })
}

#[tauri::command]
pub(crate) async fn list_application_followup_history(app: AppHandle) -> Result<History> {
    local(app, history).await
}

#[tauri::command]
pub(crate) async fn get_application_followup(
    app: AppHandle,
    input: Attempt,
) -> Result<AttemptFollowup> {
    local(app, move |dir| {
        let original = lookup(dir, &input.attempt_id, &input.preview_id)?;
        let followup = FollowupStore::new(dir).read(&original_binding(&original))?;
        Ok(AttemptFollowup {
            attempt_id: original.attempt_id,
            preview_id: original.preview_id,
            followup,
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_application_followup(
    app: AppHandle,
    input: Mutation,
) -> Result<FollowupReceipt> {
    local(app, move |dir| {
        let original = lookup(dir, &input.attempt_id, &input.preview_id)?;
        FollowupStore::new(dir).apply(&original_binding(&original), &input.request)
    })
    .await
}

#[tauri::command]
pub(crate) async fn check_application_followup(
    app: AppHandle,
    input: Mutation,
) -> Result<Option<FollowupReceipt>> {
    local(app, move |dir| {
        let original = lookup(dir, &input.attempt_id, &input.preview_id)?;
        FollowupStore::new(dir).check(&original_binding(&original), &input.request)
    })
    .await
}
