use crate::{
    goal_search_store::{SearchStore, StoreError, StoreIdentity, now},
    goal_search_types::{FixtureInput, ListingObservation, Reason, SearchOutcome, StartInput},
};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct FixtureJob {
    directory: PathBuf,
    input: FixtureInput,
    #[cfg(test)]
    run_id: String,
}
/// This is the connector entry boundary: the witness is committed before the fixture is inspected.
pub(crate) fn enter(
    store: &SearchStore,
    input: &StartInput,
    directory: &Path,
    expected: StoreIdentity,
) -> Result<(FixtureJob, StoreIdentity), StoreError> {
    #[cfg(test)]
    record_test_entry(&input.run_id);
    let identity = store
        .enter_bound(input, expected)?
        .ok_or(StoreError::Unavailable)?;
    Ok((
        FixtureJob {
            directory: directory.to_owned(),
            input: input.fixture_input.clone(),
            #[cfg(test)]
            run_id: input.run_id.clone(),
        },
        identity,
    ))
}
fn open_manifest(path: &Path) -> Result<File, StoreError> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path).map_err(|_| StoreError::Unavailable)
}
#[cfg(unix)]
fn file_identity(file: &File) -> Result<(u64, u64), StoreError> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().map_err(|_| StoreError::Unavailable)?;
    if !metadata.file_type().is_file() || metadata.nlink() != 1 || metadata.len() > 128 {
        return Err(StoreError::Unavailable);
    }
    Ok((metadata.dev(), metadata.ino()))
}
#[cfg(windows)]
fn file_identity(file: &File) -> Result<(u64, u64), StoreError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = file.as_raw_handle();
    // The open handle pins the checked file; only a single-link disk file is eligible.
    let ok = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK && GetFileInformationByHandle(handle, &mut info) != 0
    };
    if !ok
        || info.nNumberOfLinks != 1
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || !file
            .metadata()
            .map_err(|_| StoreError::Unavailable)?
            .is_file()
    {
        return Err(StoreError::Unavailable);
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}
fn manifest(directory: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    let path = directory.join("goal-search-fixture.txt");
    match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_file() && !m.file_type().is_symlink() && m.len() <= 128 => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        _ => return Err(StoreError::Unavailable),
    }
    let file = open_manifest(&path)?;
    let id = file_identity(&file)?;
    let before = file.metadata().map_err(|_| StoreError::Unavailable)?;
    let mut bytes = Vec::new();
    (&file)
        .take(129)
        .read_to_end(&mut bytes)
        .map_err(|_| StoreError::Unavailable)?;
    let after = file.metadata().map_err(|_| StoreError::Unavailable)?;
    let rebound = open_manifest(&path)?;
    if file_identity(&rebound)? != id
        || file_identity(&file)? != id
        || bytes.len() != after.len() as usize
        || bytes.len() > 128
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err(StoreError::Unavailable);
    }
    Ok(Some(bytes))
}

impl FixtureJob {
    pub fn run(self) -> Result<SearchOutcome, StoreError> {
        let kind = match manifest(&self.directory) {
            Ok(None) => Some(true),
            Ok(Some(bytes)) if bytes == b"KAREERO_FIXTURE_V1 EMPTY\n" => Some(false),
            Ok(Some(bytes)) if bytes == b"KAREERO_FIXTURE_V1 DELAYED_POSITIVE\n" => {
                std::thread::sleep(Duration::from_secs(8));
                Some(true)
            }
            _ => None,
        };
        let completed_at = now()?;
        #[cfg(test)]
        let completed_at = test_clock(&self.run_id).unwrap_or(completed_at);
        let Some(positive) = kind else {
            return Ok(SearchOutcome {
                kind: "failed".into(),
                completed_at,
                result_count: None,
                observation: None,
            });
        };
        let observation = if positive {
            expected_observation(&self.input)
        } else {
            None
        };
        Ok(match observation {
            Some(observation) => SearchOutcome {
                kind: "match".into(),
                completed_at,
                result_count: Some(1),
                observation: Some(observation),
            },
            None => SearchOutcome {
                kind: "empty".into(),
                completed_at,
                result_count: Some(0),
                observation: None,
            },
        })
    }
}

/// Reconstruct only evidence that this fixed fixture can actually return for this request.
pub fn expected_observation(input: &FixtureInput) -> Option<ListingObservation> {
    let relevant = |text: &str| {
        let normalized = text.to_lowercase().replace('-', " ");
        let words: Vec<&str> = normalized
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        words.contains(&"python") && words.windows(2).any(|pair| pair == ["water", "quality"])
    };
    let title = input.title.to_lowercase();
    let has_internship = title
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word == "internship" || word == "internships");
    if input.location.is_some() || !has_internship {
        return None;
    }
    let goal = if relevant(&input.title) {
        Some(input.title.clone())
    } else {
        input.aim.as_ref().filter(|s| relevant(s)).cloned()
    }?;
    Some(ListingObservation {
        fixture_ref: "Local listing fixture / Water Quality Data Intern".into(),
        title: "Water Quality Data Intern".into(),
        observed_at: "2026-12-01T09:00:00Z".into(),
        reasons: [
            Reason {
                goal: input.title.clone(),
                source: "This is an internship.".into(),
            },
            Reason {
                goal,
                source: "Use Python to analyze water sampling records.".into(),
            },
        ],
        location: None,
        pay: None,
    })
}

#[cfg(test)]
fn clock_values() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static VALUES: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, String>>,
    > = std::sync::OnceLock::new();
    VALUES.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
#[cfg(test)]
pub fn set_test_clock(id: &str, value: &str) {
    clock_values()
        .lock()
        .unwrap()
        .insert(id.to_owned(), value.to_owned());
}
#[cfg(test)]
fn test_clock(id: &str) -> Option<String> {
    clock_values().lock().unwrap().remove(id)
}
#[cfg(test)]
fn entry_counts() -> &'static std::sync::Mutex<std::collections::HashMap<String, usize>> {
    static COUNTS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> =
        std::sync::OnceLock::new();
    COUNTS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
#[cfg(test)]
fn record_test_entry(id: &str) {
    *entry_counts()
        .lock()
        .unwrap()
        .entry(id.to_owned())
        .or_default() += 1;
}
#[cfg(test)]
pub fn test_entry_count(id: &str) -> usize {
    *entry_counts().lock().unwrap().get(id).unwrap_or(&0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> FixtureInput {
        FixtureInput {
            title: "Environmental data internship".into(),
            aim: Some("Use Python to analyze water-quality data".into()),
            location: None,
        }
    }
    fn job(path: &Path, input: FixtureInput) -> FixtureJob {
        FixtureJob {
            directory: path.to_owned(),
            input,
            run_id: String::new(),
        }
    }
    #[test]
    fn fixture_only_matches_bound_evidence_and_distinguishes_empty_from_failure() {
        let temp = tempfile::tempdir().unwrap();
        let matched = job(temp.path(), input()).run().unwrap();
        assert_eq!(matched.kind, "match");
        assert_eq!(matched.result_count, Some(1));
        let observation = matched.observation.unwrap();
        assert_eq!(observation.reasons.len(), 2);
        assert_eq!(observation.reasons[0].source, "This is an internship.");
        assert_eq!(
            observation.reasons[1].source,
            "Use Python to analyze water sampling records."
        );
        let mut required = input();
        required.location = Some("Zurich".into());
        assert_eq!(job(temp.path(), required).run().unwrap().kind, "empty");
        let mut false_pair = input();
        false_pair.aim = Some("Use Python to model water flow and software quality".into());
        assert_eq!(job(temp.path(), false_pair).run().unwrap().kind, "empty");
        let mut false_title = input();
        false_title.title = "Noninternship role".into();
        assert_eq!(job(temp.path(), false_title).run().unwrap().kind, "empty");
        let mut plural = input();
        plural.title = "Environmental internships".into();
        assert_eq!(job(temp.path(), plural).run().unwrap().kind, "match");
        let mut spaced = input();
        spaced.aim = Some("Use Python for water   quality".into());
        assert_eq!(job(temp.path(), spaced).run().unwrap().kind, "match");
        let mut no_match = input();
        no_match.aim = Some("Other unrelated work".into());
        assert_eq!(job(temp.path(), no_match).run().unwrap().kind, "empty");
        fs::write(
            temp.path().join("goal-search-fixture.txt"),
            b"KAREERO_FIXTURE_V1 EMPTY\n",
        )
        .unwrap();
        let empty = job(temp.path(), input()).run().unwrap();
        assert_eq!(empty.kind, "empty");
        assert_eq!(empty.result_count, Some(0));
        fs::write(temp.path().join("goal-search-fixture.txt"), b"invalid").unwrap();
        let failed = job(temp.path(), input()).run().unwrap();
        assert_eq!(failed.kind, "failed");
        assert_eq!(failed.result_count, None);
        assert!(failed.observation.is_none());
    }
    #[test]
    fn linked_and_nonregular_fixture_leaves_are_failed_not_empty() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("source");
        let leaf = temp.path().join("goal-search-fixture.txt");
        fs::write(&target, b"KAREERO_FIXTURE_V1 EMPTY\n").unwrap();
        fs::hard_link(&target, &leaf).unwrap();
        let outcome = job(temp.path(), input()).run().unwrap();
        assert_eq!(outcome.kind, "failed");
        assert_eq!(outcome.result_count, None);
    }
    #[cfg(unix)]
    #[test]
    fn fifo_fixture_leaf_is_rejected_without_blocking() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let temp = tempfile::tempdir().unwrap();
        let leaf = temp.path().join("goal-search-fixture.txt");
        let name = CString::new(leaf.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert_eq!(job(temp.path(), input()).run().unwrap().kind, "failed");
    }
}
