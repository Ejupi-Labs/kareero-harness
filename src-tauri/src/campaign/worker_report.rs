//! What a worker writes down for its person: holds of searches and found jobs, waiting
//! mail, a store it cannot read, and why it ended. No check which permits a search or a
//! send reads it, and a file which cannot be read counts as empty.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const FILE: &str = "campaign-worker-report.json";
/// A terminal worker holds a shared lock of this empty file while it runs.
const LOCK: &str = "campaign-worker.lock";
const VERSION: u8 = 1;
const MAX_BYTES: u64 = 64 * 1024;
/// More holds than this drop the one which ends first, which is then tried sooner.
const KEPT: usize = 64;

/// The wait after this many failures in a row: 1, 2, 4, 8, 16, 32, then 60 minutes.
pub(crate) fn growing_delay(failures: u64) -> i64 {
    (60_i64 << failures.clamp(1, 7).saturating_sub(1)).min(3600)
}

/// What one hold is about. Any change of the plan or its run settings names another
/// subject, so that the old hold no longer holds anything.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Subject {
    pub campaign: String,
    pub revision: i64,
    pub control_revision: i64,
    /// The search whose found jobs are held. Without one, the search of the plan is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
}

impl Subject {
    fn same_work(&self, other: &Self) -> bool {
        self.campaign == other.campaign && self.operation == other.operation
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Hold {
    #[serde(flatten)]
    pub subject: Subject,
    pub failures: u64,
    pub at: i64,
    pub until: i64,
    /// A search which may have reached the provider, whose answer was not confirmed saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answer_unsaved: bool,
}

/// The longest a hold lasts from its start, whatever the file says.
const LONGEST: i64 = 3600;

impl Hold {
    pub(super) fn ends(&self) -> i64 {
        self.until.min(self.at.saturating_add(LONGEST))
    }
}

/// Something which went wrong, and when it first did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Notice {
    pub reason: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    pub version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<Notice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<Notice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mail: Option<Notice>,
    #[serde(default)]
    pub holds: Vec<Hold>,
    /// The worker which wrote this holds the lock of a running worker.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lock: bool,
}

impl Report {
    /// A time before the hold was recorded means that the clock was corrected.
    pub(super) fn held(&self, subject: &Subject, at: i64) -> bool {
        self.holds
            .iter()
            .any(|hold| hold.subject == *subject && hold.at <= at && at < hold.ends())
    }

    fn fail(&mut self, subject: &Subject, at: i64, answer_unsaved: bool) {
        let failures = self
            .holds
            .iter()
            .find(|hold| hold.subject == *subject)
            .map_or(0, |hold| hold.failures)
            .saturating_add(1);
        self.holds.retain(|hold| !hold.subject.same_work(subject));
        while self.holds.len() >= KEPT {
            let first = self
                .holds
                .iter()
                .enumerate()
                .min_by_key(|(_, hold)| hold.ends())
                .map_or(0, |(index, _)| index);
            self.holds.remove(first);
        }
        self.holds.push(Hold {
            subject: subject.clone(),
            failures,
            at,
            until: at.saturating_add(growing_delay(failures)),
            answer_unsaved,
        });
    }

    fn succeed(&mut self, subject: &Subject) {
        self.holds.retain(|hold| !hold.subject.same_work(subject));
    }
}

/// What one step of a turn passes over, and how the subjects it met went.
pub(super) struct Passing<'a> {
    report: &'a Report,
    at: i64,
    pub failed: Vec<Subject>,
    pub succeeded: Vec<Subject>,
    /// What to hold if the search which was claimed fails.
    pub claimed: Option<Subject>,
}

impl<'a> Passing<'a> {
    pub(super) fn new(report: &'a Report, at: i64) -> Self {
        Self {
            report,
            at,
            failed: Vec::new(),
            succeeded: Vec::new(),
            claimed: None,
        }
    }

    pub(super) fn held(&self, subject: &Subject) -> bool {
        self.report.held(subject, self.at)
    }
}

/// The saved report, or an empty one when it cannot be used.
pub(super) fn read(root: &Path) -> Option<Report> {
    let path = root.join(FILE);
    if !fs::symlink_metadata(&path).is_ok_and(|found| found.is_file() && found.len() <= MAX_BYTES) {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    serde_json::from_slice::<Report>(&bytes)
        .ok()
        .filter(|report| report.version == VERSION)
}

/// Take the lock which says that a worker runs. Nothing is permitted or refused
/// by it, so a folder which gives none leaves the worker running.
pub(super) fn running_lock(root: &Path) -> Option<fs::File> {
    let path = root.join(LOCK);
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .or_else(|_| fs::File::open(&path))
        .ok()?;
    // A page which asks whether a worker runs holds it for a moment.
    for _ in 0..40 {
        if file.try_lock_shared().is_ok() {
            return Some(file);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    None
}

/// The saved report, and whether the worker which wrote it is known to have ended
/// without saving why.
pub(super) fn read_with_end(root: &Path) -> (Option<Report>, bool) {
    // Held while the report is read, so that no worker starts between the two.
    let free = fs::File::open(root.join(LOCK))
        .ok()
        .filter(|file| file.try_lock().is_ok());
    let report = read(root);
    let gone = free.is_some()
        && report
            .as_ref()
            .is_some_and(|report| report.lock && report.ended.is_none());
    (report, gone)
}

/// The report of the running worker, saved only when it changes.
pub(super) struct Keeper {
    root: PathBuf,
    saved: Option<Vec<u8>>,
    pub report: Report,
}

impl Keeper {
    pub(super) fn load(root: &Path) -> Self {
        let report = read(root).unwrap_or_else(|| Report {
            version: VERSION,
            ..Report::default()
        });
        Self {
            root: root.to_path_buf(),
            saved: serde_json::to_vec(&report).ok(),
            report,
        }
    }

    /// A new start drops what the earlier worker said of itself and keeps its holds.
    pub(super) fn start(root: &Path, at: i64) -> Self {
        let mut keeper = Self::load(root);
        keeper.report.started_at = Some(at);
        keeper.report.ended = None;
        keeper.report.store = None;
        keeper.report.mail = None;
        keeper.save();
        keeper
    }

    pub(super) fn keeps_lock(&mut self, keeps: bool) {
        self.report.lock = keeps;
        self.save();
    }

    pub(super) fn fail(&mut self, subject: &Subject, at: i64) {
        self.report.fail(subject, at, false);
        self.save();
    }

    pub(super) fn answer_unsaved(&mut self, subject: &Subject, at: i64) {
        self.report.fail(subject, at, true);
        self.save();
    }

    pub(super) fn succeed(&mut self, subject: &Subject) {
        self.report.succeed(subject);
        self.save();
    }

    /// The store which cannot be read, dated from the first turn which met it.
    pub(super) fn store(&mut self, reason: Option<&str>, at: i64) {
        keep(&mut self.report.store, reason, at);
        self.save();
    }

    pub(super) fn mail(&mut self, reason: Option<&str>, at: i64) {
        keep(&mut self.report.mail, reason, at);
        self.save();
    }

    pub(super) fn ended(&mut self, reason: &str, at: i64) {
        self.report.ended = Some(Notice {
            reason: reason.into(),
            at,
        });
        self.save();
    }

    /// A report which cannot be saved is saved with its next change.
    fn save(&mut self) {
        let Ok(bytes) = serde_json::to_vec(&self.report) else {
            return;
        };
        if self.saved.as_ref() == Some(&bytes) {
            return;
        }
        let written = tempfile::Builder::new()
            .prefix(".worker-report-")
            .tempfile_in(&self.root)
            .and_then(|mut file| {
                file.write_all(&bytes)?;
                file.persist(self.root.join(FILE))
                    .map_err(|error| error.error)
            });
        if written.is_ok() {
            self.saved = Some(bytes);
        }
    }
}

fn keep(notice: &mut Option<Notice>, reason: Option<&str>, at: i64) {
    match reason {
        None => *notice = None,
        Some(reason) if notice.as_ref().is_some_and(|kept| kept.reason == reason) => (),
        Some(reason) => {
            *notice = Some(Notice {
                reason: reason.into(),
                at,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(campaign: &str, control_revision: i64) -> Subject {
        Subject {
            campaign: campaign.into(),
            revision: 1,
            control_revision,
            operation: None,
        }
    }

    #[test]
    fn a_hold_grows_survives_a_restart_and_ends_by_delay_success_or_change() {
        let dir = tempfile::tempdir().unwrap();
        let held = subject("one", 1);
        let mut keeper = Keeper::start(dir.path(), 100);
        keeper.fail(&held, 1000);
        keeper.fail(&held, 1060);
        let mut keeper = Keeper::start(dir.path(), 2000);
        assert!(keeper.report.held(&held, 1179));
        assert!(!keeper.report.held(&held, 1180));
        // The clock was set back behind the hold.
        assert!(!keeper.report.held(&held, 1059));
        assert!(!keeper.report.held(&subject("one", 2), 1100));
        for _ in 0..8 {
            keeper.fail(&held, 3000);
        }
        assert_eq!(keeper.report.holds[0].until - 3000, 3600);
        keeper.succeed(&held);
        keeper.fail(&held, 4000);
        assert_eq!(keeper.report.holds[0].failures, 1);
        assert_eq!(keeper.report.holds[0].until, 4060);
        // A change of the run settings starts again, and no older hold stays.
        keeper.fail(&subject("one", 2), 4000);
        assert_eq!(keeper.report.holds.len(), 1);
        assert_eq!(read(dir.path()).unwrap().holds.len(), 1);
    }

    #[test]
    fn a_hold_read_from_the_file_lasts_at_most_an_hour() {
        let dir = tempfile::tempdir().unwrap();
        let file = format!(
            r#"{{"version":1,"holds":[{{"campaign":"one","revision":1,"controlRevision":1,
                "failures":1,"at":100,"until":{}}}]}}"#,
            i64::MAX
        );
        fs::write(dir.path().join(FILE), file).unwrap();
        let report = read(dir.path()).unwrap();
        assert!(report.held(&subject("one", 1), 3699));
        assert!(!report.held(&subject("one", 1), 3700));
    }

    #[test]
    fn only_the_newest_holds_are_kept_and_an_unusable_file_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let mut keeper = Keeper::start(dir.path(), 100);
        for index in 0..=KEPT {
            keeper.fail(&subject(&index.to_string(), 0), 1000 + index as i64);
        }
        let saved = read(dir.path()).unwrap();
        assert_eq!(saved.holds.len(), KEPT);
        assert!(!saved.holds.iter().any(|hold| hold.subject.campaign == "0"));
        for content in ["not json", r#"{"version":2,"holds":[]}"#] {
            fs::write(dir.path().join(FILE), content).unwrap();
            assert!(read(dir.path()).is_none());
            assert!(Keeper::load(dir.path()).report.holds.is_empty());
        }
    }
}
