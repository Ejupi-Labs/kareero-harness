use super::*;
use crate::saved_goal_entries::{
    Unavailable, with_fixture_history_child, with_fixture_reopened_history,
};
use std::{
    cell::Cell,
    sync::Mutex,
    sync::atomic::{AtomicBool, Ordering},
};

struct FixtureReportSource<'a> {
    root: &'a Path,
    available: bool,
    retire_on_return: bool,
    replace_journal_at_publication: bool,
}
impl ReportHistorySource for FixtureReportSource<'_> {
    fn with_existing_report_store(
        &self,
        held: &HeldSavedGoal<'_>,
        _: &OwnedPosting,
        read: UseReportStore<'_>,
    ) -> Result<(), Unavailable> {
        if !self.available {
            return Err(Unavailable);
        }
        let namespace = FixtureNamespace::new(self.root, "writing", held.applicant);
        let files = namespace.files(false);
        let dir = namespace.profile.join(&namespace.child_name);
        let journal = dir.join(format!("{FILE}-journal"));
        let original_journal = dir.join("held-original-journal");
        let checks = Cell::new(0);
        let still_original = || {
            checks.set(checks.get() + 1);
            if self.replace_journal_at_publication && checks.get() == 4 {
                // Both the native read and JSON assembly have finished. The
                // writing directory and main database remain genuine.
                fs::rename(&journal, &original_journal).unwrap();
                fs::copy(&original_journal, &journal).unwrap();
            }
            for (name, original) in [(dir.join(FILE), &files.0), (journal.clone(), &files.1)] {
                let named = name.symlink_metadata().map_err(|_| Unavailable)?;
                let held = original.metadata().map_err(|_| Unavailable)?;
                if !named.is_file() || named.dev() != held.dev() || named.ino() != held.ino() {
                    return Err(Unavailable);
                }
            }
            Ok(())
        };
        let result = read(Some(namespace.pair(&files)), &namespace, &still_original)
            .and_then(|_| still_original());
        if self.replace_journal_at_publication {
            assert!(original_journal.is_file());
            fs::rename(original_journal, journal).unwrap();
        }
        result?;
        if self.retire_on_return {
            return Err(Unavailable);
        }
        Ok(())
    }
}

enum AttemptFixture<'a> {
    Original,
    Refuse,
    WithdrawAtPublication(&'a AtomicBool),
    Crossed(Box<Mutex<Option<SelectedOriginalAttempts>>>),
}

struct FixtureAttemptSource<'a> {
    root: &'a Path,
    originals: &'a Value,
    goal: &'a str,
    mode: AttemptFixture<'a>,
}
impl OriginalAttemptHistorySource for FixtureAttemptSource<'_> {
    fn with_original_attempts(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        publish: UseOriginalAttempts<'_>,
    ) -> Result<(), Unavailable> {
        if matches!(self.mode, AttemptFixture::Refuse) || held.goal.id != self.goal {
            return Err(Unavailable);
        }
        // This controlled source reopens the existing original and requires all of
        // its per-goal attempts to match the separately sealed cold readback.
        assert!(self.root.join("goal-agent.sqlite3").is_file());
        let applications = crate::goal_agent::tests::saved_mail_applications(self.root, self.goal);
        assert_eq!(applications, self.originals["applications"]);
        let full = applications.as_array().unwrap();
        assert_eq!(full.len(), 1);
        let saved = &full[0];
        let mail = &saved["review"]["campaignMail"];
        let matched = mail["packet"]["campaignId"] == json!(posting.binding.campaign_id)
            && mail["packet"]["assessmentId"] == json!(posting.assessment_id)
            && mail["verificationId"] == json!(posting.binding.verification_id)
            && mail["sourceUrl"] == posting.version.source_url;
        let evidence = if let AttemptFixture::Crossed(original) = &self.mode {
            original.lock().unwrap().take().unwrap()
        } else {
            let rows = if matched {
                let source = &self.originals["scopes"][0]["officialOccurrences"][0]["source"];
                assert_eq!(source["authority"], posting.version.identity.authority);
                assert_eq!(source["tenant"], posting.version.identity.tenant);
                assert_eq!(source["postingId"], posting.version.identity.posting_id);
                assert_eq!(saved["status"], "uncertain");
                assert!(saved["receipt"].is_null());
                assert_ne!(saved["attemptId"], saved["id"]);
                OriginalAttemptRows::Matched(vec![OriginalAttemptSummary {
                    reference: saved["attemptId"].as_str().unwrap().into(),
                    preview: saved["reviewDigest"].as_str().unwrap().into(),
                    outcome: "uncertain".into(),
                    receipt: None,
                }])
            } else {
                OriginalAttemptRows::ProvedEmpty
            };
            SelectedOriginalAttempts::from_original(held, posting, rows)?
        };
        let checks = Cell::new(0);
        let still_original = || {
            checks.set(checks.get() + 1);
            if let AttemptFixture::WithdrawAtPublication(current) = self.mode
                && checks.get() == 2
            {
                current.store(false, Ordering::Release);
                return Err(Unavailable);
            }
            Ok(())
        };
        publish(evidence, &still_original)?;
        still_original()
    }
}

fn read_page(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original: &crate::campaign::prior_application_history::OriginalPosting,
    after: Option<&str>,
    reports: &dyn ReportHistorySource,
    attempts: &dyn OriginalAttemptHistorySource,
) -> Result<Value, Unavailable> {
    let body =
        read_application_history_page(held, posting, &original.pages, after, reports, attempts)?;
    serde_json::from_str(&body).map_err(|_| Unavailable)
}

#[test]
#[ignore = "requires the original native uncertain attempt and both saved namesakes"]
fn current_history_pages_require_the_issuing_child_and_original_pair_through_publication() {
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let cold: Value =
        serde_json::from_slice(&fs::read(source.join("cold-original-readback.json")).unwrap())
            .unwrap();
    let fixture = tempfile::tempdir().unwrap();
    let profile = fixture.path().join("app-profile");
    fs::create_dir(&profile).unwrap();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    for name in file_bytes(&source.join("app-profile")).keys() {
        fs::copy(source.join("app-profile").join(name), profile.join(name)).unwrap();
    }
    let writable = profile.join("writing");
    fs::create_dir(&writable).unwrap();
    fs::set_permissions(&writable, fs::Permissions::from_mode(0o700)).unwrap();

    let goal = saved["first"]["goal"].as_str().unwrap();
    with_fixture_selected_posting(&profile, &saved["first"], 0, |held, posting| {
        let namespace = FixtureNamespace::new(&profile, "writing", held.applicant);
        namespace.create_pair();
        let write = namespace.files(true);
        assert_eq!(
            initialize_original(namespace.pair(&write), &namespace, held, posting),
            PreparedPairResult::CommittedCandidate(())
        );
        let selection = ReportSelection::from_entry(held, posting).unwrap();
        assert_eq!(
            write_prepared_pair(namespace.pair(&write), &namespace, |rows| {
                for n in 1..=21 {
                    populate_existing_report(rows, &selection, Uuid::from_u128(n), Uuid::new_v4())?;
                }
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        );
    });
    let store_before = file_bytes(&writable);
    let attempts_before = file_bytes(&profile);
    let reports = FixtureReportSource {
        root: &profile,
        available: true,
        retire_on_return: false,
        replace_journal_at_publication: false,
    };
    let attempts = FixtureAttemptSource {
        root: &profile,
        originals: &cold,
        goal,
        mode: AttemptFixture::Original,
    };
    let cursor = with_fixture_history_child(&profile, &saved["first"], 0, |held, posting, original, _| {
        let first =
            read_page(held, posting, original, None, &reports, &attempts).unwrap();
        assert_eq!(
            first["posting"]["sourceUrl"],
            saved["first"]["occurrences"][0]["sourceUrl"]
        );
        assert_eq!(first["reports"].as_array().unwrap().len(), PAGE_SIZE);
        assert_eq!(
            first["attempts"],
            json!([{"reference":cold["applications"][0]["attemptId"],"preview":cold["applications"][0]["reviewDigest"],"outcome":"uncertain","receipt":null}])
        );
        let cursor = first["continuation"].as_str().unwrap();
        assert_eq!(cursor.len(), 64);
        assert!(read_page(held, posting, original, Some(&Uuid::from_u128(20).to_string()), &reports, &attempts).is_err());
        let mut tampered = cursor.as_bytes().to_vec();
        tampered[0] = if tampered[0] == b'A' { b'B' } else { b'A' };
        let tampered = std::str::from_utf8(&tampered).unwrap();
        assert!(read_page(held, posting, original, Some(tampered), &reports, &attempts).is_err());
        let journal = writable.join(format!("{FILE}-journal"));
        let first_journal = writable.join("first-journal");
        fs::rename(&journal, &first_journal).unwrap();
        fs::copy(&first_journal, &journal).unwrap();
        assert!(read_page(held, posting, original, Some(cursor), &reports, &attempts).is_err());
        fs::rename(first_journal, journal).unwrap();
        let repeated = read_page(held, posting, original, None, &reports, &attempts).unwrap();
        assert_eq!(repeated, first);
        let tail = json!(
            read_page(held, posting, original, Some(cursor), &reports, &attempts)
                .unwrap()
        );
        assert_eq!(tail["reports"].as_array().unwrap().len(), 1);
        assert_eq!(tail["reports"][0]["reportId"], json!(Uuid::from_u128(21)));
        assert!(tail["continuation"].is_null());
        assert_eq!(tail["attempts"], first["attempts"]);
        let missing = FixtureAttemptSource {
            mode: AttemptFixture::Refuse,
            ..attempts
        };
        assert!(read_page(held, posting, original, None, &reports, &missing).is_err());
        assert!(
            read_page(
                held,
                posting, original,
                None,
                &FixtureReportSource {
                    available: false,
                    ..reports
                },
                &attempts
            )
            .is_err()
        );
        assert!(
            read_page(
                held,
                posting, original,
                None,
                &FixtureReportSource {
                    retire_on_return: true,
                    ..reports
                },
                &attempts
            )
            .is_err()
        );
        assert!(read_page(held, posting, original, Some(cursor), &FixtureReportSource {
            replace_journal_at_publication:true, ..reports
        }, &attempts).is_err());
        cursor.to_owned()
    }).unwrap();
    with_fixture_reopened_history(
        &profile,
        &saved["first"],
        |held, posting, original| {
            let first = read_page(held, posting, original, None, &reports, &attempts).unwrap();
            (
                held.applicant,
                first["continuation"].as_str().unwrap().to_owned(),
            )
        },
        |held, posting, original, (selection, previous)| {
            assert_eq!(selection, held.applicant);
            let fresh = read_page(held, posting, original, None, &reports, &attempts).unwrap();
            let own = fresh["continuation"].as_str().unwrap();
            assert_ne!(own, previous);
            assert!(
                read_page(
                    held,
                    posting,
                    original,
                    Some(&previous),
                    &reports,
                    &attempts
                )
                .is_err()
            );
            let next = read_page(held, posting, original, Some(own), &reports, &attempts).unwrap();
            assert_eq!(next["reports"][0]["reportId"], json!(Uuid::from_u128(21)));
            let repeat =
                read_page(held, posting, original, Some(own), &reports, &attempts).unwrap();
            assert_eq!(next, repeat);
        },
    );
    let sibling = with_fixture_history_child(
        &profile,
        &saved["first"],
        1,
        |held, posting, original, _| {
            let page = read_page(held, posting, original, None, &reports, &attempts).unwrap();
            assert_eq!(
                page["posting"]["sourceUrl"],
                saved["first"]["occurrences"][1]["sourceUrl"]
            );
            assert_eq!(page["reports"], json!([]));
            assert_eq!(page["attempts"], json!([]));
            assert!(page["continuation"].is_null());
            assert!(
                read_page(held, posting, original, Some(&cursor), &reports, &attempts).is_err()
            );
            assert!(
                SelectedOriginalAttempts::from_original(
                    held,
                    posting,
                    OriginalAttemptRows::Matched(Vec::new())
                )
                .is_err()
            );
            SelectedOriginalAttempts::from_original(held, posting, OriginalAttemptRows::ProvedEmpty)
                .unwrap()
        },
    )
    .unwrap();
    with_fixture_history_child(
        &profile,
        &saved["first"],
        0,
        |held, posting, original, _| {
            let crossed = FixtureAttemptSource {
                mode: AttemptFixture::Crossed(Box::new(Mutex::new(Some(sibling)))),
                ..attempts
            };
            assert!(read_page(held, posting, original, None, &reports, &crossed).is_err());
        },
    )
    .unwrap();
    let revoked = with_fixture_history_child(
        &profile,
        &saved["first"],
        0,
        |held, posting, original, active| {
            let retired = FixtureAttemptSource {
                mode: AttemptFixture::WithdrawAtPublication(active),
                ..attempts
            };
            assert!(read_page(held, posting, original, None, &reports, &retired).is_err());
            assert!(!active.load(Ordering::Acquire));
        },
    );
    assert!(revoked.is_err());
    assert_eq!(file_bytes(&writable), store_before);
    assert_eq!(file_bytes(&profile), attempts_before);
}
