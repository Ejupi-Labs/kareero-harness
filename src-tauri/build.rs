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

// Use Cargo's target, including when cross-compiling. The checked-in main
// capability contains no permission to start an installed model. Derive a
// target-local copy only for the desktop that can own the bounded runtime.
// Copy every other capability unchanged: this directory replaces the default one.
fn desktop_capabilities(attributes: tauri_build::Attributes) -> tauri_build::Attributes {
    println!("cargo::rustc-check-cfg=cfg(kareero_letter_model)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
        || std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("aarch64")
    {
        return attributes;
    }
    println!("cargo::rerun-if-changed=capabilities");
    let mut main: serde_json::Value = serde_json::from_str(include_str!("capabilities/main.json"))
        .expect("invalid main capability");
    assert_eq!(main["identifier"], "main-window");
    assert_eq!(main["windows"], serde_json::json!(["main"]));
    assert!(main.get("remote").is_none());
    let permissions = main["permissions"]
        .as_array_mut()
        .expect("main permissions");
    permissions.push("allow-test-local-letter-model".into());
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("build output"))
        .join("desktop-capabilities");
    if out.exists() {
        std::fs::remove_dir_all(&out).expect("clear the target-specific capabilities");
    }
    std::fs::create_dir(&out).expect("create the target-specific capabilities");
    for entry in std::fs::read_dir("capabilities").expect("read the capabilities") {
        let entry = entry.expect("read a capability");
        assert!(
            entry.file_type().expect("capability type").is_file(),
            "capabilities must stay directly in their directory"
        );
        std::fs::copy(entry.path(), out.join(entry.file_name())).expect("copy a capability");
    }
    std::fs::write(
        out.join("main.json"),
        serde_json::to_vec(&main).expect("serializable permissions"),
    )
    .expect("write the target-specific capability");
    println!("cargo::rustc-cfg=kareero_letter_model");
    // Tauri requires a static glob. Keep this pattern until build.rs exits.
    let pattern = glob::Pattern::escape(out.to_str().expect("UTF-8 build output")) + "/*";
    attributes.capabilities_path_pattern(pattern.leak())
}

fn main() {
    local_letter_counter_build::configure();
    println!("cargo::rerun-if-env-changed=KAREERO_LINUX_PACKAGE_REVISION");
    tauri_build::try_build(desktop_capabilities(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new()),
    ))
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
