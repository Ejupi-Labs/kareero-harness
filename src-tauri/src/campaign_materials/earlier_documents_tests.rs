//! Saved files of earlier public versions, read with today's code. The files and
//! the commands which wrote them are in tests/fixtures/earlier-documents.
use super::*;
use crate::{
    application_packet as packet, campaign_document_packet, career_documents::DocumentMember,
    career_history_drafts::HistoryDraftStore, goal_store::GoalStore, packet_export,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Read};

macro_rules! files {
    ($folder:literal, $($name:literal),+) => {
        &[$((
            $name,
            include_bytes!(concat!("../../tests/fixtures/earlier-documents/", $folder, "/", $name))
                .as_slice(),
        )),+]
    };
}

type Saved = &'static [(&'static str, &'static [u8])];

const REVIEWED: Saved = files!(
    "reviewed-letter-and-cv",
    "campaign-document-packets.sqlite3",
    "campaign-reviewed-materials.sqlite3",
    "career-documents.sqlite3",
    "career-profile.sqlite3",
    "goals.sqlite3",
    "goal-vacancies.sqlite3"
);
const EDITED: Saved = files!(
    "edited-letter-and-cv",
    "campaign-reviewed-materials.sqlite3",
    "career-documents.sqlite3",
    "career-profile.sqlite3",
    "goals.sqlite3",
    "goal-vacancies.sqlite3"
);
const ORDERED: Saved = files!(
    "ordered-cv",
    "campaign-reviewed-materials.sqlite3",
    "career-documents.sqlite3",
    "career-profile.sqlite3",
    "goals.sqlite3",
    "goal-vacancies.sqlite3"
);
const PACKET: Saved = files!(
    "entered-packet",
    "application-packets.sqlite3",
    "career-profile.sqlite3",
    "goals.sqlite3",
    "goal-vacancies.sqlite3"
);
const HISTORY: Saved = files!(
    "imported-history",
    "career-documents.sqlite3",
    "history-mapping-drafts.sqlite3"
);
const EXPORTED_CV: &[u8] =
    include_bytes!("../../tests/fixtures/earlier-documents/entered-packet/exported-cv.docx");
const EXPORTED_LETTER: &[u8] = include_bytes!(
    "../../tests/fixtures/earlier-documents/entered-packet/exported-cover-letter.docx"
);

/// A private copy which the test may change, as the person's own folder would be.
fn copy(saved: Saved) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, bytes) in saved {
        let path = folder.path().join(name);
        fs::write(&path, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    folder
}

fn contents(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| {
            (
                entry.file_name().into_string().unwrap(),
                fs::read(entry.path()).unwrap(),
            )
        })
        .collect()
}

fn unchanged(root: &Path, saved: Saved) {
    let now = contents(root);
    for (name, bytes) in saved {
        // No message: a failure must not print what a store holds.
        assert!(
            now.get(*name).map(Vec::as_slice) == Some(*bytes),
            "reading changed a saved file"
        );
    }
}

fn part(document: &[u8], name: &str) -> String {
    let mut text = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(document))
        .unwrap()
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn id(value: &str) -> Uuid {
    value.parse().unwrap()
}

fn words(review: &Review) -> Vec<&str> {
    review
        .draft
        .paragraphs
        .iter()
        .map(|paragraph| paragraph.text.as_str())
        .collect()
}

/// Read every review of the goal, its stored Word file and the file in Documents.
fn reviews(root: &Path, goal: Uuid) -> Vec<(Review, Option<Vec<u8>>)> {
    let page = Reviews::default()
        .list_goal(root, goal, None, None)
        .unwrap();
    assert!(page.next_before.is_none());
    page.reviews
        .into_iter()
        .map(|review| {
            let stored = lookup(root, &review.operation).unwrap().unwrap().bytes;
            assert_eq!(
                career_documents::inspect("review.docx", stored.clone())
                    .unwrap()
                    .metadata()
                    .content_digest,
                review.content_digest
            );
            let xml = part(&stored, "word/document.xml");
            assert!(words(&review).iter().all(|text| xml.contains(text)));
            let file = review.document.as_ref().map(|document| {
                let member = DocumentMember {
                    file_version_id: document.file_version_id.clone(),
                    filename: document.filename.clone(),
                    content_digest: document.content_digest.clone(),
                };
                let bytes = DocumentStore::new(root)
                    .read_verified_members(&[member])
                    .unwrap()
                    .remove(0)
                    .bytes;
                assert!(bytes == stored, "the saved file differs from its review");
                bytes
            });
            (review, file)
        })
        .collect()
}

fn review<'a>(found: &'a [(Review, Option<Vec<u8>>)], operation: &str) -> &'a Review {
    &found
        .iter()
        .find(|(review, _)| review.operation.operation_id == id(operation))
        .unwrap()
        .0
}

/// Every row of every table of every store in the folder, by store and table.
fn rows(root: &Path) -> BTreeMap<(String, String), Vec<String>> {
    let mut found = BTreeMap::new();
    for file in contents(root).into_keys() {
        if !file.ends_with(".sqlite3") {
            continue;
        }
        let db = rusqlite::Connection::open_with_flags(
            root.join(&file),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let mut tables = db
            .prepare("SELECT name FROM sqlite_schema WHERE type='table'")
            .unwrap();
        let tables: Vec<String> = tables
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for table in tables {
            let mut statement = db.prepare(&format!("SELECT * FROM \"{table}\"")).unwrap();
            let columns = statement.column_count();
            let mut rows: Vec<String> = statement
                .query_map([], |row| {
                    let values = (0..columns)
                        .map(|column| row.get::<_, rusqlite::types::Value>(column))
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok(format!("{values:?}"))
                })
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            rows.sort();
            found.insert((file.clone(), table), rows);
        }
    }
    found
}

/// Change the layout of the materials store as each first new edit does, in the
/// order in which the layouts appeared.
fn upgrade_materials(root: &Path) {
    let earlier = rows(root);
    let mut bound = store(root, true).unwrap().unwrap();
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    storage_schema::ensure_cv_drafts(&tx, || Ok(())).unwrap();
    storage_schema::enable_authored_drafts(&tx).unwrap();
    storage_schema::enable_letter_file_claims(&tx).unwrap();
    storage_schema::enable_graphical_cvs(&tx).unwrap();
    storage_schema::enable_photo_choices(&tx).unwrap();
    tx.commit().unwrap();
    bound.recheck().unwrap();
    assert!(
        storage_schema::recognize(&bound.db).unwrap() == storage_schema::Catalogue::PhotoChoices
    );
    drop(bound);
    let now = rows(root);
    for (table, kept) in earlier {
        // The rows themselves hold stored words, so only the table is named.
        assert!(
            now.get(&table) == Some(&kept),
            "an upgrade changed the rows of {table:?}"
        );
    }
}

const REVIEWED_GOAL: &str = "3f1c2b7a-5d0e-4b6a-9a51-8c2d4e6f7a10";
const LETTER: &str = "31a5a35d-03ff-4f30-b320-83ce1116000a";
const CV: &str = "35380ece-b37b-46d0-8c25-48c9e3916892";
const UNSAVED: &str = "9b2d4c11-7e35-4f68-a0c2-5d8e1f3a6b47";

fn read_reviewed(root: &Path) -> Value {
    let goal = id(REVIEWED_GOAL);
    assert!(
        GoalStore::new(root)
            .get_existing_goal(REVIEWED_GOAL)
            .unwrap()
            .title
            == "Bakery role",
        "the goal's title changed"
    );
    let found = reviews(root, goal);
    assert_eq!(found.len(), 3);
    let letter_words = [
        "Bakery role",
        "I value careful early preparation.",
        "I prepared dough for a small team.",
    ];
    for operation in [LETTER, UNSAVED] {
        assert!(
            words(review(&found, operation)) == letter_words,
            "the letter's words changed"
        );
    }
    assert!(
        words(review(&found, CV)) == ["Bakery role", "I prepared dough for a small team."],
        "the CV's words changed"
    );
    for (operation, filename) in [(LETTER, "Cover letter.docx"), (CV, CV_FILENAME)] {
        let saved = review(&found, operation);
        assert!(matches!(saved.state, State::Saved));
        assert!(
            saved.document.as_ref().unwrap().filename == filename,
            "a saved file's name changed"
        );
    }
    let unsaved = review(&found, UNSAVED);
    assert!(matches!(unsaved.state, State::Reviewed) && unsaved.document.is_none());

    let listed =
        serde_json::to_value(DocumentStore::new(root).list_documents(None).unwrap()).unwrap();
    let listed = listed["documents"].as_array().unwrap();
    assert_eq!(listed.len(), 4);
    let entry = |filename: &str| {
        let entry = listed
            .iter()
            .find(|entry| entry["filename"] == filename)
            .unwrap();
        DocumentMember {
            file_version_id: entry["fileVersionId"].as_str().unwrap().to_owned(),
            filename: filename.to_owned(),
            content_digest: entry["contentDigest"].as_str().unwrap().to_owned(),
        }
    };
    let library = DocumentStore::new(root);
    assert!(
        library
            .read_verified_members(&[entry("original.pdf")])
            .unwrap()[0]
            .bytes
            == b"%PDF-1.7\nSynthetic CV retained exactly",
        "the imported CV changed"
    );
    let story = entry("story.txt");
    assert!(
        library
            .read_narrative_source(&story.file_version_id, &story.content_digest)
            .unwrap()
            == "I value careful early preparation.\r\nSecond source line.",
        "the imported source words changed"
    );

    let packets = campaign_document_packet::list_goal(root, goal, None).unwrap();
    assert_eq!(packets.packets.len(), 1);
    let receipt = &packets.packets[0];
    assert_eq!(receipt.state, campaign_document_packet::State::Saved);
    assert!(
        receipt
            .members()
            .iter()
            .map(|member| member.filename.as_str())
            .collect::<Vec<_>>()
            == ["original.pdf", "Cover letter.docx"],
        "the packet's files changed"
    );
    assert!(
        campaign_document_packet::check(root, &receipt.operation)
            .unwrap()
            .as_ref()
            == Some(receipt)
    );
    let facts = ProfileFactStore::new(root).list().unwrap();
    assert_eq!(facts.len(), 1);
    assert!(
        facts[0].contribution == "I prepared dough for a small team.",
        "the confirmed words changed"
    );
    json!({
        "reviews": found.iter().map(|(review, _)| review).collect::<Vec<_>>(),
        "documents": listed,
        "packet": receipt,
        "facts": facts,
    })
}

#[test]
fn a_reviewed_cv_letter_and_packet_open_with_the_same_words() {
    let folder = copy(REVIEWED);
    let root = folder.path();
    let before = read_reviewed(root);
    unchanged(root, REVIEWED);
    upgrade_materials(root);
    assert!(read_reviewed(root) == before, "an upgrade changed a record");
}

const EDITED_GOAL: &str = "9c1861e2-0f10-4e00-926d-c51837963e67";
const ORIGINAL_LETTER: &str = "47777441-3ed8-4c53-9277-0131c4aae080";
const ORIGINAL_CV: &str = "dc29abfd-0084-460c-8bb9-32720e22d1b7";
const EDITED_CV: &str = "32c9ea91-b098-4171-8a4e-822fe7d679cf";

fn read_edited(root: &Path) -> Value {
    let goal = id(EDITED_GOAL);
    let found = reviews(root, goal);
    let original = [
        "Synthetic warehouse role",
        "I reconciled the day’s deliveries.",
        "Inspected incoming goods.",
    ];
    for operation in [ORIGINAL_LETTER, ORIGINAL_CV] {
        assert!(
            words(review(&found, operation)) == original,
            "the first words changed"
        );
    }
    let edited = review(&found, EDITED_CV);
    assert!(
        words(edited)[2] == "Inspected every incoming delivery.",
        "the edited words changed"
    );
    assert!(matches!(edited.state, State::Saved));

    let context = serde_json::from_value::<draft_order::ReadInput>(json!({
        "context": {
            "campaignId": edited.draft.request.campaign_id,
            "assessmentId": edited.draft.request.assessment_id,
            "selection": edited.draft.request.selection,
        },
        "draftId": null,
        "review": edited.operation,
    }))
    .unwrap();
    let draft = draft_order::read_draft(root, context).unwrap().unwrap();
    let draft = serde_json::to_value(draft).unwrap();
    assert_eq!(draft["head"]["ordinal"], 2);
    assert_eq!(draft["head"]["operation"]["operationId"], EDITED_CV);
    assert!(
        draft["review"]["draft"]["paragraphs"][2]["text"] == "Inspected every incoming delivery.",
        "the draft's words changed"
    );

    let original = review(&found, ORIGINAL_LETTER).operation.clone();
    let revision = letter_draft::head(root, &original).unwrap().unwrap();
    let revision = serde_json::to_value(revision).unwrap();
    assert!(
        revision["wording"]
            == json!({
                "opening": "  Exact opening.\nSecond line.",
                "motivation": "A synthetic reason.",
                "closing": "Kind regards",
            }),
        "the letter's words changed"
    );

    // The file made from the edited letter, the edited CV and the first files.
    let listed =
        serde_json::to_value(DocumentStore::new(root).list_documents(None).unwrap()).unwrap();
    let listed = listed["documents"].as_array().unwrap().clone();
    assert_eq!(listed.len(), 5);
    let library = DocumentStore::new(root);
    let mut edited_letter = 0;
    for entry in &listed {
        if entry["interpretation"] != "document" {
            continue;
        }
        let member = DocumentMember {
            file_version_id: entry["fileVersionId"].as_str().unwrap().to_owned(),
            filename: entry["filename"].as_str().unwrap().to_owned(),
            content_digest: entry["contentDigest"].as_str().unwrap().to_owned(),
        };
        let bytes = library.read_verified_members(&[member]).unwrap();
        let xml = part(&bytes[0].bytes, "word/document.xml");
        edited_letter += usize::from(xml.contains("Exact opening."));
    }
    assert_eq!(edited_letter, 1);
    json!({
        "reviews": found.iter().map(|(review, _)| review).collect::<Vec<_>>(),
        "draft": draft,
        "letter": revision,
        "documents": listed,
    })
}

// The edited CV is read only if its Word file can be made again byte for byte.
#[test]
#[cfg_attr(windows, ignore = "the saved edited CV was made on Linux")]
fn an_edited_cv_and_letter_open_with_the_same_words() {
    let folder = copy(EDITED);
    let root = folder.path();
    let before = read_edited(root);
    unchanged(root, EDITED);
    upgrade_materials(root);
    assert!(read_edited(root) == before, "an upgrade changed a record");
}

const ORDERED_GOAL: &str = "fff2fd3e-1c62-43f8-9b7f-1a8956dec38a";
const FIRST_ORDER: &str = "e698b5a7-93b4-484e-88e6-750c47590c7b";
const CHANGED_ORDER: &str = "d46ef701-07ad-43bb-9cba-131ae4087212";

fn read_ordered(root: &Path) -> Value {
    let found = reviews(root, id(ORDERED_GOAL));
    assert_eq!(found.len(), 2);
    let first = review(&found, FIRST_ORDER);
    let changed = review(&found, CHANGED_ORDER);
    assert!(
        words(first)
            == [
                "Synthetic warehouse role",
                "Counted test cartons.",
                "Recorded the total.",
                "Printed destination labels.",
                "Checked package weights.",
            ],
        "the first words changed"
    );
    assert!(
        words(changed)
            == [
                "Synthetic warehouse role",
                "Checked package weights.",
                "Printed destination labels.",
                "Counted test cartons.",
                "Recorded the total.",
            ],
        "the reordered words changed"
    );
    for saved in [first, changed] {
        assert!(matches!(saved.state, State::Saved));
        assert!(
            saved.document.as_ref().unwrap().filename == CV_FILENAME,
            "a saved file's name changed"
        );
    }
    let context = serde_json::from_value::<draft_order::ReadInput>(json!({
        "context": {
            "campaignId": changed.draft.request.campaign_id,
            "assessmentId": changed.draft.request.assessment_id,
            "selection": changed.draft.request.selection,
        },
        "draftId": null,
        "review": changed.operation,
    }))
    .unwrap();
    let draft = draft_order::read_draft(root, context).unwrap().unwrap();
    let draft = serde_json::to_value(draft).unwrap();
    assert_eq!(draft["head"]["ordinal"], 2);
    assert_eq!(draft["head"]["operation"]["operationId"], CHANGED_ORDER);
    assert_eq!(draft["previous"]["operation"]["operationId"], FIRST_ORDER);
    // The newest change of order comes first: one still waits, one was saved.
    let saves: Vec<_> = draft["requests"]["saves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|save| save["outcome"]["state"].as_str().unwrap())
        .collect();
    assert_eq!(saves, ["pending", "committed"]);
    let listed =
        serde_json::to_value(DocumentStore::new(root).list_documents(None).unwrap()).unwrap();
    assert_eq!(listed["documents"].as_array().unwrap().len(), 2);
    json!({
        "reviews": found.iter().map(|(review, _)| review).collect::<Vec<_>>(),
        "draft": draft,
        "documents": listed["documents"],
    })
}

#[test]
fn a_cv_with_a_saved_order_opens_with_the_same_words() {
    let folder = copy(ORDERED);
    let root = folder.path();
    let before = read_ordered(root);
    unchanged(root, ORDERED);
    upgrade_materials(root);
    assert!(read_ordered(root) == before, "an upgrade changed a record");
}

const PACKET_GOAL: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const PACKET_VACANCY: &str = "2ccefd42b0cb622dc34390aec3cfcb58cbc0137fc79b858aa5511f217ba41808";
const PACKET_OPERATION: &str = "8d45d329-67e9-4640-89a4-bfe3d6281f83";

#[test]
fn an_entered_packet_opens_with_the_same_words_and_word_files() {
    let folder = copy(PACKET);
    let root = folder.path();
    let version = packet::VersionId {
        goal_id: PACKET_GOAL.into(),
        vacancy_id: PACKET_VACANCY.into(),
        operation_id: PACKET_OPERATION.into(),
    };
    let saved = packet::get(root, &version).unwrap().unwrap();
    assert_eq!(saved.version, 1);
    assert!(
        saved.reviewed.draft.name == "Alex Marin",
        "the name changed"
    );
    assert!(
        saved.reviewed.draft.contact == "alex@example.invalid",
        "the address changed"
    );
    assert!(packet::check(root, &saved.operation).unwrap() == Some(saved.clone()));
    let files = packet_export::version_documents(root, &version).unwrap();
    for (today, then, sentence) in [
        (
            &files.cv,
            EXPORTED_CV,
            "Analysed water samples from three local streams and documented seasonal differences.",
        ),
        (
            &files.letter,
            EXPORTED_LETTER,
            "For a recent field project, I analysed samples from three streams",
        ),
    ] {
        assert!(part(then, "word/document.xml").contains(sentence));
        // The zip library names the system in one byte, so elsewhere the parts are compared.
        if cfg!(windows) {
            for name in ["word/document.xml", "[Content_Types].xml"] {
                assert!(part(today, name) == part(then, name), "a Word part changed");
            }
        } else {
            assert!(today.as_slice() == then, "a Word file changed");
        }
    }
    unchanged(root, PACKET);
}

#[test]
fn an_imported_history_and_its_saved_choices_open_with_the_same_words() {
    let folder = copy(HISTORY);
    let root = folder.path();
    let library = DocumentStore::new(root);
    let read = || {
        let listed = serde_json::to_value(library.list_documents(None).unwrap()).unwrap();
        let listed = listed["documents"].as_array().unwrap().clone();
        let history = listed
            .iter()
            .find(|entry| entry["interpretation"] == "history")
            .unwrap()
            .clone();
        let bytes = library
            .read_history_source(
                history["fileVersionId"].as_str().unwrap(),
                history["contentDigest"].as_str().unwrap(),
            )
            .unwrap();
        assert!(
            bytes == br#"{"version":1,"rows":[{"status":"sent","id":"1"},{"status":"waiting","id":"2"},{"status":"sent","id":"3"}]}"#,
            "the imported history changed"
        );
        let drafts = HistoryDraftStore::new(root);
        let page = serde_json::to_value(drafts.list(None).unwrap()).unwrap();
        let receipts: Vec<Value> = page["drafts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|draft| {
                let operation = draft["operationId"].as_str().unwrap();
                serde_json::to_value(drafts.get(operation).unwrap().unwrap()).unwrap()
            })
            .collect();
        (history, receipts)
    };
    let (history, receipts) = read();
    assert!(
        history["filename"] == "synthetic.json",
        "the imported file's name changed"
    );
    let mut counts: Vec<[u64; 4]> = receipts
        .iter()
        .map(|receipt| {
            ["accepted", "applications", "contacts", "unknownKind"]
                .map(|key| receipt[key].as_u64().unwrap())
        })
        .collect();
    counts.sort_unstable();
    assert_eq!(counts, [[3, 0, 0, 3], [3, 1, 1, 1]]);
    unchanged(root, HISTORY);

    // The first generated file changes how Documents is laid out.
    let word = packet_export::doc_bytes(&[Paragraph {
        style: ParagraphStyle::Body,
        text: "A later synthetic file.".into(),
    }])
    .unwrap();
    let report = career_documents::inspect("Report.docx", word).unwrap();
    library
        .import_generated(
            &report,
            &report.metadata().token,
            &report.metadata().content_digest,
            &Uuid::new_v4().to_string(),
            &"a".repeat(64),
        )
        .unwrap();
    let (later_history, later_receipts) = read();
    assert!(later_history == history && later_receipts == receipts);
}
