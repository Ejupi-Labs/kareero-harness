//! GitHub's official SDK, with ambient CLI behavior explicitly disabled.
//! No user credentials are read or handled by this module.
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

use copilot_sdk::{
    Client, ClientMode, ClientOptions, CreateSessionOptions, MessageOptions, RuntimeConnection,
    SpawnedProcessOptions, SystemMessageConfig,
    rpc::{ModelCapabilitiesOverride, ModelCapabilitiesOverrideLimits, ModelSwitchToRequest},
};
#[cfg(test)]
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{
    Failure, Result,
    config::{ProviderConnection, ProviderRoute},
    generation::ModelOutput,
};

const EXPECTED_RUNTIME_VERSION: &str = "1.0.120";

/// A route is enabled only on the platform where the owned runtime and its
/// no-credentials behavior have been exercised in this release.
pub fn platform_supported() -> bool {
    cfg!(any(
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64")
    ))
}

/// If the caller drops a turn at its own deadline, immediately terminate the
/// SDK-owned child even while other SDK session handles are still unwinding.
struct ClientGuard {
    client: Client,
    stopped: bool,
}

impl ClientGuard {
    fn new(client: Client) -> Self {
        Self {
            client,
            stopped: false,
        }
    }
    async fn stop(&mut self) {
        if matches!(
            tokio::time::timeout(Duration::from_secs(5), self.client.stop()).await,
            Ok(Ok(()))
        ) {
            self.stopped = true;
        }
    }
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        if !self.stopped {
            self.client.force_stop();
        }
    }
}

fn release_binary_hash() -> Result<&'static str> {
    if !platform_supported() {
        return Err(Failure::Unsupported);
    }
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => {
            Ok("a1fec72fe0c43fe3746c4a81028977f3969a777e504da8b01fa6ffa5b77389bc")
        }
        ("windows", "x86_64") => {
            Ok("2c02df2cade3fa60c6428677487ed6688890ae43cae76f15671a11033e4642be")
        }
        ("linux", "aarch64") => {
            Ok("a476d7bab57bd066636e04c52c340d49948092b0e22285aaf973273a3526b984")
        }
        ("linux", "x86_64") => {
            Ok("83447c1ef980211b2c0033ca02c52fb7fb50447694c47fc97d6d728ec9f93a61")
        }
        ("macos", "aarch64") => {
            Ok("ffb551505be08f38d7e16c8f06a32d0dfedf375087b72d52359c56b2c265989c")
        }
        ("macos", "x86_64") => {
            Ok("2045427825cb938292c9225f0753d7a15fff4a0ab13d38258de1979b6494d725")
        }
        _ => Err(Failure::Unsupported),
    }
}

fn verify_official_binary(path: &Path) -> Result<()> {
    let expected = release_binary_hash()?;
    let mut file = std::fs::File::open(path).map_err(|_| Failure::Unavailable)?;
    let before = file.metadata().map_err(|_| Failure::Unavailable)?;
    if !before.is_file() || before.len() == 0 || before.len() > 256 * 1024 * 1024 {
        return Err(Failure::Refused);
    }
    let mut digest = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let count = file.read(&mut buf).map_err(|_| Failure::Unavailable)?;
        if count == 0 {
            break;
        }
        digest.update(&buf[..count]);
    }
    let after = file.metadata().map_err(|_| Failure::Unavailable)?;
    if before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
        || format!("{:x}", digest.finalize()) != expected
    {
        return Err(Failure::Refused);
    }
    Ok(())
}

/// Native discovery: PATH supplies candidates, never a renderer-supplied path.
/// Only the exact binary from the pinned upstream release is accepted.
pub fn discover_official_cli() -> Result<PathBuf> {
    release_binary_hash()?;
    let paths = std::env::var_os("PATH").ok_or(Failure::Unavailable)?;
    let name = if cfg!(windows) {
        "copilot.exe"
    } else {
        "copilot"
    };
    for dir in std::env::split_paths(&paths).filter(|dir| dir.is_absolute()) {
        let Ok(path) = std::fs::canonicalize(dir.join(name)) else {
            continue;
        };
        if verify_official_binary(&path).is_ok() {
            return Ok(path);
        }
    }
    Err(Failure::Unavailable)
}

/// Auth is reported by the selected runtime, not a guarantee of entitlement
/// or the amount a particular model will charge.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedAuthentication {
    pub method: &'static str,
    pub account_label: Option<String>,
    pub runtime_version: &'static str,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportedModel {
    pub id: String,
    pub label: String,
    pub source: &'static str,
}

/// The same checked SDK client reports authentication and its model catalog;
/// this explicitly requested operation does not submit a model turn.
pub async fn list_models() -> Result<Vec<ReportedModel>> {
    let executable = discover_official_cli()?;
    let base = tempfile::Builder::new()
        .prefix("kareero-copilot-")
        .tempdir()
        .map_err(|_| Failure::Unavailable)?;
    let client = tokio::time::timeout(
        Duration::from_secs(20),
        Client::start(options(&executable, base.path())),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Unavailable)?;
    let mut guard = ClientGuard::new(client);
    let result = tokio::time::timeout(Duration::from_secs(30), models_for_client(&guard.client))
        .await
        .unwrap_or(Err(Failure::Timeout));
    guard.stop().await;
    result
}

async fn models_for_client(client: &Client) -> Result<Vec<ReportedModel>> {
    verify_client(client).await?;
    let models = client
        .list_models()
        .await
        .map_err(|_| Failure::Unavailable)?;
    if models.len() > 512 {
        return Err(Failure::Unavailable);
    }
    let mut result = Vec::new();
    for model in models {
        if model
            .policy
            .as_ref()
            .is_some_and(|policy| policy.state != copilot_sdk::rpc::ModelPolicyState::Enabled)
        {
            continue;
        }
        let id = model.id;
        let label = model.name;
        if !crate::config::valid_model(&id)
            || id.eq_ignore_ascii_case("auto")
            || id.eq_ignore_ascii_case("fusion")
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || label.trim().is_empty()
            || label.len() > 128
            || label.chars().any(char::is_control)
        {
            continue;
        }
        if result.iter().any(|entry: &ReportedModel| entry.id == id) {
            return Err(Failure::Unavailable);
        }
        result.push(ReportedModel {
            id,
            label,
            source: "reported",
        });
        if result.len() > 128 {
            return Err(Failure::Unavailable);
        }
    }
    Ok(result)
}

// Only session and OS settings needed to locate the official CLI, GitHub CLI,
// and its user-managed credential service cross into the isolated child.
const RUNTIME_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "WINDIR",
    "SYSTEMDRIVE",
    "HOMEDRIVE",
    "HOMEPATH",
    "COMSPEC",
    "PATHEXT",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "GH_CONFIG_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "USER",
    "LOGNAME",
    "USERNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
];

fn runtime_environment(
    base: &Path,
    read: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut environment: Vec<_> = RUNTIME_ENV
        .iter()
        .filter_map(|name| read(name).map(|value| (std::ffi::OsString::from(*name), value)))
        .collect();
    for name in ["TEMP", "TMP", "TMPDIR"] {
        environment.push((name.into(), base.as_os_str().to_owned()));
    }
    for name in ["XDG_CACHE_HOME", "COPILOT_CACHE_HOME"] {
        environment.push((name.into(), base.join("cache").into_os_string()));
    }
    environment
}

fn options(executable: &Path, base: &Path) -> ClientOptions {
    let environment = runtime_environment(base, |name| std::env::var_os(name));
    let process = SpawnedProcessOptions::new()
        .with_program(executable.to_path_buf())
        .with_working_directory(base)
        .with_env(environment)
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
    if status.version != EXPECTED_RUNTIME_VERSION
        || status.protocol_version != copilot_sdk::SDK_PROTOCOL_VERSION
    {
        return Err(Failure::Unsupported);
    }
    let auth = client
        .get_auth_status()
        .await
        .map_err(|_| Failure::Unavailable)?;
    if !auth.is_authenticated
        || auth.auth_type.as_deref() != Some("gh-cli")
        || !matches!(
            auth.host.as_deref(),
            Some("github.com" | "https://github.com")
        )
    {
        return Err(Failure::Refused);
    }
    let label = auth.login.filter(|value| {
        !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
    });
    Ok(VerifiedAuthentication {
        method: "ghCli",
        account_label: label,
        runtime_version: EXPECTED_RUNTIME_VERSION,
    })
}

#[cfg(test)]
async fn run(client: &Client, model: &str, input: &str, instruction: &str) -> Result<ModelOutput> {
    run_with_mode(client, model, input, instruction, false).await
}

async fn run_with_mode(
    client: &Client,
    model: &str,
    input: &str,
    instruction: &str,
    reply_only: bool,
) -> Result<ModelOutput> {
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
        let switched = session
            .rpc()
            .model()
            .switch_to(ModelSwitchToRequest {
                model_id: model.to_owned(),
                model_capabilities: Some(limits),
                require_available: Some(true),
                ..Default::default()
            })
            .await
            .map_err(|_| Failure::Unavailable)?;
        if switched.deferred == Some(true)
            || switched.confirmation.is_some()
            || switched.model_id.as_deref() != Some(model)
            || matches!(
                switched.status.as_deref(),
                Some("confirmation_required" | "cancelled" | "failed")
            )
        {
            return Err(Failure::Unavailable);
        }
        let schema = if reply_only {
            crate::generation::reply_schema()
        } else {
            crate::generation::model_output_schema()
        };
        let options = MessageOptions::new(input)
            .with_response_schema(schema)
            .with_max_tool_turns(1)
            .with_wait_timeout(Duration::from_secs(60));
        let event = session
            .send_and_wait(options)
            .await
            .map_err(|_| Failure::Unavailable)?
            .ok_or(Failure::UnusableOutput)?;
        if event.event_type != "assistant.message"
            || event.agent_id.is_some()
            || !event.data["toolRequests"].is_null()
            || !event.data["serverTools"].is_null()
            || (!event.data["model"].is_null() && event.data["model"].as_str() != Some(model))
            || (!event.data["outputTokens"].is_null()
                && event.data["outputTokens"]
                    .as_u64()
                    .is_none_or(|count| count > 1024))
        {
            return Err(Failure::UnusableOutput);
        }
        let content = event.data["content"]
            .as_str()
            .ok_or(Failure::UnusableOutput)?;
        if reply_only {
            ModelOutput::parse_reply(content)
        } else {
            ModelOutput::parse(content)
        }
    }
    .await;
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
    verify_official_binary(executable)?;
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
    let mut guard = ClientGuard::new(client);
    let result = tokio::time::timeout(Duration::from_secs(20), verify_client(&guard.client))
        .await
        .unwrap_or(Err(Failure::Timeout));
    guard.stop().await;
    result
}

pub(crate) async fn generate(
    executable: &Path,
    model: &str,
    input: &str,
    instruction: &str,
    reply_only: bool,
) -> Result<ModelOutput> {
    verify_official_binary(executable)?;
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
    let mut guard = ClientGuard::new(client);
    let result = tokio::time::timeout(
        Duration::from_secs(80),
        run_with_mode(&guard.client, model, input, instruction, reply_only),
    )
    .await
    .unwrap_or(Err(Failure::Timeout));
    guard.stop().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn linux_x64_runtime_is_enabled_and_pinned() {
        assert!(platform_supported());
        assert_eq!(
            release_binary_hash().unwrap(),
            "83447c1ef980211b2c0033ca02c52fb7fb50447694c47fc97d6d728ec9f93a61"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "uses an explicitly supplied official CLI in a new empty synthetic profile"]
    async fn official_cli_without_credentials_refuses_before_session() {
        use std::{ffi::OsString, path::PathBuf};
        let exe = PathBuf::from(std::env::var_os("KAREERO_SYNTHETIC_COPILOT").unwrap());
        assert_eq!(verify_official_binary(&exe), Ok(()));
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
        assert_eq!(status.protocol_version, copilot_sdk::SDK_PROTOCOL_VERSION);
        let auth = client.get_auth_status().await.unwrap();
        assert!(!auth.is_authenticated);
        assert_eq!(
            run(&client, "synthetic-model", "{}", "JSON only").await,
            Err(Failure::Refused)
        );
        use windows_sys::Win32::{
            Foundation::{CloseHandle, WAIT_OBJECT_0},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        let pid = client.pid().unwrap();
        // SAFETY: this opens only the child just started by this test, then
        // waits on and closes that owned handle without terminating another process.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null());
        let held_clone = client.clone();
        drop(ClientGuard::new(client));
        let exited = unsafe { WaitForSingleObject(handle, 5000) };
        unsafe { CloseHandle(handle) };
        assert_eq!(exited, WAIT_OBJECT_0);
        drop(held_clone);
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
        let environment = process.env.as_ref().expect("environment must be explicit");
        assert!(environment.iter().all(|(name, _)| {
            RUNTIME_ENV
                .iter()
                .any(|allowed| name == std::ffi::OsStr::new(allowed))
                || [
                    "TEMP",
                    "TMP",
                    "TMPDIR",
                    "XDG_CACHE_HOME",
                    "COPILOT_CACHE_HOME",
                ]
                .iter()
                .any(|owned| name == std::ffi::OsStr::new(owned))
        }));
        for forbidden in [
            "COPILOT_PROVIDER_BASE_URL",
            "COPILOT_PROVIDER_API_KEY_COMMAND",
            "COPILOT_PROVIDERS_CONFIG",
            "COPILOT_ALLOW_ALL",
            "COPILOT_GH_HOST",
            "GH_TOKEN",
        ] {
            assert!(
                !environment
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(forbidden))
            );
        }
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

    #[test]
    fn runtime_environment_selects_session_variables_without_reading_provider_secrets() {
        let requested = std::cell::RefCell::new(Vec::new());
        let directory = tempfile::tempdir().unwrap();
        let environment = runtime_environment(directory.path(), |name| {
            requested.borrow_mut().push(name.to_owned());
            match name {
                "PATH" => Some("synthetic-path".into()),
                "GH_CONFIG_DIR" => Some("synthetic-gh-config".into()),
                "DBUS_SESSION_BUS_ADDRESS" => Some("synthetic-session".into()),
                _ => None,
            }
        });
        assert_eq!(environment.len(), 8);
        assert!(
            environment
                .iter()
                .any(|(name, value)| name == "GH_CONFIG_DIR" && value == "synthetic-gh-config")
        );
        for name in ["TEMP", "TMP", "TMPDIR"] {
            assert!(
                environment
                    .iter()
                    .any(|(key, value)| key == name && value == directory.path().as_os_str())
            );
        }
        for name in ["XDG_CACHE_HOME", "COPILOT_CACHE_HOME"] {
            assert!(
                environment.iter().any(|(key, value)| key == name
                    && value == directory.path().join("cache").as_os_str())
            );
        }
        for forbidden in [
            "GH_TOKEN",
            "COPILOT_GITHUB_TOKEN",
            "COPILOT_PROVIDER_BASE_URL",
            "COPILOT_PROVIDER_API_KEY_COMMAND",
            "COPILOT_PROVIDERS_CONFIG",
        ] {
            assert!(
                !requested
                    .borrow()
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(forbidden))
            );
        }
    }

    #[test]
    fn unverified_binary_cannot_be_selected_by_name() {
        if !platform_supported() {
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(if cfg!(windows) {
            "copilot.exe"
        } else {
            "copilot"
        });
        std::fs::write(&path, b"synthetic wrong binary").unwrap();
        assert_eq!(verify_official_binary(&path), Err(Failure::Refused));
    }

    #[tokio::test]
    async fn model_discovery_checks_actual_sdk_authentication_before_catalog() {
        // This peer models the documented GitHub CLI route; it is not a real account.
        for (authenticated, auth_type, host, permitted) in [
            (true, "gh-cli", "github.com", true),
            (false, "gh-cli", "github.com", false),
            (true, "env", "github.com", false),
            (true, "user", "github.com", false),
            (true, "gh-cli", "example.invalid", false),
        ] {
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
                let expected = if permitted {
                    vec!["status.get", "auth.getStatus", "models.list"]
                } else {
                    vec!["status.get", "auth.getStatus"]
                };
                for method in expected {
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
                    assert_eq!(request["method"], method);
                    let result = match method {
                        "status.get" => {
                            json!({"version": EXPECTED_RUNTIME_VERSION, "protocolVersion":copilot_sdk::SDK_PROTOCOL_VERSION})
                        }
                        "auth.getStatus" => {
                            json!({"isAuthenticated":authenticated,"authType":auth_type,"host":host,"login":"synthetic-user"})
                        }
                        "models.list" => {
                            json!({"models":[{"id":"synthetic-model","name":"Synthetic model","capabilities":{}}]})
                        }
                        _ => unreachable!(),
                    };
                    let reply = serde_json::to_vec(
                        &json!({"jsonrpc":"2.0","id":request["id"],"result":result}),
                    )
                    .unwrap();
                    server_write
                        .write_all(format!("Content-Length: {}\r\n\r\n", reply.len()).as_bytes())
                        .await
                        .unwrap();
                    server_write.write_all(&reply).await.unwrap();
                }
            });
            let result = tokio::time::timeout(Duration::from_secs(5), models_for_client(&client))
                .await
                .unwrap();
            if permitted {
                let models = result.unwrap();
                assert_eq!(models.len(), 1);
                assert_eq!(models[0].id, "synthetic-model");
            } else {
                assert!(matches!(result, Err(Failure::Refused)));
            }
            server.await.unwrap();
        }
    }

    #[tokio::test]
    async fn undocumented_auth_never_reaches_a_model_turn() {
        for auth_type in ["env", "user"] {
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
                        json!({"version": EXPECTED_RUNTIME_VERSION, "protocolVersion":copilot_sdk::SDK_PROTOCOL_VERSION})
                    } else {
                        json!({"isAuthenticated":true,"authType":auth_type,"host":"github.com"})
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
                        json!({"version": EXPECTED_RUNTIME_VERSION, "protocolVersion":copilot_sdk::SDK_PROTOCOL_VERSION})
                    }
                    "auth.getStatus" => {
                        json!({"isAuthenticated":true,"authType":"gh-cli","host":"github.com","login":"synthetic-user"})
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
