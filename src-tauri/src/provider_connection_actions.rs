use provider_connections::actions::{self, ActionStatus, ConnectionAction, ModelList, StopReply};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tauri::AppHandle;

use crate::{provider_connection_commands::catalog_path, secret_entry};

fn decode<T: DeserializeOwned>(input: Option<Value>) -> Result<T, &'static str> {
    serde_json::from_value(input.ok_or("invalid_input")?).map_err(|_| "invalid_input")
}

#[tauri::command]
pub(crate) async fn configure_provider_connection(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ConnectionAction, &'static str> {
    let input = decode(input)?;
    let path = catalog_path(&app)?;
    actions::configure(path, input, move |purpose| secret_entry::ask(app, purpose)).await
}

#[tauri::command]
pub(crate) async fn connect_gmail_account(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ConnectionAction, &'static str> {
    let input = decode(input)?;
    let path = catalog_path(&app)?;
    actions::connect_gmail(path, input, move |purpose| secret_entry::ask(app, purpose)).await
}

#[tauri::command]
pub(crate) fn stop_gmail_sign_in(input: Option<Value>) -> Result<StopReply, &'static str> {
    actions::stop_gmail_sign_in(decode(input)?)
}

#[tauri::command]
pub(crate) async fn disconnect_provider_connection(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ConnectionAction, &'static str> {
    let input = decode(input)?;
    actions::disconnect(catalog_path(&app)?, input).await
}

#[tauri::command]
pub(crate) async fn revoke_google_grant(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ConnectionAction, &'static str> {
    let input = decode(input)?;
    actions::revoke_google(catalog_path(&app)?, input).await
}

#[tauri::command]
pub(crate) async fn prepare_provider_legacy_reconnection(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ConnectionAction, &'static str> {
    let input = decode(input)?;
    actions::prepare_legacy_reconnection(catalog_path(&app)?, input).await
}

#[tauri::command]
pub(crate) async fn read_provider_connection_action(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ActionStatus, &'static str> {
    let input = decode(input)?;
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || actions::read_action(&path, input))
        .await
        .map_err(|_| "connection_status_unavailable")?
}

#[tauri::command]
pub(crate) async fn acknowledge_provider_connection_action(
    app: AppHandle,
    input: Option<Value>,
) -> Result<ActionStatus, &'static str> {
    let input = decode(input)?;
    let path = catalog_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || actions::acknowledge_action(&path, input))
        .await
        .map_err(|_| "connection_status_unavailable")?
}

#[tauri::command]
pub(crate) async fn list_provider_models(input: Option<Value>) -> Result<ModelList, &'static str> {
    actions::list_models(decode(input)?).await
}

/// Only an installed main view can request a user-initiated test. This entry
/// never accepts a worker path, endpoint, credential or applicant selection.
#[cfg(kareero_letter_model)]
#[tauri::command]
pub(crate) fn test_local_letter_model<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, &'static str> {
    use tauri::Manager;
    if !cfg!(target_arch = "aarch64")
        || window.label() != "main"
        || !window.url().is_ok_and(|url| {
            url.scheme() == "tauri"
                && url.host_str() == Some("localhost")
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
        })
    {
        return Err("unsupported");
    }
    let root = window
        .path()
        .app_local_data_dir()
        .map_err(|_| "unavailable")?;
    crate::letter_model_test::request(root, request.body())
}

#[tauri::command]
pub(crate) async fn check_saved_local_model<R: tauri::Runtime>(
    window: tauri::WebviewWindow<R>,
    input: crate::model_transport::saved_model_readiness::Input,
) -> Result<crate::model_transport::saved_model_readiness::Reply, &'static str> {
    use crate::model_transport::saved_model_readiness::{Reply, Status};
    if window.label() != "main" || !input.supported_version() {
        return Err("invalid_input");
    }
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        if let Ok(root) = window.path().app_local_data_dir() {
            return Ok(crate::model_transport::saved_model_readiness::check(root, input).await);
        }
    }
    Ok(Reply::new(input, Status::Unavailable))
}

#[cfg(all(test, kareero_letter_model))]
#[test]
fn only_the_local_main_window_can_cancel_a_visit_before_start() {
    use serde_json::json;
    use tauri::{
        WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![test_local_letter_model])
        .build(tauri::generate_context!())
        .unwrap();
    let local = "tauri://localhost/index.html";
    let build = |label| {
        WebviewWindowBuilder::new(
            &app,
            label,
            WebviewUrl::CustomProtocol(local.parse().unwrap()),
        )
        .build()
        .unwrap()
    };
    let main = build("main");
    let other = build("other");
    assert_eq!(main.url().unwrap().as_str(), local);
    let call = |owner: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            owner,
            InvokeRequest {
                cmd: "test_local_letter_model".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let visit = uuid::Uuid::new_v4().to_string();
    let request = |action: &str| json!({"input":{"version":1,"action":action,"visitId":visit}});
    let stop = request("stop");
    assert!(call(&other, local, stop.clone()).is_err());
    assert!(call(&main, "https://example.invalid", stop.clone()).is_err());
    for bad in [
        json!([stop["input"]]),
        json!({"input":stop["input"],"extra":null}),
    ] {
        assert_eq!(call(&main, local, bad).unwrap_err(), "invalid_input");
    }
    let reply =
        |status: &str| json!({"version":1,"visitId":visit,"operationId":null,"status":status});
    assert_eq!(call(&main, local, stop).unwrap(), reply("cancelled"));
    assert_eq!(call(&main, local, request("start")).unwrap(), reply("busy"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renderer_cannot_supply_a_secret_or_subscription_executable() {
        let id = uuid::Uuid::new_v4().to_string();
        let credential = json!({"requestId": id, "clientId": "synthetic.apps.googleusercontent.com",
            "useNativeClientSecret": true, "clientSecret": "synthetic-private-value"});
        assert!(matches!(
            decode::<actions::ConnectGmailInput>(Some(credential)),
            Err("invalid_input")
        ));
        let runtime = json!({"requestId": id,
            "route": {"kind": "copilot_subscription", "model": "synthetic-model", "executable": "copilot.exe"}});
        assert!(matches!(
            decode::<actions::ConfigureInput>(Some(runtime)),
            Err("invalid_input")
        ));
        assert!(matches!(
            decode::<actions::ReadInput>(None),
            Err("invalid_input")
        ));
    }
}
