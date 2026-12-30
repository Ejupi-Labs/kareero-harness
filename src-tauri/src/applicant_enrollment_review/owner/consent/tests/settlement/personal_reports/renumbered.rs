//! Applications recorded as sent elsewhere stay the person's own after a restart
//! which gave the disk another device number.
use super::*;
use crate::{
    recorded_object::renumbered_disk,
    saved_goal_entries::{
        change_ordinary_reports, read_ordinary_reports, verify_ordinary_report_changes,
        write_ordinary_reports,
    },
};

pub(super) const CHILD: &str = "renumbered::record_applications_then_renumber_the_disk";
pub(super) const COMPLETE: &str = "RENUMBERED_REPORTS_COMPLETE";

#[test]
#[ignore = "launched in its own process by the renumbered report check"]
fn record_applications_then_renumber_the_disk() {
    let (location, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let writing = confirmed_for_writing(&location, &config);
    let evidence = write_ordinary_reports(&location, &config);

    renumbered_disk::restart_process();
    read_ordinary_reports(&location, &config, &evidence);
    change_ordinary_reports(&location, &config, &evidence);
    verify_ordinary_report_changes(&location, &config, &evidence);

    // Ignoring the device number admits neither a copy nor a second name.
    let readable = || {
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            report_store::with_existing(owner, |pair, _| Ok(pair.is_some()))
        })
        .unwrap_or(false)
    };
    assert!(readable());
    for original in [
        config.join("applicant-enrollment").join(RECORD),
        writing.join(MAIN),
        writing.join(JOURNAL),
    ] {
        let kept = original.with_extension("kept");
        fs::hard_link(&original, &kept).unwrap();
        assert!(!readable(), "a second name was accepted");
        fs::remove_file(&original).unwrap();
        fs::copy(&kept, &original).unwrap();
        assert!(!readable(), "a copy was accepted");
        fs::remove_file(&original).unwrap();
        fs::rename(&kept, &original).unwrap();
        assert!(readable());
    }
    println!("\n{COMPLETE}");
}
