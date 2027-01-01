//! Records and files saved before a document could hold contact details. Each
//! still opens with the same record, bytes, digests and text. The stores here
//! hold invented people and work, and were written by that earlier revision.
use super::*;
use std::{collections::BTreeMap, io::Read};

type Lines = BTreeMap<String, Vec<String>>;

fn stores() -> [(&'static str, &'static [u8]); 2] {
    [
        ("cv.sqlite3", include_bytes!("saved_records/cv.sqlite3")),
        (
            "letters.sqlite3",
            include_bytes!("saved_records/letters.sqlite3"),
        ),
    ]
}

fn word_lines(bytes: &[u8]) -> Vec<String> {
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml.split(r#"<w:t xml:space="preserve">"#)
        .skip(1)
        .map(|rest| {
            rest.split_once("</w:t>")
                .unwrap()
                .0
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        })
        .collect()
}

fn text_column(db: &rusqlite::Connection, sql: &str) -> Vec<String> {
    let mut statement = db.prepare(sql).unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn check_review(db: &rusqlite::Connection, id: &str, lines: &[String]) {
    let (review_digest, draft_digest, record, bytes, content_digest): (
        String,
        String,
        String,
        Vec<u8>,
        String,
    ) = db
        .query_row(
            "SELECT review_digest,draft_digest,record,docx,content_digest FROM material_reviews WHERE operation=?",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .unwrap();
    let operation = Operation {
        operation_id: Uuid::parse_str(id).unwrap(),
        review_digest,
    };
    let stored = lookup_in(db, &operation).unwrap().unwrap();
    assert_eq!(stored_review_record(&stored.draft).unwrap(), record);
    assert_eq!(evidence_digest(&stored.draft).unwrap(), draft_digest);
    assert_eq!(
        evidence_digest(&(&stored.draft, &content_digest)).unwrap(),
        operation.review_digest
    );
    assert_eq!(stored.digest, content_digest);
    assert_eq!(stored.bytes, bytes);
    assert_eq!(docx(&stored.draft).unwrap(), bytes);
    assert_eq!(word_lines(&bytes), lines);
    if stored.draft.request.kind == Kind::Cv {
        let text = retained_cv_text(&stored.draft, &operation);
        assert_eq!(
            text.paragraphs()
                .map(|(_, paragraph)| paragraph.text.as_str())
                .collect::<Vec<_>>(),
            lines
        );
    }
}

fn check_two_column(db: &rusqlite::Connection, id: &str, lines: &[String]) {
    let (review_digest, bytes): (String, Vec<u8>) = db
        .query_row(
            "SELECT review_digest,docx FROM graphical_cv_reviews WHERE operation=?",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let (digest, written) =
        draft_order::graphical_file::reread_saved_record(db, Uuid::parse_str(id).unwrap()).unwrap();
    assert_eq!(digest, review_digest);
    if let Some(written) = written {
        assert_eq!(written, bytes);
    }
    assert_eq!(word_lines(&bytes), lines);
}

fn check_edited_letter(db: &rusqlite::Connection, request: &str, lines: &[String]) {
    let (frozen, bytes): (String, Vec<u8>) = db
        .query_row(
            "SELECT frozen,docx FROM letter_file_claims WHERE request=?",
            [request],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let ordinary = |original: &Operation| {
        let stored = lookup_in(db, original)?.ok_or(Error::StoreUnavailable)?;
        Ok((stored.draft, None))
    };
    assert_eq!(
        letter_draft::file::rewrite_saved_claim(db, &frozen, ordinary).unwrap(),
        bytes
    );
    assert_eq!(word_lines(&bytes), lines);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "the kept stores hold Word files as Linux writes them"
)]
fn saved_cvs_and_letters_keep_their_record_bytes_digests_and_text() {
    let expected: BTreeMap<String, Lines> =
        serde_json::from_str(include_str!("saved_records/lines.json")).unwrap();
    for (name, contents) in stores() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(name);
        std::fs::write(&path, contents).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        let tables = text_column(&db, "SELECT name FROM sqlite_schema WHERE type='table'");
        let mut seen = 0;
        for (table, key) in [
            ("material_reviews", "operation"),
            ("graphical_cv_reviews", "operation"),
            ("letter_file_claims", "request"),
        ] {
            if !tables.iter().any(|found| found == table) {
                continue;
            }
            for id in text_column(&db, &format!("SELECT {key} FROM {table}")) {
                let lines = &expected[name][&format!("{table}/{id}")];
                match table {
                    "material_reviews" => check_review(&db, &id, lines),
                    "graphical_cv_reviews" => check_two_column(&db, &id, lines),
                    _ => check_edited_letter(&db, &id, lines),
                }
                seen += 1;
            }
        }
        assert_eq!(seen, expected[name].len(), "{name}");
    }
}

#[test]
#[cfg_attr(
    windows,
    ignore = "the kept stores hold Word files as Linux writes them"
)]
fn saved_personal_letters_keep_their_record_bytes_and_digests() {
    let expected: BTreeMap<String, Lines> =
        serde_json::from_str(include_str!("saved_records/lines.json")).unwrap();
    let lines = &expected["personal_letters.sqlite3"];
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("personal_letters.sqlite3");
    std::fs::write(
        &path,
        include_bytes!("saved_records/personal_letters.sqlite3"),
    )
    .unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let (id, review_digest, bytes): (String, String, Vec<u8>) = db
        .query_row(
            "SELECT operation,review_digest,docx FROM material_reviews",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let operation = Operation {
        operation_id: Uuid::parse_str(&id).unwrap(),
        review_digest,
    };
    // Reading compares the record, both digests and the Word file.
    prepared_letter::reread_saved_record(&db, &operation).unwrap();
    assert_eq!(word_lines(&bytes), lines[&format!("material_reviews/{id}")]);

    let (request, frozen, bytes): (String, String, Vec<u8>) = db
        .query_row(
            "SELECT request,frozen,docx FROM letter_file_claims",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let personal = |original: &Operation| {
        let (draft, projection) = prepared_letter::reread_saved_record(&db, original)?;
        Ok((draft, Some(projection)))
    };
    assert_eq!(
        letter_draft::file::rewrite_saved_claim(&db, &frozen, personal).unwrap(),
        bytes
    );
    assert_eq!(
        word_lines(&bytes),
        lines[&format!("letter_file_claims/{request}")]
    );
    assert_eq!(lines.len(), 2);
}

/// A copy of a kept store with `block` added as the contact details of the draft
/// at the end of one record.
fn with_block(
    name: &str,
    contents: &[u8],
    table: &str,
    draft: &str,
    block: serde_json::Value,
) -> (tempfile::TempDir, rusqlite::Connection, String) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(name);
    std::fs::write(&path, contents).unwrap();
    let db = rusqlite::Connection::open(&path).unwrap();
    let id = text_column(&db, &format!("SELECT operation FROM {table}")).remove(0);
    let record: String = db
        .query_row(
            &format!("SELECT record FROM {table} WHERE operation=?"),
            [&id],
            |row| row.get(0),
        )
        .unwrap();
    let mut changed: serde_json::Value = serde_json::from_str(&record).unwrap();
    changed
        .pointer_mut(draft)
        .and_then(serde_json::Value::as_object_mut)
        .unwrap()
        .insert("contactDetails".into(), block);
    db.execute(
        &format!("UPDATE {table} SET record=? WHERE operation=?"),
        [&changed.to_string(), &id],
    )
    .unwrap();
    (directory, db, id)
}

#[test]
fn a_saved_two_column_record_refuses_a_block_and_names_a_later_one() {
    let (name, contents) = stores()
        .into_iter()
        .find(|(_, contents)| {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("store");
            std::fs::write(&path, contents).unwrap();
            let db = rusqlite::Connection::open(&path).unwrap();
            db.prepare("SELECT operation FROM graphical_cv_reviews")
                .is_ok_and(|mut rows| rows.exists([]).unwrap())
        })
        .unwrap();
    for (version, refusal) in [("1", Error::StoreUnavailable), ("2", Error::LaterVersion)] {
        let block = serde_json::json!({"version": version, "name": "Noa Example", "lines": []});
        let (_kept, db, id) = with_block(name, contents, "graphical_cv_reviews", "/draft", block);
        let read =
            draft_order::graphical_file::reread_saved_record(&db, Uuid::parse_str(&id).unwrap());
        assert_eq!(read.map(drop), Err(refusal), "version {version}");
    }
}

#[test]
fn a_saved_personal_letter_with_a_later_block_is_told_apart_from_a_damaged_one() {
    for (version, refusal) in [("1", Error::StoreUnavailable), ("2", Error::LaterVersion)] {
        let block = serde_json::json!({"version": version, "name": "Noa Example", "lines": []});
        let (_kept, db, id) = with_block(
            "personal_letters.sqlite3",
            include_bytes!("saved_records/personal_letters.sqlite3"),
            "material_reviews",
            "/sourceDraft",
            block,
        );
        let operation = Operation {
            operation_id: Uuid::parse_str(&id).unwrap(),
            review_digest: text_column(&db, "SELECT review_digest FROM material_reviews").remove(0),
        };
        let read = prepared_letter::reread_saved_record(&db, &operation);
        assert_eq!(read.map(drop), Err(refusal), "version {version}");
    }
}

/// The history of a store with these contents, as the page receives it.
fn history(contents: &[u8], goal: Uuid) -> Vec<serde_json::Value> {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // A store opened by Kareero has the permissions which a later read requires.
    drop(store(root, true).unwrap().unwrap());
    std::fs::write(root.join(FILE), contents).unwrap();
    let listed = Reviews::default()
        .mixed_catalogue(None, root, goal, None)
        .unwrap();
    serde_json::to_value(listed).unwrap()["reviews"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn a_record_with_a_later_block_is_one_held_history_row_which_says_so() {
    let [cv, letters] = stores();
    let personal: (&str, &[u8]) = (
        "personal_letters.sqlite3",
        include_bytes!("saved_records/personal_letters.sqlite3"),
    );
    let mut two_column = 0;
    for ((name, contents), table, draft) in [
        (cv, "material_reviews", ""),
        (letters, "material_reviews", ""),
        (personal, "material_reviews", "/sourceDraft"),
        (cv, "graphical_cv_reviews", "/draft"),
        (letters, "graphical_cv_reviews", "/draft"),
    ] {
        let probe = tempfile::tempdir().unwrap();
        std::fs::write(probe.path().join(name), contents).unwrap();
        let db = rusqlite::Connection::open(probe.path().join(name)).unwrap();
        if !db
            .prepare(&format!("SELECT operation FROM {table}"))
            .is_ok_and(|mut rows| rows.exists([]).unwrap())
        {
            continue;
        }
        two_column += usize::from(table == "graphical_cv_reviews");
        let block = serde_json::json!({"version": "2", "name": "Noa Example", "lines": []});
        let (kept, db, id) = with_block(name, contents, table, draft, block);
        let goal = Uuid::parse_str(
            &text_column(
                &db,
                &format!("SELECT goal FROM {table} WHERE operation='{id}'"),
            )
            .remove(0),
        )
        .unwrap();
        // Empty for a two-column record, whose row names no kind.
        let kind = text_column(
            &db,
            &format!(
                "SELECT coalesce(json_extract(record,'${}.request.kind'),'') FROM {table}
                 WHERE operation='{id}'",
                draft.replace('/', ".")
            ),
        )
        .remove(0);
        drop(db);
        let before = history(contents, goal);
        let after = history(&std::fs::read(kept.path().join(name)).unwrap(), goal);
        assert_eq!(after.len(), before.len(), "{name} {table}");
        let held = if table == "graphical_cv_reviews" {
            serde_json::json!({"state":"graphical_unavailable","goalId":goal,
                "operationId":id,"reason":"unsupported"})
        } else {
            serde_json::json!({"state":"unreadable_review","goalId":goal,
                "operationId":id,"kind":kind,"reason":"newer"})
        };
        assert_eq!(
            after.iter().filter(|row| **row == held).count(),
            1,
            "{name} {table}: {after:?}"
        );
    }
    assert_eq!(two_column, 1);
}
