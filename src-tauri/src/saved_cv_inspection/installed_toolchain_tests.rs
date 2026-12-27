use super::installed_toolchain::{Component, Roles, Selection};
use crate::saved_cv_inspection::contract::sha256;
use std::{
    fs::{self, File, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};

fn digest() -> String {
    sha256(b"synthetic component")
}

fn manifest(digest: &str) -> Vec<Component<'_>> {
    Roles::ALL
        .into_iter()
        .zip([
            "tools/launcher",
            "tools/splash",
            "tools/writer",
            "tools/writer-library",
            "tools/writer-filter",
            "tools/vcl-library",
            "tools/writer-version",
            "tools/sandbox",
            "tools/page-info",
            "tools/page-text",
            "tools/page-image",
            "tools/page-fonts",
            "tools/page-runs",
            "tools/decoder-library",
            "tools/regular-font",
            "tools/bold-font",
        ])
        .map(|(role, path)| Component {
            role,
            package: "synthetic-1.aarch64",
            path,
            size: 19,
            mode: 0o755,
            digest,
        })
        .collect()
}

fn materialize(root: &Path, components: &[Component<'_>]) {
    fs::create_dir(root.join("tools")).unwrap();
    for component in components {
        let path = root.join(component.path);
        assert!(fs::write(&path, b"synthetic component").is_ok());
        fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
    }
}

fn owner() -> u32 {
    // SAFETY: this reads the current test process's effective user ID.
    unsafe { libc::geteuid() }
}

#[test]
fn passive_selection_binds_all_roles_and_the_conversion_policy() {
    let directory = tempfile::tempdir().unwrap();
    let digest = digest();
    let mut components = manifest(&digest);
    materialize(directory.path(), &components);
    let select = |members: &[Component<'_>], policy| {
        Selection::recognize(
            File::open(directory.path()).unwrap(),
            owner(),
            members,
            policy,
        )
    };
    let selected = select(&components, "ordinary policy").unwrap();
    selected.reverify().unwrap();
    let changed = select(&components, "different policy").unwrap();
    assert_ne!(selected.configuration(), changed.configuration());
    let original = components[0];
    components[0].package = "synthetic-2.aarch64";
    assert_ne!(
        selected.configuration(),
        select(&components, "ordinary policy")
            .unwrap()
            .configuration()
    );
    components[0] = original;
    assert!(select(&components[..15], "ordinary policy").is_err());
    components.push(components[0]);
    assert!(select(&components, "ordinary policy").is_err());
    components.pop();
    components[1].role = components[0].role;
    assert!(select(&components, "ordinary policy").is_err());
}

#[test]
fn a_live_selection_rejects_replaced_names_ancestors_and_changed_held_bytes() {
    for fault in [
        "same-byte file",
        "same-byte ancestor",
        "held bytes",
        "missing name",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let digest = digest();
        let components = manifest(&digest);
        materialize(directory.path(), &components);
        let select = || {
            Selection::recognize(
                File::open(directory.path()).unwrap(),
                owner(),
                &components,
                "ordinary policy",
            )
        };
        let selected = select().unwrap();
        let path = directory.path().join(components[0].path);
        match fault {
            "same-byte ancestor" => {
                fs::rename(
                    directory.path().join("tools"),
                    directory.path().join("prior"),
                )
                .unwrap();
                materialize(directory.path(), &components);
                assert!(select().is_ok());
            }
            "same-byte file" => {
                fs::rename(&path, path.with_extension("prior")).unwrap();
                fs::write(&path, b"synthetic component").unwrap();
                fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
                assert!(select().is_ok());
            }
            "held bytes" => fs::write(&path, b"synthetic substitute").unwrap(),
            _ => fs::remove_file(&path).unwrap(),
        }
        assert!(selected.reverify().is_err(), "{fault}");
    }
}

#[test]
fn passive_open_refuses_malformed_members_and_unsafe_names() {
    for fault in [
        "wrong owner",
        "writable parent",
        "writable file",
        "symlink",
        "ancestor symlink",
        "hard link",
        "directory",
        "wrong size",
        "wrong digest",
        "no execute",
        "missing",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let digest = digest();
        let components = manifest(&digest);
        materialize(directory.path(), &components);
        let path = directory.path().join(components[0].path);
        let uid = if fault == "wrong owner" {
            owner().wrapping_add(1)
        } else {
            owner()
        };
        match fault {
            "writable parent" => {
                fs::set_permissions(path.parent().unwrap(), Permissions::from_mode(0o777)).unwrap()
            }
            "writable file" => fs::set_permissions(&path, Permissions::from_mode(0o777)).unwrap(),
            "no execute" => fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap(),
            "symlink" => {
                fs::rename(&path, path.with_extension("prior")).unwrap();
                symlink(path.with_extension("prior"), &path).unwrap();
            }
            "ancestor symlink" => {
                fs::rename(
                    directory.path().join("tools"),
                    directory.path().join("prior"),
                )
                .unwrap();
                symlink("prior", directory.path().join("tools")).unwrap();
            }
            "hard link" => fs::hard_link(&path, path.with_extension("sibling")).unwrap(),
            "directory" => {
                fs::remove_file(&path).unwrap();
                fs::create_dir(&path).unwrap();
            }
            "wrong size" => fs::write(&path, b"short").unwrap(),
            "wrong digest" => fs::write(&path, b"synthetic bad bytes").unwrap(),
            "missing" => fs::remove_file(&path).unwrap(),
            _ => {}
        }
        assert!(
            Selection::recognize(
                File::open(directory.path()).unwrap(),
                uid,
                &components,
                "ordinary policy",
            )
            .is_err(),
            "{fault}"
        );
    }
}
