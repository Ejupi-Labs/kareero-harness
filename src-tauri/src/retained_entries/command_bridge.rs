//! Exact request envelope and blocking execution for unregistered retained commands.
use super::{Caller, Entries, Unavailable};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use tauri::{
    State, WebviewWindow,
    ipc::{InvokeBody, Request},
};

pub(super) fn input<T: DeserializeOwned>(body: &InvokeBody) -> Result<T, Unavailable> {
    let InvokeBody::Json(payload) = body else {
        return Err(Unavailable);
    };
    let envelope = payload.as_object().ok_or(Unavailable)?;
    let value = envelope.get("input").ok_or(Unavailable)?;
    if envelope.len() != 1 || !value.is_object() {
        return Err(Unavailable);
    }
    serde_json::from_value(value.clone()).map_err(|_| Unavailable)
}

pub(super) async fn on_worker<T: DeserializeOwned + Send + 'static, R: Send + 'static>(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    request: Request<'_>,
    work: impl FnOnce(&Entries, &Caller, &WebviewWindow, T) -> Result<R, Unavailable> + Send + 'static,
) -> Result<R, Unavailable> {
    let input = input(request.body())?;
    let caller = Caller::from_window(&window)?;
    let entries = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let response = work(&entries, &caller, &window, input)?;
        if Caller::from_window(&window)? != caller {
            return Err(Unavailable);
        }
        Ok(response)
    })
    .await
    .map_err(|_| Unavailable)?
}

// Keep the exact bundle-only manifest in one place. This handler is compiled
// but is deliberately not installed in the standard desktop builder.
macro_rules! qualification_commands {
    ($consumer:ident) => {
        $consumer![
            requests::probe_retained_panta_history,
            requests::review_retained_panta_first,
            requests::dismiss_retained_panta_first,
            requests::confirm_retained_panta_first,
            requests::open_retained_panta_first,
            display_requests::display_retained_panta_first,
            display_requests::dismiss_retained_panta_display,
            display_requests::keep_retained_panta_row,
            display_requests::review_retained_panta_forget,
            display_requests::cancel_retained_panta_forget,
            display_requests::confirm_retained_panta_forget,
            display_requests::check_retained_panta_forget,
            recovery_requests::list_retained_destination_checks,
            recovery_requests::check_retained_destination,
            recovery_requests::review_retained_destination_ack,
            recovery_requests::ack_retained_destination_check,
            recovery_requests::cancel_retained_destination_ack,
        ]
    };
}

#[allow(
    dead_code,
    reason = "The qualification handler is compiled without installing it"
)]
fn qualification_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool {
    macro_rules! compile {
        ($($module:ident :: $command:ident),+ $(,)?) => {
            tauri::generate_handler![$(super::$module::$command),+]
        };
    }
    qualification_commands!(compile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[test]
    fn retained_handler_expands_for_exactly_the_qualification_commands() {
        let _uninstalled = qualification_handler();
        macro_rules! list {
            ($($module:ident :: $command:ident),+ $(,)?) => {
                [$(stringify!($command)),+]
            };
        }
        let commands = qualification_commands!(list);
        assert_eq!(
            commands,
            [
                "probe_retained_panta_history",
                "review_retained_panta_first",
                "dismiss_retained_panta_first",
                "confirm_retained_panta_first",
                "open_retained_panta_first",
                "display_retained_panta_first",
                "dismiss_retained_panta_display",
                "keep_retained_panta_row",
                "review_retained_panta_forget",
                "cancel_retained_panta_forget",
                "confirm_retained_panta_forget",
                "check_retained_panta_forget",
                "list_retained_destination_checks",
                "check_retained_destination",
                "review_retained_destination_ack",
                "ack_retained_destination_check",
                "cancel_retained_destination_ack",
            ]
        );
    }

    #[test]
    fn retained_ipc_requires_one_input_object_with_the_exact_fields() {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            entry: String,
        }

        let entry = "10000000-0000-4000-8000-000000000001";
        let good = InvokeBody::Json(json!({"input": {"entry": entry}}));
        assert_eq!(input::<Fields>(&good).unwrap().entry, entry);
        for bad in [
            InvokeBody::Raw(vec![1]),
            InvokeBody::Json(json!([{"input":{"entry":entry}}])),
            InvokeBody::Json(json!({"entry":entry})),
            InvokeBody::Json(json!({"input":{"entry":entry},"entry":entry})),
            InvokeBody::Json(json!({"input":{"entry":entry},"profile":"outside"})),
            InvokeBody::Json(json!({"input":[entry]})),
            InvokeBody::Json(json!({"input":{"entry":entry,"profile":"inside"}})),
            InvokeBody::Json(json!({"input":{"entry":1}})),
            InvokeBody::Json(json!({"input":null})),
            InvokeBody::Json(json!({"input":{}})),
        ] {
            assert!(input::<Fields>(&bad).is_err());
        }
    }
}
