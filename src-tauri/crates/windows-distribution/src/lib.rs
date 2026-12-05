//! The ownership and file pins shared by setup and the installed runtime.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const PROGRAMS: [&str; 2] = ["kareero.exe", "kareero-cli.exe"];
pub const OWNER: &[u8] = b"Kareero Windows installation v1\n";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Binary {
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Release {
    pub format: u32,
    pub revision: String,
    pub product_version: String,
    pub platform: String,
    pub desktop: Binary,
    pub cli: Binary,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct State {
    pub format: u32,
    pub launcher_sha256: String,
    pub active: Release,
    pub previous: Option<Release>,
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|v| v.is_ascii_digit() || matches!(v, b'a'..=b'f'))
}
pub fn valid(r: &Release) -> bool {
    r.format == 1
        && r.platform == "windows-arm64"
        && is_hex(&r.revision, 40)
        && !r.product_version.is_empty()
        && r.product_version.len() < 48
        && [&r.desktop, &r.cli]
            .iter()
            .all(|b| b.bytes > 0 && b.bytes <= 150 * 1024 * 1024 && is_hex(&b.sha256, 64))
}
pub fn simple(path: &Path, is_dir: bool) -> Result<()> {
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
pub fn bounded(p: &Path, limit: u64) -> Result<Vec<u8>> {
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
pub fn read_state(root: &Path) -> Result<State> {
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
pub fn verify_program(path: &Path, pin: &Binary) -> Result<()> {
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
pub fn verify_release(root: &Path, r: &Release) -> Result<PathBuf> {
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

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InstalledWorker {
    pub executable: PathBuf,
    pub revision: String,
    pub sha256: String,
}

fn release_for_program(program: &Path, local: &Path) -> Result<(PathBuf, State)> {
    let release_directory = program.parent().ok_or("Missing program directory")?;
    let releases = release_directory
        .parent()
        .ok_or("Missing releases directory")?;
    let root = releases.parent().ok_or("Missing installation directory")?;
    if !program.is_absolute()
        || !PROGRAMS.iter().any(|name| {
            program
                .file_name()
                .is_some_and(|file| file.eq_ignore_ascii_case(name))
        })
        || releases.file_name().is_none_or(|name| name != "releases")
    {
        return Err("The program is outside a versioned Kareero installation".into());
    }
    for path in [root, releases, release_directory] {
        simple(path, true)?;
    }
    simple(program, false)?;
    let canonical_root = fs::canonicalize(root)?;
    let canonical_local = fs::canonicalize(local)?;
    if canonical_root == canonical_local || !canonical_root.starts_with(canonical_local) {
        return Err("The installation is outside the current user's local programs".into());
    }
    let state = read_state(root)?;
    if release_directory
        .file_name()
        .is_none_or(|name| name != state.active.revision.as_str())
    {
        return Err("The program no longer belongs to the active release".into());
    }
    Ok((root.to_owned(), state))
}

/// Verify the installed executable pair once, before a launch is reviewed or a worker enters.
pub fn installed_worker(program: &Path, local: &Path) -> Result<InstalledWorker> {
    let (root, state) = release_for_program(program, local)?;
    let release = verify_release(&root, &state.active)?;
    Ok(InstalledWorker {
        executable: release.join(PROGRAMS[0]),
        revision: state.active.revision,
        sha256: state.active.desktop.sha256,
    })
}

/// Check the active marker at each admission without rereading the installed image.
pub fn worker_still_active(worker: &InstalledWorker, local: &Path) -> bool {
    release_for_program(&worker.executable, local).is_ok_and(|(_, state)| {
        state.active.revision == worker.revision && state.active.desktop.sha256 == worker.sha256
    })
}
