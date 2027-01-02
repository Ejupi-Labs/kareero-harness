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

pub(crate) use ordinary_store::pause::{self, Cut, Stop};
pub(crate) mod first_stop;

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
        Self::spawn("paused_save_child", root, leaf, (CUT, cut.name()), goal)
    }
    /// Run `child` of this module and wait until it is held.
    fn spawn(
        child: &str,
        root: &Path,
        leaf: &str,
        held_at: (&str, &str),
        goal: Option<Uuid>,
    ) -> Self {
        let signals = tempfile::tempdir().unwrap();
        let signal = signals.path().join("paused");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                &format!("stopped_save::tests::{child}"),
                "--nocapture",
            ])
            .env(ROOT, root)
            .env(LEAF, leaf)
            .env(held_at.0, held_at.1)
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
                "the child stopped before it was held in {leaf} at {}",
                held_at.1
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

/// A generated document turns the store into format 2, which also keeps the
/// origin of every document.
fn import_generated(root: &Path, name: &str) {
    use crate::application_packet::{Paragraph, ParagraphStyle};
    let bytes = crate::packet_export::doc_bytes(&[Paragraph {
        style: ParagraphStyle::Body,
        text: "Synthetic reviewed material".to_owned(),
    }])
    .unwrap();
    let document = career_documents::inspect(name, bytes).unwrap();
    DocumentStore::new(root)
        .import_generated(
            &document,
            &document.metadata().token,
            &document.metadata().content_digest,
            &Uuid::new_v4().to_string(),
            &"a".repeat(64),
        )
        .unwrap();
}

/// The format version in the header of the document store.
fn documents_version(root: &Path) -> u32 {
    let bytes = fs::read(root.join(DOCUMENTS)).unwrap();
    u32::from_be_bytes(bytes[60..64].try_into().unwrap())
}

#[test]
fn saved_documents_open_again_after_a_killed_save() {
    for (cut, version) in Cut::BOTH.into_iter().flat_map(|cut| [(cut, 1), (cut, 2)]) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = import(root, "first.pdf");
        let mut saved = vec!["first.pdf"];
        if version == 2 {
            import_generated(root, "letter.docx");
            saved.push("letter.docx");
        }
        assert_eq!(documents_version(root), version, "{cut:?}");
        let store = DocumentStore::new(root);
        stop_a_save(root, DOCUMENTS, cut, None, &|| {
            store.list_documents(None).is_ok()
        });

        assert_eq!(document_names(root), saved, "{cut:?} {version}");
        no_sidecars(root, DOCUMENTS);
        let member = DocumentMember {
            file_version_id: first.file_version_id,
            filename: first.filename,
            content_digest: first.content_digest,
        };
        let read = store.read_verified_members(&[member]).unwrap();
        assert_eq!(read[0].bytes, b"%PDF-1.7\nSynthetic first.pdf");
        import(root, "next.pdf");
        saved.push("next.pdf");
        assert_eq!(document_names(root), saved, "{cut:?} {version}");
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

const STOP: &str = "KAREERO_STOPPED_SAVE_STOP";

/// An empty file of this user, as a first save leaves before its first page.
fn empty_file(path: &Path) {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).unwrap();
}

/// A new store is held before and after it gets its name. The earlier stops are
/// reached inside the file which was already under that name.
fn fills_a_file(stop: Stop) -> bool {
    !matches!(stop, Stop::BeforePublication | Stop::Published)
}

/// The first save of one store, made through the same public functions.
#[test]
fn paused_first_save_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let leaf = std::env::var(LEAF).unwrap();
    let named = std::env::var(STOP).unwrap();
    let stop = Stop::ALL
        .into_iter()
        .find(|stop| stop.name() == named)
        .unwrap();
    let goal = std::env::var(GOAL)
        .ok()
        .map(|goal| Uuid::parse_str(&goal).unwrap());
    let signal = PathBuf::from(std::env::var_os(SIGNAL).unwrap());
    // What the save needs is read first; then the store is as never saved.
    let arm = || {
        let store = root.join(&leaf);
        if store.exists() {
            fs::remove_file(&store).unwrap();
        }
        if fills_a_file(stop) {
            empty_file(&store);
        }
        pause::arm_stop(&leaf, stop, &signal);
    };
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
            let request = material_reviews(&root, goal.unwrap())
                .remove(0)
                .draft
                .request;
            let saved = packet::list_goal(&root, goal.unwrap(), None)
                .unwrap()
                .packets
                .remove(0);
            arm();
            packet::Reviews::default()
                .review(
                    &root,
                    request.campaign_id.unwrap(),
                    request.assessment_id,
                    &request.selection,
                    saved.members(),
                )
                .unwrap();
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
    panic!("the save finished without reaching its stop");
}

/// The bytes of a store and of its journal, where they are there.
fn held(root: &Path, leaf: &str) -> [Option<Vec<u8>>; 2] {
    [root.join(leaf), journal(root, leaf)].map(|path| fs::read(path).ok())
}

/// Kill the first save of `leaf` at every stop. Then `count` reads an empty list
/// without writing, and the save which `save` makes is there.
fn stop_every_first_save(
    root: &Path,
    leaf: &str,
    goal: Option<Uuid>,
    count: &dyn Fn() -> usize,
    next_save: &dyn Fn() -> Box<dyn FnOnce()>,
) {
    for stop in Stop::ALL {
        let at = stop.name();
        // Taken from the store before the child removes it.
        let save = next_save();
        let child = Paused::spawn("paused_first_save_child", root, leaf, (STOP, at), goal);
        assert_eq!(count(), 0, "{leaf} during a {at} first save");
        child.kill();
        let left = held(root, leaf);
        assert_eq!(count(), 0, "{leaf} after a {at} stop");
        // Windows and other systems alike: a read changes neither file.
        assert!(
            held(root, leaf) == left,
            "{leaf} was written by a read: {at}"
        );
        save();
        assert_eq!(count(), 1, "{leaf} after the next save: {at}");
        no_sidecars(root, leaf);
    }
}

#[test]
fn a_stopped_first_save_of_the_documents_reads_as_empty_and_the_next_import_works() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    stop_every_first_save(
        &root,
        DOCUMENTS,
        None,
        &|| document_names(&root).len(),
        &|| {
            let root = root.clone();
            Box::new(move || {
                import(&root, "first.pdf");
                assert_eq!(document_names(&root), ["first.pdf"]);
            })
        },
    );
}

#[test]
fn a_stopped_first_save_of_the_history_drafts_reads_as_empty_and_the_next_save_works() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    stop_every_first_save(&root, HISTORY, None, &|| history_drafts(&root), &|| {
        let root = root.clone();
        Box::new(move || {
            let input = history_input(&root, 2);
            let operation = input.operation_id.clone();
            let drafts = HistoryDraftStore::new(&root);
            drafts.save(input).unwrap();
            let read = drafts.read_for_staging(&operation).unwrap().unwrap();
            assert_eq!(read.accepted_row_ids.len(), 2);
        })
    });
}

#[test]
fn a_stopped_first_save_of_the_packets_reads_as_empty_and_the_next_packet_works() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let goal = Uuid::new_v4();
    prepare_campaign(&root, goal);
    stop_every_first_save(
        &root,
        PACKETS,
        Some(goal),
        &|| packet_count(&root, goal),
        &|| {
            let root = root.clone();
            let request = material_reviews(&root, goal).remove(0).draft.request;
            let saved = packet::list_goal(&root, goal, None)
                .unwrap()
                .packets
                .remove(0);
            Box::new(move || {
                packet::Reviews::default()
                    .review(
                        &root,
                        request.campaign_id.unwrap(),
                        request.assessment_id,
                        &request.selection,
                        saved.members(),
                    )
                    .unwrap();
            })
        },
    );
}

#[test]
fn a_stopped_first_save_of_the_materials_reads_as_empty_and_the_next_review_works() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let goal = Uuid::new_v4();
    prepare_campaign(&root, goal);
    stop_every_first_save(
        &root,
        MATERIALS,
        Some(goal),
        &|| material_reviews(&root, goal).len(),
        &|| {
            let root = root.clone();
            let request = another_letter(&root, goal);
            Box::new(move || {
                let reviews = materials::Reviews::default();
                let next = reviews.review(&root, request).unwrap();
                reviews.save(&root, &next.operation).unwrap();
            })
        },
    );
}

/// A newer Kareero may be stopped in its very first save. What it leaves is not
/// rolled back by a version which does not open it.
#[test]
fn a_first_save_of_a_version_the_store_does_not_open_is_refused_unchanged() {
    // The first version after those which each store opens.
    for (leaf, unknown) in [(DOCUMENTS, 3), (HISTORY, 2), (PACKETS, 2), (MATERIALS, 8)] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = Uuid::new_v4();
        let needs_goal = matches!(leaf, PACKETS | MATERIALS);
        if needs_goal {
            prepare_campaign(root, goal);
        }
        let next_save: Box<dyn Fn() -> bool + '_> = match leaf {
            DOCUMENTS => Box::new(|| {
                let bytes = b"%PDF-1.7\nSynthetic next".to_vec();
                let next = career_documents::inspect("next.pdf", bytes).unwrap();
                DocumentStore::new(root)
                    .import(
                        &next,
                        &next.metadata().token,
                        &next.metadata().content_digest,
                        "document",
                        None,
                        &Uuid::new_v4().to_string(),
                    )
                    .is_ok()
            }),
            HISTORY => {
                let input = history_input(root, 1);
                Box::new(move || HistoryDraftStore::new(root).save(input.clone()).is_ok())
            }
            PACKETS => {
                let request = material_reviews(root, goal).remove(0).draft.request;
                let saved = packet::list_goal(root, goal, None)
                    .unwrap()
                    .packets
                    .remove(0);
                Box::new(move || {
                    packet::Reviews::default()
                        .review(
                            root,
                            request.campaign_id.unwrap(),
                            request.assessment_id,
                            &request.selection,
                            saved.members(),
                        )
                        .is_ok()
                })
            }
            _ => {
                let request = another_letter(root, goal);
                Box::new(move || {
                    materials::Reviews::default()
                        .review(root, request.clone())
                        .is_ok()
                })
            }
        };
        let reads = || match leaf {
            DOCUMENTS => DocumentStore::new(root).list_documents(None).is_ok(),
            HISTORY => HistoryDraftStore::new(root).list(None).is_ok(),
            PACKETS => packet::list_goal(root, goal, None).is_ok(),
            _ => materials::Reviews::default()
                .list_goal(root, goal, None, None)
                .is_ok(),
        };
        Paused::spawn(
            "paused_first_save_child",
            root,
            leaf,
            (STOP, Stop::PagesWritten.name()),
            needs_goal.then_some(goal),
        )
        .kill();
        let mut newer = fs::read(root.join(leaf)).unwrap();
        newer[60..64].copy_from_slice(&u32::to_be_bytes(unknown));
        fs::write(root.join(leaf), &newer).unwrap();
        let left = held(root, leaf);
        assert!(left.iter().all(Option::is_some), "{leaf}");
        assert!(!reads(), "{leaf} was read");
        assert!(held(root, leaf) == left, "{leaf} was changed by a reading");
        assert!(!next_save(), "{leaf} was saved over");
        assert!(held(root, leaf) == left, "{leaf} was changed by a saving");
    }
}

/// An empty file which is not provably a first save of this user stays refused.
#[test]
fn an_empty_document_store_with_two_names_or_for_others_is_refused_unchanged() {
    for leaf in [DOCUMENTS, HISTORY, PACKETS, MATERIALS] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = Uuid::new_v4();
        let refused = |case: &str| {
            let read = match leaf {
                DOCUMENTS => DocumentStore::new(root).list_documents(None).is_err(),
                HISTORY => HistoryDraftStore::new(root).list(None).is_err(),
                PACKETS => packet::list_goal(root, goal, None).is_err(),
                _ => materials::Reviews::default()
                    .list_goal(root, goal, None, None)
                    .is_err(),
            };
            assert!(read, "{leaf} was read: {case}");
            assert_eq!(fs::metadata(root.join(leaf)).unwrap().len(), 0, "{leaf}");
        };
        empty_file(&root.join(leaf));
        let link = root.join("second-link");
        fs::hard_link(root.join(leaf), &link).unwrap();
        refused("a second link");
        fs::remove_file(&link).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::Permissions::from_mode(0o644);
            fs::set_permissions(root.join(leaf), mode).unwrap();
            refused("readable by others");
        }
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
