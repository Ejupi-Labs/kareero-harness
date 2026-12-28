use super::*;
use crate::SwissLocation;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const FIRST: &str = "/api/v1/jobs?q=software+engineer&limit=5&region=ZH&engagement=internship";
const SECOND: &str =
    "/api/v1/jobs?q=software+engineer&limit=5&region=ZH&engagement=internship&offset=7";

fn listing(id: &str) -> Value {
    json!({
        "id": id, "title": "Software engineer", "source_enabled": true,
        "location_class": "physical_ch", "employment_type": "Internship",
        "source_id": "example-board", "matched_posting_id": id,
        "source_url": "https://careers.example.org/opening",
        "matched_location": {"canton": "ZH", "basis": "observation",
            "source_id": "example-board", "source_job_id": id,
            "source_url": "https://careers.example.org/opening"}
    })
}

fn page(path: &str) -> Value {
    let (offset, next, date, rows) = match path {
        FIRST => (0, 7, "2026-10-10T10:00:00Z", vec![listing("A")]),
        SECOND => (
            7,
            14,
            "2026-10-10T11:00:00Z",
            vec![listing("A"), listing("B")],
        ),
        _ => panic!("unexpected fixture request"),
    };
    json!({"page_count": rows.len(), "count": null, "limit": 5, "offset": offset,
        "has_more": true, "next_offset": next, "snapshot_at": date,
        "query": "software engineer", "interpreted_terms": ["software", "engineer"],
        "query_truncated": false, "jobs": rows})
}

// A separate OS process records parsed HTTP requests. Checkpoints on the same
// listener bracket each completed operation and do not count as provider reads.
#[test]
#[ignore = "started by the native collection request test"]
fn count_panta_requests_in_a_separate_process() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    println!("\nreceiver={}", listener.local_addr().unwrap());
    std::io::stdout().flush().unwrap();
    let mut arrivals = Vec::new();
    for incoming in listener.incoming() {
        let mut connection = incoming.unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut request = BufReader::new(&connection);
        let mut line = String::new();
        request.read_line(&mut line).unwrap();
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        let ["GET", path, "HTTP/1.1"] = fields.as_slice() else {
            panic!("unexpected request");
        };
        let mut header = String::new();
        loop {
            header.clear();
            assert!(request.read_line(&mut header).unwrap() > 0);
            if header == "\r\n" {
                break;
            }
        }
        let finished = *path == "/fixture/finish";
        let body = if *path == "/fixture/check" || finished {
            json!(arrivals)
        } else {
            arrivals.push(path.to_string());
            page(path)
        }
        .to_string();
        write!(
            connection,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        if finished {
            break;
        }
    }
}

struct Receiver {
    process: Child,
    address: SocketAddr,
}

impl Receiver {
    fn start() -> Self {
        let module = module_path!().split_once("::").unwrap().1;
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                &format!("{module}::count_panta_requests_in_a_separate_process"),
                "--nocapture",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let address = BufReader::new(process.stdout.as_mut().unwrap())
            .lines()
            .map(|line| line.unwrap())
            .find_map(|line| line.strip_prefix("receiver=").map(str::to_owned))
            .expect("receiver did not publish its address")
            .parse()
            .unwrap();
        Self { process, address }
    }

    fn observed(&self, checkpoint: &str) -> Vec<String> {
        let timeout = Duration::from_secs(5);
        let mut socket = TcpStream::connect_timeout(&self.address, timeout).unwrap();
        socket.set_read_timeout(Some(timeout)).unwrap();
        write!(
            socket,
            "GET /fixture/{checkpoint} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.address
        )
        .unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn search() -> ReadOperation {
    let brief = ReviewedBrief::new(
        "software engineer",
        Some("ZH"),
        Some(SwissLocation::Physical),
        true,
    )
    .unwrap();
    ReadOperation::first(brief)
}

fn state(profile: &Path, consent: Uuid, brief: Uuid, original: &str) -> String {
    let db = Connection::open_with_flags(
        profile.join("swiss-listing-access/request-budget.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let (bound_brief, key, state): (String, Vec<u8>, String) = db
        .query_row(
            "SELECT brief, operation, state FROM attempts WHERE consent=?1",
            [consent.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(bound_brief, brief.to_string());
    assert_eq!(key.as_slice(), &Sha256::digest(original.as_bytes())[..]);
    state
}

async fn confirm(
    access: &PantaAccess,
    preview: ReadPreview,
    path: &str,
    profile: &Path,
    destination: SocketAddr,
    handoffs: Arc<AtomicUsize>,
) -> ReadReceipt {
    let consent = preview.consent_id;
    let brief = preview.brief_id;
    let expected = format!("https://withpanta.com{path}");
    assert_eq!(preview.url.as_str(), expected);
    let profile = profile.to_owned();
    access
        .confirm_with(
            consent,
            move |url| async move {
                assert_eq!(url.as_str(), expected);
                assert_eq!(state(&profile, consent, brief, &expected), "in_flight");
                handoffs.fetch_add(1, Ordering::SeqCst);
                transport::get_from_loopback_fixture(url, destination).await
            },
            OffsetDateTime::now_utc,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn reviewed_collection_pages_charge_the_original_brief_and_reach_the_receiver_once() {
    let temp = tempfile::tempdir().unwrap();
    let access = PantaAccess::for_review(temp.path()).unwrap();
    let mut receiver = Receiver::start();
    let handoffs = Arc::new(AtomicUsize::new(0));
    let operation = search();
    let brief = operation.brief;
    let dismissed = access.review(&operation, AttemptKind::Initial).unwrap();
    assert!(access.dismiss(dismissed.consent_id).unwrap());
    let first = access.review(&operation, AttemptKind::Initial).unwrap();
    assert!(receiver.observed("check").is_empty());
    assert_eq!(handoffs.load(Ordering::SeqCst), 0);
    #[cfg(any(target_os = "linux", windows))]
    assert!(!temp.path().join("swiss-listing-access").exists());
    let first = confirm(
        &access,
        first,
        FIRST,
        temp.path(),
        receiver.address,
        handoffs.clone(),
    )
    .await;
    assert_eq!(
        state(
            temp.path(),
            first.consent_id,
            brief,
            &format!("https://withpanta.com{FIRST}")
        ),
        "finished"
    );
    let Ok(ReadData::Page(first_page)) = first.outcome else {
        panic!("missing first page");
    };
    assert_eq!(first_page.page().leads[0].id(), "A");
    let second = access
        .review(&first_page.next().unwrap(), AttemptKind::Initial)
        .unwrap();
    assert_eq!(second.brief_id, brief);
    assert_eq!(receiver.observed("check"), [FIRST]);
    let second = confirm(
        &access,
        second,
        SECOND,
        temp.path(),
        receiver.address,
        handoffs.clone(),
    )
    .await;
    assert_eq!(
        state(
            temp.path(),
            second.consent_id,
            brief,
            &format!("https://withpanta.com{SECOND}")
        ),
        "finished"
    );
    let Ok(ReadData::Page(second_page)) = second.outcome else {
        panic!("missing next page");
    };
    assert_eq!(second_page.page().duplicates, 1);
    assert_eq!(second_page.page().leads.len(), 1);
    assert_eq!(second_page.page().leads[0].id(), "B");
    assert!(second_page.page().has_more());
    assert!(second_page.next().is_none());
    assert_eq!(receiver.observed("check"), [FIRST, SECOND]);
    assert_eq!(handoffs.load(Ordering::SeqCst), 2);

    drop(access);
    let access = PantaAccess::for_review(temp.path()).unwrap();
    let db = Connection::open_with_flags(
        crate::budget_file::path(temp.path()),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let cold_debits: (i64, i64, i64) = db.query_row(
        "SELECT count(*), count(DISTINCT operation), count(DISTINCT brief) FROM attempts WHERE state='finished'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).unwrap();
    assert_eq!(cold_debits, (2, 2, 1));
    drop(db);
    assert_eq!(receiver.observed("check"), [FIRST, SECOND]);
    assert_eq!(handoffs.load(Ordering::SeqCst), 2);

    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let refused_address = closed.local_addr().unwrap();
    drop(closed);
    let refused = access.review(&search(), AttemptKind::Initial).unwrap();
    let refused = confirm(
        &access,
        refused,
        FIRST,
        temp.path(),
        refused_address,
        handoffs.clone(),
    )
    .await;
    assert!(matches!(
        refused.outcome,
        Err(ReadFailure::TransportUnavailable)
    ));
    assert_eq!(
        state(
            temp.path(),
            refused.consent_id,
            refused.brief_id,
            &format!("https://withpanta.com{FIRST}")
        ),
        "retryable"
    );
    assert_eq!(handoffs.load(Ordering::SeqCst), 3);
    assert_eq!(receiver.observed("finish"), [FIRST, SECOND]);
    assert!(receiver.process.wait().unwrap().success());
    let db = Connection::open_with_flags(
        temp.path()
            .join("swiss-listing-access/request-budget.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let count: i64 = db
        .query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 3);
    eprintln!(
        "Observed 3 native transport invocations and 2 independently received requests; the refused connection remained charged."
    );
}
