//! The Word file of a review which was never saved leaves the store, and the
//! rest of its row stays.
use super::*;

pub(super) type Row = (
    String,
    String,
    String,
    String,
    Vec<u8>,
    Option<String>,
    Option<String>,
);

/// A CV of a synthetic vacancy, in a folder of its own or beside another.
async fn a_cv(root: &Path, posting: &str, reviews: &Reviews) -> (Uuid, Value) {
    let goal_id = goal(root);
    let adoption = draft_order_fixture::current_campaign(root, goal_id, posting).await;
    let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, reviews));
    (goal_id, composition(&draft, "equal"))
}

/// A phrase which repeats too rarely for a saved file to make it small.
fn noise(name: &str) -> Vec<u8> {
    (0..80u32)
        .flat_map(|part| Sha256::digest(format!("{name} {part}").as_bytes()))
        .collect()
}

fn rows(root: &Path) -> Vec<Row> {
    let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    db.prepare(
        "SELECT operation,goal,review_digest,record,docx,claim,receipt
         FROM graphical_cv_reviews ORDER BY rowid",
    )
    .unwrap()
    .query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
            row.get(6)?,
        ))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

pub(super) fn row(root: &Path, operation: &Operation) -> Row {
    let id = operation.operation_id.to_string();
    rows(root).into_iter().find(|row| row.0 == id).unwrap()
}

fn has_file(root: &Path, review: &native::GraphicalReview) -> bool {
    !row(root, &review.operation).4.is_empty()
}

/// Only the file of the row has changed, and it is empty.
fn assert_emptied(root: &Path, before: &Row) {
    let mut expected = before.clone();
    expected.4.clear();
    let id = &before.0;
    assert!(
        rows(root).into_iter().find(|row| &row.0 == id) == Some(expected),
        "the row did not keep everything but its file"
    );
}

/// An earlier version kept every such file: put them back.
pub(super) fn restore_files(root: &Path, kept: &[Row]) {
    let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    for row in kept {
        db.execute(
            "UPDATE graphical_cv_reviews SET docx=?1 WHERE operation=?2",
            rusqlite::params![row.4, row.0],
        )
        .unwrap();
    }
}

/// Parts of `file` which none of the files that stay holds.
fn own_parts<'a>(file: &'a [u8], others: &[&[u8]]) -> Vec<&'a [u8]> {
    file.chunks_exact(48)
        .step_by(16)
        .filter(|part| {
            others
                .iter()
                .all(|other| !other.windows(part.len()).any(|found| found == *part))
        })
        .collect()
}

fn parts_in_store(root: &Path, parts: &[&[u8]]) -> usize {
    parts.iter().filter(|part| holds_pixels(root, part)).count()
}

fn described(review: &native::GraphicalReview) -> Value {
    let mut value = serde_json::to_value(review).unwrap();
    value.as_object_mut().unwrap().remove("state");
    value
}

fn state(review: &native::GraphicalReview) -> Value {
    serde_json::to_value(review).unwrap()["state"].clone()
}

#[test]
fn a_photo_change_empties_the_unsaved_review_and_keeps_the_saved_one() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (goal_id, input) = a_cv(root, "42", &reviews).await;
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let first = confirm(&editor, &editor.open(), &noise("saved"));
        let kept = editor.review(&first).unwrap();
        let saved = apply(&reviews, root, &save_request(goal_id, &kept.operation)).unwrap();
        let file = saved.document.clone().unwrap();
        let bytes = stored_bytes(root, &file);
        let kept_row = row(root, &kept.operation);

        let second = confirm(&editor, &first, &noise("never saved"));
        let unsaved = editor.review(&second).unwrap();
        let before = row(root, &unsaved.operation);
        let parts = own_parts(&before.4, &[&kept_row.4]);
        assert!(parts_in_store(root, &parts) > 4);

        let third = confirm(&editor, &second, &noise("third"));
        assert_emptied(root, &before);
        assert_eq!(parts_in_store(root, &parts), 0);

        let read = readback(root, goal_id, &unsaved.operation);
        assert_eq!(state(&read), "file_not_kept");
        assert_eq!(described(&read), described(&unsaved));
        let history = Reviews::default();
        let page =
            serde_json::to_value(history.mixed_catalogue(None, root, goal_id, None).unwrap())
                .unwrap();
        let listed = page["reviews"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["review"]["operation"] == json!(unsaved.operation))
            .unwrap();
        assert_eq!(listed["state"], "graphical_cv");
        assert_eq!(listed["review"]["state"], "file_not_kept");

        // A Save which was on the way claims nothing.
        let refused = apply(&reviews, root, &save_request(goal_id, &unsaved.operation)).unwrap();
        assert_eq!(state(&refused), "file_not_kept");
        assert!(refused.document.is_none());
        assert_emptied(root, &before);

        assert!(row(root, &kept.operation) == kept_row);
        assert_eq!(stored_bytes(root, &file), bytes);
        assert_eq!(
            readback(root, goal_id, &kept.operation).document,
            Some(file)
        );
        let fresh = editor.review(&third).unwrap();
        let fresh = apply(&reviews, root, &save_request(goal_id, &fresh.operation)).unwrap();
        assert_eq!(state(&fresh), "saved");
    });
}

#[test]
fn a_newer_review_empties_only_the_earlier_readable_ones_of_its_cv() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (goal_id, input) = a_cv(root, "42", &reviews).await;
        let (_, other_input) = a_cv(root, "43", &reviews).await;
        let other = Editor {
            reviews: &reviews,
            root,
            document: &other_input,
            id: Uuid::new_v4(),
        };
        let elsewhere = other.review(&other.open()).unwrap();
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let off = editor.open();
        // A Save which stopped after its claim can still finish: its file stays.
        let claimed = editor.review(&off).unwrap();
        let stopped = native::save_with_hook(
            &reviews,
            root,
            goal_id,
            claimed.operation.clone(),
            |point| match point {
                native::SavePoint::AfterClaim => Err(Error::StoreUnavailable),
                _ => Ok(()),
            },
        );
        assert!(stopped.is_err());
        let claimed = row(root, &claimed.operation);
        let first = editor.review(&off).unwrap();
        let before = row(root, &first.operation);
        let second = editor.review(&off).unwrap();
        assert_emptied(root, &before);
        assert!(rows(root).contains(&claimed));
        assert!(has_file(root, &second) && has_file(root, &elsewhere));

        // A record of a later version cannot be read, so its file stays.
        let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        db.execute(
            "UPDATE graphical_cv_reviews SET record=replace(record,'\"version\":1','\"version\":9')
             WHERE operation=?1",
            [second.operation.operation_id.to_string()],
        )
        .unwrap();
        drop(db);
        let third = editor.review(&off).unwrap();
        assert!(has_file(root, &second) && has_file(root, &third));
    });
}

#[test]
fn a_refused_review_fills_the_unused_pages() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (_, input) = a_cv(root, "42", &reviews).await;
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let mut shown = editor.open();
        editor.review(&shown).unwrap();
        leave_unused_pages(root, b"never saved. ", 1024 * 1024, false);
        // The file is not the one which the person saw.
        shown["byteLength"] = json!(1);
        assert!(editor.review(&shown).is_err());
        assert!(!holds_pixels(root, b"never saved. "));
    });
}

#[test]
fn one_save_empties_a_limited_size_of_earlier_files() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (_, input) = a_cv(root, "42", &reviews).await;
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let off = editor.open();
        let mut earlier = Vec::new();
        for _ in 0..3 {
            let review = editor.review(&off).unwrap();
            earlier.push(row(root, &review.operation));
        }
        let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        db.execute(
            "UPDATE graphical_cv_reviews SET docx=zeroblob(12582912)",
            [],
        )
        .unwrap();
        drop(db);
        editor.review(&off).unwrap();
        let sizes: Vec<bool> = rows(root).iter().map(|row| row.4.is_empty()).collect();
        // The two newest of the three fit in one save.
        assert_eq!(sizes, [false, true, true, false]);
    });
}

#[test]
fn a_start_empties_what_an_earlier_version_left_one_file_in_each_save() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (goal_id, input) = a_cv(root, "42", &reviews).await;
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let current = confirm(&editor, &editor.open(), &noise("start"));
        let kept = editor.review(&current).unwrap();
        apply(&reviews, root, &save_request(goal_id, &kept.operation)).unwrap();
        let kept_row = row(root, &kept.operation);
        let mut left = Vec::new();
        for _ in 0..3 {
            let review = editor.review(&current).unwrap();
            left.push(row(root, &review.operation));
        }
        restore_files(root, &left);

        // The page still shows these reviews, then the editor of the CV is open.
        editor.send(json!({"kind":"retire"})).unwrap();
        retained_photo::clear_leftovers(&reviews, root);
        assert!(left.iter().all(|before| rows(root).contains(before)));
        let open = Reviews::default();
        Editor {
            reviews: &open,
            root,
            document: &input,
            id: Uuid::new_v4(),
        }
        .open();
        retained_photo::clear_leftovers(&open, root);
        assert!(left.iter().all(|before| rows(root).contains(before)));

        let count = saves(root);
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(saves(root), count + 3);
        for before in &left {
            assert_emptied(root, before);
        }
        assert!(row(root, &kept.operation) == kept_row);
        let after = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert!(
            fs::read(root.join(crate::campaign_materials::FILE)).unwrap() == after,
            "a second start wrote"
        );
    });
}

#[test]
fn leaving_after_an_earlier_removal_empties_the_reviews_which_hold_the_photo() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (_, input) = a_cv(root, "42", &reviews).await;
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let current = confirm(&editor, &editor.open(), &noise("removed"));
        let pictured = editor.review(&current).unwrap();
        let pictured = row(root, &pictured.operation);
        let removed = remove(&editor, &current);
        assert_emptied(root, &pictured);
        let off = editor.review(&removed).unwrap();
        restore_files(root, std::slice::from_ref(&pictured));

        finish(&editor, &removed).unwrap();
        assert_emptied(root, &pictured);
        assert!(has_file(root, &off));
    });
}

const HELD_ROOT: &str = "KAREERO_TEST_UNSAVED_REVIEW_ROOT";
const HELD_STOP: &str = "KAREERO_TEST_UNSAVED_REVIEW_STOP";
const HELD_SIGNAL: &str = "held-review-save";
const HELD_DOCUMENT: &str = "held-review-document.json";

/// The save of a newer review which the test below kills.
#[test]
fn stopped_review_child() {
    let Some(root) = std::env::var_os(HELD_ROOT).map(std::path::PathBuf::from) else {
        return;
    };
    let stop = std::env::var(HELD_STOP).unwrap();
    let document: Value =
        serde_json::from_slice(&fs::read(root.join(HELD_DOCUMENT)).unwrap()).unwrap();
    let reviews = Reviews::default();
    let editor = Editor {
        reviews: &reviews,
        root: &root,
        document: &document,
        id: Uuid::new_v4(),
    };
    let current = editor.open();
    let cut = Cut::BOTH
        .into_iter()
        .find(|cut| cut.name() == stop)
        .unwrap();
    pause::arm(
        crate::campaign_materials::FILE,
        cut,
        &root.join(HELD_SIGNAL),
    );
    editor.review(&current).unwrap();
    panic!("the save was not held");
}

#[test]
fn a_killed_review_save_keeps_the_earlier_file_and_no_newer_review() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let (goal_id, input) = a_cv(root, "42", &reviews).await;
        fs::write(
            root.join(HELD_DOCUMENT),
            serde_json::to_vec(&input).unwrap(),
        )
        .unwrap();
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let earlier = editor.review(&editor.open()).unwrap();
        let before = rows(root);
        let test = format!(
            "{}::stopped_review_child",
            module_path!().split_once("::").unwrap().1
        );
        let signal = root.join(HELD_SIGNAL);
        for cut in Cut::BOTH {
            let _ = fs::remove_file(&signal);
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &test, "--nocapture"])
                .env(HELD_ROOT, root)
                .env(HELD_STOP, cut.name())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(60);
            while !signal.exists()
                && Instant::now() < deadline
                && child.try_wait().unwrap().is_none()
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(signal.exists(), "the save did not reach {}", cut.name());
            // The next read of the store undoes the stopped save.
            let read = readback(root, goal_id, &earlier.operation);
            assert_eq!(state(&read), "reviewed", "{}", cut.name());
            retained_photo::clear_leftovers(&reviews, root);
            assert!(rows(root) == before, "{}", cut.name());
        }
    });
}
