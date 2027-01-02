//! The saved letters of a packet are read in one pass: how often the stores are
//! opened, what a change during the read costs and what a slow read returns.
use super::reviewed_file::{claimed_letter_input, provided_packet};
use super::*;
use crate::campaign_document_packet::saved_letters::{self, store_openings};
use serde_json::Value;

fn list(reference: &Value) -> Value {
    json!({"input":{"action":"list", "reference":reference}})
}

fn items(reply: &Value) -> usize {
    assert_eq!(reply["state"], "listed");
    reply["items"].as_array().unwrap().len()
}

#[test]
fn a_read_which_runs_out_of_time_returns_the_letters_found_and_says_so() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = provided_packet(root, &fixture);
    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let mut parent = None;
    for opening in ["First invented opening", "Second", "Third"] {
        let revision = saved(
            save(
                root,
                request(anchor.clone(), parent, wording(opening, "", "")),
            )
            .unwrap(),
        );
        let input = claimed_letter_input(root, &anchor, &revision);
        file::save(root, serde_json::from_value(input).unwrap()).unwrap();
        parent = Some(revision.id);
    }
    let read = |letters_in_time: usize| {
        let mut asked = 0;
        store_openings::taken();
        let reply = saved_letters::read_while(None, root, &list(&reference), &mut || {
            asked += 1;
            asked <= letters_in_time
        });
        // One opening of the packet and its five stores, whatever is read.
        assert_eq!(store_openings::taken(), 5);
        json!(reply)
    };

    let all = read(3);
    assert_eq!(items(&all), 3);
    assert_eq!(all["incomplete"], false);
    assert!(all.get("unread").is_none());
    for in_time in [0, 2] {
        let some = read(in_time);
        assert_eq!(items(&some), in_time);
        assert_eq!(some["incomplete"], true);
        assert_eq!(some["unread"], true);
        for item in some["items"].as_array().unwrap() {
            assert!(all["items"].as_array().unwrap().contains(item));
        }
    }
}

#[cfg(target_os = "linux")]
mod personal {
    use super::*;
    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::{
            applicant_checks, writing_store::store_openings as writing_openings,
        },
        applicant_enrollment_review::local_letter_test_owner as owner,
        campaign_materials::{
            letter_draft::file, prepared_letter, standalone_letter::tests::LetterFixture,
        },
    };

    struct Applicant {
        owner: owner::Fixture,
        fixture: LetterFixture,
        reference: Value,
    }

    fn applicant() -> Applicant {
        let applicant = applicant_without_direction();
        owner::save_short(&applicant.owner);
        applicant
    }

    fn applicant_without_direction() -> Applicant {
        let owner = owner::initialized();
        let fixture = tauri::async_runtime::block_on(letter_fixture(&owner.root, false));
        let reference = provided_packet(&owner.root, &fixture);
        Applicant {
            owner,
            fixture,
            reference,
        }
    }

    /// Prepare one personal letter and save its edit as a file of its own.
    /// Returns the identity of that file's request.
    fn save_personal(applicant: &Applicant, number: usize) -> Uuid {
        let (config, root) = (&applicant.owner.config, &applicant.owner.root);
        let mut application = applicant.fixture.request.clone();
        application.operation_id = Some(Uuid::new_v4());
        // The shared fixture writes in English, which a saved direction never covers.
        application.language = "it".into();
        let expected = prepared_letter::expected(config, root, &application).unwrap();
        let operation = prepared_letter::prepare(
            &Reviews::default(),
            config,
            root,
            &application,
            &expected.intent,
        )
        .unwrap()
        .operation;
        let edit = request(
            anchor(&applicant.fixture, operation.clone()),
            None,
            wording(
                "Invented opening",
                &format!("Invented wording {number}"),
                "",
            ),
        );
        let id = Uuid::new_v4();
        prepared_letter::with_original(Some(config), root, &operation, |access| {
            let Outcome::Saved { revision } = save_with_access(root, edit.clone(), access)?.outcome
            else {
                panic!("expected a saved revision");
            };
            let selected: file::ReviewInput =
                serde_json::from_value(json!({"anchor":edit.anchor,"revisionId":revision.id}))
                    .unwrap();
            let review = json!(file::review_with_access(root, selected.clone(), access)?);
            let input = serde_json::from_value(json!({
                "review":selected,"requestId":id,"reviewDigest":review["file"]["reviewDigest"]
            }))
            .unwrap();
            file::save_with_access(root, input, access)?;
            Ok(())
        })
        .unwrap();
        id
    }

    /// The reply, then how often a store of the packet was opened and the
    /// applicant checked for it.
    fn counted(applicant: &Applicant, go_on: &mut dyn FnMut() -> bool) -> (Value, usize, usize) {
        store_openings::taken();
        applicant_checks::taken();
        let reply = saved_letters::read_while(
            Some(&applicant.owner.config),
            &applicant.owner.root,
            &list(&applicant.reference),
            go_on,
        );
        (
            json!(reply),
            store_openings::taken(),
            applicant_checks::taken(),
        )
    }

    #[test]
    #[ignore = "needs an isolated account"]
    fn many_personal_letters_are_read_under_one_applicant_check_and_a_changed_one_alone() {
        let applicant = applicant();
        let mut saved = vec![save_personal(&applicant, 0)];
        let (reply, openings, checks) = counted(&applicant, &mut || true);
        assert_eq!(items(&reply), 1);
        // Two openings of the packet and its five stores, one applicant check.
        assert_eq!((openings, checks), (10, 1));

        saved.extend((1..32).map(|number| save_personal(&applicant, number)));
        let (reply, openings, checks) = counted(&applicant, &mut || true);
        assert_eq!(items(&reply), 32);
        assert_eq!(reply["incomplete"], false);
        assert!(reply.get("unread").is_none());
        assert_eq!((openings, checks), (10, 1));

        // Another writer changes one letter while the letters are being read.
        let changed = saved[17].to_string();
        let mut committed = false;
        let (reply, openings, checks) = counted(&applicant, &mut || {
            if !std::mem::replace(&mut committed, true) {
                let db = rusqlite::Connection::open(
                    applicant.owner.root.join(crate::campaign_materials::FILE),
                )
                .unwrap();
                let rows = db
                    .execute(
                        "UPDATE letter_file_claims SET receipt=NULL WHERE request=?1",
                        [&changed],
                    )
                    .unwrap();
                assert_eq!(rows, 1);
            }
            true
        });
        assert_eq!(items(&reply), 31);
        assert_eq!(reply["incomplete"], true);
        assert!(reply["items"].as_array().unwrap().iter().all(|item| {
            item["personal"] == true && item["pin"]["origin"]["operationId"] != changed.as_str()
        }));
        // The read which saw the change is repeated once.
        assert_eq!((openings, checks), (15, 2));
        println!(
            "KAREERO_ACCOUNT_CHECK many_personal_letters_are_read_under_one_applicant_check_and_a_changed_one_alone"
        );
    }

    #[test]
    #[ignore = "needs an isolated account"]
    fn an_applicant_who_changes_during_the_read_releases_no_personal_letter() {
        let applicant = applicant();
        save_personal(&applicant, 0);
        save_personal(&applicant, 1);
        let ordinary = anchor(&applicant.fixture, applicant.fixture.originals[0].0.clone());
        let revision = super::super::saved(
            save(
                &applicant.owner.root,
                request(ordinary.clone(), None, wording("Invented opening", "", "")),
            )
            .unwrap(),
        );
        let input = claimed_letter_input(&applicant.owner.root, &ordinary, &revision);
        file::save(
            &applicant.owner.root,
            serde_json::from_value(input).unwrap(),
        )
        .unwrap();
        let (reply, ..) = counted(&applicant, &mut || true);
        assert_eq!(items(&reply), 3);

        // The first letter asked about is the ordinary one, which the first
        // pass reads before the applicant is checked.
        let mut retired = false;
        let (reply, ..) = counted(&applicant, &mut || {
            if !std::mem::replace(&mut retired, true) {
                owner::retire(&applicant.owner);
            }
            true
        });
        assert!(retired);
        assert_eq!(items(&reply), 1);
        assert!(reply["items"][0].get("personal").is_none());
        assert_eq!(reply["incomplete"], true);
        assert!(reply.get("unread").is_none());
        println!(
            "KAREERO_ACCOUNT_CHECK an_applicant_who_changes_during_the_read_releases_no_personal_letter"
        );
    }

    #[test]
    #[ignore = "needs an isolated account"]
    fn letters_of_as_many_writing_directions_are_all_listed() {
        let applicant = applicant_without_direction();
        // The first letter is prepared before any writing direction is saved.
        save_personal(&applicant, 0);
        writing_openings::taken();
        let (reply, ..) = counted(&applicant, &mut || true);
        assert_eq!(items(&reply), 1);
        let for_one = writing_openings::taken();
        assert!(for_one > 0);

        let mut direction = owner::save_short(&applicant.owner);
        save_personal(&applicant, 1);
        for number in 2..32 {
            direction = owner::revise(
                &applicant.owner,
                &direction,
                &format!("Invented direction {number}"),
            );
            save_personal(&applicant, number);
        }
        // Each opened direction held for the whole read would take more change
        // monitors than one person's programs may use by default.
        writing_openings::taken();
        let (all, openings, checks) = counted(&applicant, &mut || true);
        assert_eq!(items(&all), 32);
        assert_eq!(all["incomplete"], false);
        assert_eq!(writing_openings::taken(), for_one);
        assert_eq!((openings, checks), (10, 1));

        for in_time in [0, 2] {
            let mut asked = 0;
            let (some, ..) = counted(&applicant, &mut || {
                asked += 1;
                asked <= in_time
            });
            assert_eq!(items(&some), in_time);
            assert_eq!(some["incomplete"], true);
            assert_eq!(some["unread"], true);
            for item in some["items"].as_array().unwrap() {
                assert!(all["items"].as_array().unwrap().contains(item));
            }
        }
        println!("KAREERO_ACCOUNT_CHECK letters_of_as_many_writing_directions_are_all_listed");
    }
}
