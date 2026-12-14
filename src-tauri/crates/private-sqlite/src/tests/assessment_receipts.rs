use super::*;
use rusqlite::params;
use uuid::Uuid;

const LIMIT: usize = 24 * 1024 * 1024;

fn requests() -> (StoreFixture, Connection) {
    let store = StoreFixture::new();
    let writer = Connection::open(store.path()).unwrap();
    writer.execute_batch(
        "CREATE TABLE requests (id TEXT PRIMARY KEY NOT NULL, digest TEXT NOT NULL, receipt TEXT NOT NULL) STRICT",
    ).unwrap();
    (store, writer)
}

fn receipt(goal: Uuid, label: &str) -> String {
    format!(
        r#"{{"kind":"vacancy_assessment","assessment":{{"binding":{{"goalId":"{goal}"}}}},"label":"{label}"}}"#
    )
}

fn add(writer: &Connection, id: Uuid, receipt: &str) -> i64 {
    writer
        .execute(
            "INSERT INTO requests VALUES (?1, 'fixture-digest', ?2)",
            params![id.to_string(), receipt],
        )
        .unwrap();
    writer.last_insert_rowid()
}

fn read(
    store: &StoreFixture,
    goal: Uuid,
    selected: Uuid,
) -> Result<Vec<AssessmentReceiptRow>, PrivateStoreUnavailable> {
    read_snapshot_with_campaign_assessments(
        store.store(),
        || true,
        |_, _, reader| reader.read(goal, selected),
    )
}

#[test]
fn excludes_newer_foreign_goal_and_other_kind_before_charging_receipt_payload() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let selected = Uuid::new_v4();
    let newer = Uuid::new_v4();
    add(
        &writer,
        Uuid::new_v4(),
        "bad JSON before the selected horizon",
    );
    let first = receipt(goal, "original application");
    let first_row = add(&writer, selected, &first);
    let oversized = "x".repeat(LIMIT + 1);
    add(
        &writer,
        Uuid::new_v4(),
        &receipt(Uuid::new_v4(), &oversized),
    );
    add(
        &writer,
        Uuid::new_v4(),
        &format!(r#"{{"kind":"approval_review","label":"{oversized}"}}"#),
    );
    let second = receipt(goal, "newer ineligible disposition belongs to the domain");
    let second_row = add(&writer, newer, &second);
    drop(writer);

    let rows = read(&store, goal, selected).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].row_id,
            rows[0].request_id.as_str(),
            rows[0].receipt.as_str()
        ),
        (second_row, newer.to_string().as_str(), second.as_str())
    );
    assert_eq!(
        (
            rows[1].row_id,
            rows[1].request_id.as_str(),
            rows[1].receipt.as_str()
        ),
        (first_row, selected.to_string().as_str(), first.as_str())
    );
}

#[test]
fn charges_the_exact_aggregate_byte_limit_for_multibyte_receipts() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let selected = Uuid::new_v4();
    let newer = Uuid::new_v4();
    let first = receipt(goal, "original é");
    add(&writer, selected, &first);
    let free = LIMIT - first.len() - receipt(goal, "").len();
    let label = "é".repeat(free / 2) + if free.is_multiple_of(2) { "" } else { "x" };
    let exact = receipt(goal, &label);
    add(&writer, newer, &exact);
    drop(writer);
    assert_eq!(
        read(&store, goal, selected)
            .unwrap()
            .iter()
            .map(|row| row.receipt.len())
            .sum::<usize>(),
        LIMIT
    );
    let writer = Connection::open(store.path()).unwrap();
    writer
        .execute(
            "UPDATE requests SET receipt = ?1 WHERE id = ?2",
            params![receipt(goal, &(label + "x")), newer.to_string()],
        )
        .unwrap();
    drop(writer);
    assert!(read(&store, goal, selected).is_err());
}

#[test]
fn requires_the_exact_selected_member_even_with_a_newer_matching_assessment() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let wrong_goal = Uuid::new_v4();
    let wrong_kind = Uuid::new_v4();
    add(&writer, wrong_goal, &receipt(Uuid::new_v4(), "namesake"));
    add(&writer, wrong_kind, r#"{"kind":"review"}"#);
    add(
        &writer,
        Uuid::new_v4(),
        &receipt(goal, "valid later assessment"),
    );
    drop(writer);
    assert!(read(&store, goal, wrong_goal).is_err());
    assert!(read(&store, goal, wrong_kind).is_err());
    assert!(read(&store, goal, Uuid::new_v4()).is_err());
}

#[test]
fn closes_ambiguous_selectors_and_restores_the_default_authorizer_on_error() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let selected = Uuid::new_v4();
    let later = Uuid::new_v4();
    add(&writer, selected, &receipt(goal, "original"));
    add(&writer, later, "bad JSON inside the selected horizon");
    drop(writer);

    read_snapshot_with_campaign_assessments(
        store.store(),
        || true,
        |db, _, reader| {
            let arbitrary_json = "SELECT json_extract('{\"a\":1}', '$.a')";
            assert!(db.prepare(arbitrary_json).is_err());
            assert!(reader.read(goal, selected).is_err());
            assert!(db.prepare(arbitrary_json).is_err());
            assert!(db.execute("DELETE FROM requests", []).is_err());
            assert!(db.prepare("ATTACH ':memory:' AS another").is_err());
            Ok::<(), PrivateStoreUnavailable>(())
        },
    )
    .unwrap();

    let writer = Connection::open(store.path()).unwrap();
    let ambiguous = format!(
        r#"{{"kind":"review","kind":"vacancy_assessment","assessment":{{"binding":{{"goalId":"{goal}"}}}}}}"#
    );
    writer
        .execute(
            "UPDATE requests SET receipt = ?1 WHERE id = ?2",
            params![ambiguous, later.to_string()],
        )
        .unwrap();
    assert!(read(&store, goal, selected).is_err());
    let ambiguous_goal = format!(
        r#"{{"kind":"vacancy_assessment","assessment":{{"binding":{{"goalId":"{}","goalId":"{goal}"}}}}}}"#,
        Uuid::new_v4()
    );
    writer
        .execute(
            "UPDATE requests SET receipt = ?1 WHERE id = ?2",
            params![ambiguous_goal, later.to_string()],
        )
        .unwrap();
    assert!(read(&store, goal, selected).is_err());
    writer
        .execute(
            "UPDATE requests SET receipt = ?1 WHERE id = ?2",
            params![receipt(goal, "now attributable"), later.to_string()],
        )
        .unwrap();
    drop(writer);
    read_snapshot_with_campaign_assessments(
        store.store(),
        || true,
        |db, _, reader| {
            assert_eq!(reader.read(goal, selected)?.len(), 2);
            assert!(db.prepare("SELECT json_extract('{}', '$.a')").is_err());
            Ok::<(), PrivateStoreUnavailable>(())
        },
    )
    .unwrap();
}

#[test]
fn rejects_a_malformed_applicable_request_id() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let selected = Uuid::new_v4();
    add(&writer, selected, &receipt(goal, "original"));
    writer
        .execute(
            "INSERT INTO requests VALUES (?1, 'fixture-digest', ?2)",
            params!["x".repeat(5000), receipt(goal, "later")],
        )
        .unwrap();
    drop(writer);
    assert!(read(&store, goal, selected).is_err());
}

#[test]
fn equal_looking_replacement_withholds_the_original_receipts() {
    let (store, writer) = requests();
    let goal = Uuid::new_v4();
    let selected = Uuid::new_v4();
    add(&writer, selected, &receipt(goal, "original"));
    drop(writer);
    let copy = store.path().with_extension("copy");
    let original = store.path().with_extension("original");
    fs::copy(store.path(), &copy).unwrap();
    let result = read_snapshot_with_campaign_assessments(
        store.store(),
        || true,
        |_, check, reader| {
            assert_eq!(reader.read(goal, selected)?.len(), 1);
            check()?;
            fs::rename(store.path(), &original).unwrap();
            fs::rename(&copy, store.path()).unwrap();
            assert!(check().is_err());
            Ok::<_, PrivateStoreUnavailable>(())
        },
    );
    assert_eq!(result, Err(PrivateStoreUnavailable));
}
