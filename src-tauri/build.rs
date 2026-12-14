mod local_letter_counter_build;

fn main() {
    local_letter_counter_build::configure();
    println!("cargo::rerun-if-env-changed=KAREERO_LINUX_PACKAGE_REVISION");
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new()),
    )
    .expect("failed to configure the Tauri build");

    // Both programs belong to the same installation. Resolve the identifier
    // using the desktop target's configuration and the same CLI merge patch.
    let target = tauri_utils::platform::Target::from_triple(&std::env::var("TARGET").unwrap());
    let (mut config, _) =
        tauri_utils::config::parse::read_from(target, &std::env::current_dir().unwrap())
            .expect("failed to read the desktop target configuration");
    if let Ok(overlay) = std::env::var("TAURI_CONFIG") {
        let overlay = serde_json::from_str(&overlay).expect("invalid Tauri configuration override");
        json_patch::merge(&mut config, &overlay);
    }
    let id = config["identifier"]
        .as_str()
        .expect("missing desktop identifier");
    println!("cargo:rustc-env=KAREERO_DESKTOP_IDENTIFIER={id}");
}
