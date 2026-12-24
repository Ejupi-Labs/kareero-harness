use super::*;
use std::{
    io::{Write, stdin},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(12);
const READY: &[u8] = b"source evidence held";
const PROCEED: &[u8] = b"attempt source settlement";
const REFUSED: &[u8] = b"stale source evidence refused";
const COMMITTED: &[u8] = b"held source evidence committed";

#[derive(Clone, Copy)]
#[repr(u8)]
enum HeldResponse {
    Changed,
    Failure,
    ChangedWithEqualEvidence,
    WinningChange,
}

fn expect_signal(stream: &mut UnixStream, expected: &[u8]) {
    let mut actual = vec![0; expected.len()];
    stream
        .read_exact(&mut actual)
        .expect("source process signal");
    assert!(actual == expected, "unexpected source process signal");
}

struct EvidenceHolder {
    process: Child,
    stream: UnixStream,
}

impl EvidenceHolder {
    fn start(receipt: FollowReceipt, response: HeldResponse) -> Self {
        let (stream, child_stream) = UnixStream::pair().unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(TIMEOUT)).unwrap();
        let child_fd: OwnedFd = child_stream.into();
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = format!("{module}::hold_original_source_evidence");
        let process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &test,
                "--ignored",
                "--test-threads=1",
            ])
            .stdin(Stdio::from(child_fd))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start source evidence holder");
        let mut holder = Self { process, stream };
        holder.stream.write_all(receipt.goal.as_bytes()).unwrap();
        holder.stream.write_all(receipt.request.as_bytes()).unwrap();
        holder.stream.write_all(&[response as u8]).unwrap();
        expect_signal(&mut holder.stream, READY);
        holder
    }

    fn finish(mut self, signal: &[u8]) {
        self.stream.write_all(PROCEED).unwrap();
        expect_signal(&mut self.stream, signal);
        assert_eq!(self.stream.read(&mut [0]).unwrap(), 0);
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.process.try_wait().unwrap() {
                assert_eq!(status.code(), Some(0), "source evidence holder failed");
                return;
            }
            assert!(
                Instant::now() < deadline,
                "source evidence holder did not exit"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for EvidenceHolder {
    fn drop(&mut self) {
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

fn receive_id(stream: &mut UnixStream) -> Uuid {
    let mut bytes = [0; 16];
    stream.read_exact(&mut bytes).unwrap();
    let id = Uuid::from_bytes(bytes);
    assert!(!id.is_nil());
    id
}

fn existing_fixture(
    location: PathBuf,
    config: PathBuf,
    goal: Uuid,
    request: Uuid,
) -> OriginalSourceFixture {
    let initial = start_frame(&config, &location);
    let mut original = input(&initial, goal);
    original.request = request;
    let original = original.freeze().unwrap();
    let receipt = write_company_follow(
        &config,
        &location,
        &original,
        &|selection, goal| held(&original, selection, goal),
        |_, _, _| panic!("the evidence holder cannot create a Follow"),
        |rows, ready| follow::confirm(rows, ready, &original),
    )
    .unwrap();
    assert_eq!(receipt.outcome, FollowOutcome::Saved);
    let (_, log) = original_bytes(&config);
    let separator = b"kareero-company-lifecycle-v1\n";
    let offset = log
        .windows(separator.len())
        .position(|window| window == separator)
        .unwrap();
    let pair = pair_location(&config, &location, &initial, &frames(&log, &log[..offset]));
    OriginalSourceFixture {
        config,
        location,
        pair,
        initial,
        original,
        receipt,
    }
}

fn updated_page(detail: &CompanyDetail, excerpt: &str, digest: u8) -> ReviewedObservation {
    let mut page = detail.current.clone();
    page.excerpt = excerpt.into();
    page.source_body_digest = [digest; 32];
    page.observed_at += 60;
    page.channel = None;
    page
}

fn child_page(detail: &CompanyDetail) -> ReviewedObservation {
    updated_page(detail, "The official page describes the evening workshops.", 0x31)
}

#[test]
#[ignore = "private process for the isolated original source test"]
fn hold_original_source_evidence() {
    let (location, config) = isolated_application_paths().expect("isolated account required");
    let mut stream = UnixStream::from(stdin().as_fd().try_clone_to_owned().unwrap());
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    let goal = receive_id(&mut stream);
    let request = receive_id(&mut stream);
    let mut response = [0];
    stream.read_exact(&mut response).unwrap();
    let fixture = existing_fixture(location, config, goal, request);
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    let (company, original) = fixture.read(&fixture.original, fixture.receipt);
    assert!(watch.current(), "the initial evidence read must be passive");
    let changed = || SourceCheckResponse::Page(child_page(&original));
    let wins = response[0] == HeldResponse::WinningChange as u8;
    let (response, require_witness) = match response[0] {
        value if value == HeldResponse::Changed as u8 || wins => (changed(), false),
        value if value == HeldResponse::Failure as u8 => (SourceCheckResponse::Unavailable, false),
        value if value == HeldResponse::ChangedWithEqualEvidence as u8 => (changed(), true),
        _ => panic!("unexpected source process response"),
    };
    stream.write_all(READY).unwrap();
    expect_signal(&mut stream, PROCEED);

    let witness_refused = Cell::new(false);
    let result = fixture.apply(&company, &original.expected, response, &|cut| {
        let current = watch.at(cut);
        witness_refused.set(witness_refused.get() || !current);
        current
    });
    if wins {
        assert_eq!(result.unwrap(), CompanyCheckStatus::Changed);
        assert_eq!(watch.admissions.get(), 1);
        stream.write_all(COMMITTED).unwrap();
        return;
    }
    assert!(result.is_err(), "stale evidence reached settlement");
    assert_eq!(watch.admissions.get(), 0);
    if require_witness {
        assert!(
            witness_refused.get(),
            "equal saved evidence must reach the file witness"
        );
    }
    stream.write_all(REFUSED).unwrap();
}

fn settle(
    fixture: &OriginalSourceFixture,
    response: SourceCheckResponse,
    expected: CompanyCheckStatus,
) {
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    let (company, detail) = fixture.read(&fixture.original, fixture.receipt);
    let before = fixture.store();
    assert_eq!(
        fixture
            .apply(&company, &detail.expected, response, &|cut| watch.at(cut))
            .unwrap(),
        expected
    );
    assert_eq!(watch.admissions.get(), 1);
    assert!(fixture.store()[0] != before[0], "the winner must durably write");
}

fn require_refusal(fixture: &OriginalSourceFixture, holder: EvidenceHolder) -> CompanyDetail {
    let before = fixture.store();
    let (_, winning_detail) = fixture.read(&fixture.original, fixture.receipt);
    holder.finish(REFUSED);
    assert!(
        fixture.store() == before,
        "the refused process changed the original pair"
    );
    assert!(fixture.read(&fixture.original, fixture.receipt).1 == winning_detail);
    winning_detail
}

#[test]
fn source_check_rejects_stale_evidence_held_by_another_process() {
    let Some(fixture) = OriginalSourceFixture::install() else {
        return;
    };
    let other = input(&fixture.initial, goal(&fixture.location))
        .freeze()
        .unwrap();
    let other_receipt = submit_follow(&fixture.config, &fixture.location, &other).unwrap();
    assert_eq!(fixture.receipt.company, other_receipt.company);
    assert_ne!(fixture.receipt.association, other_receipt.association);
    let (_, other_before) = fixture.read(&other, other_receipt);
    let account_before = original_bytes(&fixture.config);
    let (_, original) = fixture.read(&fixture.original, fixture.receipt);

    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::Changed);
    settle(
        &fixture,
        SourceCheckResponse::Unavailable,
        CompanyCheckStatus::Unavailable,
    );
    let failed = require_refusal(&fixture, holder);
    assert_eq!(failed.check_status, CompanyCheckStatus::Unavailable);
    assert!(failed.current == original.current && failed.history.is_empty());

    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::Failure);
    let revised = updated_page(
        &failed,
        "The original official page now explains the workshop programme.",
        0x32,
    );
    settle(
        &fixture,
        SourceCheckResponse::Page(revised.clone()),
        CompanyCheckStatus::Changed,
    );
    let changed = require_refusal(&fixture, holder);
    assert_eq!(changed.check_status, CompanyCheckStatus::Changed);
    assert!(changed.current == revised);
    assert_eq!(changed.history.len(), 1);
    assert_eq!(changed.history[0].id(), fixture.receipt.observation);
    assert!(changed.history[0].observation() == &original.current);

    let unchanged = || SourceCheckResponse::Page(revised.clone());
    settle(&fixture, unchanged(), CompanyCheckStatus::Unchanged);
    let (_, earlier) = fixture.read(&fixture.original, fixture.receipt);
    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::ChangedWithEqualEvidence);
    settle(&fixture, unchanged(), CompanyCheckStatus::Unchanged);
    assert!(require_refusal(&fixture, holder) == earlier);

    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::ChangedWithEqualEvidence);
    settle(
        &fixture,
        SourceCheckResponse::WrongPublisher,
        CompanyCheckStatus::WrongPublisher,
    );
    settle(&fixture, unchanged(), CompanyCheckStatus::Unchanged);
    let restored = require_refusal(&fixture, holder);
    assert!(restored == earlier);
    assert_eq!(restored.reason, REASON);
    assert!(restored.original == original.original && restored.history == changed.history);
    assert!(fixture.read(&other, other_receipt).1 == other_before);
    assert_eq!(original_bytes(&fixture.config), account_before);

    let database = rusqlite::Connection::open_with_flags(
        fixture.pair.join("followed-companies.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let totals: (u32, u32, u32, u32) = database
        .query_row(
            "SELECT (SELECT count(*) FROM followed_company_identities),
                (SELECT count(*) FROM followed_company_follows),
                (SELECT count(*) FROM followed_company_observations),
                (SELECT count(*) FROM followed_company_follow_outcomes)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(totals, (1, 2, 3, 2));
    database.close().unwrap();
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK source_check_rejects_stale_evidence_held_by_another_process"
    );
}

#[test]
fn first_source_check_can_commit_before_a_later_check() {
    let Some(fixture) = OriginalSourceFixture::install() else {
        return;
    };
    let account_before = original_bytes(&fixture.config);

    // The parent claims its evidence first. The child holds a later,
    // different candidate before the original invitation is withdrawn.
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    let (company, original) = fixture.read(&fixture.original, fixture.receipt);
    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::Changed);
    let mut withdrawn = original.current.clone();
    assert!(withdrawn.channel.take().is_some());
    assert_eq!(
        fixture
            .apply(
                &company,
                &original.expected,
                SourceCheckResponse::Page(withdrawn.clone()),
                &|cut| watch.at(cut),
            )
            .unwrap(),
        CompanyCheckStatus::Changed
    );
    assert_eq!(watch.admissions.get(), 1);
    let first = require_refusal(&fixture, holder);
    assert_eq!(first.check_status, CompanyCheckStatus::Changed);
    assert!(first.current == withdrawn && first.original == original.original);
    assert_eq!(first.history.len(), 1);
    assert!(first.history[0].observation() == &original.current);

    // Reverse the process roles. The child claims first and commits its own
    // revision while the parent holds a different candidate from that view.
    let holder = EvidenceHolder::start(fixture.receipt, HeldResponse::WinningChange);
    let watch = BeforeSourceEffect::observe(&fixture.pair);
    let (company, later) = fixture.read(&fixture.original, fixture.receipt);
    assert!(later == first);
    let losing_page = updated_page(
        &later,
        "The official page describes the weekend workshops.",
        0x34,
    );
    let winning_page = child_page(&later);
    assert!(losing_page != winning_page);
    let before = fixture.store();
    holder.finish(COMMITTED);
    let after = fixture.store();
    assert!(after[0] != before[0]);
    assert!(
        fixture
            .apply(
                &company,
                &later.expected,
                SourceCheckResponse::Page(losing_page),
                &|cut| watch.at(cut),
            )
            .is_err()
    );
    assert_eq!(watch.admissions.get(), 0);
    assert!(fixture.store() == after);
    let (_, second) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(second.check_status, CompanyCheckStatus::Changed);
    assert_eq!(second.reason, REASON);
    assert!(second.original == original.original && second.current == winning_page);
    assert_eq!(second.history.len(), 2);
    assert!(
        second
            .history
            .iter()
            .any(|entry| entry.observation() == &withdrawn)
    );
    assert!(second.history.contains(&first.history[0]));
    assert_eq!(original_bytes(&fixture.config), account_before);
    println!("\nKAREERO_COMPANY_WRITE_CHECK first_source_check_can_commit_before_a_later_check");
}
