use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PROGRAMS: [&str; 2] = ["kareero.exe", "kareero-cli.exe"];
const ENTRIES: [&str; 3] = ["Kareero.exe", "kareero-cli.exe", "Kareero Setup.exe"];
const OWNER: &[u8] = b"Kareero Windows installation v1\n";
const HELP: &str = "Kareero Setup for Windows ARM64\n\nKareero Setup.exe install [--root DIRECTORY]\nKareero Setup.exe status [--root DIRECTORY]\nKareero Setup.exe rollback [--root DIRECTORY]\n\nInstall defaults to the current user's LocalAppData\\Programs\\Kareero.\nOpen Kareero.exe or run kareero-cli.exe --help in that folder.\nThe desktop requires Microsoft Edge WebView2 Runtime.\nApplication data stays in LocalAppData\\com.ejupilabs.kareero.\nRollback selects the retained earlier program files. It does not roll back application data.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Binary {
    bytes: u64,
    sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Release {
    format: u32,
    revision: String,
    product_version: String,
    platform: String,
    desktop: Binary,
    cli: Binary,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct State {
    format: u32,
    launcher_sha256: String,
    active: Release,
    previous: Option<Release>,
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|v| v.is_ascii_digit() || matches!(v, b'a'..=b'f'))
}
fn valid(r: &Release) -> bool {
    r.format == 1
        && r.platform == "windows-arm64"
        && is_hex(&r.revision, 40)
        && !r.product_version.is_empty()
        && r.product_version.len() < 48
        && [&r.desktop, &r.cli]
            .iter()
            .all(|b| b.bytes > 0 && b.bytes <= 150 * 1024 * 1024 && is_hex(&b.sha256, 64))
}
fn simple(path: &Path, is_dir: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink()
        || if is_dir {
            !meta.is_dir()
        } else {
            !meta.is_file()
        }
    {
        return Err("Expected a regular local file or directory".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err("Linked directories and files are unavailable for installation".into());
        }
    }
    Ok(())
}
fn bounded(p: &Path, limit: u64) -> Result<Vec<u8>> {
    simple(p, false)?;
    let mut buffer = Vec::new();
    let file = File::open(p)?;
    if file.metadata()?.len() > limit {
        return Err("File exceeds expected size".into());
    }
    file.take(limit + 1).read_to_end(&mut buffer)?;
    if buffer.len() as u64 > limit {
        return Err("File exceeds expected size".into());
    }
    Ok(buffer)
}
fn read_state(root: &Path) -> Result<State> {
    if bounded(&root.join(".kareero-installation"), 128)? != OWNER {
        return Err("Invalid installation marker".into());
    }
    let s: State = serde_json::from_slice(&bounded(&root.join("active.json"), 12000)?)?;
    if s.format != 1
        || !is_hex(&s.launcher_sha256, 64)
        || !valid(&s.active)
        || s.previous
            .as_ref()
            .is_some_and(|p| !valid(p) || p.revision == s.active.revision)
    {
        return Err("Unrecognized installation state".into());
    }
    Ok(s)
}
fn replace_state(root: &Path, s: &State) -> Result<()> {
    let mut next = tempfile::Builder::new()
        .prefix(".activation-")
        .tempfile_in(root)?;
    serde_json::to_writer(&mut next, s)?;
    next.as_file_mut().sync_all()?;
    next.persist(root.join("active.json"))?;
    Ok(())
}
fn verify_program(path: &Path, pin: &Binary) -> Result<()> {
    let raw = bounded(path, 150 * 1024 * 1024)?;
    let pe = raw
        .get(60..64)
        .and_then(|b| b.try_into().ok())
        .map(u32::from_le_bytes)
        .map(|p| p as usize);
    if raw.len() as u64 != pin.bytes
        || digest(&raw) != pin.sha256
        || !raw.starts_with(b"MZ")
        || pe.is_none_or(|p| raw.get(p..p + 6) != Some(b"PE\0\0\x64\xaa"))
    {
        return Err(format!("Invalid or damaged ARM64 program: {}", path.display()).into());
    }
    Ok(())
}
fn verify_release(root: &Path, r: &Release) -> Result<PathBuf> {
    if !valid(r) {
        return Err("Invalid release identity".into());
    }
    let releases = root.join("releases");
    simple(&releases, true)?;
    let dir = releases.join(&r.revision);
    simple(&dir, true)?;
    verify_program(&dir.join(PROGRAMS[0]), &r.desktop)?;
    verify_program(&dir.join(PROGRAMS[1]), &r.cli)?;
    Ok(dir)
}
fn copy_immutable(from: &Path, to: &Path) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(to)?;
    io::copy(&mut File::open(from)?, &mut file)?;
    file.sync_all()?;
    Ok(())
}
fn is_missing(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn validated_root(root: &Path, local: &Path) -> Result<PathBuf> {
    if !root.is_absolute()
        || root
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("Choose an absolute installation directory".into());
    }
    let data = local.join("com.ejupilabs.kareero");
    let portable = fs::canonicalize(local)?;
    let mut ancestor = root;
    while is_missing(ancestor)? {
        ancestor = ancestor.parent().ok_or("Missing root")?;
    }
    simple(ancestor, true)?;
    let canonical = fs::canonicalize(ancestor)?.join(root.strip_prefix(ancestor)?);
    let absolute_data = portable.join(data.strip_prefix(local)?);
    let in_data = canonical
        .strip_prefix(&portable)
        .ok()
        .and_then(|r| r.components().next())
        .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case("com.ejupilabs.kareero"));
    if !canonical.starts_with(&portable)
        || canonical == portable
        || in_data
        || canonical.starts_with(&absolute_data)
        || absolute_data.starts_with(&canonical)
    {
        return Err("Choose a separate current-user directory outside Kareero data".into());
    }
    for path in root.ancestors() {
        if !is_missing(path)? {
            simple(path, true)?;
        }
    }
    Ok(root.to_owned())
}
fn lock_install(root: &Path, create: bool) -> Result<File> {
    if create {
        fs::create_dir_all(root)?;
    }
    simple(root, true)?;
    let marker = root.join(".kareero-installation");
    if is_missing(&marker)? {
        if !create || root.read_dir()?.next().is_some() {
            return Err("This directory is not an owned Kareero installation".into());
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)?;
        f.write_all(OWNER)?;
        f.sync_all()?;
    }
    if bounded(&marker, 128)? != OWNER {
        return Err("Invalid installation marker".into());
    }
    let writer = root.join(".kareero-writer");
    if !is_missing(&writer)? {
        simple(&writer, false)?;
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(writer)?;
    lock.try_lock()?;
    Ok(lock)
}
fn install(root: &Path, package: &Path, setup: &Path, manifest_hash: &str) -> Result<()> {
    let raw = bounded(&package.join("release.json"), 12000)?;
    if digest(&raw) != manifest_hash {
        return Err("Package manifest does not match this installer".into());
    }
    let r: Release = serde_json::from_slice(&raw)?;
    if !valid(&r) {
        return Err("Unknown package format or target".into());
    }
    let payload = package.join("payload");
    simple(&payload, true)?;
    verify_program(&payload.join(PROGRAMS[0]), &r.desktop)?;
    verify_program(&payload.join(PROGRAMS[1]), &r.cli)?;
    let _lock = lock_install(root, true)?;
    let previous = if is_missing(&root.join("active.json"))? {
        None
    } else {
        Some(read_state(root)?)
    };
    let setup_hash = digest(&bounded(setup, 32 * 1024 * 1024)?);
    let launcher_hash = previous
        .as_ref()
        .map(|s| &s.launcher_sha256)
        .unwrap_or(&setup_hash);
    for entry in ENTRIES {
        let dst = root.join(entry);
        if is_missing(&dst)? {
            if launcher_hash != &setup_hash {
                return Err("Restore missing launchers using the original distribution".into());
            }
            copy_immutable(setup, &dst)?;
        }
        if digest(&bounded(&dst, 32 * 1024 * 1024)?) != *launcher_hash {
            return Err("The existing launcher has changed".into());
        }
    }
    let releases = root.join("releases");
    if is_missing(&releases)? {
        fs::create_dir(&releases)?;
    }
    simple(&releases, true)?;
    let dst = releases.join(&r.revision);
    if is_missing(&dst)? {
        let stage = tempfile::Builder::new()
            .prefix("staging-")
            .tempdir_in(&releases)?;
        for (name, pin) in PROGRAMS.iter().zip([&r.desktop, &r.cli]) {
            let to = stage.path().join(name);
            copy_immutable(&payload.join(name), &to)?;
            verify_program(&to, pin)?;
        }
        fs::rename(stage.path(), &dst)?;
    }
    verify_release(root, &r)?;
    if previous.as_ref().is_some_and(|s| s.active == r) {
        return Ok(());
    }
    if let Some(s) = &previous {
        if s.active.revision == r.revision {
            return Err("Existing revision has different metadata".into());
        }
        verify_release(root, &s.active)?;
    }
    replace_state(
        root,
        &State {
            format: 1,
            launcher_sha256: launcher_hash.clone(),
            active: r,
            previous: previous.as_ref().map(|s| s.active.clone()),
        },
    )
}
fn rollback(root: &Path) -> Result<()> {
    let _lock = lock_install(root, false)?;
    let mut state = read_state(root)?;
    let prior = state.previous.take().ok_or("No retained earlier version")?;
    verify_release(root, &prior)?;
    let former = std::mem::replace(&mut state.active, prior);
    // Keep an intact former version available. A damaged one is never activated.
    if verify_release(root, &former).is_ok() {
        state.previous = Some(former);
    }
    replace_state(root, &state)
}
fn status(root: &Path, local: &Path) -> Result<()> {
    let s = read_state(root)?;
    verify_release(root, &s.active)?;
    for entry in ENTRIES {
        if digest(&bounded(&root.join(entry), 32 * 1024 * 1024)?) != s.launcher_sha256 {
            return Err("Installed launcher integrity unavailable".into());
        }
    }
    println!(
        "{}",
        serde_json::json!({"state":"ready","revision":s.active.revision,"version":s.active.product_version,"previousRevision":s.previous.map(|r|r.revision),"desktop":root.join(ENTRIES[0]),"cli":root.join(ENTRIES[1]),"applicationData":local.join("com.ejupilabs.kareero"),"runtime":"Microsoft Edge WebView2","browserPairing":"unavailable_on_windows"})
    );
    Ok(())
}
fn run() -> Result<i32> {
    if !cfg!(all(windows, target_arch = "aarch64")) {
        return Err("This package requires ARM64 Windows".into());
    }
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let exe = env::current_exe()?;
    let here = exe.parent().ok_or("Unknown setup location")?;
    let local = dirs::data_local_dir().ok_or("Current-user data directory unavailable")?;
    let name = exe
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if let Some(i) = PROGRAMS.iter().position(|v| v == &name) {
        let root = validated_root(here, &local)?;
        let s = read_state(&root)?;
        let bin = verify_release(&root, &s.active)?.join(PROGRAMS[i]);
        if i == 0 {
            if !args.is_empty() {
                return Err("The desktop launcher expects no arguments".into());
            }
            Command::new(bin).spawn()?;
            return Ok(0);
        }
        return Ok(Command::new(bin).args(args).status()?.code().unwrap_or(1));
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(0);
    }
    let installed = !is_missing(&here.join(".kareero-installation"))?;
    let mut root = if installed {
        here.to_owned()
    } else {
        local.join("Programs").join("Kareero")
    };
    let verb = args
        .first()
        .and_then(|s| s.to_str())
        .unwrap_or(if installed { "status" } else { "install" });
    match args.as_slice() {
        [] | [_] => (),
        [_, flag, value] if flag == "--root" => root = PathBuf::from(value),
        _ => return Err(HELP.into()),
    }
    let root = validated_root(&root, &local)?;
    match verb {
        "install" => install(
            &root,
            here,
            &exe,
            option_env!("KAREERO_PACKAGE_MANIFEST_SHA256")
                .ok_or("Build this installer with the distribution builder")?,
        )?,
        "rollback" => rollback(&root)?,
        "status" => (),
        _ => return Err(HELP.into()),
    }
    status(&root, &local)?;
    Ok(0)
}
fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => {
            eprintln!("Kareero Setup: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;
