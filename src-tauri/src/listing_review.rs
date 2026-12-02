use crate::{goal_store::GoalStore, goals::validate_id};
use listing_inbox::{Inbox, InboxError, SavedListing};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tauri::Manager;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Assignment {
    commit_receipt_id: String,
    operation_id: String,
    payload_sha256: String,
    goal_id: String,
}

fn directory(app: &tauri::AppHandle) -> Result<PathBuf, InboxError> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| InboxError::Unavailable)
}

#[tauri::command]
pub async fn get_pending_browser_listing(
    app: tauri::AppHandle,
) -> Result<Option<SavedListing>, InboxError> {
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || Inbox::new(dir).pending())
        .await
        .map_err(|_| InboxError::Unavailable)?
}

#[tauri::command]
pub async fn assign_browser_listing(
    app: tauri::AppHandle,
    input: Assignment,
) -> Result<(), InboxError> {
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || assign_to_existing_goal(&dir, &input))
        .await
        .map_err(|_| InboxError::Unavailable)?
}

fn assign_to_existing_goal(directory: &Path, input: &Assignment) -> Result<(), InboxError> {
    validate_id(&input.goal_id).map_err(|_| InboxError::InvalidInput)?;
    GoalStore::new(directory)
        .get_existing_goal(&input.goal_id)
        .map_err(|_| InboxError::GoalUnavailable)?;
    Inbox::new(directory).assign(
        &input.commit_receipt_id,
        &input.operation_id,
        &input.payload_sha256,
        &input.goal_id,
    )
}

#[tauri::command]
pub async fn get_goal_browser_listings(
    app: tauri::AppHandle,
    goal_id: String,
) -> Result<Vec<SavedListing>, InboxError> {
    validate_id(&goal_id).map_err(|_| InboxError::InvalidInput)?;
    let dir = directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        GoalStore::new(&dir)
            .get_existing_goal(&goal_id)
            .map_err(|_| InboxError::GoalUnavailable)?;
        Inbox::new(dir).for_goal(&goal_id)
    })
    .await
    .map_err(|_| InboxError::Unavailable)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goals::CreateGoalInput;
    use listing_inbox::{Outcome, Request};
    use serde_json::json;
    use uuid::Uuid;

    #[test]
    fn selecting_an_unknown_goal_in_a_new_profile_creates_no_files() {
        let temporary = tempfile::tempdir().unwrap();
        let unopened = temporary.path().join("unopened");
        let input = Assignment {
            goal_id: Uuid::new_v4().to_string(),
            commit_receipt_id: Uuid::new_v4().to_string(),
            operation_id: Uuid::new_v4().to_string(),
            payload_sha256: "0".repeat(64),
        };
        assert_eq!(
            assign_to_existing_goal(&unopened, &input),
            Err(InboxError::GoalUnavailable)
        );
        assert!(!unopened.exists());
    }

    #[test]
    fn pending_item_attaches_only_to_an_existing_explicit_goal_and_preserves_today() {
        let directory = tempfile::tempdir().unwrap();
        let inbox = Inbox::new(directory.path());
        let goals = GoalStore::new(directory.path());
        let id = || Uuid::new_v4().to_string();
        let explicit = goals
            .create_goal(CreateGoalInput {
                id: id(),
                title: "Research".into(),
                aim: None,
            })
            .unwrap();
        let alternate = goals
            .create_goal(CreateGoalInput {
                id: id(),
                title: "Engineering".into(),
                aim: None,
            })
            .unwrap();
        let latest = goals.get_today().unwrap().recent_goal.unwrap();
        let payload = json!({"schemaVersion":1,"title":"Synthetic opportunity","employer":null,"excerpt":null,
            "observedAt":"2026-11-30T12:00:00Z","source":{"kind":"odoo-recruitment","origin":"http://127.0.0.1:18669",
            "listingId":"1","originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"}});
        let digest = serde_json::from_value::<listing_inbox::Listing>(payload.clone())
            .unwrap()
            .digest()
            .unwrap();
        let operation = id();
        let send = json!({"kind":"SUBMIT","version":1,"exchangeId":id(),"operationId":operation,"payloadSha256":digest,"payload":payload});
        let response = inbox.exchange(
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
            &Request::decode(send.to_string().as_bytes()).unwrap(),
        );
        assert_eq!(response.outcome, Outcome::Committed);
        let mut choice = Assignment {
            operation_id: operation,
            payload_sha256: digest,
            commit_receipt_id: response.commit_receipt_id.unwrap(),
            goal_id: id(),
        };
        assert_eq!(
            assign_to_existing_goal(directory.path(), &choice),
            Err(InboxError::GoalUnavailable)
        );
        assert_eq!(
            inbox.pending().unwrap().unwrap().commit_receipt_id,
            choice.commit_receipt_id
        );
        choice.goal_id = explicit.id.clone();
        assign_to_existing_goal(directory.path(), &choice).unwrap();
        assert_eq!(
            inbox.for_goal(&explicit.id).unwrap()[0].commit_receipt_id,
            choice.commit_receipt_id
        );
        choice.goal_id = alternate.id.clone();
        assert_eq!(
            assign_to_existing_goal(directory.path(), &choice),
            Err(InboxError::StaleItem)
        );
        assert!(inbox.for_goal(&alternate.id).unwrap().is_empty());
        assert!(inbox.pending().unwrap().is_none());
        assert_eq!(goals.get_today().unwrap().recent_goal.unwrap(), latest);
    }
}
