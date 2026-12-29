//! Attached only to the independently verified Linux writer test images.

use super::{
    DraftContext, Error, ReadInput, SaveOutcome, Uuid, read_draft, request, settle, stage,
};
use serde::Deserialize;
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::{self, BufRead, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const SCOPE: &str = "/kareero-cv-scope";
const FIXTURE_UID: u32 = 61001;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Boundary {
    Inactive,
    AwaitingSchema,
    Schema,
    Busy,
    Edit,
}

thread_local! {
    static BOUNDARY: Cell<Boundary> = const { Cell::new(Boundary::Inactive) };
}

fn report(line: &str) {
    let mut output = io::stdout().lock();
    writeln!(output, "{line}").expect("write reorder marker");
    output.flush().expect("flush reorder marker");
}

fn frame(limit: u64) -> Vec<u8> {
    let mut frame = Vec::new();
    io::stdin()
        .lock()
        .take(limit)
        .read_until(b'\n', &mut frame)
        .expect("read reorder input");
    assert!(frame.pop() == Some(b'\n'));
    frame
}

fn command(expected: &[u8]) {
    assert!(frame(16) == expected);
}

pub(crate) fn schema_begin() {
    if BOUNDARY.get() != Boundary::Inactive {
        assert!(BOUNDARY.replace(Boundary::Schema) == Boundary::AwaitingSchema);
        report("REORDER SCHEMA BEGIN");
    }
}

pub(crate) fn schema_error(error: &rusqlite::Error) {
    if BOUNDARY.get() != Boundary::Inactive
        && matches!(error, rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::DatabaseBusy)
    {
        assert!(BOUNDARY.replace(Boundary::Busy) == Boundary::Schema);
    }
}

pub(crate) fn edit_held(transaction: &rusqlite::Transaction<'_>) {
    if BOUNDARY.get() != Boundary::Inactive {
        assert!(BOUNDARY.replace(Boundary::Edit) == Boundary::Schema);
        assert!(!transaction.is_autocommit() && transaction.total_changes() == 0);
        report("REORDER EDIT HELD");
        command(b"continue");
    }
}

fn require_directory(path: &Path, owner: u32, mode: u32) {
    let info = path.symlink_metadata().expect("read reorder directory");
    assert!(info.is_dir() && info.uid() == owner && info.gid() == owner);
    assert!(info.mode() & 0o7777 == mode);
}

fn fixture_workspace() -> PathBuf {
    assert!(unsafe { libc::getuid() } == FIXTURE_UID && unsafe { libc::geteuid() } == FIXTURE_UID);
    assert!(unsafe { libc::getgid() } == FIXTURE_UID && unsafe { libc::getegid() } == FIXTURE_UID);
    let scope = Path::new(SCOPE);
    require_directory(scope, 0, 0o755);
    let marker = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(scope.join("ordinary-publication-account"))
        .expect("open reorder admission");
    let info = marker.metadata().expect("read reorder admission");
    assert!(info.is_file() && info.uid() == 0 && info.gid() == 0);
    assert!(info.nlink() == 1 && info.mode() & 0o7777 == 0o444 && info.len() == 6);
    let mut bytes = [0; 6];
    (&marker)
        .read_exact(&mut bytes)
        .expect("read reorder account");
    assert!(&bytes == b"61001\n");

    let home = scope.join("home");
    assert!(std::env::var_os("HOME").as_deref() == Some(home.as_os_str()));
    require_directory(&home, FIXTURE_UID, 0o700);
    let data = dirs::data_local_dir().expect("locate reorder data");
    let case = data.parent().expect("locate reorder case");
    assert!(case.parent() == Some(home.as_path()) && data == case.join("data"));
    let name = case
        .file_name()
        .and_then(|name| name.to_str())
        .expect("read reorder case");
    let id = name
        .strip_prefix(".kareero-catalogue-")
        .expect("name reorder case");
    assert!(
        Uuid::parse_str(id).is_ok_and(|uuid| uuid.get_version_num() == 4 && uuid.to_string() == id)
    );
    require_directory(case, FIXTURE_UID, 0o700);
    require_directory(&data, FIXTURE_UID, 0o700);

    let configuration = case.join("configuration");
    assert!(std::env::var_os("XDG_CONFIG_HOME").as_deref() == Some(configuration.as_os_str()));
    require_directory(&configuration, FIXTURE_UID, 0o700);
    let workspace = data.join("com.ejupilabs.kareero");
    require_directory(&workspace, FIXTURE_UID, 0o700);
    let materials = fs::symlink_metadata(workspace.join(super::super::super::FILE))
        .expect("read original reorder Materials");
    assert!(materials.is_file() && materials.uid() == FIXTURE_UID && materials.nlink() == 1);
    workspace
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    context: DraftContext,
    draft_id: Uuid,
}

fn save_exact(root: &Path, staged: &super::OrderSave) -> Result<super::OrderSave, Error> {
    command(b"save");
    assert!(BOUNDARY.replace(Boundary::AwaitingSchema) == Boundary::Inactive);
    let result = settle(root, staged);
    let boundary = BOUNDARY.replace(Boundary::Inactive);
    if boundary == Boundary::Busy {
        assert!(matches!(result, Err(Error::StoreUnavailable)));
        report("REORDER SCHEMA BUSY");
    } else {
        assert!(boundary == Boundary::Edit && result.is_ok());
    }
    result
}

#[test]
#[ignore = "requires the disposable ordinary account and an independent reservation observer"]
fn reorder_writer_actor() {
    let root = fixture_workspace();
    report("REORDER READY");
    let target: Target = serde_json::from_slice(&frame(4096))
        .ok()
        .expect("read exact reorder target");
    let initial = read_draft(
        &root,
        ReadInput {
            context: target.context,
            draft_id: Some(target.draft_id),
            review: None,
        },
    )
    .ok()
    .flatten()
    .expect("read the existing reorder draft");
    assert!(initial.binding.draft_id == target.draft_id);
    let new_order: Vec<_> = initial.head.order.iter().rev().cloned().collect();
    assert!(new_order.len() >= 2 && new_order != initial.head.order);
    let staged = stage(&root, request(&initial, new_order))
        .ok()
        .expect("stage real reorder");
    assert!(matches!(staged.outcome, SaveOutcome::Pending));
    report("REORDER STAGED");

    let saved = match save_exact(&root, &staged) {
        Ok(saved) => saved,
        Err(Error::StoreUnavailable) => save_exact(&root, &staged)
            .ok()
            .expect("settle exact reorder after release"),
        Err(_) => unreachable!("reorder failed outside the authorized boundary"),
    };
    assert!(saved.request == staged.request && saved.payload_digest == staged.payload_digest);
    let SaveOutcome::Committed { revision } = saved.outcome else {
        panic!("reorder did not commit");
    };
    assert!(revision.parent.as_ref() == Some(&initial.head.operation));
    assert!(revision.ordinal == initial.head.ordinal + 1 && revision.order == staged.request.order);
    report("REORDER SAVED");
    command(b"finish");
    report("REORDER COMPLETE");
}
