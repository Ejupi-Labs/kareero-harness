use super::{
    Choice, SelectionOwner,
    photo_source::{self, SourcePoint},
};
use crate::vacancies::VacancyError;
use std::{cell::Cell, fs, path::Path, sync::Arc};

fn bytes(path: &Path) -> Result<Vec<u8>, VacancyError> {
    photo_source::with_photo_bytes(path, || true, |_| Ok(()), |bytes| Ok(bytes.to_vec()))
}

#[test]
fn photo_and_document_choosers_hold_one_reservation_without_discarding_an_inspected_document() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("profile");
    let source = dir.path().join("synthetic.pdf");
    fs::write(&source, b"%PDF-1.7\nSynthetic source").unwrap();
    let owner = Arc::new(SelectionOwner::default());
    let document = owner.begin().unwrap();
    assert!(owner.begin_photo().is_err());
    let selected = match owner.accept_path(&root, document, Some(&source)) {
        Choice::Inspected { document } => document.token,
        _ => panic!("expected synthetic document inspection"),
    };
    let photo = owner.begin_photo().unwrap();
    assert!(owner.begin().is_err());
    assert!(owner.begin_photo().is_err());
    // A previous document worker's late drop cannot release the photo.
    let _ = owner.finish(document, None);
    assert!(owner.begin().is_err());
    assert_eq!(
        owner
            .0
            .lock()
            .unwrap()
            .selected
            .as_ref()
            .unwrap()
            .metadata()
            .token,
        selected
    );
    drop(photo);
    assert_eq!(
        owner
            .0
            .lock()
            .unwrap()
            .selected
            .as_ref()
            .unwrap()
            .metadata()
            .token,
        selected
    );
    assert!(!root.exists());
    let newer = owner.begin().unwrap();
    assert!(owner.begin_photo().is_err());
    let _ = owner.finish(document, None);
    assert!(owner.is_current(newer));
    assert!(owner.begin_photo().is_err());
    assert!(owner.finish(newer, None).unwrap());
    assert!(owner.begin_photo().is_ok());
}

#[test]
fn regular_photo_source_is_bounded_and_capture_retirement_prevents_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("synthetic-input");
    let original = b"synthetic immutable input";
    fs::write(&chosen, original).unwrap();
    assert_eq!(bytes(&chosen).unwrap(), original);

    let active = Cell::new(true);
    let consumed = Cell::new(false);
    let result = photo_source::with_photo_bytes(
        &chosen,
        || active.get(),
        |point| {
            if point == SourcePoint::BytesRead {
                active.set(false);
            }
            Ok(())
        },
        |_| {
            consumed.set(true);
            Ok(())
        },
    );
    assert!(result.is_err());
    assert!(!consumed.get());
    assert!(
        photo_source::with_photo_bytes::<()>(
            &chosen,
            || active.get(),
            |_| panic!("retired capture opened the source"),
            |_| panic!("retired capture decoded the source"),
        )
        .is_err()
    );

    fs::File::create(&chosen)
        .unwrap()
        .set_len(cv_photo::MAX_INPUT_BYTES as u64 + 1)
        .unwrap();
    assert!(bytes(&chosen).is_err());
    fs::File::create(&chosen).unwrap();
    assert!(bytes(&chosen).is_err());
    assert!(bytes(dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn source_refuses_links_and_named_special_files_before_read() {
    use std::{
        ffi::CString,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };
    let dir = tempfile::tempdir().unwrap();
    let regular = dir.path().join("synthetic-input");
    fs::write(&regular, b"synthetic input").unwrap();
    let link = dir.path().join("linked-input");
    symlink(&regular, &link).unwrap();
    assert!(bytes(&link).is_err());
    let hard = dir.path().join("hard-linked-input");
    fs::hard_link(&regular, &hard).unwrap();
    assert!(bytes(&hard).is_err());
    assert!(bytes(&regular).is_err());
    let fifo = dir.path().join("special-input");
    let name = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    assert!(bytes(&fifo).is_err());
}

#[cfg(unix)]
#[test]
fn equal_size_named_replacement_and_concurrent_write_never_deliver_captured_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("synthetic-input");
    let alternate = dir.path().join("synthetic-alternate");
    let moved = dir.path().join("synthetic-original");
    fs::write(&chosen, b"original").unwrap();
    fs::write(&alternate, b"replaced").unwrap();
    let replaced = photo_source::with_photo_bytes::<()>(
        &chosen,
        || true,
        |point| {
            if point == SourcePoint::DescriptorPinned {
                fs::rename(&chosen, &moved).unwrap();
                fs::rename(&alternate, &chosen).unwrap();
            }
            Ok(())
        },
        |_| panic!("replacement was opened for decoding"),
    );
    assert!(replaced.is_err());
    fs::remove_file(&chosen).unwrap();
    fs::rename(&moved, &chosen).unwrap();

    let changed = photo_source::with_photo_bytes(
        &chosen,
        || true,
        |_| Ok(()),
        |input| {
            assert_eq!(input, b"original");
            fs::write(&chosen, b"modified").unwrap();
            Ok(())
        },
    );
    assert!(changed.is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn temporarily_displaced_original_name_cannot_be_restored_to_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("synthetic-input");
    let moved = dir.path().join("synthetic-moved");
    fs::write(&chosen, b"original").unwrap();
    let outcome = photo_source::with_photo_bytes(
        &chosen,
        || true,
        |_| Ok(()),
        |input| {
            assert_eq!(input, b"original");
            fs::rename(&chosen, &moved).unwrap();
            fs::rename(&moved, &chosen).unwrap();
            Ok(())
        },
    );
    assert!(outcome.is_err());
    assert_eq!(bytes(&chosen).unwrap(), b"original");
}

#[cfg(windows)]
#[test]
fn windows_named_stream_and_write_sharing_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("synthetic-input");
    fs::write(&chosen, b"original").unwrap();
    let stream = chosen.with_file_name("synthetic-input:alternate");
    assert!(bytes(&stream).is_err());
    let result = photo_source::with_photo_bytes(
        &chosen,
        || true,
        |_| Ok(()),
        |bytes| {
            assert_eq!(bytes, b"original");
            assert!(fs::write(&chosen, b"modified").is_err());
            assert!(fs::rename(&chosen, dir.path().join("moved")).is_err());
            Ok(())
        },
    );
    assert!(result.is_ok());
}
