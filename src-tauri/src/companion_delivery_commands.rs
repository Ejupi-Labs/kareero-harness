use crate::{
    campaign::retained_browser::Reference,
    goal_agent::application_ways::Browser,
    reviewed_application::{
        self, Approval, Choice, Error, PacketContext, PacketContextInput, Selection, Status,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

mod sessions;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadApplication {
    goal_id: Uuid,
    attempt_id: Uuid,
}

#[tauri::command]
pub(crate) async fn get_companion_application_status(
    app: AppHandle,
    input: ReadApplication,
) -> Result<Status, Error> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::new("store_unavailable"))?;
    tauri::async_runtime::spawn_blocking(move || {
        reviewed_application::status(&root, input.goal_id, input.attempt_id)
    })
    .await
    .map_err(|_| Error::new("store_unavailable"))?
}

#[tauri::command]
pub(crate) async fn get_companion_application_context(
    app: AppHandle,
    input: PacketContextInput,
) -> Result<PacketContext, Error> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::new("store_unavailable"))?;
    tauri::async_runtime::spawn_blocking(move || reviewed_application::packet_context(&root, input))
        .await
        .map_err(|_| Error::new("store_unavailable"))?
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ConnectionChange {
    Status,
    Pair { extension_id: String },
    Unpair { extension_id: String },
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Connection {
    Paired { extension_id: String },
    Unpaired,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ApplicationChange {
    Inspect {
        reference: Reference,
        assessment_id: Uuid,
        request_id: Uuid,
        review_digest: String,
    },
    Open {
        selection: Selection,
    },
    Review {
        session_id: Uuid,
        choices: Vec<Choice>,
    },
    Place {
        session_id: Uuid,
        approval: Approval,
    },
    Submit {
        session_id: Uuid,
        approval: Approval,
    },
}

#[cfg(windows)]
pub(crate) type LiveApplication = sessions::Sessions<application::Host>;
#[cfg(not(windows))]
pub(crate) type LiveApplication = sessions::Sessions<sessions::NoHost>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StopApplication {
    goal_id: Uuid,
    approval: Approval,
    answer: crate::goal_agent::delivery_reports::Answer,
}

/// Stop a filled form with the person's answer, with a browser session or
/// without one, on every system.
#[tauri::command]
pub(crate) async fn stop_companion_application<R: tauri::Runtime>(
    app: AppHandle<R>,
    state: State<'_, std::sync::Arc<LiveApplication>>,
    input: StopApplication,
) -> Result<Status, Error> {
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Error::new("store_unavailable"))?;
    let state = std::sync::Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        state.stopping(input.approval.attempt_id, || {
            reviewed_application::stop(&root, input.goal_id, input.approval, input.answer)
        })
    })
    .await
    .map_err(|_| Error::new("write_outcome_unknown"))?
}

/// Whether the browser host runs a command, and which form it holds.
#[tauri::command]
pub(crate) fn get_companion_application_session(
    state: State<'_, std::sync::Arc<LiveApplication>>,
) -> sessions::Lookup {
    state.lookup()
}

#[tauri::command]
pub(crate) async fn manage_companion_application<R: tauri::Runtime>(
    app: AppHandle<R>,
    state: State<'_, std::sync::Arc<LiveApplication>>,
    input: ApplicationChange,
) -> Result<Value, Error> {
    if let ApplicationChange::Open { selection } = &input {
        let root = app
            .path()
            .app_local_data_dir()
            .map_err(|_| Error::new("store_unavailable"))?;
        let selection = selection.clone();
        tauri::async_runtime::spawn_blocking(move || {
            reviewed_application::check_employer(&root, &selection)
        })
        .await
        .map_err(|_| Error::new("store_unavailable"))??;
    }
    #[cfg(windows)]
    {
        let state = std::sync::Arc::clone(state.inner());
        tauri::async_runtime::spawn_blocking(move || application::request(&state, input))
            .await
            .map_err(|_| Error::new("companion_unavailable"))?
    }
    #[cfg(not(windows))]
    {
        let _ = (state, input);
        Err(Error::new("unsupported_platform"))
    }
}

/// Call a browser form command through the desktop itself, in a desktop whose
/// data folder is `root`. Linux only: on Windows a simulated desktop needs a
/// manifest which unit test programs do not have.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn command(
    root: &std::path::Path,
    name: &str,
    input: Value,
) -> std::result::Result<Value, Value> {
    use tauri::{
        WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let mut context = tauri::generate_context!();
    // An absolute identifier names the data folder itself.
    context.config_mut().identifier = root.to_str().unwrap().into();
    let app = mock_builder()
        .manage(std::sync::Arc::new(LiveApplication::default()))
        .invoke_handler(tauri::generate_handler![
            manage_companion_application,
            stop_companion_application,
            get_companion_application_session
        ])
        .build(context)
        .unwrap();
    assert_eq!(app.path().app_local_data_dir().unwrap(), root);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    get_ipc_response(
        &window,
        InvokeRequest {
            cmd: name.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: "tauri://localhost/index.html".parse().unwrap(),
            body: InvokeBody::Json(serde_json::json!({ "input": input })),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .map(|reply| reply.deserialize().unwrap())
}

/// The code with which opening a browser form answered.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn open_code(root: &std::path::Path, selection: &Selection) -> String {
    let input = serde_json::json!({"action":"open","selection":selection});
    let error = command(root, "manage_companion_application", input).unwrap_err();
    error["code"].as_str().unwrap().into()
}

#[tauri::command]
pub(crate) async fn manage_companion_connection(
    input: ConnectionChange,
) -> Result<Connection, Error> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || connection(input))
        .await
        .map_err(|_| Error::new("companion_unavailable"))?;
    #[cfg(not(windows))]
    {
        match input {
            ConnectionChange::Pair { extension_id } | ConnectionChange::Unpair { extension_id } => {
                drop(extension_id)
            }
            ConnectionChange::Status => {}
        }
        Err(Error::new("unsupported_platform"))
    }
}

/// What this computer offers for a browser form. Reading it changes nothing.
pub(crate) fn browser() -> Browser {
    #[cfg(windows)]
    return match connection(ConnectionChange::Status) {
        Ok(Connection::Paired { .. }) => Browser::Paired,
        Ok(Connection::Unpaired) => Browser::NotPaired,
        Err(_) => Browser::Unknown,
    };
    #[cfg(not(windows))]
    Browser::Unsupported
}

#[cfg(windows)]
fn connection(input: ConnectionChange) -> Result<Connection, Error> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    fn valid_extension(value: &str) -> bool {
        value.len() == 32 && value.bytes().all(|b| (b'a'..=b'p').contains(&b))
    }
    let unavailable = || Error::new("companion_unavailable");
    let (installed, local, cli) = installed_cli()?;
    let run = |arguments: &[&str]| {
        if !kareero_setup::worker_still_active(&installed, &local) {
            return Err(unavailable());
        }
        let output = Command::new(&cli)
            .arg("browser-session")
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|_| unavailable())?;
        if !output.status.success() || output.stdout.len() > 512 {
            return Err(unavailable());
        }
        Ok(output.stdout)
    };
    let status = || -> Result<Connection, Error> {
        let registration: Connection =
            serde_json::from_slice(&run(&["status"])?).map_err(|_| unavailable())?;
        match &registration {
            Connection::Unpaired => Ok(registration),
            Connection::Paired { extension_id } if valid_extension(extension_id) => {
                Ok(registration)
            }
            Connection::Paired { .. } => Err(unavailable()),
        }
    };
    let (verb, extension_id) = match input {
        ConnectionChange::Status => return status(),
        ConnectionChange::Pair { extension_id } => ("pair", extension_id),
        ConnectionChange::Unpair { extension_id } => ("unpair", extension_id),
    };
    // Match the packaged Companion. The CLI retains its separately scoped support
    // for test packages and existing registrations with a different identity.
    if extension_id != "ecmebohahpppjkdmbelpjhgjajogncjk" {
        return Err(Error::new("validation"));
    }
    let previous = status()?;
    match &previous {
        Connection::Paired {
            extension_id: current,
        } if current != &extension_id => {
            return Err(Error::new("pairing_conflict"));
        }
        Connection::Paired { .. } if verb == "pair" => return Ok(previous),
        Connection::Unpaired if verb == "unpair" => return Ok(previous),
        _ => {}
    }
    run(&[verb, &extension_id])?;
    match status()? {
        Connection::Paired {
            extension_id: current,
        } if verb == "pair" && current == extension_id => Ok(Connection::Paired {
            extension_id: current,
        }),
        Connection::Unpaired if verb == "unpair" => Ok(Connection::Unpaired),
        _ => Err(unavailable()),
    }
}

#[cfg(windows)]
fn installed_cli() -> Result<
    (
        kareero_setup::InstalledWorker,
        std::path::PathBuf,
        std::path::PathBuf,
    ),
    Error,
> {
    let unavailable = || Error::new("companion_unavailable");
    let local = dirs::data_local_dir().ok_or_else(unavailable)?;
    let running = std::env::current_exe().map_err(|_| unavailable())?;
    let installed = kareero_setup::installed_worker(&running, &local).map_err(|_| unavailable())?;
    let cli = installed
        .executable
        .with_file_name(kareero_setup::PROGRAMS[1]);
    Ok((installed, local, cli))
}

#[cfg(windows)]
mod application;
