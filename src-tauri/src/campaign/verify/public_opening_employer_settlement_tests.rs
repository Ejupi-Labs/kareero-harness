use super::{publication_groups, tests};
use crate::campaign::{
    Error, FILE, open, stored, validate_campaign_store, verify,
    verify::{RouteOutcome, RouteRequest, State, producer_key},
};
use provider_connections::campaign_fixture::Receiver;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    process::Command,
    thread,
    time::Duration,
};
use uuid::Uuid;

const AT: i64 = 10;
const PAGE: &str = "https://careers.example.org/jobs/hardware-engineer";
const COLD_ROOT: &str = "KAREERO_VERIFIED_EMPLOYER_OPENING_FIXTURE_ROOT";

fn board(root: &Path) -> (Receiver, thread::JoinHandle<()>) {
    board_job(root, 42, PAGE, "Alder Works", "Hardware engineer")
}

pub(super) fn board_job(
    root: &Path,
    posting: u32,
    page: &str,
    publisher: &str,
    title: &str,
) -> (Receiver, thread::JoinHandle<()>) {
    board_job_with_content(
        root,
        posting,
        page,
        publisher,
        title,
        "<h2>Requirements</h2><p>Design mechanical parts.</p>",
    )
}

#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(in crate::campaign) fn board_mail_job(
    root: &Path,
    posting: u32,
    page: &str,
    publisher: &str,
    title: &str,
) -> (Receiver, thread::JoinHandle<()>) {
    board_job_with_content(
        root,
        posting,
        page,
        publisher,
        title,
        "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>",
    )
}

fn board_job_with_content(
    root: &Path,
    posting: u32,
    page: &str,
    publisher: &str,
    title: &str,
    content: &'static str,
) -> (Receiver, thread::JoinHandle<()>) {
    let page = page.to_owned();
    let publisher = publisher.to_owned();
    let title = title.to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let receiver = Receiver::configure(
        &root.join(format!("synthetic-provider-{posting}.sqlite3")),
        port,
    )
    .unwrap();
    let received = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(
            line,
            format!("GET /v1/boards/synthetic/jobs/{posting} HTTP/1.1\r\n")
        );
        loop {
            line.clear();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
        }
        drop(reader);
        let body = json!({
            "id": posting, "title": title, "company_name": publisher,
            "content": content, "absolute_url": page,
        })
        .to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len(),
        )
        .unwrap();
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    });
    (receiver, received)
}

fn original(root: &Path, operation: Uuid) -> (i64, String, String) {
    open(root, false)
        .unwrap()
        .unwrap()
        .query_row(
            "SELECT rowid,digest,receipt FROM requests WHERE id=?1",
            [producer_key(operation, 0)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
}

fn checked_page(root: &Path) -> (Option<String>, State) {
    let mut db = open(root, false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    validate_campaign_store(&tx).unwrap();
    let groups = publication_groups(&tx).unwrap();
    let positive = groups.values().flat_map(|group| &group.verified).next();
    (
        positive.and_then(|row| {
            row.employer_page
                .as_ref()
                .map(|page| page.company_url().to_owned())
        }),
        if positive.is_some() {
            State::Verified
        } else {
            State::Pending
        },
    )
}

#[test]
fn original_greenhouse_producer_retains_the_exact_reverse_page_through_cold_readback() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path();
    let goal = tests::goal(profile, "Synthetic employer proof");
    let input = || tests::unverified_public_attempt(profile, goal, "synthetic", 42, AT);
    tauri::async_runtime::block_on(async {
        let selected = input();
        let campaign = selected.campaign_id;
        let operation = selected.operation_id;
        let (receiver, received) = board(profile);
        let admitted = std::cell::RefCell::new(None);
        let reply = verify::execute(
            profile,
            selected,
            || AT,
            |request| {
                let admitted = &admitted;
                let receiver = &receiver;
                async move {
                    *admitted.borrow_mut() = Some(original(profile, operation));
                    let RouteRequest::Greenhouse(request) = request else {
                        panic!("unexpected adapter");
                    };
                    let (outcome, page) = receiver.verify_posting_with_page(request).await;
                    assert!(page.is_some());
                    RouteOutcome::GreenhouseWithPage(outcome, page.map(Box::new))
                }
            },
        )
        .await
        .unwrap();
        received.join().unwrap();
        let (rowid, digest, raw) = original(profile, operation);
        let (before_id, before_digest, before_raw) = admitted.into_inner().unwrap();
        assert_eq!((rowid, &digest), (before_id, &before_digest));
        let mut settled: Value = stored(&raw).unwrap();
        let retained = settled
            .as_object_mut()
            .unwrap()
            .remove("employerOpening")
            .unwrap();
        assert_eq!(settled, stored::<Value>(&before_raw).unwrap());
        assert_eq!(retained["companyUrl"], PAGE);

        assert_eq!(checked_page(profile).0.as_deref(), Some(PAGE));
        let reusable = stored(
            &json!({
                "version":1,"campaignId":campaign,"operationId":operation,
                "sourceUrl":provider_connections::campaign_fixture::SOURCE,
                "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"],
            })
            .to_string(),
        )
        .unwrap();
        let replay = verify::execute(
            profile,
            reusable,
            || AT,
            |_| -> std::future::Ready<RouteOutcome> {
                panic!("the original settlement replays without another source read")
            },
        )
        .await
        .unwrap();
        assert_eq!(replay, reply);
        assert_eq!(
            original(profile, operation),
            (rowid, digest.clone(), raw.clone())
        );
        assert!(reply.get("employerOpening").is_none());
        let before_cold = std::fs::read(profile.join(FILE)).unwrap();
        let selector = format!(
            "{}::a_fresh_campaign_reader_rejoins_the_retained_employer_page",
            module_path!().split_once("::").unwrap().1,
        );
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &selector, "--ignored", "--nocapture"])
            .env(COLD_ROOT, profile)
            .output()
            .unwrap();
        assert!(child.status.success());
        assert!(
            std::str::from_utf8(&child.stdout)
                .unwrap()
                .lines()
                .any(|line| line == "RETAINED_EMPLOYER_PAGE_CHECK")
        );
        assert_eq!(std::fs::read(profile.join(FILE)).unwrap(), before_cold);

        let mut db = open(profile, false).unwrap().unwrap();
        let tx = db.transaction().unwrap();
        let key = producer_key(operation, 0);
        let mut crossed = retained.clone();
        crossed["companyUrl"] = json!("https://careers.example.org/jobs/somewhere-else");
        for bad in [
            json!({"version": 1, "companyUrl": PAGE}),
            json!([PAGE]),
            Value::Null,
            crossed,
        ] {
            let mut altered = settled.clone();
            altered["employerOpening"] = bad;
            tx.execute(
                "UPDATE requests SET receipt=?2 WHERE id=?1",
                (&key, altered.to_string()),
            )
            .unwrap();
            assert!(
                verify::prove_historical_producer(&tx, &key, &digest, &altered.to_string())
                    .unwrap()
            );
            let groups = publication_groups(&tx).unwrap();
            let mut rows = groups.values().flat_map(|group| &group.verified);
            assert!(rows.next().unwrap().employer_page.is_none());
            assert!(rows.next().is_none());
        }
        let evidence: String = tx
            .query_row(
                "SELECT evidence FROM attempts WHERE id=?1",
                [operation.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        let mut changed: Value = stored(&evidence).unwrap();
        changed["postings"][0]["posting"]["contentSha256"] = json!("c".repeat(64));
        changed["postings"][0]["observation"]["contentSha256"] = json!("c".repeat(64));
        tx.execute("UPDATE requests SET receipt=?2 WHERE id=?1", (&key, &raw))
            .unwrap();
        tx.execute(
            "UPDATE attempts SET evidence=?2 WHERE id=?1",
            (operation.to_string(), changed.to_string()),
        )
        .unwrap();
        assert!(verify::prove_historical_producer(&tx, &key, &digest, &raw).unwrap());
        let groups = publication_groups(&tx).unwrap();
        let mut rows = groups.values().flat_map(|group| &group.verified);
        assert!(rows.next().unwrap().employer_page.is_none());
        assert!(rows.next().is_none());
        tx.execute(
            "UPDATE attempts SET evidence=?2 WHERE id=?1",
            (operation.to_string(), evidence),
        )
        .unwrap();
        tx.execute(
            "UPDATE requests SET receipt=?2 WHERE id=?1",
            (&key, &before_raw),
        )
        .unwrap();
        assert!(verify::prove_historical_producer(&tx, &key, &digest, &before_raw).unwrap());
        assert!(
            publication_groups(&tx)
                .unwrap()
                .values()
                .any(|group| !group.verified.is_empty())
        );
        tx.execute(
            "UPDATE requests SET receipt=?2 WHERE id=?1",
            (&key, format!("{raw}{}", " ".repeat(16 * 1024))),
        )
        .unwrap();
        assert!(matches!(
            publication_groups(&tx),
            Err(Error::StoreUnavailable)
        ));
        tx.execute(
            "UPDATE requests SET id=?2,receipt=?3 WHERE id=?1",
            (&key, producer_key(operation, 1), &raw),
        )
        .unwrap();
        assert!(
            publication_groups(&tx)
                .unwrap()
                .values()
                .all(|group| group.verified.is_empty())
        );
    });
}

#[test]
#[ignore = "the parent retains the synthetic Campaign profile for a new process"]
fn a_fresh_campaign_reader_rejoins_the_retained_employer_page() {
    let profile = std::env::var_os(COLD_ROOT).expect("marked synthetic Campaign profile");
    assert_eq!(checked_page(Path::new(&profile)).0.as_deref(), Some(PAGE));
    println!("RETAINED_EMPLOYER_PAGE_CHECK");
}

#[test]
fn a_changed_admitted_row_prevents_the_entire_greenhouse_settlement() {
    failed_settlement(false);
}

#[test]
fn a_failed_attempt_write_rolls_back_the_already_written_reverse_page() {
    failed_settlement(true);
}

fn failed_settlement(fail_late: bool) {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path();
    let goal = tests::goal(profile, "Synthetic employer proof");
    let input = tests::unverified_public_attempt(profile, goal, "synthetic", 42, AT);
    let operation = input.operation_id;
    let (receiver, received) = board(profile);
    let outcome = tauri::async_runtime::block_on(verify::execute(
        profile,
        input,
        || AT,
        |request| async move {
            let RouteRequest::Greenhouse(request) = request else {
                panic!("unexpected adapter");
            };
            let (outcome, page) = receiver.verify_posting_with_page(request).await;
            assert!(page.is_some());
            let db = open(profile, false).unwrap().unwrap();
            if fail_late {
                db.execute_batch(
                    "CREATE TRIGGER reject_test_settlement BEFORE UPDATE OF evidence ON attempts
                 BEGIN SELECT RAISE(ABORT, 'synthetic attempt settlement failure'); END",
                )
                .unwrap();
            } else {
                db.execute(
                    "UPDATE requests SET receipt=receipt || ' ' WHERE id=?1",
                    [producer_key(operation, 0)],
                )
                .unwrap();
            }
            RouteOutcome::GreenhouseWithPage(outcome, page.map(Box::new))
        },
    ));
    received.join().unwrap();
    assert_eq!(outcome, Err(Error::StoreUnavailable));
    if fail_late {
        rusqlite::Connection::open(profile.join(FILE))
            .unwrap()
            .execute_batch("DROP TRIGGER reject_test_settlement")
            .unwrap();
    }
    assert!(matches!(checked_page(profile), (None, State::Pending)));
    let raw_attempt: String = open(profile, false)
        .unwrap()
        .unwrap()
        .query_row(
            "SELECT evidence FROM attempts WHERE id=?1",
            [operation.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        stored::<Value>(&raw_attempt).unwrap()["postings"][0]["state"],
        "pending"
    );
    assert!(!original(profile, operation).2.contains("employerOpening"));
}

#[test]
fn an_unchanged_later_check_keeps_the_retained_employer_page() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path();
    let goal = tests::goal(profile, "Synthetic employer proof");
    let selected = tests::unverified_public_attempt(profile, goal, "synthetic", 42, AT);
    tauri::async_runtime::block_on(async {
        let (receiver, received) = board(profile);
        verify::execute(
            profile,
            selected,
            || AT,
            |request| {
                let receiver = &receiver;
                async move {
                    let RouteRequest::Greenhouse(request) = request else {
                        panic!("unexpected adapter");
                    };
                    let (outcome, page) = receiver.verify_posting_with_page(request).await;
                    RouteOutcome::GreenhouseWithPage(outcome, page.map(Box::new))
                }
            },
        )
        .await
        .unwrap();
        received.join().unwrap();
    });
    let identity = {
        let mut db = open(profile, false).unwrap().unwrap();
        let tx = db.transaction().unwrap();
        let groups = publication_groups(&tx).unwrap();
        let positive = groups.values().flat_map(|group| &group.verified).next();
        positive.unwrap().observation.identity.clone()
    };
    let check = |found| crate::campaign::source_check::save_answer(profile, &identity, AT, found);
    check(crate::campaign::source_check::Found::Unchanged);
    assert_eq!(checked_page(profile).0.as_deref(), Some(PAGE));
    // A withdrawn posting keeps its history and loses its employer page.
    check(crate::campaign::source_check::Found::Closed);
    assert_eq!(checked_page(profile).0, None);
}
