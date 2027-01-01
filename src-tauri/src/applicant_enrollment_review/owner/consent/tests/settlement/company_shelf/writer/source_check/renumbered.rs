//! Followed companies and their records stay the person's own after a restart
//! which gave the disk another device number.
use super::*;
use crate::{recorded_object::renumbered_disk, saved_goal_entries::Entries};

pub(in super::super) const CHILD: &str =
    "source_check::renumbered::follow_save_then_renumber_the_disk";
pub(in super::super) const COMPLETE: &str = "RENUMBERED_COMPANY_COMPLETE";

#[test]
#[ignore = "launched in its own process by the renumbered company check"]
fn follow_save_then_renumber_the_disk() {
    // The page names its trade registration, which notes and drafts rely on.
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"))
            .expect("marked isolated Linux account case");
    let (config, location) = (&fixture.config, &fixture.location);
    let (goal, follow) = (fixture.original.goal(), fixture.original.request());
    let issuer = FirstApplicantAuthority::new(config.clone());
    let database = fixture.pair.join("followed-companies.sqlite3");
    Entries::save_company_records(location, &issuer, goal, follow, &database);

    renumbered_disk::restart_process();
    Entries::read_and_save_company_records_again(location, &issuer, goal, follow);
    let distinct = PROOF.replace(r#""qualifier":null"#, r#""qualifier":"/works""#);
    install_namesake(&fixture, "https://other-alder.example/works", &distinct);

    // Ignoring the device number admits neither a copy nor a second name.
    let writing = reserved_child(config, location).join(format!(
        "applicant-writing-{}",
        fixture.initial.writing_child
    ));
    // Repeating a saved request only confirms it, so it shows whether the
    // originals are still accepted.
    let readable = || submit_follow(config, location, &fixture.original).is_ok();
    assert!(readable());
    for name in [
        "followed-companies.sqlite3",
        "followed-companies.sqlite3-journal",
    ] {
        let original = fixture.pair.join(name);
        let kept = writing.join(format!("kept-{name}"));
        fs::hard_link(&original, &kept).unwrap();
        assert!(!readable(), "a second name for {name} was accepted");
        fs::remove_file(&original).unwrap();
        fs::copy(&kept, &original).unwrap();
        assert!(!readable(), "a copy of {name} was accepted");
        fs::remove_file(&original).unwrap();
        fs::rename(&kept, &original).unwrap();
        assert!(readable());
    }
    println!("\n{COMPLETE}");
}
