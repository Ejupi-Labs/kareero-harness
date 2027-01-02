//! Each check which writes a Word file again refuses a saved file which says
//! other words, also where every recorded digest agrees with that file. The
//! check of an edited CV has its own test. Invented people and work.
use super::other_system_files::goal_of;
use super::*;
use crate::campaign_materials::kept_word_files::{
    lines_of, with_another_word, write_other_words_where,
};
use sha2::{Digest, Sha256};

const TITLE: &str = "Synthetic warehouse role";
const CARTONS: &str = "Counted cartons.";
const LABELS: &str = "Printed labels.";
const WEIGHTS: &str = "Checked weights.";

/// While this lasts, the file of these facts is written with other words.
fn other_words_for(facts: &[&str]) -> crate::campaign_materials::kept_word_files::OtherWords {
    let lines: Vec<String> = std::iter::once(TITLE)
        .chain(facts.iter().copied())
        .map(str::to_owned)
        .collect();
    write_other_words_where(move |written| written == lines)
}

fn read_cv(root: &Path, view: &DraftView) -> Result<(), Error> {
    lookup(root, &view.head.operation).map(drop)
}

/// An original, the same in reverse order, and that one with a section left out.
fn reordered_then_shortened(root: &Path) -> DraftView {
    let (_, original) = tauri::async_runtime::block_on(prepared_without_details(root));
    let reversed = original.head.order.iter().rev().cloned().collect();
    let admitted = stage(root, super::super::super::request(&original, reversed)).unwrap();
    settle(root, &admitted).unwrap();
    let reordered = reopen(root, &original);
    let target = reordered.head.order[1].clone();
    membership_save(root, &reordered, omit(&reordered, &target))
}

/// An original with its second section left out.
fn shortened(root: &Path) -> DraftView {
    let (_, original) = tauri::async_runtime::block_on(prepared_without_details(root));
    let target = original.head.order[1].clone();
    membership_save(root, &original, omit(&original, &target))
}

fn the_original_review(root: &Path) {
    let other = other_words_for(&[CARTONS, LABELS, WEIGHTS]);
    let view = reordered_then_shortened(root);
    assert_eq!(read_cv(root, &view), Ok(()));
    drop(other);
    assert_eq!(read_cv(root, &view), Err(Error::StoreUnavailable));
}

fn the_earlier_revision_of_a_section_change(root: &Path) {
    let other = other_words_for(&[WEIGHTS, LABELS, CARTONS]);
    let view = reordered_then_shortened(root);
    assert_eq!(read_cv(root, &view), Ok(()));
    drop(other);
    assert_eq!(read_cv(root, &view), Err(Error::StoreUnavailable));
}

fn a_cv_with_a_section_left_out(root: &Path) {
    let other = other_words_for(&[CARTONS, WEIGHTS]);
    let view = shortened(root);
    assert_eq!(read_cv(root, &view), Ok(()));
    drop(other);
    assert_eq!(read_cv(root, &view), Err(Error::StoreUnavailable));
}

/// The list reaches its own check only where the original review is missing.
fn a_revision_in_the_list_of_sections(root: &Path) {
    let other = other_words_for(&[CARTONS, WEIGHTS]);
    let view = shortened(root);
    drop(other);
    write(root, |db| {
        db.execute(
            "DELETE FROM material_reviews WHERE operation=?",
            [view.root.operation_id.to_string()],
        )
        .map_err(|_| Error::StoreUnavailable)
    })
    .unwrap();
    let states = || {
        let listed = Reviews::default()
            .mixed_catalogue(None, root, goal_of(&view), None)
            .unwrap();
        serde_json::to_value(listed).unwrap()["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["state"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
    };
    let other = other_words_for(&[CARTONS, WEIGHTS]);
    assert_eq!(states(), ["section_unavailable"]);
    drop(other);
    assert_eq!(states(), ["unreadable_review"]);
}

/// Changes the words of the one recorded wording request and makes its digest
/// over them, which it returns.
fn change_recorded_words(root: &Path) -> String {
    write(root, |db| {
        let record: String = db
            .query_row("SELECT record FROM cv_wording_saves", [], |row| row.get(0))
            .map_err(|_| Error::StoreUnavailable)?;
        let changed = record.replacen("Counted crates.", "Counted barrels.", 1);
        assert!(changed != record, "the words of the request");
        let digest = format!("{:x}", Sha256::digest(&changed));
        db.execute(
            "UPDATE cv_wording_saves SET record=?1,review_digest=?2",
            [&changed, &digest],
        )
        .map_err(|_| Error::StoreUnavailable)?;
        Ok(digest)
    })
    .unwrap()
}

fn the_wording_request_under_a_section_change(root: &Path) {
    let view = shortened(root);
    let target = view.head.order[0].clone();
    let worded = author_occurrence(root, &view, &target, 1, "Counted crates.");
    assert_eq!(read_cv(root, &worded), Ok(()));
    change_recorded_words(root);
    assert_eq!(read_cv(root, &worded), Err(Error::StoreUnavailable));
}

fn a_recorded_wording_request(root: &Path) {
    let (_, original) = tauri::async_runtime::block_on(prepared_without_details(root));
    let mut input = wording_input(&original, "Counted crates.");
    input.target.emitted_ordinal = 1;
    let review = wording::review(root, input).unwrap();
    wording::stage(root, approved_wording(&review)).unwrap();
    let mut key = wording_key(&review);
    assert!(wording::check(root, &key).unwrap().is_some());
    key.review_digest = change_recorded_words(root);
    assert_eq!(
        wording::check(root, &key).map(drop),
        Err(Error::StoreUnavailable)
    );
}

/// A reviewed two-column CV, then asked for again or saved while the writer
/// gives other words for it. A file which says other words is refused before it
/// is kept, so only the writer can differ here.
fn two_columns(root: &Path, save: bool) {
    let (view, layout) =
        tauri::async_runtime::block_on(two_column_layout(root, [CARTONS, LABELS], "equal", None));
    let (preview, reviewed) = layout_preview::preview_bytes(root, layout.clone()).unwrap();
    let preview = serde_json::to_value(preview).unwrap();
    let reviews = Reviews::default();
    let answer = |value: &serde_json::Value| {
        let input = graphical_file::Input::parse(value).unwrap();
        graphical_file::handle(&reviews, root, input)
            .map(|reply| serde_json::to_value(reply).unwrap())
    };
    let request = serde_json::json!({"kind":"review", "requestId":Uuid::new_v4(),
        "composition":layout, "photo":"off",
        "contentDigest":preview["contentDigest"], "byteLength":preview["byteLength"]});
    let first = answer(&request).unwrap();
    let again = serde_json::json!({"kind":"save",
        "goalId":goal_of(&view), "operation":first["operation"]});
    let lines = lines_of(&reviewed);
    let other = write_other_words_where(move |written| written == lines);
    let (asked, refusal) = if save {
        (&again, Error::ReviewUnavailable)
    } else {
        (&request, Error::StoreUnavailable)
    };
    assert_eq!(answer(asked).map(drop), Err(refusal));
    drop(other);
    assert!(answer(asked).is_ok());
}

fn a_repeated_two_column_review(root: &Path) {
    two_columns(root, false);
}

fn a_two_column_save(root: &Path) {
    two_columns(root, true);
}

/// A store with a personal letter and the claim of a personal copy of it, kept by
/// an earlier version.
fn kept_letters(root: &Path) -> rusqlite::Connection {
    let path = root.join("personal_letters.sqlite3");
    std::fs::write(
        &path,
        include_bytes!("saved_records/personal_letters.sqlite3"),
    )
    .unwrap();
    rusqlite::Connection::open(&path).unwrap()
}

fn letter_review(db: &rusqlite::Connection) -> (Operation, String, Vec<u8>) {
    db.query_row(
        "SELECT operation,review_digest,record,docx FROM material_reviews",
        [],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
            ))
        },
    )
    .map(|(id, review_digest, record, bytes)| {
        let operation = Operation {
            operation_id: Uuid::parse_str(&id).unwrap(),
            review_digest,
        };
        (operation, record, bytes)
    })
    .unwrap()
}

fn the_review_of_a_personal_letter(root: &Path) {
    use crate::campaign_materials::prepared_letter::reread_saved_record;
    let db = kept_letters(root);
    let (mut operation, record, bytes) = letter_review(&db);
    let review_digest = |content: &str| {
        format!(
            "{:x}",
            Sha256::digest(format!("[{record},\"{content}\"]").as_bytes())
        )
    };
    let content = format!("{:x}", Sha256::digest(&bytes));
    assert!(review_digest(&content) == operation.review_digest);
    assert!(reread_saved_record(&db, &operation).is_ok());

    let other = with_another_word(&bytes);
    let content = format!("{:x}", Sha256::digest(&other));
    operation.review_digest = review_digest(&content);
    db.execute(
        "UPDATE material_reviews SET docx=?1,content_digest=?2,review_digest=?3",
        rusqlite::params![other, content, operation.review_digest],
    )
    .unwrap();
    assert_eq!(
        reread_saved_record(&db, &operation).map(drop),
        Err(Error::StoreUnavailable)
    );
}

fn the_claim_of_a_personal_letter(root: &Path) {
    let db = kept_letters(root);
    let (_, _, original) = letter_review(&db);
    let (frozen, bytes): (String, Vec<u8>) = db
        .query_row("SELECT frozen,docx FROM letter_file_claims", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    let check = || {
        letter_draft::file::verify_saved_claim(&db, &frozen, &bytes, |operation| {
            crate::campaign_materials::prepared_letter::reread_saved_record(&db, operation)
        })
    };
    assert_eq!(check(), Ok(()));
    let lines = lines_of(&bytes);
    assert!(lines != lines_of(&original), "the claim has its own words");
    let _other = write_other_words_where(move |written| written == lines);
    assert_eq!(check(), Err(Error::StoreUnavailable));
}

fn a_recorded_save_of_an_edited_letter(root: &Path) {
    let fixture =
        tauri::async_runtime::block_on(standalone_letter::tests::letter_fixture(root, false));
    let anchor = letter_draft::tests::anchor(&fixture, fixture.originals[0].0.clone());
    letter_draft::save(
        root,
        letter_draft::tests::request(
            anchor.clone(),
            None,
            letter_draft::tests::wording("Dear hiring team,", "My reason.", ""),
        ),
    )
    .unwrap();
    let revision = letter_draft::head(root, &anchor.original).unwrap().unwrap();
    let review = serde_json::json!(
        {"anchor":anchor,"revisionId":serde_json::json!(revision)["id"]}
    );
    let other = write_other_words_where(|lines| lines.iter().any(|line| line == "My reason."));
    let shown = serde_json::json!(
        letter_draft::file::review(root, serde_json::from_value(review.clone()).unwrap()).unwrap()
    );
    let request = serde_json::json!({"review":review,
        "requestId":Uuid::new_v4(), "reviewDigest":shown["file"]["reviewDigest"]});
    let recorded = || serde_json::from_value(request.clone()).unwrap();
    let saved = serde_json::json!(letter_draft::file::save(root, recorded()).unwrap());
    assert_eq!(saved["status"], "saved");
    assert!(letter_draft::file::check(root, recorded()).is_ok());
    drop(other);
    assert_eq!(
        letter_draft::file::check(root, recorded()).map(drop),
        Err(Error::RequestConflict)
    );
}

#[test]
fn each_check_refuses_a_saved_file_which_says_other_words() {
    type Case = fn(&Path);
    let cases: [(&str, Case); 11] = [
        ("the original review", the_original_review),
        (
            "the earlier revision of a section change",
            the_earlier_revision_of_a_section_change,
        ),
        ("a CV with a section left out", a_cv_with_a_section_left_out),
        (
            "a revision in the list of sections",
            a_revision_in_the_list_of_sections,
        ),
        (
            "the wording request under a section change",
            the_wording_request_under_a_section_change,
        ),
        ("a recorded wording request", a_recorded_wording_request),
        ("a repeated two-column review", a_repeated_two_column_review),
        ("a two-column Save", a_two_column_save),
        (
            "the review of a personal letter",
            the_review_of_a_personal_letter,
        ),
        (
            "the claim of a personal letter",
            the_claim_of_a_personal_letter,
        ),
        (
            "a recorded Save of an edited letter",
            a_recorded_save_of_an_edited_letter,
        ),
    ];
    for (name, case) in cases {
        // The name of the case which fails stands above its failure.
        println!("{name}");
        let directory = tempfile::tempdir().unwrap();
        case(directory.path());
    }
}
