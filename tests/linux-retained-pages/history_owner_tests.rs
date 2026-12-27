use super::*;
use std::fs;
use tempfile::tempdir;

#[test]
fn an_absent_history_is_never_created_by_open() {
    let dir = tempdir().unwrap();
    for writable in [false, true] {
        assert!(HistoryOwner::open(dir.path(), [17; 32], writable).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn an_incomplete_provider_directory_is_not_adopted_or_repaired() {
    let dir = tempdir().unwrap();
    let provider = dir.path().join("swiss-listing-access");
    fs::create_dir(&provider).unwrap();
    let leaf = provider.join("request-budget-v3.sqlite3");
    fs::write(&leaf, b"incomplete fixture").unwrap();
    assert!(HistoryOwner::open(dir.path(), [17; 32], true).is_err());
    assert_eq!(fs::read(&leaf).unwrap(), b"incomplete fixture");
    assert_eq!(fs::read_dir(provider).unwrap().count(), 1);
}

#[test]
fn domain_refusals_do_not_replace_close_uncertainty() {
    let disputed = AtomicBool::new(false);
    assert_eq!(
        finish(
            PreparedPairResult::<()>::RolledBack,
            Some(AccessError::ClockChanged),
            &disputed
        ),
        Err(AccessError::ClockChanged)
    );
    assert!(!disputed.load(Ordering::Acquire));
    assert_eq!(
        finish(
            PreparedPairResult::<()>::CheckOriginal,
            Some(AccessError::ClockChanged),
            &disputed
        ),
        Err(UNAVAILABLE)
    );
    assert!(disputed.load(Ordering::Acquire));
}
