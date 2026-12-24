mod local_letter_counter_build;

fn link_windows_integration_test_resource() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }

    // The pinned Tauri resource build already supplies the desktop manifest.
    let output = std::env::var_os("OUT_DIR").expect("Cargo is missing OUT_DIR");
    let resource = std::path::PathBuf::from(output).join("resource.lib");
    assert!(
        resource.is_file(),
        "Tauri did not produce the MSVC desktop resource required by integration tests: {}",
        resource.display()
    );
    println!("cargo:rustc-link-arg-tests={}", resource.display());
}

fn main() {
    local_letter_counter_build::configure();
    println!("cargo::rerun-if-env-changed=KAREERO_LINUX_PACKAGE_REVISION");
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new()),
    )
    .expect("failed to configure the Tauri build");
    link_windows_integration_test_resource();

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
