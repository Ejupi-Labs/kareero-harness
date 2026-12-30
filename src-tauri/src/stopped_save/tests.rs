//! Each case kills a real process inside a save and then uses the store again.

use super::{Refusal, end_stopped_save};
use crate::{
    campaign_document_packet as packet, campaign_materials as materials,
    career_documents::{self, DocumentMember, DocumentStore},
    career_history_drafts::{HistoryDraftInput, HistoryDraftStore},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) mod pause;

const DOCUMENTS: &str = "career-documents.sqlite3";
const HISTORY: &str = "history-mapping-drafts.sqlite3";
const PACKETS: &str = "campaign-document-packets.sqlite3";
const MATERIALS: &str = "campaign-reviewed-materials.sqlite3";

const ROOT: &str = "KAREERO_STOPPED_SAVE_ROOT";
const LEAF: &str = "KAREERO_STOPPED_SAVE_LEAF";
const CUT: &str = "KAREERO_STOPPED_SAVE_CUT";
const SIGNAL: &str = "KAREERO_STOPPED_SAVE_SIGNAL";
const GOAL: &str = "KAREERO_STOPPED_SAVE_GOAL";

const JOURNAL_MAGIC: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cut {
    /// The journal has been written and not yet synced; the store is untouched.
    Journal,
    /// The journal is synced and the pages are in the store; the save is not finished.
    Pages,
}
impl Cut {
    pub(crate) const BOTH: [Self; 2] = [Self::Journal, Self::Pages];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Journal => "journal",
            Self::Pages => "pages",
        }
    }
}

fn application_id(leaf: &str) -> i64 {
    match leaf {
        DOCUMENTS => career_documents::APP,
        HISTORY => crate::career_history_drafts::APP,
        PACKETS => packet::APP,
        MATERIALS => materials::APP,
        other => panic!("unknown store {other}"),
    }
}

fn journal(root: &Path, leaf: &str) -> PathBuf {
    root.join(format!("{leaf}-journal"))
}

fn import(root: &Path, name: &str) -> career_documents::StoredDocument {
    let bytes = format!("%PDF-1.7\nSynthetic {name}").into_bytes();
    let document = career_documents::inspect(name, bytes).unwrap();
    DocumentStore::new(root)
        .import(
            &document,
            &document.metadata().token,
            &document.metadata().content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap()
}

fn document_names(root: &Path) -> Vec<String> {
    let mut names: Vec<_> = DocumentStore::new(root)
        .list_documents(None)
        .unwrap()
        .documents
        .into_iter()
        .map(|listed| listed.document.filename)
        .collect();
    names.sort();
    names
}

/// One saved history file with a mapping that can be saved again as a new draft.
fn history_input(root: &Path, accepted: usize) -> HistoryDraftInput {
    use crate::career_history::{HistoryMapping, map_saved_history};
    let documents = DocumentStore::new(root);
    let raw = br#"{"version":1,"rows":[{"status":"sent","id":"1"},{"status":"waiting","id":"2"}]}"#;
    let source = crate::career_history::inspect_history(raw.to_vec()).unwrap();
    let item = career_documents::inspect_history_document("synthetic.json", &source).unwrap();
    let saved = documents
        .import(
            &item,
            &item.metadata().token,
            &item.metadata().content_digest,
            "history",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    let mapping = HistoryMapping {
        source_authority: None,
        posting_id: Some("id".into()),
        advertised_url: None,
        destination: None,
        channel: None,
        date: None,
        outcome: "status".into(),
        reported_values: vec!["sent".into()],
        uncertain_values: vec!["waiting".into()],
        record_kind: None,
        application_values: vec![],
        contact_values: vec![],
        record_kind_overrides: vec![],
        record_kind_base_draft_id: None,
        record_kind_base_mapping_digest: None,
        record_kind_changes: vec![],
    };
    let batch = map_saved_history(
        &documents,
        &saved.file_version_id,
        &saved.content_digest,
        &mapping,
    )
    .unwrap();
    HistoryDraftInput {
        operation_id: Uuid::new_v4().to_string(),
        file_version_id: saved.file_version_id,
        content_digest: saved.content_digest,
        mapping_digest: batch.mapping_digest,
        mapping,
        accepted_row_ids: batch
            .rows
            .iter()
            .take(accepted)
            .map(|row| row.row_id.clone())
            .collect(),
    }
}

fn history_drafts(root: &Path) -> usize {
    HistoryDraftStore::new(root)
        .list(None)
        .unwrap()
        .drafts
        .len()
}

fn packet_count(root: &Path, goal: Uuid) -> usize {
    packet::list_goal(root, goal, None).unwrap().packets.len()
}

fn material_reviews(root: &Path, goal: Uuid) -> Vec<materials::Review> {
    materials::Reviews::default()
        .list_goal(root, goal, None, None)
        .unwrap()
        .reviews
}

/// A real Campaign journey: saved files, one saved letter and one saved packet.
fn prepare_campaign(root: &Path, goal: Uuid) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations",
        ])
        .env("KAREERO_MATERIALS_PREP_ROOT", root)
        .env("KAREERO_MATERIALS_PREP_GOAL", goal.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "campaign fixture failed: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn another_letter(root: &Path, goal: Uuid) -> materials::Request {
    let mut request = material_reviews(root, goal).remove(0).draft.request;
    request.operation_id = None;
    request.language = "de".into();
    request
}

fn another_packet(root: &Path, goal: Uuid) {
    let request = material_reviews(root, goal).remove(0).draft.request;
    let saved = packet::list_goal(root, goal, None)
        .unwrap()
        .packets
        .remove(0);
    packet::Reviews::default()
        .review(
            root,
            request.campaign_id.unwrap(),
            request.assessment_id,
            &request.selection,
            saved.members(),
        )
        .unwrap();
}

/// The save that the parent kills, made through the same public functions.
#[test]
fn paused_save_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let leaf = std::env::var(LEAF).unwrap();
    let cut = match std::env::var(CUT).unwrap().as_str() {
        "journal" => Cut::Journal,
        "pages" => Cut::Pages,
        other => panic!("unknown cut {other}"),
    };
    let goal = std::env::var(GOAL)
        .ok()
        .map(|goal| Uuid::parse_str(&goal).unwrap());
    let signal = PathBuf::from(std::env::var_os(SIGNAL).unwrap());
    let arm = || pause::arm(&leaf, cut, &signal);
    match leaf.as_str() {
        DOCUMENTS => {
            arm();
            import(&root, "unfinished.pdf");
        }
        HISTORY => {
            let input = history_input(&root, 1);
            arm();
            HistoryDraftStore::new(&root).save(input).unwrap();
        }
        PACKETS => {
            arm();
            another_packet(&root, goal.unwrap());
        }
        MATERIALS => {
            let request = another_letter(&root, goal.unwrap());
            arm();
            materials::Reviews::default()
                .review(&root, request)
                .unwrap();
        }
        other => panic!("unknown store {other}"),
    }
    panic!("the save finished without reaching its cut");
}

struct Paused(Child);
impl Paused {
    fn start(root: &Path, leaf: &str, cut: Cut, goal: Option<Uuid>) -> Self {
        let signals = tempfile::tempdir().unwrap();
        let signal = signals.path().join("paused");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "stopped_save::tests::paused_save_child",
                "--nocapture",
            ])
            .env(ROOT, root)
            .env(LEAF, leaf)
            .env(CUT, cut.name())
            .env(SIGNAL, &signal)
            .stdout(Stdio::null());
        if let Some(goal) = goal {
            command.env(GOAL, goal.to_string());
        }
        let mut child = Self(command.spawn().unwrap());
        let deadline = Instant::now() + Duration::from_secs(120);
        while !signal.exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "the child stopped before the {cut:?} cut of {leaf}"
            );
            assert!(Instant::now() < deadline, "no pause for {leaf}");
            std::thread::sleep(Duration::from_millis(10));
        }
        child
    }
    fn kill(mut self) {
        self.0.kill().unwrap();
        assert!(!self.0.wait().unwrap().success());
    }
}
impl Drop for Paused {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Kill a save at one cut. While it is alive, `read` must be refused and
/// nothing may change; afterwards the journal is left for the caller.
fn stop_a_save(root: &Path, leaf: &str, cut: Cut, goal: Option<Uuid>, read: &dyn Fn() -> bool) {
    let store = root.join(leaf);
    let before = fs::read(&store).unwrap_or_default();
    let child = Paused::start(root, leaf, cut, goal);
    // Windows refuses to read the lock bytes of a store while a writer holds them.
    let held = cfg!(unix).then(|| {
        (
            fs::read(&store).unwrap(),
            fs::read(journal(root, leaf)).unwrap(),
        )
    });
    assert!(!read(), "{leaf} was read during a live {cut:?} save");
    assert_eq!(
        end_stopped_save(root, leaf, application_id(leaf)),
        Err(Refusal::Busy),
        "{leaf}"
    );
    if let Some(held) = held {
        assert_eq!(fs::read(&store).unwrap(), held.0, "{leaf}");
        assert_eq!(fs::read(journal(root, leaf)).unwrap(), held.1, "{leaf}");
    }
    child.kill();
    let left = fs::read(journal(root, leaf)).unwrap();
    match cut {
        Cut::Journal => {
            assert!(left.iter().take(8).all(|byte| *byte == 0), "{leaf}");
            assert_eq!(fs::read(&store).unwrap(), before, "{leaf}");
        }
        Cut::Pages => {
            assert_eq!(left[..8], JOURNAL_MAGIC, "{leaf}");
            assert_ne!(fs::read(&store).unwrap(), before, "{leaf}");
        }
    }
}

fn no_sidecars(root: &Path, leaf: &str) {
    for suffix in ["-journal", "-wal", "-shm"] {
        assert!(
            !root.join(format!("{leaf}{suffix}")).exists(),
            "{leaf}{suffix}"
        );
    }
}

#[test]
fn saved_documents_open_again_after_a_killed_save() {
    for cut in Cut::BOTH {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = import(root, "first.pdf");
        let store = DocumentStore::new(root);
        stop_a_save(root, DOCUMENTS, cut, None, &|| {
            store.list_documents(None).is_ok()
        });

        assert_eq!(document_names(root), ["first.pdf"], "{cut:?}");
        no_sidecars(root, DOCUMENTS);
        let member = DocumentMember {
            file_version_id: first.file_version_id,
            filename: first.filename,
            content_digest: first.content_digest,
        };
        let read = store.read_verified_members(&[member]).unwrap();
        assert_eq!(read[0].bytes, b"%PDF-1.7\nSynthetic first.pdf");
        import(root, "next.pdf");
        assert_eq!(document_names(root), ["first.pdf", "next.pdf"], "{cut:?}");
    }
}

#[test]
fn history_drafts_open_again_after_a_killed_save() {
    for cut in Cut::BOTH {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let drafts = HistoryDraftStore::new(root);
        let first = history_input(root, 2);
        let first_id = first.operation_id.clone();
        drafts.save(first).unwrap();
        stop_a_save(root, HISTORY, cut, None, &|| drafts.list(None).is_ok());

        assert_eq!(history_drafts(root), 1, "{cut:?}");
        no_sidecars(root, HISTORY);
        let read = drafts.read_for_staging(&first_id).unwrap().unwrap();
        assert_eq!(read.accepted_row_ids.len(), 2);
        drafts.save(history_input(root, 1)).unwrap();
        assert_eq!(history_drafts(root), 2, "{cut:?}");
    }
}

#[test]
fn document_packets_open_again_after_a_killed_save() {
    for cut in Cut::BOTH {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = Uuid::new_v4();
        prepare_campaign(root, goal);
        let first = packet::list_goal(root, goal, None).unwrap().packets;
        assert_eq!(first.len(), 1);
        stop_a_save(root, PACKETS, cut, Some(goal), &|| {
            packet::list_goal(root, goal, None).is_ok()
        });

        assert_eq!(packet_count(root, goal), 1, "{cut:?}");
        no_sidecars(root, PACKETS);
        assert_eq!(
            packet::check(root, &first[0].operation).unwrap().as_ref(),
            Some(&first[0])
        );
        another_packet(root, goal);
        assert_eq!(packet_count(root, goal), 2, "{cut:?}");
    }
}

#[test]
fn reviewed_materials_open_again_after_a_killed_save() {
    for cut in Cut::BOTH {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = Uuid::new_v4();
        prepare_campaign(root, goal);
        let first = material_reviews(root, goal);
        assert_eq!(first.len(), 1);
        stop_a_save(root, MATERIALS, cut, Some(goal), &|| {
            materials::Reviews::default()
                .list_goal(root, goal, None, None)
                .is_ok()
        });

        let after = material_reviews(root, goal);
        assert_eq!(after.len(), 1, "{cut:?}");
        assert_eq!(after[0].operation, first[0].operation);
        assert_eq!(after[0].draft, first[0].draft);
        no_sidecars(root, MATERIALS);
        let reviews = materials::Reviews::default();
        let next = reviews.review(root, another_letter(root, goal)).unwrap();
        reviews.save(root, &next.operation).unwrap();
        assert_eq!(material_reviews(root, goal).len(), 2, "{cut:?}");
    }
}

#[test]
fn a_stop_during_the_first_save_leaves_the_next_save_working() {
    for cut in Cut::BOTH {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let store = DocumentStore::new(root);
        stop_a_save(root, DOCUMENTS, cut, None, &|| {
            store.list_documents(None).is_ok()
        });
        import(root, "first.pdf");
        assert_eq!(document_names(root), ["first.pdf"], "{cut:?}");
        no_sidecars(root, DOCUMENTS);
    }
}

/// Everything that is not provably SQLite's own leftover stays as it was found.
#[test]
fn a_store_or_journal_that_cannot_be_trusted_is_refused_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    import(root, "first.pdf");
    stop_a_save(root, DOCUMENTS, Cut::Pages, None, &|| {
        DocumentStore::new(root).list_documents(None).is_ok()
    });
    let store = root.join(DOCUMENTS);
    let journal = journal(root, DOCUMENTS);
    let pages = fs::read(&store).unwrap();
    let left = fs::read(&journal).unwrap();
    let refused = |case: &str| {
        let before = (fs::read(&store).unwrap(), fs::read(&journal).unwrap());
        assert!(
            DocumentStore::new(root).list_documents(None).is_err(),
            "{case}"
        );
        let after = (fs::read(&store).unwrap(), fs::read(&journal).unwrap());
        assert_eq!(after, before, "{case}");
    };

    for unknown in [&b"unresolved"[..], b"x", b"\0\0\0unresolved"] {
        fs::write(&journal, unknown).unwrap();
        refused("unknown journal content");
    }
    fs::write(&journal, &left).unwrap();

    let mut foreign = pages.clone();
    foreign[68..72].copy_from_slice(&0x1234_5678_i32.to_be_bytes());
    fs::write(&store, &foreign).unwrap();
    refused("another application id");
    let mut other = pages.clone();
    other[..16].copy_from_slice(b"another format\0\0");
    fs::write(&store, &other).unwrap();
    refused("not an SQLite store");
    fs::write(&store, &pages).unwrap();

    for suffix in ["-wal", "-shm"] {
        let sidecar = root.join(format!("{DOCUMENTS}{suffix}"));
        fs::write(&sidecar, b"").unwrap();
        refused(suffix);
        fs::remove_file(sidecar).unwrap();
    }

    let link = root.join("second-link");
    for target in [&journal, &store] {
        fs::hard_link(target, &link).unwrap();
        refused("a second link");
        fs::remove_file(&link).unwrap();
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        for target in [&journal, &store] {
            fs::set_permissions(target, fs::Permissions::from_mode(0o644)).unwrap();
            refused("readable by others");
            fs::set_permissions(target, fs::Permissions::from_mode(0o600)).unwrap();
        }
        fs::rename(&journal, &link).unwrap();
        symlink(&link, &journal).unwrap();
        refused("a symbolic link");
        fs::remove_file(&journal).unwrap();
        fs::rename(&link, &journal).unwrap();
    }

    // The untouched leftover is still the unfinished save, and it ends.
    assert_eq!(document_names(root), ["first.pdf"]);
    no_sidecars(root, DOCUMENTS);
}
