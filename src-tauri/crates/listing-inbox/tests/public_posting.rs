use listing_inbox::{Inbox, InboxError, Listing, Request, host::serve_one};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};
use tempfile::tempdir;
use uuid::Uuid;

const CHROME: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
const OTHER: &str = "chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/";
const FIREFOX: &str = "firefox-addon:listing-inbox@kareero.org";
const POSTING_ID: &str = "46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d";
const POSTING_URL: &str = "https://jobs.lever.co/linden-lab/46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d";
const LEVER_BYTES: &str = r#"{"employer":null,"excerpt":null,"observedAt":"2026-04-20T08:30:45.123Z","schemaVersion":2,"source":{"kind":"lever-posting","listingId":"46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d","origin":"https://jobs.lever.co","originalUrl":"https://jobs.lever.co/linden-lab/46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d"},"title":"Technicienne de laboratoire – Genève"}"#;
const LEVER_DIGEST: &str = "a3c5a45b90dd31379afe92b2d99553819cb9e5965fcef23638c7f30b6d6708a0";
const ODOO_DIGEST: &str = "77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e";

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn lever() -> Value {
    serde_json::from_str(LEVER_BYTES).unwrap()
}

fn odoo() -> Value {
    json!({
        "employer":null,"excerpt":"Synthetic vacancy for the local Kareero recruitment fixture.",
        "observedAt":"2026-11-30T12:00:00Z","schemaVersion":1,
        "source":{"kind":"odoo-recruitment","listingId":"1","origin":"http://127.0.0.1:18669",
            "originalUrl":"http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
        "title":"Kareero Fixture — Synthetic Research Associate"
    })
}

fn wire_digest(payload: &Value) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(payload).unwrap()))
}

fn submit(operation: &str, exchange: &str, payload: &Value) -> Value {
    json!({"version":1,"kind":"SUBMIT","operationId":operation,"exchangeId":exchange,
        "payloadSha256":wire_digest(payload),"payload":payload})
}

fn check(operation: &str, digest: &str) -> Value {
    json!({"version":1,"kind":"STATUS","exchangeId":id(),"operationId":operation,"payloadSha256":digest})
}

fn support() -> Value {
    json!({"version":1,"kind":"LISTING_SUPPORT","exchangeId":id()})
}

fn frame(bytes: &[u8]) -> Vec<u8> {
    [&(bytes.len() as u32).to_ne_bytes()[..], bytes].concat()
}

fn receive(inbox: &Inbox, origin: &str, message: &Value) -> Value {
    let mut output = Vec::new();
    serve_one(
        origin,
        origin,
        inbox,
        frame(message.to_string().as_bytes()).as_slice(),
        &mut output,
    )
    .unwrap();
    let (length, reply) = output.split_at(4);
    assert_eq!(
        u32::from_ne_bytes(length.try_into().unwrap()) as usize,
        reply.len()
    );
    serde_json::from_slice(reply).unwrap()
}

fn refused(inbox: &Inbox, origin: &str, paired_origin: &str, bytes: &[u8]) {
    let mut output = Vec::new();
    assert!(
        serve_one(
            origin,
            paired_origin,
            inbox,
            frame(bytes).as_slice(),
            &mut output
        )
        .is_err()
    );
    assert!(output.is_empty());
}

struct LostReply;

impl io::Write for LostReply {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn database(directory: &Path) -> Connection {
    Connection::open(directory.join("browser-listings.sqlite3")).unwrap()
}

fn version(directory: &Path) -> i64 {
    database(directory)
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

fn row_counts(directory: &Path) -> (i64, i64, i64) {
    database(directory)
        .query_row(
            "SELECT (SELECT count(*) FROM operations), (SELECT count(*) FROM listings),
                    (SELECT count(*) FROM exchanges)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

fn different_posting() -> Value {
    let mut payload = lever();
    payload["source"]["listingId"] = json!("69e4dbac-c7b2-48c0-a225-52e09cbaf655");
    payload["source"]["originalUrl"] =
        json!("https://jobs.lever.co/linden-lab/69e4dbac-c7b2-48c0-a225-52e09cbaf655");
    payload
}

fn assert_unavailable_without_grant(reply: &Value) {
    assert_eq!(reply["outcome"], "UNAVAILABLE");
    assert!(reply.get("commitReceiptId").is_none());
    assert!(reply.get("committedExchangeId").is_none());
    assert!(reply.get("retryExchangeId").is_none());
}

fn assert_not_saved(reply: &Value) {
    assert_eq!(reply["outcome"], "VERIFIED_EMPTY_NOT_COMMITTED");
    assert_eq!(reply["currentSlot"]["state"], "EMPTY");
    assert!(reply["retryExchangeId"].is_string());
    assert!(reply.get("commitReceiptId").is_none());
    assert!(reply.get("committedExchangeId").is_none());
}

#[test]
fn linked_expired_observations_recover_the_original_receipt_and_report_the_current_slot() {
    for payload in [odoo(), lever()] {
        let profile = tempdir().unwrap();
        let path = profile.path();
        let inbox = Inbox::new(path);
        let operation = id();
        let exchange = id();
        let goal = id();
        let digest = wire_digest(&payload);
        let message = submit(&operation, &exchange, &payload);
        let lost = serve_one(
            FIREFOX,
            FIREFOX,
            &inbox,
            frame(message.to_string().as_bytes()).as_slice(),
            LostReply,
        )
        .unwrap_err();
        assert_eq!(lost.kind(), io::ErrorKind::BrokenPipe);
        let original = inbox.pending().unwrap().unwrap();
        assert_eq!(original.operation_id, operation);
        assert_eq!(original.payload_sha256, digest);
        assert_eq!(
            original.payload.canonical_bytes().unwrap(),
            serde_json::to_vec(&payload).unwrap()
        );
        inbox
            .assign(&original.commit_receipt_id, &operation, &digest, &goal)
            .unwrap();
        database(path)
            .execute(
                "UPDATE operations SET first_seen=0 WHERE operation=?1",
                [&operation],
            )
            .unwrap();
        let original_record = |db: &Connection| {
            db.query_row(
                "SELECT o.digest,o.first_seen,o.retry_exchange,o.committed_exchange,o.receipt,l.payload,l.goal_id
                 FROM operations o JOIN listings l USING(receipt) WHERE o.operation=?1",
                [&operation],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Vec<u8>>(5)?,
                        row.get::<_, String>(6)?,
                    ))
                },
            )
            .unwrap()
        };
        let before = original_record(&database(path));
        assert_eq!(before.1, 0);
        assert!(before.2.is_none());
        drop(inbox);

        let reopened = Inbox::new(path);
        let counts = row_counts(path);
        let first = check(&operation, &digest);
        let empty = receive(&reopened, FIREFOX, &first);
        assert_eq!(empty["outcome"], "RECORDED_FOR_THIS_SEND");
        assert_eq!(empty["commitReceiptId"], original.commit_receipt_id);
        assert_eq!(empty["committedExchangeId"], exchange);
        assert_eq!(empty["currentSlot"]["state"], "EMPTY");
        assert!(empty["currentSlot"]["checkedAt"].is_string());
        assert!(empty.get("retryExchangeId").is_none());
        assert_eq!(row_counts(path), (counts.0, counts.1, counts.2 + 1));
        assert_unavailable_without_grant(&receive(&reopened, FIREFOX, &first));
        assert_unavailable_without_grant(&receive(&reopened, FIREFOX, &message));
        assert!(reopened.pending().unwrap().is_none());

        let new_operation = id();
        let next = receive(
            &reopened,
            FIREFOX,
            &submit(&new_operation, &id(), &different_posting()),
        );
        assert_eq!(next["outcome"], "COMMITTED");
        let pending = reopened.pending().unwrap().unwrap();
        assert_eq!(pending.operation_id, new_operation);
        let counts = row_counts(path);
        let other = receive(&reopened, FIREFOX, &check(&operation, &digest));
        assert_eq!(other["outcome"], "RECORDED_FOR_THIS_SEND");
        assert_eq!(other["commitReceiptId"], original.commit_receipt_id);
        assert_eq!(other["committedExchangeId"], exchange);
        assert_eq!(other["currentSlot"]["state"], "OTHER");
        assert!(other["currentSlot"]["checkedAt"].is_string());
        assert!(other.get("retryExchangeId").is_none());
        assert_eq!(row_counts(path), (counts.0, counts.1, counts.2 + 1));
        assert_eq!(reopened.pending().unwrap().unwrap(), pending);
        assert_eq!(reopened.for_goal(&goal).unwrap(), vec![original]);
        assert_eq!(original_record(&database(path)), before);
    }
}

#[test]
fn an_old_status_certifies_unsaved_attempts_and_recovers_only_consistent_history() {
    for payload in [odoo(), lever()] {
        let profile = tempdir().unwrap();
        let path = profile.path();
        let inbox = Inbox::new(path);
        let operation = id();
        let exchange = id();
        let blocked_operation = id();
        let blocked_exchange = id();
        let goal = id();
        let digest = wire_digest(&payload);
        let saved = receive(&inbox, CHROME, &submit(&operation, &exchange, &payload));
        assert_eq!(saved["outcome"], "COMMITTED");
        let blocked = submit(&blocked_operation, &blocked_exchange, &payload);
        assert_eq!(
            receive(&inbox, CHROME, &blocked)["outcome"],
            "IDENTICAL_ALREADY_WAITING"
        );
        inbox
            .assign(
                saved["commitReceiptId"].as_str().unwrap(),
                &operation,
                &digest,
                &goal,
            )
            .unwrap();
        let db = database(path);
        db.execute("UPDATE operations SET first_seen=0", [])
            .unwrap();

        // Another browser's question about the same number is a different attempt.
        for (origin, asked) in [
            (CHROME, blocked_operation.clone()),
            (CHROME, id()),
            (OTHER, operation.clone()),
        ] {
            assert_not_saved(&receive(&inbox, origin, &check(&asked, &digest)));
        }
        for reply in [
            receive(&inbox, CHROME, &blocked),
            receive(&inbox, CHROME, &check(&operation, &"0".repeat(64))),
        ] {
            assert_unavailable_without_grant(&reply);
        }
        assert!(inbox.pending().unwrap().is_none());
        db.execute(
            "UPDATE operations SET first_seen=?1 WHERE operation=?2",
            params![i64::MAX, operation],
        )
        .unwrap();
        // The clock now stands before the save of this linked listing.
        let early = receive(&inbox, CHROME, &check(&operation, &digest));
        assert_eq!(early["outcome"], "RECORDED_FOR_THIS_SEND");
        assert_eq!(early["commitReceiptId"], saved["commitReceiptId"]);
        assert_eq!(early["committedExchangeId"], exchange);
        assert_eq!(early["currentSlot"]["state"], "EMPTY");
        assert!(early.get("retryExchangeId").is_none());
        db.execute(
            "UPDATE operations SET first_seen=0 WHERE operation=?1",
            [&operation],
        )
        .unwrap();

        // A busy writer cannot establish a current slot or extend the historical fallback.
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        let busy = receive(&inbox, CHROME, &check(&operation, &digest));
        assert_unavailable_without_grant(&busy);
        assert_eq!(busy["currentSlot"]["state"], "UNKNOWN");
        assert!(busy["currentSlot"]["checkedAt"].is_null());
        db.execute_batch("ROLLBACK").unwrap();

        db.execute("UPDATE listings SET goal_id='invalid-goal'", [])
            .unwrap();
        assert_unavailable_without_grant(&receive(&inbox, CHROME, &check(&operation, &digest)));
        db.execute("UPDATE listings SET goal_id=?1", [&goal])
            .unwrap();
        db.execute("DELETE FROM exchanges WHERE exchange=?1", [&exchange])
            .unwrap();
        assert_unavailable_without_grant(&receive(&inbox, CHROME, &check(&operation, &digest)));
        db.execute(
            "INSERT INTO exchanges VALUES(?1,?2,?3,'SUBMIT')",
            params![exchange, CHROME, operation],
        )
        .unwrap();
        db.execute("DELETE FROM listings", []).unwrap();
        assert_unavailable_without_grant(&receive(&inbox, CHROME, &check(&operation, &digest)));
    }
}

#[test]
fn public_posting_preserves_the_shared_canonical_bytes_and_full_identifier() {
    let payload: Listing = serde_json::from_str(LEVER_BYTES).unwrap();
    assert_eq!(payload.canonical_bytes().unwrap(), LEVER_BYTES.as_bytes());
    assert_eq!(payload.digest().unwrap(), LEVER_DIGEST);
    assert_eq!(payload.title, "Technicienne de laboratoire – Genève");
    assert_eq!(payload.source.listing_id, POSTING_ID);
    assert_eq!(payload.source.original_url, POSTING_URL);
    assert!(payload.employer.is_none() && payload.excerpt.is_none());
    assert_eq!(wire_digest(&lever()), LEVER_DIGEST);
    assert!(Request::decode(submit(&id(), &id(), &lever()).to_string().as_bytes()).is_ok());

    let distinct: Listing = serde_json::from_value(different_posting()).unwrap();
    assert_eq!(distinct.title, payload.title);
    assert_ne!(distinct.source.listing_id, payload.source.listing_id);
    assert_ne!(distinct.digest().unwrap(), LEVER_DIGEST);

    // Posting UUIDs have different rules from native operation UUIDs.
    for (site, posting, title, observed_at) in [
        (
            "A_B-0".to_owned(),
            "00000000-0000-0000-0000-000000000001",
            "😀".repeat(100),
            "0001-01-01T00:00:00.000Z",
        ),
        (
            "a".repeat(80),
            "4abcdef0-1234-5678-0123-22ff1234abcd",
            "Exact Case".to_owned(),
            "9999-12-31T23:59:59.999Z",
        ),
    ] {
        let mut valid = lever();
        valid["title"] = json!(title);
        valid["observedAt"] = json!(observed_at);
        valid["source"]["listingId"] = json!(posting);
        valid["source"]["originalUrl"] = json!(format!("https://jobs.lever.co/{site}/{posting}"));
        assert!(Request::decode(submit(&id(), &id(), &valid).to_string().as_bytes()).is_ok());
    }
}

#[test]
fn paired_capability_frame_is_closed_and_never_opens_storage() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("unopened");
    let inbox = Inbox::new(&path);
    let message = support();
    let expected = json!({"version":1,"kind":"LISTING_SUPPORT_RESULT","exchangeId":message["exchangeId"],
        "schemaVersion":2,"sourceKind":"lever-posting"});

    for origin in [OTHER, "chrome-extension://*/", "https://jobs.lever.co"] {
        refused(&inbox, origin, CHROME, message.to_string().as_bytes());
    }
    for (key, value) in [
        ("version", json!(2)),
        ("exchangeId", json!("46c6285e-c15b-4bdb-b7eb-9cf1f990bd9D")),
        ("exchangeId", json!("00000000-0000-0000-0000-000000000001")),
        ("operationId", json!(id())),
        ("payloadSha256", json!(LEVER_DIGEST)),
        ("payload", lever()),
        ("schemaVersion", json!(2)),
        ("sourceKind", json!("lever-posting")),
    ] {
        let mut invalid = message.clone();
        invalid[key] = value;
        refused(&inbox, CHROME, CHROME, invalid.to_string().as_bytes());
    }
    let duplicate = message
        .to_string()
        .replace("\"version\":1", "\"version\":1,\"version\":1");
    refused(&inbox, CHROME, CHROME, duplicate.as_bytes());
    assert!(!path.exists());
    assert_eq!(receive(&inbox, CHROME, &message), expected);
    assert_eq!(receive(&inbox, FIREFOX, &message), expected);
    assert!(!path.exists());

    fs::create_dir(&path).unwrap();
    let db = path.join("browser-listings.sqlite3");
    fs::write(&db, b"unreadable inbox").unwrap();
    assert_eq!(receive(&inbox, CHROME, &message), expected);
    assert_eq!(fs::read(&db).unwrap(), b"unreadable inbox");
    assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
}

#[test]
fn malformed_or_mixed_observations_never_reach_the_inbox() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("unopened");
    let inbox = Inbox::new(&path);
    let mut invalid = Vec::new();
    for (key, value) in [
        ("schemaVersion", json!(1)),
        ("schemaVersion", json!(2.0)),
        ("employer", json!("Synthetic employer")),
        ("excerpt", json!("Synthetic description")),
        ("title", json!("Line\nbreak")),
        ("title", json!("  Spaced")),
        ("title", json!("Double  space")),
        ("title", json!("Bad\u{200e}direction")),
        ("title", json!("Bad\u{061c}direction")),
        ("title", json!("Bad\u{202e}direction")),
        ("title", json!("Bad\u{2069}direction")),
        ("title", json!("With\u{feff}mark")),
        ("title", json!("😀".repeat(101))),
        ("title", json!("")),
        ("observedAt", json!("2026-02-29T08:30:45.123Z")),
        ("observedAt", json!("2026-01-01T00:00:60.000Z")),
        ("observedAt", json!("0000-01-01T00:00:00.000Z")),
        ("observedAt", json!("2026-04-20T08:30:45Z")),
        ("observedAt", json!("2026-04-20T08:30:45.1234Z")),
        ("observedAt", json!("2026-04-20T08:30:45.123+00:00")),
        ("unexpected", json!(false)),
    ] {
        let mut payload = lever();
        payload[key] = value;
        invalid.push(payload);
    }
    for key in [
        "employer",
        "excerpt",
        "title",
        "observedAt",
        "source",
        "schemaVersion",
    ] {
        let mut payload = lever();
        payload.as_object_mut().unwrap().remove(key);
        invalid.push(payload);
    }
    for (key, value) in [
        ("kind", json!("odoo-recruitment")),
        ("origin", json!("https://jobs.lever.co:443")),
        ("listingId", json!(POSTING_ID.to_uppercase())),
        ("listingId", json!("00000000-0000-0000-0000-000000000000")),
        ("extra", json!(false)),
        (
            "originalUrl",
            different_posting()["source"]["originalUrl"].clone(),
        ),
        ("originalUrl", json!(format!("{POSTING_URL}/apply"))),
        ("originalUrl", json!(format!("{POSTING_URL}?a=b"))),
        ("originalUrl", json!(format!("{POSTING_URL}#info"))),
        (
            "originalUrl",
            json!(format!("https://jobs.lever.co:443/linden-lab/{POSTING_ID}")),
        ),
        (
            "originalUrl",
            json!(format!(
                "https://jobs.lever.co.evil.example/linden-lab/{POSTING_ID}"
            )),
        ),
        (
            "originalUrl",
            json!(format!(
                "https://user@jobs.lever.co/linden-lab/{POSTING_ID}"
            )),
        ),
        (
            "originalUrl",
            json!(format!("https://jobs.lever.co/%6cinden-lab/{POSTING_ID}")),
        ),
        (
            "originalUrl",
            json!(format!("https://jobs.lever.co/linden-lab//{POSTING_ID}")),
        ),
        (
            "originalUrl",
            json!(format!("https://jobs.lever.co/_bad/{POSTING_ID}")),
        ),
        (
            "originalUrl",
            json!(format!(
                "https://jobs.lever.co/{}/{POSTING_ID}",
                "a".repeat(81)
            )),
        ),
    ] {
        let mut payload = lever();
        payload["source"][key] = value;
        invalid.push(payload);
    }
    let mut mixed = odoo();
    mixed["schemaVersion"] = json!(2);
    invalid.push(mixed);

    // A recomputed wire digest prevents hash mismatch from hiding invalid content checks.
    for payload in invalid {
        let message = submit(&id(), &id(), &payload).to_string();
        assert!(
            Request::decode(message.as_bytes()).is_err(),
            "accepted {payload}"
        );
        refused(&inbox, CHROME, CHROME, message.as_bytes());
    }
    let original = submit(&id(), &id(), &lever());
    for (old, new) in [
        (
            "\"schemaVersion\":2",
            "\"schemaVersion\":2,\"schemaVersion\":2",
        ),
        ("\"employer\":null", "\"employer\":null,\"employer\":null"),
        (
            "\"kind\":\"lever-posting\"",
            "\"kind\":\"lever-posting\",\"kind\":\"lever-posting\"",
        ),
        ("\"version\":1", "\"version\":1,\"version\":1"),
        ("Technicienne de laboratoire – Genève", "\\ud800"),
    ] {
        let raw = original.to_string().replace(old, new);
        refused(&inbox, CHROME, CHROME, raw.as_bytes());
    }
    let mut changed_site = original.clone();
    changed_site["payload"]["source"]["originalUrl"] =
        json!(format!("https://jobs.lever.co/Linden-lab/{POSTING_ID}"));
    refused(&inbox, CHROME, CHROME, changed_site.to_string().as_bytes());
    let mut wrong_digest = original;
    wrong_digest["payloadSha256"] = json!("0".repeat(64));
    refused(&inbox, CHROME, CHROME, wrong_digest.to_string().as_bytes());
    assert!(!path.exists());
}

#[test]
fn both_source_orders_share_one_slot_and_the_original_retry_grant() {
    for (first, second, before_version) in [(odoo(), lever(), 1), (lever(), odoo(), 2)] {
        let profile = tempdir().unwrap();
        let path = profile.path();
        let inbox = Inbox::new(path);
        let first_operation = id();
        let second_operation = id();
        let blocked_exchange = id();
        let first_digest = wire_digest(&first);
        let second_digest = wire_digest(&second);
        let saved = receive(&inbox, CHROME, &submit(&first_operation, &id(), &first));
        assert_eq!(saved["outcome"], "COMMITTED");
        assert_eq!(version(path), before_version);
        let file = path.join("browser-listings.sqlite3");
        let before_probe = fs::read(&file).unwrap();
        let probe = receive(&inbox, CHROME, &support());
        assert_eq!(probe["kind"], "LISTING_SUPPORT_RESULT");
        assert_eq!(fs::read(&file).unwrap(), before_probe);
        let blocked = receive(
            &inbox,
            CHROME,
            &submit(&second_operation, &blocked_exchange, &second),
        );
        assert_eq!(blocked["outcome"], "OCCUPIED_DIFFERENT");
        assert!(blocked.get("commitReceiptId").is_none());
        let checked = receive(&inbox, CHROME, &check(&second_operation, &second_digest));
        assert_eq!(checked["outcome"], "OCCUPIED_DIFFERENT");
        assert_eq!(checked["currentSlot"]["state"], "OTHER");
        assert!(checked.get("retryExchangeId").is_none());
        assert_eq!(version(path), before_version);
        let pending = Inbox::new(path).pending().unwrap().unwrap();
        assert_eq!(serde_json::to_value(&pending.payload).unwrap(), first);
        assert_eq!(pending.operation_id, first_operation);
        let goal = id();
        inbox
            .assign(
                &pending.commit_receipt_id,
                &first_operation,
                &first_digest,
                &goal,
            )
            .unwrap();
        let settled = receive(&inbox, CHROME, &check(&second_operation, &second_digest));
        assert_eq!(settled["outcome"], "VERIFIED_EMPTY_NOT_COMMITTED");
        let grant = settled["retryExchangeId"].as_str().unwrap();
        assert_eq!(version(path), before_version);
        assert_eq!(
            receive(
                &inbox,
                CHROME,
                &submit(&second_operation, &blocked_exchange, &second)
            )["outcome"],
            "UNAVAILABLE"
        );
        let accepted = receive(
            &Inbox::new(path),
            CHROME,
            &submit(&second_operation, grant, &second),
        );
        assert_eq!(accepted["outcome"], "COMMITTED");
        assert_eq!(accepted["committedExchangeId"], grant);
        assert_eq!(version(path), 2);
        assert_eq!(Inbox::new(path).for_goal(&goal).unwrap(), vec![pending]);
        assert_eq!(
            serde_json::to_value(Inbox::new(path).pending().unwrap().unwrap().payload).unwrap(),
            second
        );
        assert_eq!(row_counts(path).0, 2);
        assert_eq!(row_counts(path).1, 2);
    }
}

#[test]
fn cold_checks_and_assignment_preserve_the_exact_receipt_and_earlier_odoo_observation() {
    let profile = tempdir().unwrap();
    let path = profile.path();
    let old_operation = id();
    let old_exchange = id();
    let old_goal = id();
    let inbox = Inbox::new(path);
    let old = receive(
        &inbox,
        FIREFOX,
        &submit(&old_operation, &old_exchange, &odoo()),
    );
    assert_eq!(old["outcome"], "COMMITTED");
    assert_eq!(old["payloadSha256"], ODOO_DIGEST);
    let old_receipt = old["commitReceiptId"].as_str().unwrap();
    inbox
        .assign(old_receipt, &old_operation, ODOO_DIGEST, &old_goal)
        .unwrap();
    let old_saved = inbox.for_goal(&old_goal).unwrap();
    let old_record =
        |db: &Connection| {
            db.query_row(
            "SELECT o.digest, o.first_seen, o.committed_exchange, o.receipt, l.payload, l.goal_id
             FROM operations o JOIN listings l USING(receipt) WHERE o.operation=?1",
            [&old_operation],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?,
                row.get::<_, String>(3)?, row.get::<_, Vec<u8>>(4)?, row.get::<_, String>(5)?)),
        ).unwrap()
        };
    let before = old_record(&database(path));
    assert_eq!(before.4, serde_json::to_vec(&odoo()).unwrap());
    assert_eq!(version(path), 1);

    let operation = id();
    let original_exchange = id();
    // Break the framed response after the receiver has committed.
    let message = submit(&operation, &original_exchange, &lever());
    let response_error = serve_one(
        FIREFOX,
        FIREFOX,
        &inbox,
        frame(message.to_string().as_bytes()).as_slice(),
        LostReply,
    )
    .unwrap_err();
    assert_eq!(response_error.kind(), io::ErrorKind::BrokenPipe);
    drop(inbox);
    assert_eq!(version(path), 2);
    let competing_operation = id();
    let competing = receive(
        &Inbox::new(path),
        FIREFOX,
        &submit(&competing_operation, &id(), &different_posting()),
    );
    assert_eq!(competing["outcome"], "OCCUPIED_DIFFERENT");
    assert!(competing.get("commitReceiptId").is_none());
    let competing_check = receive(
        &Inbox::new(path),
        FIREFOX,
        &check(&competing_operation, &wire_digest(&different_posting())),
    );
    assert_eq!(competing_check["currentSlot"]["state"], "OTHER");
    assert!(competing_check.get("commitReceiptId").is_none());

    let reopened = Inbox::new(path);
    let pending = reopened.pending().unwrap().unwrap();
    assert_eq!(
        pending.payload.canonical_bytes().unwrap(),
        LEVER_BYTES.as_bytes()
    );
    assert_eq!(&pending.operation_id, &operation);
    assert_eq!(pending.payload_sha256, LEVER_DIGEST);
    let first_check = receive(&reopened, FIREFOX, &check(&operation, LEVER_DIGEST));
    assert_eq!(first_check["outcome"], "RECORDED_FOR_THIS_SEND");
    assert_eq!(first_check["commitReceiptId"], pending.commit_receipt_id);
    assert_eq!(first_check["committedExchangeId"], original_exchange);
    assert_eq!(first_check["currentSlot"]["state"], "MATCHING_CURRENT");
    let holder = database(path);
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let busy = receive(&reopened, FIREFOX, &check(&operation, LEVER_DIGEST));
    assert_eq!(busy["outcome"], "RECORDED_FOR_THIS_SEND");
    assert_eq!(busy["commitReceiptId"], pending.commit_receipt_id);
    assert_eq!(busy["currentSlot"]["state"], "UNKNOWN");
    assert!(busy["currentSlot"]["checkedAt"].is_null());
    holder.execute_batch("ROLLBACK").unwrap();
    drop(holder);
    let wrong = receive(&reopened, CHROME, &check(&operation, LEVER_DIGEST));
    assert!(wrong.get("commitReceiptId").is_none());
    let wrong = receive(&reopened, FIREFOX, &check(&operation, ODOO_DIGEST));
    assert_eq!(wrong["outcome"], "UNAVAILABLE");
    assert!(wrong.get("commitReceiptId").is_none());
    let goal = id();
    for (receipt, operation_id, digest) in [
        (old_receipt, operation.as_str(), LEVER_DIGEST),
        (
            pending.commit_receipt_id.as_str(),
            competing_operation.as_str(),
            LEVER_DIGEST,
        ),
        (
            pending.commit_receipt_id.as_str(),
            operation.as_str(),
            ODOO_DIGEST,
        ),
    ] {
        assert_eq!(
            reopened.assign(receipt, operation_id, digest, &goal),
            Err(InboxError::StaleItem)
        );
    }
    // The assignment commits; its caller closes before reading back the result.
    reopened
        .assign(&pending.commit_receipt_id, &operation, LEVER_DIGEST, &goal)
        .unwrap();
    drop(reopened);

    let reopened = Inbox::new(path);
    for _ in 0..2 {
        let checked = receive(&reopened, FIREFOX, &check(&operation, LEVER_DIGEST));
        assert_eq!(checked["outcome"], "RECORDED_FOR_THIS_SEND");
        assert_eq!(checked["commitReceiptId"], pending.commit_receipt_id);
        assert_eq!(checked["committedExchangeId"], original_exchange);
        assert_eq!(checked["currentSlot"]["state"], "EMPTY");
    }
    assert!(reopened.pending().unwrap().is_none());
    assert_eq!(reopened.for_goal(&goal).unwrap(), vec![pending.clone()]);
    assert_eq!(
        reopened
            .attached(&goal, &pending.commit_receipt_id, &operation, LEVER_DIGEST)
            .unwrap(),
        Some(pending.clone())
    );
    assert!(
        reopened
            .attached(
                &old_goal,
                &pending.commit_receipt_id,
                &operation,
                LEVER_DIGEST
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(
        reopened.assign(
            &pending.commit_receipt_id,
            &operation,
            LEVER_DIGEST,
            &old_goal
        ),
        Err(InboxError::StaleItem)
    );
    assert_eq!(reopened.for_goal(&old_goal).unwrap(), old_saved);
    assert_eq!(old_record(&database(path)), before);
    let original_check = receive(&reopened, FIREFOX, &check(&old_operation, ODOO_DIGEST));
    assert_eq!(original_check["commitReceiptId"], old_receipt);
    assert_eq!(original_check["committedExchangeId"], old_exchange);
    assert_eq!(row_counts(path).1, 2);
}

#[test]
fn failed_first_public_commit_rolls_back_version_and_every_new_record() {
    let profile = tempdir().unwrap();
    let path = profile.path();
    let inbox = Inbox::new(path);
    let old_operation = id();
    let old_goal = id();
    let saved = receive(&inbox, CHROME, &submit(&old_operation, &id(), &odoo()));
    let old_receipt = saved["commitReceiptId"].as_str().unwrap();
    inbox
        .assign(old_receipt, &old_operation, ODOO_DIGEST, &old_goal)
        .unwrap();
    let old_observation = inbox.for_goal(&old_goal).unwrap();
    let file = path.join("browser-listings.sqlite3");
    let before = fs::read(&file).unwrap();
    let before_counts = row_counts(path);

    // Hold a rollback-journal reader through the writer's commit attempt.
    let reader = database(path);
    reader.execute_batch("BEGIN").unwrap();
    let count: i64 = reader
        .query_row("SELECT count(*) FROM listings", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let operation = id();
    let attempted = receive(&inbox, CHROME, &submit(&operation, &id(), &lever()));
    assert!(matches!(
        attempted["outcome"].as_str(),
        Some("UNAVAILABLE" | "BUSY_REFUSED")
    ));
    assert!(attempted.get("commitReceiptId").is_none());
    reader.execute_batch("ROLLBACK").unwrap();
    drop(reader);

    assert_eq!(version(path), 1);
    assert_eq!(row_counts(path), before_counts);
    assert_eq!(fs::read(&file).unwrap(), before);
    assert!(Inbox::new(path).pending().unwrap().is_none());
    assert_eq!(
        Inbox::new(path).for_goal(&old_goal).unwrap(),
        old_observation
    );
    let unknown = receive(&Inbox::new(path), CHROME, &check(&operation, LEVER_DIGEST));
    assert_not_saved(&unknown);
    // The check adds its own record and two exchanges and changes nothing else.
    let after = (before_counts.0 + 1, before_counts.1, before_counts.2 + 2);
    assert_eq!(row_counts(path), after);
    assert_eq!(version(path), 1);
    assert_eq!(
        Inbox::new(path).for_goal(&old_goal).unwrap(),
        old_observation
    );
    let original = receive(
        &Inbox::new(path),
        CHROME,
        &check(&old_operation, ODOO_DIGEST),
    );
    assert_eq!(original["commitReceiptId"], old_receipt);
    assert_eq!(version(path), 1);
}

#[test]
fn a_newer_observation_in_an_older_store_and_an_unknown_store_version_are_refused() {
    let profile = tempdir().unwrap();
    let path = profile.path();
    let inbox = Inbox::new(path);
    let operation = id();
    let goal = id();
    let receipt = receive(&inbox, CHROME, &submit(&operation, &id(), &lever()))["commitReceiptId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(version(path), 2);
    let file = path.join("browser-listings.sqlite3");
    assert_eq!(fs::read(&file).unwrap()[60..64], 2i32.to_be_bytes());
    inbox
        .assign(&receipt, &operation, LEVER_DIGEST, &goal)
        .unwrap();

    // Exercise every receiver guard against hostile version stamping of a copy.
    // Version 1 cannot lawfully contain this exact schema-2 payload, even when linked.
    for unsupported in [1, 3] {
        let copy = tempdir().unwrap();
        let path = copy.path();
        let file = path.join("browser-listings.sqlite3");
        fs::copy(profile.path().join("browser-listings.sqlite3"), &file).unwrap();
        database(path)
            .pragma_update(None, "user_version", unsupported)
            .unwrap();
        let bytes = fs::read(&file).unwrap();
        let reopened = Inbox::new(path);
        assert_eq!(reopened.pending(), Err(InboxError::Unavailable));
        assert_eq!(reopened.for_goal(&goal), Err(InboxError::Unavailable));
        assert_eq!(
            reopened.attached(&goal, &receipt, &operation, LEVER_DIGEST),
            Err(InboxError::Unavailable)
        );
        assert_eq!(
            reopened.assign(&receipt, &operation, LEVER_DIGEST, &goal),
            Err(InboxError::Unavailable)
        );
        let checked = receive(&reopened, CHROME, &check(&operation, LEVER_DIGEST));
        assert_eq!(checked["outcome"], "UNAVAILABLE");
        assert!(checked.get("commitReceiptId").is_none());
        let submit_response = receive(&reopened, CHROME, &submit(&id(), &id(), &odoo()));
        assert_eq!(submit_response["outcome"], "UNAVAILABLE");
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }

    // The original compatible inbox remains usable and contains the original receipt.
    let db = database(path);
    let stored: Vec<u8> = db
        .query_row(
            "SELECT payload FROM listings WHERE receipt=?1",
            params![receipt],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, LEVER_BYTES.as_bytes());
    assert_eq!(version(path), 2);
}
