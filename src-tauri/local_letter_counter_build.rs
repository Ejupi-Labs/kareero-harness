use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const SOURCE_ENV: &str = "KAREERO_LOCAL_LETTER_COUNTER_SOURCE";
const PACKAGE_BUILD_ENV: &str = "KAREERO_LOCAL_LETTER_COUNTER_PACKAGE_BUILD";
const UPSTREAM_REVISION: &str = "44d50873b56b568c28ef2ad8d6445069feaa9fbd";
const UPSTREAM_TREE: &str = "d9a0286da91d6acebcd27f80712561a2ede99699";
const LINUX_ARM64: &str = "aarch64-unknown-linux-gnu";

pub fn configure() {
    println!("cargo::rustc-check-cfg=cfg(kareero_local_letter_counter)");
    println!("cargo::rerun-if-env-changed={SOURCE_ENV}");
    println!("cargo::rerun-if-env-changed={PACKAGE_BUILD_ENV}");
    println!("cargo::rerun-if-changed=local_letter_counter_build.rs");
    println!("cargo::rerun-if-changed=native/local-letter-counter");
    if env::var_os("CARGO_FEATURE_LOCAL_LETTER_COUNTER").is_none()
        || env::var("TARGET").as_deref() != Ok(LINUX_ARM64)
    {
        return;
    }
    assert_eq!(
        env::var("HOST").as_deref(),
        Ok(LINUX_ARM64),
        "build the local letter counter on native Linux ARM64"
    );
    let repository = PathBuf::from(
        env::var_os(SOURCE_ENV)
            .expect("set KAREERO_LOCAL_LETTER_COUNTER_SOURCE to the pinned llama.cpp repository"),
    );
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"))
        .join("local-letter-counter");
    let native =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"))
            .join("native/local-letter-counter");
    let source = prepare_source(&repository, &output);
    let build = output.join("build");
    let mut source_option = std::ffi::OsString::from("-DLLAMA_SOURCE=");
    source_option.push(source);
    run(Command::new("cmake")
        .arg("-S")
        .arg(native)
        .arg("-B")
        .arg(&build)
        .args(["-G", "Ninja"])
        .arg(source_option));
    run(Command::new("cmake").arg("--build").arg(&build).args([
        "--parallel",
        "1",
        "--target",
        "kareero-local-letter-counter",
    ]));

    println!("cargo::rustc-link-search=native={}", build.display());
    println!("cargo::rustc-link-lib=static=kareero_local_letter_counter");
    println!("cargo::rustc-link-lib=dylib=stdc++");
    println!("cargo::rustc-cfg=kareero_local_letter_counter");
}

fn git() -> Command {
    let mut git = Command::new("git");
    git.arg("--no-replace-objects")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1");
    git
}

fn prepare_source(repository: &Path, output: &Path) -> PathBuf {
    let tree = git()
        .arg("-C")
        .arg(repository)
        .args([
            "rev-parse",
            "--verify",
            &format!("{UPSTREAM_REVISION}^{{tree}}"),
        ])
        .output()
        .expect("verify the pinned llama.cpp revision");
    assert!(
        tree.status.success() && String::from_utf8_lossy(&tree.stdout).trim() == UPSTREAM_TREE,
        "the supplied llama.cpp repository must contain {UPSTREAM_REVISION} with tree {UPSTREAM_TREE}"
    );
    // An external Cargo target may still hold old source and CMake outputs.
    // Each package build requests a fresh execution of this build script.
    if output.exists() {
        fs::remove_dir_all(output).expect("discard previous generated local letter counter inputs");
    }
    let source = output.join("source");
    fs::create_dir(output).expect("prepare generated local letter counter directory");
    fs::create_dir(&source).expect("prepare generated llama.cpp source directory");
    let archive_path = output.join("source.tar");
    // Archive the pinned Git object without using files from a user's working tree.
    let mut archive = git();
    archive
        .arg("-C")
        .arg(repository)
        .args(["archive", "--format=tar", UPSTREAM_REVISION]);
    archive.stdout(Stdio::from(
        fs::File::create(&archive_path).expect("prepare source archive"),
    ));
    run(&mut archive);
    run(Command::new("tar")
        .arg("-xf")
        .arg(&archive_path)
        .arg("-C")
        .arg(&source));
    fs::remove_file(archive_path).expect("remove temporary source archive");
    verify_extracted_tree(&source, &output.join("source-index"));
    source
}

fn verify_extracted_tree(source: &Path, index: &Path) {
    run(git()
        .args(["init", "--quiet", "--bare", "--template="])
        .arg(index));
    let mut repository = git();
    repository
        .arg("--git-dir")
        .arg(index)
        .arg("--work-tree")
        .arg(source)
        .args(["-c", "core.fileMode=true", "-c", "core.autocrlf=false"]);
    run(repository
        .args(["add", "--all", "--force", "--", "."])
        .current_dir(source));
    let tree = git()
        .arg("--git-dir")
        .arg(index)
        .arg("write-tree")
        .output()
        .expect("verify the extracted llama.cpp source tree");
    assert!(
        tree.status.success() && String::from_utf8_lossy(&tree.stdout).trim() == UPSTREAM_TREE,
        "the extracted llama.cpp source does not match the pinned tree {UPSTREAM_TREE}"
    );
    fs::remove_dir_all(index).expect("remove temporary source verification repository");
}

fn run(command: &mut Command) {
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("could not run {command:?}: {error}"));
    assert!(status.success(), "{command:?} exited with {status}");
}
