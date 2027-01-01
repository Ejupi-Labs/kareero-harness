//! Kill a second process inside the first save of an ordinary store.

use ordinary_store::pause::{self, Stop};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ROOT: &str = "KAREERO_FIRST_STOP_ROOT";
const WAY: &str = "KAREERO_FIRST_STOP_WAY";
const STOP: &str = "KAREERO_FIRST_STOP_STOP";
const SIGNAL: &str = "KAREERO_FIRST_STOP_SIGNAL";

/// How the killed process makes the first save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// As earlier versions did: an empty file under its own name, then the tables.
    Earlier,
    /// As [`Way::Earlier`], stopped in the save which followed the first one.
    EarlierSecondSave,
    /// A complete file under a temporary name, then a rename.
    Published,
    /// On a file system which cannot rename without replacing.
    InPlace,
    /// As [`Way::Published`], stopped in a later save of the new file: the one
    /// which follows this many others of those which put a first record into it.
    Record(usize),
}

impl Way {
    fn name(self) -> String {
        match self {
            Self::Earlier => "earlier".into(),
            Self::EarlierSecondSave => "earlier-second".into(),
            Self::Published => "published".into(),
            Self::InPlace => "in-place".into(),
            Self::Record(before) => format!("record-{before}"),
        }
    }
}

/// Every stop a first save can be left at.
pub(crate) fn first_save_stops() -> Vec<(Way, Stop)> {
    // The four which are inside a save into a file under its own name.
    let inside = [
        Stop::Created,
        Stop::JournalUnsynced,
        Stop::JournalSynced,
        Stop::PagesWritten,
    ];
    let named = [Way::Earlier, Way::InPlace]
        .into_iter()
        .flat_map(|way| inside.map(|stop| (way, stop)));
    named
        .chain(Stop::ALL.map(|stop| (Way::Published, stop)))
        .collect()
}

/// Every stop inside each of `saves` saves which put a first record into a new
/// store. A journal is held before its sync only in the first of them.
pub(crate) fn record_save_stops(saves: usize) -> Vec<(Way, Stop)> {
    (0..saves)
        .flat_map(|before| {
            [
                Stop::JournalUnsynced,
                Stop::JournalSynced,
                Stop::PagesWritten,
            ]
            .map(|stop| (Way::Record(before), stop))
        })
        .filter(|(way, stop)| *way == Way::Record(0) || *stop != Stop::JournalUnsynced)
        .collect()
}

/// Run the test `child` of the module `module` and kill it at `stop`.
pub(crate) fn kill_first_save(module: &str, root: &Path, way: Way, stop: Stop) {
    let signals = tempfile::tempdir().unwrap();
    let signal = signals.path().join("paused");
    let module = module.split_once("::").unwrap().1;
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::first_save_child")])
        .env(ROOT, root)
        .env(WAY, way.name())
        .env(STOP, stop.name())
        .env(SIGNAL, &signal)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !signal.exists() && child.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let reached = signal.exists() && child.try_wait().unwrap().is_none();
    let _ = child.kill();
    child.wait().unwrap();
    assert!(reached, "{way:?} was not held at {stop:?}");
}

/// In the second process: arm the stop its parent asked for and say how to save.
/// `leaf` is the store's file and `temporary` the start of its temporary name.
pub(crate) fn as_child(leaf: &str, temporary: &str) -> Option<(PathBuf, Way)> {
    let root = PathBuf::from(std::env::var_os(ROOT)?);
    let signal = PathBuf::from(std::env::var_os(SIGNAL).unwrap());
    let way = std::env::var(WAY).unwrap();
    let way = match way.strip_prefix("record-") {
        Some(before) => Way::Record(before.parse().unwrap()),
        None => [
            Way::Earlier,
            Way::EarlierSecondSave,
            Way::Published,
            Way::InPlace,
        ]
        .into_iter()
        .find(|known| known.name() == way)
        .unwrap(),
    };
    let stop = std::env::var(STOP).unwrap();
    let stop = Stop::ALL
        .into_iter()
        .find(|known| known.name() == stop)
        .unwrap();
    match way {
        Way::Earlier => pause::arm_stop(leaf, stop, &signal),
        Way::EarlierSecondSave => pause::arm_stop_after(1, leaf, stop, &signal),
        Way::Published => pause::arm_stop(&format!("{temporary}*"), stop, &signal),
        Way::InPlace => {
            pause::refuse_exclusive_rename();
            pause::arm_stop(leaf, stop, &signal);
        }
        // The temporary file has another name, so the first save under the
        // store's own name is the first one of the record.
        Way::Record(0) => pause::arm_stop(leaf, stop, &signal),
        Way::Record(before) => pause::arm_stop_after(before, leaf, stop, &signal),
    }
    Some((root, way))
}
