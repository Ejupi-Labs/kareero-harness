//! Windows libtest entry point for the real UI with synthetic connections to a separate HTTP process.
use crate::provider_connection_commands::CATALOG;
use provider_connections::campaign_fixture::Receiver;
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use uuid::Uuid;

mod dom;

struct Binding {
    profile: PathBuf,
    receiver: Receiver,
    dom: Option<PathBuf>,
}

static BINDING: OnceLock<Binding> = OnceLock::new();

pub(super) fn for_profile(profile: &Path) -> Option<&'static Receiver> {
    BINDING.get().map(|binding| {
        assert_eq!(binding.profile, profile);
        &binding.receiver
    })
}

pub(super) fn receiver() -> Option<&'static Receiver> {
    BINDING.get().map(|binding| &binding.receiver)
}

pub(super) fn test_builder(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    let Some(binding) = BINDING.get() else {
        return builder;
    };
    let builder = builder.any_thread();
    if let Some(dir) = &binding.dom {
        builder.plugin(dom::plugin(dir.clone()))
    } else {
        builder
    }
}

#[test]
#[ignore = "Windows hosted runner through tests/application-delivery/run_gui_network.py"]
fn desktop() {
    let built_revision = option_env!("KAREERO_QA_GUI_SOURCE_REVISION")
        .expect("build the GUI qualification image with the source revision");
    assert_eq!(built_revision.len(), 40);
    assert!(built_revision.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(
        env::var("KAREERO_QA_GUI_EXPECT_REVISION").unwrap(),
        built_revision
    );
    assert_eq!(
        env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(env::var("RUNNER_OS").as_deref(), Ok("Windows"));
    assert_eq!(env!("KAREERO_DESKTOP_IDENTIFIER"), "com.ejupilabs.kareero");
    let temp = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap())
        .canonicalize()
        .unwrap();
    let work = PathBuf::from(env::var_os("KAREERO_QA_GUI_WORK").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(work.parent(), Some(temp.as_path()));
    assert!(
        work.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("kareero-gui-network-")
    );
    let port = env::var("KAREERO_QA_NETWORK_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let profile = dirs::data_local_dir()
        .unwrap()
        .join(env!("KAREERO_DESKTOP_IDENTIFIER"));
    let catalog = profile.join(CATALOG);
    let witness = work.join("synthetic-connections.json");
    let stage = env::var("KAREERO_QA_GUI_STAGE").unwrap();
    let receiver = match stage.as_str() {
        "first" => {
            assert!(!witness.exists());
            fs::create_dir(&profile).expect("require fresh isolated standard profile");
            let receiver = Receiver::configure(&catalog, port).unwrap();
            let ids = [
                receiver.provider.id,
                receiver.provider.generation,
                receiver.account.id,
                receiver.account.generation,
            ];
            fs::write(&witness, serde_json::to_vec(&ids).unwrap()).unwrap();
            receiver
        }
        "cold" => {
            let ids: [Uuid; 4] = serde_json::from_slice(&fs::read(witness).unwrap()).unwrap();
            Receiver::reopen(&catalog, port, ids).unwrap()
        }
        _ => panic!("unknown UI phase"),
    };
    let dom = (env::var("KAREERO_QA_GUI_DOM").as_deref() == Ok("1")).then(|| {
        let dir = work.join(format!("dom-{stage}"));
        fs::create_dir(&dir).expect("require a fresh DOM control exchange for this launch");
        dir
    });
    assert!(
        BINDING
            .set(Binding {
                profile,
                receiver,
                dom
            })
            .is_ok()
    );
    crate::run();
}
