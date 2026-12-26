use super::*;
use crate::pending_source_store::{self, Existing};
use std::os::unix::fs::{OpenOptionsExt, symlink};

pub(super) const GOAL: &str = "original-goal";
const OTHER: &str = "another-goal";
pub(super) const LISTING: &str = "original-listing";
const READ: &str = "retained-first:original-collection:original-consent";
pub(super) const FIRST: &str = "10000000-0000-4000-8000-000000000001";
const SECOND: &str = "10000000-0000-4000-8000-000000000002";
pub(super) const VACANCIES: &str = "goal-vacancies.sqlite3";
pub(super) const SOURCES: &str = "pending-panta-sources-v2.sqlite3";

pub(super) fn fixture_profile(dir: &Path) -> super::retained_destination::RetainedProfile<'_> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(dir).unwrap();
    super::retained_destination::RetainedProfile {
        root: dir,
        original: (m.dev(), m.ino()),
    }
}

pub(super) fn lead(title: &str) -> Lead {
    Lead {
        listing_id: LISTING.into(),
        title: title.into(),
        employer: None,
        location_class: "unknown".into(),
        location_text: None,
        employment_type: None,
        job_url: None,
        job_open_key: None,
        active_in_index: None,
        sources: vec![Source {
            posting_id: None,
            source_id: None,
            source_name: None,
            source_kind: None,
            source_url: None,
            open_key: None,
            link_status: "missing".into(),
            availability: "unknown".into(),
            freshness: None,
            observed_open_at: None,
            verified_open_at: None,
            last_seen_at: None,
            published_at: None,
            active: None,
            source_enabled: None,
        }],
        matched_location: None,
        countries: Vec::new(),
    }
}

fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    files.sort();
    files
}

pub(super) fn check(dir: &Path, operation: &str) -> Result<Existing, VacancyError> {
    pending_source_store::check_retained_source(
        fixture_profile(dir),
        GOAL,
        READ,
        LISTING,
        operation,
    )
}

pub(super) fn keep(dir: &Path, operation: &str) -> Result<(), VacancyError> {
    pending_source_store::keep_retained_source(
        fixture_profile(dir),
        GOAL,
        READ,
        operation,
        lead("Original"),
        vec!["region".into()],
        stamp(OffsetDateTime::UNIX_EPOCH).unwrap(),
    )
}

#[test]
fn destination_absence_is_passive_and_empty_or_damaged_files_are_disputed() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let store = VacancyStore::new(dir);
    assert!(
        !store
            .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
            .unwrap()
    );
    assert!(matches!(check(dir, FIRST).unwrap(), Existing::Missing));
    assert!(snapshot(dir).is_empty());

    let orphan = dir.join(format!("{SOURCES}-wal"));
    fs::write(&orphan, b"orphaned sidecar").unwrap();
    let before = snapshot(dir);
    assert!(check(dir, FIRST).is_err());
    assert_eq!(snapshot(dir), before);
    fs::remove_file(orphan).unwrap();

    for bytes in [b"".as_slice(), b"SQLite but damaged".as_slice()] {
        for leaf in [VACANCIES, SOURCES] {
            use std::io::Write;
            OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(dir.join(leaf))
                .unwrap()
                .write_all(bytes)
                .unwrap();
        }
        let before = snapshot(dir);
        assert!(
            store
                .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
                .is_err()
        );
        assert!(check(dir, FIRST).is_err());
        assert_eq!(snapshot(dir), before);
    }
}

#[test]
fn retained_match_preserves_newer_observation_and_cold_check_needs_no_write_lock() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let store = VacancyStore::new(dir);
    let at = OffsetDateTime::UNIX_EPOCH;
    store
        .save_retained_match(fixture_profile(dir).original, GOAL, &lead("Original"), at)
        .unwrap();
    let newer = store
        .observe(GOAL, &lead("Newer"), at + time::Duration::seconds(1), true)
        .unwrap()
        .unwrap();
    let latest_bytes = snapshot(dir);
    store
        .save_retained_match(fixture_profile(dir).original, GOAL, &lead("Original"), at)
        .unwrap();
    assert_eq!(snapshot(dir), latest_bytes);

    let mut writer = store.connection(false).unwrap().unwrap();
    let reservation = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let cold = VacancyStore::new(dir);
    assert!(
        cold.check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
            .unwrap()
    );
    assert!(
        !cold
            .check_retained_match(fixture_profile(dir).original, OTHER, LISTING)
            .unwrap()
    );
    reservation.rollback().unwrap();
    drop(writer);
    assert_eq!(snapshot(dir), latest_bytes);
    assert_eq!(cold.get(GOAL, &newer.vacancy_id).unwrap().unwrap(), newer);
}

#[test]
fn retained_source_cold_check_preserves_active_duplicate_and_removed_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    keep(dir, FIRST).unwrap();
    assert_eq!(keep(dir, SECOND).unwrap_err().code, "source_already_kept");
    let before = snapshot(dir);
    let mut writer = pending_source_store::connection(dir, false)
        .unwrap()
        .unwrap();
    let reservation = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let Existing::Active(active) = check(dir, FIRST).unwrap() else {
        panic!("missing active operation");
    };
    assert!(matches!(check(dir, SECOND).unwrap(), Existing::Rejected));
    assert!(
        pending_source_store::check_retained_source(
            fixture_profile(dir),
            OTHER,
            READ,
            LISTING,
            FIRST
        )
        .is_err()
    );
    reservation.rollback().unwrap();
    drop(writer);
    assert_eq!(snapshot(dir), before);

    assert!(pending_source_store::remove(dir, GOAL, &active.id).unwrap());
    let before = snapshot(dir);
    assert!(matches!(check(dir, FIRST).unwrap(), Existing::Removed));
    assert_eq!(keep(dir, FIRST).unwrap_err().code, "source_removed");
    assert!(matches!(check(dir, SECOND).unwrap(), Existing::Rejected));
    assert_eq!(snapshot(dir), before);
}

#[test]
fn changed_leaf_and_journal_never_prove_absence_or_presence() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let store = VacancyStore::new(dir);
    store
        .save_retained_match(
            fixture_profile(dir).original,
            GOAL,
            &lead("Original"),
            OffsetDateTime::UNIX_EPOCH,
        )
        .unwrap();
    keep(dir, FIRST).unwrap();

    for leaf in [VACANCIES, SOURCES] {
        let journal = dir.join(format!("{leaf}-journal"));
        fs::write(&journal, b"untrusted journal").unwrap();
        let before = snapshot(dir);
        if leaf == VACANCIES {
            assert!(
                store
                    .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
                    .is_err()
            );
        } else {
            assert!(check(dir, FIRST).is_err());
        }
        assert_eq!(snapshot(dir), before);
        fs::remove_file(journal).unwrap();
        fs::rename(dir.join(leaf), dir.join("original")).unwrap();
        symlink(dir.join("original"), dir.join(leaf)).unwrap();
        let before = snapshot(dir);
        if leaf == VACANCIES {
            assert!(
                store
                    .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
                    .is_err()
            );
        } else {
            assert!(check(dir, FIRST).is_err());
        }
        assert_eq!(snapshot(dir), before);
        fs::remove_file(dir.join(leaf)).unwrap();
        fs::rename(dir.join("original"), dir.join(leaf)).unwrap();
    }
}

#[test]
fn initialized_but_damaged_exact_rows_cannot_prove_destination_status() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let store = VacancyStore::new(dir);
    store
        .save_retained_match(
            fixture_profile(dir).original,
            GOAL,
            &lead("Original"),
            OffsetDateTime::UNIX_EPOCH,
        )
        .unwrap();
    keep(dir, FIRST).unwrap();
    store
        .connection(false)
        .unwrap()
        .unwrap()
        .execute("UPDATE vacancies SET vacancy_id='unexpected'", [])
        .unwrap();
    pending_source_store::connection(dir, false)
        .unwrap()
        .unwrap()
        .execute("UPDATE pending_sources SET digest='damaged'", [])
        .unwrap();

    let before = snapshot(dir);
    assert!(
        store
            .check_retained_match(fixture_profile(dir).original, GOAL, LISTING)
            .is_err()
    );
    assert!(check(dir, FIRST).is_err());
    assert_eq!(snapshot(dir), before);
}
