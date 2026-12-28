use super::*;
use std::{cell::Cell, fs, os::unix::fs::symlink};
use tempfile::{TempDir, tempdir};

const TINY: Member = Member {
    name: "test-model",
    size: 3,
    digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
};
const TINY_RUNTIME: &[Member] = &[Member {
    name: "llama-server",
    ..TINY
}];

fn fixture() -> (TempDir, std::path::PathBuf) {
    let root = tempdir().unwrap();
    let folder = root.path().join(FOLDER);
    fs::create_dir_all(folder.join(RUNTIME)).unwrap();
    fs::write(folder.join(TINY.name), b"abc").unwrap();
    fs::write(folder.join(RUNTIME).join("llama-server"), b"abc").unwrap();
    (root, folder)
}

fn tiny(root: &Path) -> Result<Installation, Status> {
    intake(root, &TINY, TINY_RUNTIME, &|| false)
}

#[test]
fn copies_only_expected_regular_files_into_sealed_read_only_descriptors() {
    let (root, folder) = fixture();
    let server = folder.join(RUNTIME).join("llama-server");
    symlink("ignored", folder.join(RUNTIME).join("libllama.so.1")).unwrap();
    fs::write(folder.join(RUNTIME).join("other.so"), b"unexpected").unwrap();
    let Ok(result) = tiny(root.path()) else {
        panic!("small verified installation refused");
    };
    fs::write(&server, b"xyz").unwrap();
    fs::remove_file(folder.join(TINY.name)).unwrap();
    assert_eq!(result.runtime.len(), 1);
    assert_eq!(result.runtime[0].0, "llama-server");
    for mut file in [&result.model, &result.runtime[0].1] {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"abc");
        assert!(file.write_all(b"x").is_err());
        assert!(file.set_len(0).is_err());
        // SAFETY: the installed descriptor is still borrowed here.
        assert_eq!(
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) },
            SEALS
        );
    }
    assert_eq!(fs::read(server).unwrap(), b"xyz");
}

#[test]
fn refuses_missing_wrong_length_wrong_digest_and_links() {
    let (root, folder) = fixture();
    let server = folder.join(RUNTIME).join("llama-server");
    fs::remove_file(&server).unwrap();
    assert!(matches!(tiny(root.path()), Err(Status::Missing)));
    for bytes in ["a", "abd", "abcd"] {
        fs::write(&server, bytes).unwrap();
        assert!(matches!(tiny(root.path()), Err(Status::Unrecognized)));
    }
    fs::remove_file(&server).unwrap();
    symlink(folder.join(TINY.name), &server).unwrap();
    assert!(matches!(tiny(root.path()), Err(Status::Unrecognized)));
    fs::remove_file(&server).unwrap();
    fs::hard_link(folder.join(TINY.name), &server).unwrap();
    assert!(matches!(tiny(root.path()), Err(Status::Unrecognized)));
    fs::remove_file(&server).unwrap();
    fs::write(&server, b"abc").unwrap();
    let original = root.path().join("original");
    fs::rename(&folder, &original).unwrap();
    symlink(original, folder).unwrap();
    assert!(matches!(tiny(root.path()), Err(Status::Unrecognized)));
}

#[test]
fn an_equal_replacement_of_a_held_leaf_or_directory_invalidates_intake() {
    for directory in [false, true] {
        let (root, folder) = fixture();
        let Ok(held) = Sources::open(root.path(), &TINY, TINY_RUNTIME, &|| false) else {
            panic!("test installation refused");
        };
        if directory {
            fs::rename(folder.join(RUNTIME), folder.join("prior")).unwrap();
            fs::create_dir(folder.join(RUNTIME)).unwrap();
            fs::write(folder.join(RUNTIME).join("llama-server"), b"abc").unwrap();
        } else {
            fs::rename(folder.join(TINY.name), folder.join("prior")).unwrap();
            fs::write(folder.join(TINY.name), b"abc").unwrap();
        }
        assert!(matches!(
            held.recheck(root.path()),
            Err(Status::Unrecognized)
        ));
    }
}

#[test]
fn cancellation_preempts_lookup_and_interrupts_a_copy_between_blocks() {
    let (root, folder) = fixture();
    assert!(matches!(
        prepare(root.path(), &|| true),
        Err(Status::Cancelled)
    ));
    let large = Member {
        size: (BLOCK + 1) as u64,
        ..TINY
    };
    fs::write(folder.join(TINY.name), vec![0; BLOCK + 1]).unwrap();
    let Ok(held) = Sources::open(root.path(), &large, TINY_RUNTIME, &|| false) else {
        panic!("test installation refused");
    };
    let calls = Cell::new(0);
    let result = held.model.seal(&|| {
        calls.set(calls.get() + 1);
        calls.get() > 1
    });
    assert!(matches!(result, Err(Status::Cancelled)));
    assert_eq!(
        fs::metadata(folder.join(TINY.name)).unwrap().len(),
        large.size
    );
}

#[test]
fn loader_names_only_refer_to_verified_distribution_files() {
    let mut names = std::collections::HashSet::new();
    for member in FILES {
        assert!(names.insert(member.name));
        assert!(!member.name.contains('/'));
        assert!(member.size > 0 && member.digest.len() == 64);
    }
    assert!(names.contains("llama-server"));
    assert!(!names.contains("ggml-rpc-server"));
    for &(alias, target) in ALIASES {
        assert!(!alias.contains('/') && names.insert(alias));
        assert!(FILES.iter().any(|entry| entry.name == target));
    }
}
