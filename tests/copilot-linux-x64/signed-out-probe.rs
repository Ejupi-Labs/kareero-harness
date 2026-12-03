//! Included only in a temporary copy of the exact native source.
use super::*;

#[tokio::test]
async fn official_linux_x64_runtime_is_signed_out_and_refused() {
    assert_eq!(std::env::consts::OS, "linux");
    assert_eq!(std::env::consts::ARCH, "x86_64");
    let executable = std::env::var_os("KAREERO_CI_COPILOT").unwrap();
    assert!(platform_supported());
    assert!(verify_official_binary(Path::new(&executable)).is_ok());
    let base = tempfile::tempdir().unwrap();
    let start = tokio::time::timeout(
        Duration::from_secs(30),
        Client::start(options(Path::new(&executable), base.path())),
    )
    .await;
    assert!(start.is_ok(), "runtime startup timed out");
    let client = start.unwrap();
    assert!(client.is_ok(), "runtime startup failed");
    let mut guard = ClientGuard::new(client.unwrap());
    let pid = guard.client.pid().expect("owned process required");
    let status = guard.client.get_status().await;
    assert!(status.is_ok(), "status request failed");
    let status = status.unwrap();
    assert_eq!(status.version, EXPECTED_RUNTIME_VERSION);
    assert_eq!(status.protocol_version, copilot_sdk::SDK_PROTOCOL_VERSION);
    assert_eq!(status.protocol_version, 4);
    let auth = guard.client.get_auth_status().await;
    assert!(auth.is_ok(), "authentication status request failed");
    assert!(!auth.unwrap().is_authenticated, "profile was not signed out");
    assert!(matches!(verify_client(&guard.client).await, Err(Failure::Refused)));
    guard.stop().await;
    let mut exited = false;
    for _ in 0..50 {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            exited = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(exited, "owned runtime did not exit");
    let connection = ProviderConnection {
        id: uuid::Uuid::new_v4(),
        generation: uuid::Uuid::new_v4(),
        route: ProviderRoute::CopilotSubscription {
            executable: PathBuf::from(executable),
            model: "synthetic-model".to_owned(),
        },
    };
    assert!(matches!(verify(&connection).await, Err(Failure::Refused)));
    println!("SIGNED_OUT_REFUSED; VERIFIED_ENTRY_REFUSED; RUNTIME=1.0.120; PROTOCOL=4; MODEL_TURNS=0; CHILD_EXITED");
}
