//! Desktop bodies only. The app owner registers state, commands and capability.
use crate::{
    campaign::Error,
    campaign_document_packet::{self, GoalPackets, Member, Operation, Receipt, Reviews},
    vacancy_assessment::Selection,
};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

fn root(app: &AppHandle) -> Result<PathBuf, Error> {
    app.path()
        .app_local_data_dir()
        .map_err(|_| Error::StoreUnavailable)
}
async fn local<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| Error::StoreUnavailable)?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    #[serde(default)]
    campaign_id: Option<Uuid>,
    #[serde(default)]
    panta_context_id: Option<Uuid>,
    assessment_id: Uuid,
    selection: Selection,
    members: Vec<Member>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ListInput {
    goal_id: Uuid,
    before: Option<Uuid>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OperationInput {
    operation: Operation,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Check {
    outcome: &'static str,
    receipt: Option<Receipt>,
}

#[tauri::command]
pub(crate) async fn review_campaign_document_packet(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: ReviewInput,
) -> Result<Receipt, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || match (input.campaign_id, input.panta_context_id) {
        (Some(campaign), None) => reviews.review(
            &path,
            campaign,
            input.assessment_id,
            &input.selection,
            &input.members,
        ),
        (None, Some(context)) => {
            let goal =
                Uuid::parse_str(&input.selection.goal_id).map_err(|_| Error::InvalidRequest)?;
            reviews.review_panta(
                &path,
                goal,
                context,
                input.assessment_id,
                &input.selection,
                &input.members,
            )
        }
        _ => Err(Error::InvalidRequest),
    })
    .await
}

#[tauri::command]
pub(crate) async fn list_campaign_document_packets(
    app: AppHandle,
    input: ListInput,
) -> Result<GoalPackets, Error> {
    let path = root(&app)?;
    local(move || campaign_document_packet::list_goal(&path, input.goal_id, input.before)).await
}

#[tauri::command]
pub(crate) async fn present_campaign_document_packet(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Receipt, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || reviews.present(&path, &input.operation)).await
}

#[tauri::command]
pub(crate) async fn save_campaign_document_packet(
    app: AppHandle,
    state: State<'_, Arc<Reviews>>,
    input: OperationInput,
) -> Result<Receipt, Error> {
    let path = root(&app)?;
    let reviews = state.inner().clone();
    local(move || reviews.save(&path, &input.operation)).await
}

#[tauri::command]
pub(crate) async fn check_campaign_document_packet(
    app: AppHandle,
    input: OperationInput,
) -> Result<Check, Error> {
    let path = root(&app)?;
    local(move || {
        let receipt = campaign_document_packet::check(&path, &input.operation)?;
        Ok(Check {
            outcome: if receipt.is_some() {
                "observed"
            } else {
                "not_observed"
            },
            receipt,
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn closed_inputs_do_not_accept_paths_or_extra_authority() {
        let id = Uuid::new_v4();
        let operation = json!({"packetVersionId": id, "reviewDigest": "a".repeat(64)});
        assert!(
            serde_json::from_value::<OperationInput>(json!({"operation": operation.clone()}))
                .is_ok()
        );
        assert!(
            serde_json::from_value::<OperationInput>(
                json!({"operation": operation, "path":"/tmp/file"})
            )
            .is_err()
        );
        assert!(serde_json::from_value::<ListInput>(json!({"goalId": id, "before": null})).is_ok());
        assert!(
            serde_json::from_value::<ListInput>(
                json!({"goalId": id, "before": null, "authorized":true})
            )
            .is_err()
        );
        let result = serde_json::to_value(Check {
            outcome: "not_observed",
            receipt: None,
        })
        .unwrap();
        assert_eq!(result, json!({"outcome":"not_observed", "receipt":null}));
    }
}
