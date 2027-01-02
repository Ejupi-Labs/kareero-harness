//! The first save of the inbox, and the save of its first listing: each stop,
//! which a killed process makes, and each shape made by hand. Then the order of
//! a send and a browser check which separate processes carry.

use super::*;
use ordinary_store::pause::{self, Stop};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const ROOT: &str = "KAREERO_INBOX_STOP_ROOT";
const WAY: &str = "KAREERO_INBOX_STOP_WAY";
const STOP: &str = "KAREERO_INBOX_STOP_STOP";
const SIGNAL: &str = "KAREERO_INBOX_STOP_SIGNAL";
const MESSAGE: &str = "KAREERO_INBOX_STOP_MESSAGE";
const DELAY: &str = "KAREERO_INBOX_STOP_DELAY_MICROS";
/// The way of a process which is not held but starts at a common signal.
const AT_ONCE: &str = "AtOnce";
const FILE: &str = "browser-listings.sqlite3";

/// Which save the killed process is held in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// A new inbox under a temporary name, then a rename.
    Published,
    /// On a file system which cannot rename without replacing.
    InPlace,
    /// The save of the first listing into the new inbox.
    Listing,
}

fn stops() -> Vec<(Way, Stop)> {
    let inside = [
        Stop::Created,
        Stop::JournalUnsynced,
        Stop::JournalSynced,
        Stop::PagesWritten,
    ];
    Stop::ALL
        .map(|stop| (Way::Published, stop))
        .into_iter()
        .chain(inside.map(|stop| (Way::InPlace, stop)))
        .chain(inside[1..].iter().map(|stop| (Way::Listing, *stop)))
        .collect()
}

/// In the second process: serve one message of the browser and be held.
#[test]
fn first_save_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let signal = PathBuf::from(std::env::var_os(SIGNAL).unwrap());
    let way = std::env::var(WAY).unwrap();
    let stop = std::env::var(STOP).unwrap();
    let stop = Stop::ALL
        .into_iter()
        .find(|known| known.name() == stop)
        .unwrap();
    match way.as_str() {
        "Published" => pause::arm_stop(".browser-listings-init-*", stop, &signal),
        "InPlace" => {
            pause::refuse_exclusive_rename();
            pause::arm_stop(FILE, stop, &signal);
        }
        // The new inbox is made under another name, so the first save under
        // its own name is the one of the listing.
        "Listing" => pause::arm_stop(FILE, stop, &signal),
        AT_ONCE => {
            fs::write(&signal, b"ready").unwrap();
            let deadline = Instant::now() + Duration::from_secs(60);
            while !signal.with_extension("go").exists() {
                assert!(Instant::now() < deadline, "no common signal");
                std::thread::sleep(Duration::from_micros(100));
            }
            let delay = std::env::var(DELAY).unwrap().parse().unwrap();
            std::thread::sleep(Duration::from_micros(delay));
        }
        other => panic!("unknown way {other}"),
    }
    let message = std::env::var(MESSAGE).unwrap();
    serve_one(
        CHROME,
        CHROME,
        &Inbox::new(root),
        Cursor::new(frame(message.as_bytes())),
        fs::File::create(signal.with_file_name("reply")).unwrap(),
    )
    .unwrap();
}

/// A second process which serves one message of the browser.
struct Helper {
    child: Child,
    signals: TempDir,
}

impl Helper {
    fn start(root: &Path, way: &str, stop: Stop, message: &Value, delay_micros: u64) -> Self {
        let signals = tempdir().unwrap();
        let module = module_path!().split_once("::").unwrap().1;
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("{module}::first_save_child")])
            .env(ROOT, root)
            .env(WAY, way)
            .env(STOP, stop.name())
            .env(SIGNAL, signals.path().join("paused"))
            .env(MESSAGE, message.to_string())
            .env(DELAY, delay_micros.to_string())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Self { child, signals }
    }

    /// Whether it wrote its signal and is still there.
    fn waits(&mut self) -> bool {
        let signal = self.signals.path().join("paused");
        let deadline = Instant::now() + Duration::from_secs(60);
        while !signal.exists()
            && self.child.try_wait().unwrap().is_none()
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        signal.exists() && self.child.try_wait().unwrap().is_none()
    }

    fn go_on(&self) {
        fs::write(self.signals.path().join("paused.go"), b"").unwrap();
    }

    /// What it has written for the browser so far.
    fn written(&self) -> Vec<u8> {
        fs::read(self.signals.path().join("reply")).unwrap()
    }

    /// Wait for it to end and return its answer to the browser.
    fn answer(mut self) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "the helper did not end");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(status.success(), "the helper failed");
        serde_json::from_slice(&self.written()[4..]).unwrap()
    }
}

// A failed assertion leaves no held process behind.
impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A second process which serves `message` and is held at `stop`. It has given
/// the browser no reply.
fn held_save(root: &Path, way: Way, stop: Stop, message: &Value) -> Helper {
    let mut helper = Helper::start(root, &format!("{way:?}"), stop, message, 0);
    assert!(helper.waits(), "{way:?} was not held at {stop:?}");
    assert!(helper.written().is_empty(), "{way:?} at {stop:?}: replied");
    helper
}

/// Kill a second process at `stop`. It has given the browser no reply.
/// Returns the message it was serving.
fn kill_a_save(root: &Path, way: Way, stop: Stop) -> Value {
    let message = submit(&id(), &id(), listing());
    drop(held_save(root, way, stop, &message));
    message
}

/// Every file under the inbox's name with its bytes.
fn files(root: &Path) -> BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(FILE))
        .map(|entry| (entry.file_name(), fs::read(entry.path()).unwrap()))
        .collect()
}

/// A file which only its owner may read and write, as Kareero creates them.
fn private_file(path: &Path, bytes: &[u8]) {
    fs::write(path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

/// The inbox is empty without an error and nothing is written by looking; then
/// the next listing from the browser is saved and visible.
fn is_empty_and_takes_a_listing(root: &Path, at: &str) {
    let inbox = Inbox::new(root);
    let before = files(root);
    // Compared inside, so that a failure prints no stored listing.
    assert!(inbox.pending() == Ok(None), "{at}: not empty");
    assert!(inbox.for_goal(&id()) == Ok(Vec::new()), "{at}: linked");
    assert!(files(root) == before, "{at}: a look wrote");
    takes_a_listing(root, at);
}

fn takes_a_listing(root: &Path, at: &str) {
    let saved = run(&Inbox::new(root), &submit(&id(), &id(), listing()));
    assert_eq!(saved.outcome, Outcome::Committed, "{at}");
    let pending = Inbox::new(root).pending().unwrap();
    assert_eq!(
        pending.map(|item| item.commit_receipt_id),
        saved.commit_receipt_id,
        "{at}"
    );
}

#[test]
fn a_stopped_first_save_leaves_an_empty_inbox_which_takes_the_next_listing() {
    for (way, stop) in stops() {
        let at = format!("{way:?} at {stop:?}");
        let dir = tempdir().unwrap();
        kill_a_save(dir.path(), way, stop);
        if way == Way::Listing {
            // The stop left a store with a journal, which a start ends.
            Inbox::new(dir.path()).end_stopped_save();
        }
        is_empty_and_takes_a_listing(dir.path(), &at);
    }
}

#[test]
fn the_next_listing_ends_a_stopped_save_of_the_first_one_without_a_start() {
    for stop in [Stop::JournalSynced, Stop::PagesWritten] {
        let dir = tempdir().unwrap();
        kill_a_save(dir.path(), Way::Listing, stop);
        takes_a_listing(dir.path(), stop.name());
    }
}

#[test]
fn a_check_after_each_stopped_save_records_that_send_and_refuses_its_late_copy() {
    for (way, stop) in stops() {
        let at = format!("{way:?} at {stop:?}");
        let dir = tempdir().unwrap();
        let sent = kill_a_save(dir.path(), way, stop);
        let operation = sent["operationId"].as_str().unwrap();
        // No start ends the leftover first: the check does.
        let checked = run(&Inbox::new(dir.path()), &status(operation, DIGEST));
        let grant = not_saved(&checked, &at);
        let late = run(&Inbox::new(dir.path()), &sent);
        assert_eq!(late.outcome, Outcome::Unavailable, "{at}");
        assert!(Inbox::new(dir.path()).pending() == Ok(None), "{at}: saved");
        let retry = submit(operation, &grant, listing());
        let saved = run(&Inbox::new(dir.path()), &retry);
        assert_eq!(saved.outcome, Outcome::Committed, "{at}");
    }
}

#[test]
fn a_send_overtaken_by_a_check_before_it_reaches_the_inbox_saves_nothing() {
    for stop in [Stop::BeforePublication, Stop::Published] {
        let at = stop.name();
        let dir = tempdir().unwrap();
        let operation = id();
        let sent = submit(&operation, &id(), listing());
        let helper = held_save(dir.path(), Way::Published, stop, &sent);
        let checked = run(&Inbox::new(dir.path()), &status(&operation, DIGEST));
        let grant = not_saved(&checked, at);
        helper.go_on();
        assert_eq!(helper.answer()["outcome"], "UNAVAILABLE", "{at}");
        assert!(Inbox::new(dir.path()).pending() == Ok(None), "{at}: saved");
        let retry = submit(&operation, &grant, listing());
        let saved = run(&Inbox::new(dir.path()), &retry);
        assert_eq!(saved.outcome, Outcome::Committed, "{at}");
    }
}

#[test]
fn a_check_claims_nothing_while_a_send_is_inside_its_save() {
    // Before its first write to the journal a save holds nothing yet.
    let inside = stops()
        .into_iter()
        .filter(|(way, stop)| *way != Way::Published && *stop != Stop::Created);
    for (way, stop) in inside {
        let at = format!("{way:?} at {stop:?}");
        let dir = tempdir().unwrap();
        let operation = id();
        let sent = submit(&operation, &id(), listing());
        let helper = held_save(dir.path(), way, stop, &sent);
        let checked = run(&Inbox::new(dir.path()), &status(&operation, DIGEST));
        assert_eq!(checked.outcome, Outcome::Unavailable, "{at}");
        let slot = checked.current_slot.unwrap().state;
        assert_eq!(slot, SlotState::Unknown, "{at}");
        assert!(checked.retry_exchange_id.is_none(), "{at}");
        // Once that process is gone, the same question is settled.
        drop(helper);
        let settled = run(&Inbox::new(dir.path()), &status(&operation, DIGEST));
        not_saved(&settled, &at);
    }
}

#[test]
fn a_send_and_a_check_at_one_moment_never_say_not_saved_of_a_saved_listing() {
    let mut certified = 0;
    let mut committed = 0;
    for round in 0..126_u64 {
        let dir = tempdir().unwrap();
        // Every other round starts without an inbox, which both then create.
        if round % 2 == 1 {
            not_saved(&run(&Inbox::new(dir.path()), &status(&id(), DIGEST)), "new");
        }
        let operation = id();
        let sent = submit(&operation, &id(), listing());
        // One of the two starts up to 3 ms late, so that both orders happen.
        let late_by = (round / 2 % 21) as i64 * 300 - 3000;
        let delays = [late_by.max(0) as u64, (-late_by).max(0) as u64];
        let messages = [&sent, &status(&operation, DIGEST)];
        let mut helpers = [0, 1].map(|side| {
            let (message, delay) = (messages[side], delays[side]);
            Helper::start(dir.path(), AT_ONCE, Stop::Created, message, delay)
        });
        assert!(helpers.iter_mut().all(Helper::waits), "round {round}");
        helpers.iter().for_each(Helper::go_on);
        let [send, check] = helpers.map(Helper::answer);
        let saved = Inbox::new(dir.path()).pending().unwrap().is_some();
        let at = format!(
            "round {round}: send {}, check {}",
            send["outcome"], check["outcome"]
        );
        assert_eq!(send["outcome"] == "COMMITTED", saved, "{at}");
        match check["outcome"].as_str().unwrap() {
            "VERIFIED_EMPTY_NOT_COMMITTED" => {
                certified += 1;
                assert!(!saved, "{at}");
                let copy = run(&Inbox::new(dir.path()), &sent);
                assert_eq!(copy.outcome, Outcome::Unavailable, "{at}");
                assert!(Inbox::new(dir.path()).pending() == Ok(None), "{at}");
            }
            "RECORDED_FOR_THIS_SEND" => assert!(saved, "{at}"),
            "UNAVAILABLE" => (),
            _ => panic!("{at}"),
        }
        committed += u64::from(saved);
    }
    assert!(certified > 0, "no check came first");
    assert!(committed > 0, "no send came first");
}

#[test]
fn an_empty_file_made_by_hand_is_an_empty_inbox() {
    let dir = tempdir().unwrap();
    private_file(&dir.path().join(FILE), b"");
    let asked = run(&Inbox::new(dir.path()), &status(&id(), DIGEST));
    not_saved(&asked, "empty file");
    assert!(!fs::read(dir.path().join(FILE)).unwrap().is_empty());
    is_empty_and_takes_a_listing(dir.path(), "empty file");
}

#[test]
fn a_file_with_another_id_stays_refused_and_unchanged() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(FILE);
    private_file(&path, b"");
    Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA application_id=1; PRAGMA user_version=1; CREATE TABLE other(value)")
        .unwrap();
    let before = files(dir.path());
    let inbox = Inbox::new(dir.path());
    inbox.end_stopped_save();
    assert_eq!(inbox.pending(), Err(InboxError::Unavailable));
    let sent = run(&inbox, &submit(&id(), &id(), listing()));
    assert_eq!(sent.outcome, Outcome::Unavailable);
    assert!(files(dir.path()) == before);
}
