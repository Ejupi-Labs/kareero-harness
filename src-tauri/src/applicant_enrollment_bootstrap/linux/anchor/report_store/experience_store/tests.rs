use super::*;
use crate::{
    applicant_enrollment_commands::NamedEnrollmentResult,
    applicant_enrollment_review::{
        ApplicantSetupReviews, ReviewAction, ReviewStatus, local_letter_test_owner,
    },
    recorded_object::renumbered_disk,
};
use std::os::unix::fs::OpenOptionsExt;

const OWNER: &str = "private-employer-experiences.owner";
const SPENT: &str = "private-employer-experiences.spent";
const MAIN: &str = "private-employer-experiences.sqlite3";
const JOURNAL: &str = "private-employer-experiences.sqlite3-journal";

struct Fixture {
    profile: PathBuf,
    config: PathBuf,
    writing: PathBuf,
}

impl Fixture {
    fn enroll(with_writing: bool) -> Self {
        let (profile, config) = local_letter_test_owner::isolated_location();
        let reviews = ApplicantSetupReviews::default();
        let ReviewStatus::Generation { generation } =
            reviews.review(ReviewAction::ReadGeneration, None)
        else {
            panic!("expected unreviewed enrollment");
        };
        let request = serde_json::from_value(serde_json::json!({
            "predecessor": generation,
            "requestId": Uuid::new_v4(),
        }))
        .unwrap();
        let display_name = "Synthetic applicant".into();
        let action = if with_writing {
            ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name,
            }
        } else {
            ReviewAction::ReviewNamedNew {
                request,
                display_name,
            }
        };
        let ReviewStatus::NamedProposal { presentation } =
            reviews.review_for_window(action, Some(&profile), Some(&config))
        else {
            panic!("expected original applicant review");
        };
        let result = if with_writing {
            reviews
                .confirm_named_with_writing(&config, &profile, presentation.review_id)
                .0
        } else {
            reviews.confirm_named(&config, &profile, presentation.review_id)
        };
        assert!(matches!(
            result,
            NamedEnrollmentResult::Confirmed {
                restart_verified: true,
                ..
            }
        ));
        let writing = with_protected_writing(&config, &profile, WritingAccess::Read, |owner| {
            Ok(owner.workspace_location.join(&owner.writing_name))
        })
        .unwrap();
        Self {
            profile,
            config,
            writing,
        }
    }

    fn account(&self, leaf: &str) -> PathBuf {
        self.config.join("applicant-enrollment").join(leaf)
    }

    fn read(&self, company: Uuid) -> Result<Current, Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Read, |owner| {
            read(owner, company, &|| true)
        })
    }

    fn commit(&self, company: Uuid, change: &Change) -> Result<CommitOutcome, Unconfirmed> {
        with_protected_writing(&self.config, &self.profile, WritingAccess::Write, |owner| {
            commit(owner, company, &|| true, change)
        })
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_first_save_and_editor_revisions_are_independent() {
    let fixture = Fixture::enroll(false);
    let company = Uuid::new_v4();
    let namesake = Uuid::new_v4();
    let owner = std::fs::read(fixture.account(OWNER)).unwrap();
    let exclusion = std::fs::read(fixture.account("employer-exclusions.owner")).unwrap();
    let report = std::fs::read(fixture.account("prior-application-reports.owner")).unwrap();
    let absent = fixture.read(company).unwrap();
    assert_eq!(absent.revision, None);
    assert_eq!(absent.text, None);
    for text in ["  \n\t", "valid\0suffix", "unexpected\u{7f}"] {
        assert!(Change::save(None, text.into()).is_err());
    }
    assert!(Change::save(None, "🦀".repeat(1025)).is_err());

    let retired = Change::save(None, "Retired editor".into()).unwrap();
    assert!(
        with_protected_writing(
            &fixture.config,
            &fixture.profile,
            WritingAccess::Write,
            |owner| { commit(owner, company, &|| false, &retired) }
        )
        .is_err()
    );
    assert_eq!(std::fs::read(fixture.account(OWNER)).unwrap(), owner);
    assert!(!fixture.account(SPENT).exists());
    assert!(!fixture.writing.join(MAIN).exists());
    assert!(!fixture.writing.join(JOURNAL).exists());

    let first = Change::save(None, "Synthetic note\n\t🦀".into()).unwrap();
    let stale = Change::save(None, "Synthetic note\n\t🦀".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &first),
        Ok(CommitOutcome::Recorded(_))
    ));
    assert!(fixture.account(SPENT).exists());
    assert!(fixture.writing.join(MAIN).is_file() && fixture.writing.join(JOURNAL).is_file());
    let reread = fixture.read(company).unwrap();
    assert!(first.confirms(&reread));
    assert!(!stale.confirms(&reread));
    assert!(matches!(
        fixture.commit(company, &stale),
        Ok(CommitOutcome::Conflict)
    ));
    assert_eq!(fixture.read(namesake).unwrap().revision, None);

    let edit = Change::save(reread.revision, "Synthetic edit".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &edit),
        Ok(CommitOutcome::Recorded(_))
    ));
    let removal = Change::remove(edit.revision());
    assert!(matches!(
        fixture.commit(company, &removal),
        Ok(CommitOutcome::Recorded(_))
    ));
    let removed = fixture.read(company).unwrap();
    assert_eq!(removed.text, None);
    assert!(removal.confirms(&removed));
    assert!(!edit.confirms(&removed));
    assert!(matches!(
        fixture.commit(company, &edit),
        Ok(CommitOutcome::Conflict)
    ));
    assert_eq!(
        std::fs::read(fixture.account("employer-exclusions.owner")).unwrap(),
        exclusion
    );
    assert_eq!(
        std::fs::read(fixture.account("prior-application-reports.owner")).unwrap(),
        report
    );
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_first_save_and_editor_revisions_are_independent"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_missing_or_substituted_witness_never_provisions() {
    let fixture = Fixture::enroll(true);
    let company = Uuid::new_v4();
    assert_eq!(fixture.read(company).unwrap().revision, None);
    let save = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &save),
        Ok(CommitOutcome::Recorded(_))
    ));

    let journal = fixture.writing.join(JOURNAL);
    let original = journal.with_extension("before");
    std::fs::rename(&journal, &original).unwrap();
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    let copy = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&journal)
        .unwrap();
    std::io::copy(&mut std::fs::File::open(original).unwrap(), &mut &copy).unwrap();
    drop(copy);
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    std::fs::remove_file(fixture.account(OWNER)).unwrap();
    assert!(fixture.account(SPENT).exists());
    assert!(fixture.read(company).is_err());
    assert!(fixture.commit(company, &save).is_err());
    assert!(!fixture.account(OWNER).exists());
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_missing_or_substituted_witness_never_provisions"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn private_experience_is_read_and_saved_after_the_disk_is_renumbered() {
    let fixture = Fixture::enroll(true);
    let company = Uuid::new_v4();
    let first = Change::save(None, "Synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &first),
        Ok(CommitOutcome::Recorded(_))
    ));

    let _restarted = renumbered_disk::restart();
    let current = fixture.read(company).unwrap();
    assert_eq!(current.text.as_deref(), Some("Synthetic note"));
    let second = Change::save(current.revision, "Another synthetic note".into()).unwrap();
    assert!(matches!(
        fixture.commit(company, &second),
        Ok(CommitOutcome::Recorded(_))
    ));
    let text = fixture.read(company).unwrap().text;
    assert_eq!(text.as_deref(), Some("Another synthetic note"));

    // Ignoring the device number admits neither a copy nor a second name.
    for original in [
        fixture.account(OWNER),
        fixture.writing.join(MAIN),
        fixture.writing.join(JOURNAL),
    ] {
        let kept = original.with_extension("kept");
        std::fs::hard_link(&original, &kept).unwrap();
        assert!(fixture.read(company).is_err());
        std::fs::remove_file(&original).unwrap();
        std::fs::copy(&kept, &original).unwrap();
        assert!(fixture.read(company).is_err());
        assert!(fixture.commit(company, &second).is_err());
        std::fs::remove_file(&original).unwrap();
        std::fs::rename(&kept, &original).unwrap();
        assert!(fixture.read(company).is_ok());
    }
    println!(
        "KAREERO_PRIVATE_EXPERIENCE_CHECK private_experience_is_read_and_saved_after_the_disk_is_renumbered"
    );
}
