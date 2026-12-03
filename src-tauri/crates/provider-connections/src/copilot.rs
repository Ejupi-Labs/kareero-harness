//! GitHub's official SDK, with ambient CLI behavior explicitly disabled.
//! No user credentials are read or handled by this module.
use std::{path::Path, time::Duration};

use copilot_sdk::{
    Client, ClientMode, ClientOptions, CreateSessionOptions, MessageOptions, RuntimeConnection,
    SpawnedProcessOptions, SystemMessageConfig,
    rpc::{ModelCapabilitiesOverride, ModelCapabilitiesOverrideLimits, ModelSwitchToRequest},
};
use serde_json::json;

use crate::{
    Failure, Result,
    config::{ProviderConnection, ProviderRoute},
    generation::ModelOutput,
};

const EXPECTED_RUNTIME_VERSION: &str = "1.0.120";

/// Auth is reported by the selected runtime, not a guarantee of entitlement
/// or the amount a particular model will charge.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedAuthentication {
    pub method: &'static str,
    pub account_label: Option<String>,
    pub runtime_version: &'static str,
}

fn options(executable: &Path, base: &Path) -> ClientOptions {
    let process = SpawnedProcessOptions::new()
        .with_program(executable.to_path_buf())
        .with_working_directory(base)
        .with_env_remove([
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "COPILOT_GITHUB_TOKEN",
            "COPILOT_SDK_AUTH_TOKEN",
            "GITHUB_COPILOT_API_TOKEN",
            "COPILOT_API_URL",
            "GH_HOST",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "AZURE_OPENAI_API_KEY",
            "COPILOT_SDK_DEFAULT_CONNECTION",
        ])
        .with_owned(|owned| {
            owned
                .with_base_directory(base)
                .with_session_idle_timeout_seconds(90)
        });
    ClientOptions::new(ClientMode::Empty)
        .with_runtime(RuntimeConnection::SpawnedStdio(process))
        .with_github(|github| github.with_use_logged_in_user(true))
}

async fn verify_client(client: &Client) -> Result<VerifiedAuthentication> {
    let status = client
        .get_status()
        .await
        .map_err(|_| Failure::Unavailable)?;
    if status.version != EXPECTED_RUNTIME_VERSION {
        return Err(Failure::Unsupported);
    }
    let auth = client
        .get_auth_status()
        .await
        .map_err(|_| Failure::Unavailable)?;
    if !auth.is_authenticated
        || !matches!(auth.auth_type.as_deref(), Some("user" | "gh-cli"))
        || !matches!(
            auth.host.as_deref(),
            Some("github.com" | "https://github.com")
        )
    {
        return Err(Failure::Refused);
    }
    let method = match auth.auth_type.as_deref() {
        Some("user") => "user",
        Some("gh-cli") => "ghCli",
        _ => return Err(Failure::Refused),
    };
    let label = auth.login.filter(|value| {
        !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
    });
    Ok(VerifiedAuthentication {
        method,
        account_label: label,
        runtime_version: EXPECTED_RUNTIME_VERSION,
    })
}

async fn run(client: &Client, model: &str, input: &str, instruction: &str) -> Result<ModelOutput> {
    verify_client(client).await?;
    let settings = CreateSessionOptions::default()
        .with_model(model)
        .with_enable_config_discovery(false)
        .with_system_message(
            SystemMessageConfig::new()
                .with_mode("replace")
                .with_content(instruction),
        )
        .with_tools(|tools| tools.with_available_tools(Vec::<String>::new()));
    let session = client
        .create_session(settings)
        .await
        .map_err(|_| Failure::Unavailable)?;
    let limits = ModelCapabilitiesOverride {
        limits: Some(ModelCapabilitiesOverrideLimits {
            max_output_tokens: Some(1024),
            ..Default::default()
        }),
        ..Default::default()
    };
    let result = async {
        let switched = session.rpc().model().switch_to(ModelSwitchToRequest {
            model_id: model.to_owned(), model_capabilities: Some(limits), require_available: Some(true), ..Default::default()
        }).await.map_err(|_| Failure::Unavailable)?;
        if switched.deferred == Some(true) || switched.confirmation.is_some() || switched.model_id.as_deref() != Some(model)
            || matches!(switched.status.as_deref(), Some("confirmation_required" | "cancelled" | "failed")) {
            return Err(Failure::Unavailable);
        }
        let schema = json!({"type":"object","additionalProperties":false,"required":["reply","proposals"],"properties":{
            "reply":{"type":"string"}, "proposals":{"type":"array","maxItems":6,"items":{"anyOf":[
                {"type":"object","additionalProperties":false,"required":["kind","terms"],"properties":{"kind":{"type":"string","const":"search_saved_vacancies"},"terms":{"type":"string"}}},
                {"type":"object","additionalProperties":false,"required":["kind","vacancyId"],"properties":{"kind":{"type":"string","const":"assess_vacancy"},"vacancyId":{"type":"string"}}},
                {"type":"object","additionalProperties":false,"required":["kind","vacancyId"],"properties":{"kind":{"type":"string","const":"prepare_materials"},"vacancyId":{"type":"string"}}}
            ]}}
        }});
        let options = MessageOptions::new(input).with_response_schema(schema)
            .with_max_tool_turns(1).with_wait_timeout(Duration::from_secs(60));
        let event = session.send_and_wait(options).await.map_err(|_| Failure::Unavailable)?.ok_or(Failure::UnusableOutput)?;
        if event.event_type != "assistant.message" || event.agent_id.is_some()
            || !event.data["toolRequests"].is_null() || !event.data["serverTools"].is_null()
            || (!event.data["model"].is_null() && event.data["model"].as_str() != Some(model))
            || (!event.data["outputTokens"].is_null() && event.data["outputTokens"].as_u64().is_none_or(|count| count > 1024)) {
            return Err(Failure::UnusableOutput);
        }
        ModelOutput::parse(event.data["content"].as_str().ok_or(Failure::UnusableOutput)?)
    }.await;
    if result.is_err() {
        let _ = session.abort().await;
    }
    let _ = client.delete_session(session.id()).await;
    result
}

/// An explicit connection test; it creates no model turn and exposes no token.
pub async fn verify(connection: &ProviderConnection) -> Result<VerifiedAuthentication> {
    connection.validate()?;
    let ProviderRoute::CopilotSubscription { executable, .. } = &connection.route else {
        return Err(Failure::InvalidInput);
    };
    let metadata = std::fs::symlink_metadata(executable).map_err(|_| Failure::Unavailable)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(Failure::Unavailable);
    }
    let base = tempfile::Builder::new()
        .prefix("kareero-copilot-")
        .tempdir()
        .map_err(|_| Failure::Unavailable)?;
    let client = tokio::time::timeout(
        Duration::from_secs(20),
        Client::start(options(executable, base.path())),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Unavailable)?;
    let result = tokio::time::timeout(Duration::from_secs(20), verify_client(&client))
        .await
        .unwrap_or(Err(Failure::Timeout));
    if tokio::time::timeout(Duration::from_secs(5), client.stop())
        .await
        .is_err()
    {
        client.force_stop();
    }
    result
}

pub(crate) async fn generate(
    executable: &Path,
    model: &str,
    input: &str,
    instruction: &str,
) -> Result<ModelOutput> {
    let metadata = std::fs::symlink_metadata(executable).map_err(|_| Failure::Unavailable)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(Failure::Unavailable);
    }
    let base = tempfile::Builder::new()
        .prefix("kareero-copilot-")
        .tempdir()
        .map_err(|_| Failure::Unavailable)?;
    let client = tokio::time::timeout(
        Duration::from_secs(20),
        Client::start(options(executable, base.path())),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Unavailable)?;
    let result = tokio::time::timeout(
        Duration::from_secs(80),
        run(&client, model, input, instruction),
    )
    .await
    .unwrap_or(Err(Failure::Timeout));
    if tokio::time::timeout(Duration::from_secs(5), client.stop())
        .await
        .is_err()
    {
        client.force_stop();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "uses an explicitly supplied official CLI in a new empty synthetic profile"]
    async fn official_cli_without_credentials_refuses_before_session() {
        use std::{ffi::OsString, path::PathBuf};
        let exe = PathBuf::from(std::env::var_os("KAREERO_SYNTHETIC_COPILOT").unwrap());
        let base = tempfile::tempdir().unwrap();
        let mut options = options(&exe, base.path());
        let Some(RuntimeConnection::SpawnedStdio(process)) = options.runtime.as_mut() else {
            panic!("expected stdio")
        };
        let root = OsString::from(r"C:\Windows");
        let home = base.path().as_os_str().to_os_string();
        process.env = Some(vec![
            ("SYSTEMROOT".into(), root),
            ("PATH".into(), r"C:\Windows\System32".into()),
            ("USERPROFILE".into(), home.clone()),
            ("HOME".into(), home.clone()),
            ("APPDATA".into(), home.clone()),
            ("LOCALAPPDATA".into(), home.clone()),
            ("TEMP".into(), home.clone()),
            ("TMP".into(), home),
            ("COPILOT_TELEMETRY_DISABLED".into(), "true".into()),
        ]);
        let client = tokio::time::timeout(Duration::from_secs(30), Client::start(options))
            .await
            .unwrap()
            .unwrap();
        let status = client.get_status().await.unwrap();
        assert_eq!(status.version, EXPECTED_RUNTIME_VERSION);
        let auth = client.get_auth_status().await.unwrap();
        assert!(!auth.is_authenticated);
        assert_eq!(
            run(&client, "synthetic-model", "{}", "JSON only").await,
            Err(Failure::Refused)
        );
        let _ = client.stop().await;
    }

    #[test]
    fn runtime_options_do_not_inherit_alternate_billing_tokens() {
        let directory = tempfile::tempdir().unwrap();
        let options = options(
            &directory.path().join(if cfg!(windows) {
                "copilot.exe"
            } else {
                "copilot"
            }),
            directory.path(),
        );
        assert_eq!(options.mode, ClientMode::Empty);
        let Some(RuntimeConnection::SpawnedStdio(process)) = options.runtime else {
            panic!("expected private stdio process")
        };
        for name in [
            "GITHUB_COPILOT_API_TOKEN",
            "COPILOT_API_URL",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "COPILOT_GITHUB_TOKEN",
            "OPENAI_API_KEY",
        ] {
            assert!(process.env_remove.iter().any(|entry| entry == name));
        }
        assert!(options.github.token.is_none());
        assert_eq!(options.github.use_logged_in_user, Some(true));
    }

    #[tokio::test]
    async fn reported_environment_auth_never_reaches_a_model_turn() {
        let directory = tempfile::tempdir().unwrap();
        let (client_io, server_io) = tokio::io::duplex(8192);
        let (client_read, client_write) = tokio::io::split(client_io);
        let (server_read, mut server_write) = tokio::io::split(server_io);
        let client = Client::from_streams(
            ClientMode::Empty,
            client_read,
            client_write,
            directory.path().to_owned(),
        )
        .unwrap();
        let server = tokio::spawn(async move {
            let mut reader = BufReader::new(server_read);
            for expected in ["status.get", "auth.getStatus"] {
                let mut header = String::new();
                reader.read_line(&mut header).await.unwrap();
                let length: usize = header
                    .trim()
                    .strip_prefix("Content-Length: ")
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut blank = String::new();
                reader.read_line(&mut blank).await.unwrap();
                let mut data = vec![0; length];
                reader.read_exact(&mut data).await.unwrap();
                let request: serde_json::Value = serde_json::from_slice(&data).unwrap();
                assert_eq!(request["method"], expected);
                let payload = if expected == "status.get" {
                    json!({"version": EXPECTED_RUNTIME_VERSION, "protocolVersion":3})
                } else {
                    json!({"isAuthenticated":true,"authType":"env","host":"github.com"})
                };
                let encoded = serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":request["id"],"result":payload}),
                )
                .unwrap();
                server_write
                    .write_all(format!("Content-Length: {}\r\n\r\n", encoded.len()).as_bytes())
                    .await
                    .unwrap();
                server_write.write_all(&encoded).await.unwrap();
            }
        });
        assert_eq!(
            run(&client, "synthetic-model", "{}", "JSON only").await,
            Err(Failure::Refused)
        );
        server.await.unwrap();
    }

    #[tokio::test]
    async fn actual_sdk_uses_empty_mode_and_bounds_the_synthetic_turn() {
        let directory = tempfile::tempdir().unwrap();
        let (client_io, server_io) = tokio::io::duplex(128 * 1024);
        let (client_read, client_write) = tokio::io::split(client_io);
        let (server_read, mut server_write) = tokio::io::split(server_io);
        let client = Client::from_streams(
            ClientMode::Empty,
            client_read,
            client_write,
            directory.path().to_owned(),
        )
        .unwrap();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let captured = calls.clone();
        let server = tokio::spawn(async move {
            let mut reader = BufReader::new(server_read);
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).await.unwrap() == 0 {
                    break;
                }
                let length: usize = header
                    .trim()
                    .strip_prefix("Content-Length: ")
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut blank = String::new();
                reader.read_line(&mut blank).await.unwrap();
                let mut data = vec![0; length];
                reader.read_exact(&mut data).await.unwrap();
                let request: serde_json::Value = serde_json::from_slice(&data).unwrap();
                let method = request["method"].as_str().unwrap_or("").to_owned();
                captured.lock().unwrap().push(request.clone());
                let response = match method.as_str() {
                    "status.get" => {
                        json!({"version": EXPECTED_RUNTIME_VERSION, "protocolVersion":3})
                    }
                    "auth.getStatus" => {
                        json!({"isAuthenticated":true,"authType":"gh-cli","host":"github.com"})
                    }
                    "session.create" => {
                        json!({"sessionId":request["params"]["sessionId"],"workspacePath":"."})
                    }
                    "session.options.update" => json!({"success":true}),
                    "session.detach" => json!({"success":true}),
                    "session.model.switchTo" => {
                        json!({"modelId":"synthetic-model","deferred":false,"status":"success"})
                    }
                    "session.sendAndWait" => {
                        json!({"messageId":"fixture-message","aborted":false,"response":{
                        "id":"fixture-response","timestamp":"2026-01-01T00:00:00Z","type":"assistant.message","data":{
                            "messageId":"fixture-response","content":"{\"reply\":\"Synthetic reply\",\"proposals\":[]}"}}})
                    }
                    "session.delete" => json!({"success":true}),
                    other => panic!("unexpected method {other}"),
                };
                if request.get("id").is_none() {
                    continue;
                }
                let encoded = serde_json::to_vec(
                    &json!({"jsonrpc":"2.0","id":request["id"],"result":response}),
                )
                .unwrap();
                server_write
                    .write_all(format!("Content-Length: {}\r\n\r\n", encoded.len()).as_bytes())
                    .await
                    .unwrap();
                server_write.write_all(&encoded).await.unwrap();
                if method == "session.delete" {
                    break;
                }
            }
        });
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            run(&client, "synthetic-model", "{}", "JSON only"),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result.reply, "Synthetic reply");
        server.await.unwrap();
        let calls = calls.lock().unwrap();
        let create = calls
            .iter()
            .find(|call| call["method"] == "session.create")
            .unwrap();
        assert_eq!(
            create["params"]["tools"]["availableTools"],
            json!([]),
            "{create}"
        );
        assert_eq!(create["params"]["enableConfigDiscovery"], false);
        assert_eq!(create["params"]["skills"]["enabled"], false);
        assert_eq!(create["params"]["hooks"]["enableRepositoryHooks"], false);
        assert_eq!(create["params"]["git"]["enableHostGitOperations"], false);
        let update = calls
            .iter()
            .find(|call| call["method"] == "session.options.update")
            .unwrap();
        assert_eq!(update["params"]["plugins"]["installed"], json!([]));
        assert_eq!(
            update["params"]["skills"]["includedBuiltinSkills"],
            json!([])
        );
        let switched = calls
            .iter()
            .find(|call| call["method"] == "session.model.switchTo")
            .unwrap();
        assert_eq!(
            switched["params"]["modelCapabilities"]["limits"]["max_output_tokens"],
            1024
        );
    }
}
