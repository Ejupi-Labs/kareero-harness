//! Registered writer and independent cold reader for one accepted Campaign message.
use super::*;
use crate::saved_goal_entries::{
    AcceptedCampaignMailEvidence, read_accepted_campaign_mail, write_accepted_campaign_mail,
};
use std::io::Write;
use std::os::unix::fs::{FileExt, OpenOptionsExt};

const HANDOFF: &str = "accepted-campaign-mail-evidence.json";
const MAX_HANDOFF: u64 = 4 * 1024;

#[test]
#[ignore = "requires a fresh isolated registered applicant"]
fn save_the_accepted_campaign_email_from_the_selected_goal() {
    run_writer(false);
    println!("\nKAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK writer originals=1 namesakes=1 replies=2");
}

#[cfg(feature = "protected-employer-discovery")]
#[test]
#[ignore = "the separate employer return requires its own registered applicant"]
fn restore_the_selected_employer_after_recording_the_interview() {
    run_writer(true);
    println!(
        "\nKAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK writer originals=1 namesakes=1 replies=2 restored=1"
    );
}

fn run_writer(restore_employer: bool) {
    let (profile, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let case = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    let owner = ApplicantSetupReviews::default();
    let ReviewStatus::Generation { generation } = owner.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("registered acceptance review generation")
    };
    let ReviewStatus::NamedProposal { presentation } = owner.review_for_window(
        ReviewAction::ReviewNamedNewForWriting {
            request: Request {
                predecessor: generation,
                request_id: Uuid::new_v4(),
            },
            display_name: "Synthetic applicant".into(),
        },
        Some(&profile),
        Some(&config),
    ) else {
        panic!("registered acceptance enrollment review")
    };
    let (confirmed, prepared) =
        owner.confirm_named_with_writing(&config, &profile, presentation.review_id);
    assert!(matches!(
        confirmed,
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(prepared, Some(true));
    let writing = settled_writing(&profile, &config);
    assert_unused_report_storage(&profile, &config, &writing);

    let evidence = write_accepted_campaign_mail(&profile, &config, restore_employer);
    let bytes = serde_json::to_vec(&evidence).expect("accepted handoff is serializable");
    assert!((1..=MAX_HANDOFF as usize).contains(&bytes.len()));
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(case.join(HANDOFF))
        .expect("exclusive accepted handoff");
    file.write_all(&bytes).expect("write accepted handoff");
    file.sync_all().expect("settle accepted handoff");
    File::open(case).unwrap().sync_all().unwrap();
    drop(file);
    assert!(fs::read(profile.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
}

#[test]
#[ignore = "launched in a fresh process after the registered accepted writer exits"]
fn read_the_accepted_campaign_email_in_a_new_process() {
    run_reader(false);
    println!("\nKAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK reader originals=1 namesakes=1 replies=2");
}

#[cfg(feature = "protected-employer-discovery")]
#[test]
#[ignore = "the separate employer return requires its own registered applicant"]
fn return_to_the_original_interview_after_restoring_the_employer() {
    run_reader(true);
    println!(
        "\nKAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK reader originals=1 namesakes=1 replies=2 restored=1"
    );
}

fn run_reader(restore_employer: bool) {
    let (profile, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let case = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    let path = case.join(HANDOFF);
    let open = || {
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)
            .expect("open accepted handoff")
    };
    let witness = |file: &File| {
        let metadata = file.metadata().expect("check accepted handoff");
        assert!(
            metadata.is_file()
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.nlink() == 1
                && metadata.mode() & 0o7777 == 0o600
                && (1..=MAX_HANDOFF).contains(&metadata.len())
        );
        (
            metadata.dev(),
            metadata.ino(),
            metadata.len(),
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        )
    };
    let original = open();
    let identity = witness(&original);
    let bytes = |file: &File| {
        assert!(witness(file) == identity);
        let mut bytes = vec![0; usize::try_from(identity.2).unwrap()];
        file.read_exact_at(&mut bytes, 0)
            .expect("read accepted handoff");
        assert!(witness(file) == identity);
        bytes
    };
    let handoff = bytes(&original);
    let evidence: AcceptedCampaignMailEvidence =
        serde_json::from_slice(&handoff).unwrap_or_else(|_| panic!("malformed accepted handoff"));
    assert!(bytes(&open()) == handoff);
    assert!(fs::read(profile.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
    read_accepted_campaign_mail(&profile, &config, &evidence, restore_employer);
    assert!(bytes(&original) == handoff && bytes(&open()) == handoff);
    assert!(fs::read(profile.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
}
