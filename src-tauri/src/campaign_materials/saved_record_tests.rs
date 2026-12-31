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
