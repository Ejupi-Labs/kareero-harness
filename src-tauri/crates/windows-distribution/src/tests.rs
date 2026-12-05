use super::*;

fn package(parent: &Path, id: char, marker: u8) -> (PathBuf, Release, String) {
    let dir = parent.join(format!("package-{id}"));
    let payload = dir.join("payload");
    fs::create_dir_all(&payload).unwrap();
    let mut raw = vec![marker; 128];
    raw[..2].copy_from_slice(b"MZ");
    raw[60..64].copy_from_slice(&64u32.to_le_bytes());
    raw[64..70].copy_from_slice(b"PE\0\0\x64\xaa");
    let desktop = Binary {
        bytes: 128,
        sha256: digest(&raw),
    };
    fs::write(payload.join(PROGRAMS[0]), &raw).unwrap();
    raw[127] ^= 1;
    let cli = Binary {
        bytes: 128,
        sha256: digest(&raw),
    };
    fs::write(payload.join(PROGRAMS[1]), &raw).unwrap();
    let manifest = Release {
        format: 1,
        revision: id.to_string().repeat(40),
        product_version: "0.1.0".into(),
        platform: "windows-arm64".into(),
        desktop,
        cli,
    };
    let bytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(dir.join("release.json"), &bytes).unwrap();
    fs::write(dir.join("setup.exe"), format!("installer {id}")).unwrap();
    (dir, manifest, digest(&bytes))
}
fn stage(root: &Path, p: &(PathBuf, Release, String)) -> Result<()> {
    install(root, &p.0, &p.0.join("setup.exe"), &p.2)
}
#[test]
fn upgrade_is_idempotent_and_rollback_moves_the_pair_together() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Programs");
    let a = package(t.path(), 'a', 1);
    let b = package(t.path(), 'b', 2);
    stage(&root, &a).unwrap();
    assert!(rollback(&root).is_err());
    stage(&root, &b).unwrap();
    stage(&root, &b).unwrap();
    let s = read_state(&root).unwrap();
    assert_eq!(s.previous.unwrap(), a.1);
    rollback(&root).unwrap();
    let s = read_state(&root).unwrap();
    assert_eq!(s.active, a.1);
    assert_eq!(s.previous.unwrap(), b.1);
    verify_release(&root, &s.active).unwrap();
}
#[test]
fn broken_upgrade_and_in_use_install_lock_leave_the_active_version_intact() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Programs");
    let a = package(t.path(), 'a', 1);
    let b = package(t.path(), 'b', 2);
    stage(&root, &a).unwrap();
    {
        let _locked = lock_install(&root, false).unwrap();
        assert!(stage(&root, &b).is_err());
    }
    assert!(install(&root, &b.0, &b.0.join("setup.exe"), &"0".repeat(64)).is_err());
    fs::write(b.0.join("payload").join(PROGRAMS[1]), b"altered").unwrap();
    assert!(stage(&root, &b).is_err());
    assert_eq!(read_state(&root).unwrap().active, a.1);
    assert!(!root.join("releases").join(&b.1.revision).exists());
}
#[test]
fn rollback_works_even_when_a_new_program_is_damaged() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Programs");
    let a = package(t.path(), 'a', 1);
    let b = package(t.path(), 'b', 2);
    stage(&root, &a).unwrap();
    stage(&root, &b).unwrap();
    fs::write(
        root.join("releases").join(&b.1.revision).join(PROGRAMS[0]),
        b"damaged",
    )
    .unwrap();
    assert!(verify_release(&root, &b.1).is_err());
    rollback(&root).unwrap();
    let s = read_state(&root).unwrap();
    assert_eq!(s.active, a.1);
    assert!(s.previous.is_none());
}
#[test]
fn foreign_paths_and_unsafe_manifest_names_cannot_be_claimed() {
    let t = tempfile::tempdir().unwrap();
    let a = package(t.path(), 'a', 1);
    let foreign = t.path().join("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("notes.txt"), "untouched").unwrap();
    assert!(stage(&foreign, &a).is_err());
    assert_eq!(
        fs::read_to_string(foreign.join("notes.txt")).unwrap(),
        "untouched"
    );
    assert!(!foreign.join(".kareero-installation").exists());
    for path in [
        t.path().to_owned(),
        t.path().join("COM.EJUPILABS.KAREERO/data"),
        t.path().join("sub/../other"),
    ] {
        assert!(validated_root(&path, t.path()).is_err());
    }
    assert!(validated_root(&t.path().join("Programs/Kareero"), t.path()).is_ok());
    let mut altered = a.1;
    altered.revision = "../other".into();
    assert!(!valid(&altered));
}

#[test]
fn worker_executable_is_pinned_to_the_installed_active_release() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Programs");
    let a = package(t.path(), 'a', 1);
    let b = package(t.path(), 'b', 2);
    stage(&root, &a).unwrap();
    let program = root.join("releases").join(&a.1.revision).join(PROGRAMS[1]);
    let worker = kareero_setup::installed_worker(&program, t.path()).unwrap();
    assert_eq!(worker.revision, a.1.revision);
    assert_eq!(worker.executable.file_name().unwrap(), PROGRAMS[0]);
    assert!(kareero_setup::worker_still_active(&worker, t.path()));
    assert!(kareero_setup::installed_worker(&root.join(PROGRAMS[1]), t.path()).is_err());
    stage(&root, &b).unwrap();
    assert!(!kareero_setup::worker_still_active(&worker, t.path()));
    assert!(kareero_setup::installed_worker(&program, t.path()).is_err());
    rollback(&root).unwrap();
    assert!(kareero_setup::worker_still_active(&worker, t.path()));
}
