//! Refuse the file watches of a preparation and a save from each one in turn,
//! and require the answer to say truthfully what was written.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::{
    route_checks::{self, Between, Waits},
    watch_shortage,
};
use std::path::Path;

/// The status of an answer, or why the command gave none.
fn status_of(company: &Company<'_>, (command, input): Call) -> String {
    match get_ipc_response(company.main, native_request(command, input)) {
        Ok(body) => body.deserialize::<Value>().unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned(),
        Err(error) => error.as_str().unwrap_or("refused").to_owned(),
    }
}

/// Whether the saved-goal visit still answers commands.
fn open(company: &Company<'_>) -> bool {
    company
        .entries
        .current_company_child(company.caller, company.entry)
        .is_ok()
}

/// A shortage tells whether it ended the visit, and never names it otherwise.
fn names_the_visit(company: &Company<'_>, answer: &str) {
    match answer {
        "watch_limit" => assert!(open(company), "a closed visit was not named"),
        "watch_limit_closed" => assert!(!open(company), "an open visit was named closed"),
        _ => {}
    }
}

fn preparation(company: &Company<'_>) -> Call {
    company.input(DRAFT_COMMAND, "prepare", json!({}))
}

/// Prepare an application and return its save.
fn offered_save(company: &Company<'_>) -> Call {
    let offer = company.prepared();
    company.input(
        DRAFT_COMMAND,
        "save",
        json!({
            "requestId":offer["requestId"],
            "fileVersionId":offer["documents"][0]["fileVersionId"],
            "introduction":INTRODUCTION,
        }),
    )
}

/// The same request asked passively.
fn check_of((command, mut input): Call) -> Call {
    input["operation"] = json!("check");
    (command, input)
}

#[derive(Default)]
struct Seen {
    unwritten: usize,
    prepared_again: usize,
    closed: usize,
    unconfirmed: usize,
    saved: usize,
}

impl Entries {
    pub(crate) fn refuse_file_watches_to_a_draft(
        profile: &Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
        database: &Path,
    ) {
        import_cv(profile);
        let journal = database.with_file_name("followed-companies.sqlite3-journal");
        let files = [database.to_path_buf(), journal];
        let read = || files.clone().map(|path| std::fs::read(path).unwrap());
        let restore = |stored: &[Vec<u8>; 2]| {
            for (path, bytes) in files.iter().zip(stored) {
                std::fs::write(path, bytes).unwrap();
            }
        };
        // A refused command can end its visit, so each one opens its own.
        let opened = |run: &mut dyn FnMut(&mut Company<'_>)| {
            with_company(profile, issuer, goal, follow, |mut company| {
                run(&mut company);
            });
        };
        let original = read();

        // How many file watches a preparation and a save ask for.
        let mut counts = [0; 2];
        opened(&mut |company| {
            let before = watch_shortage::asked();
            assert_eq!(status_of(company, preparation(company)), "ready");
            counts[0] = watch_shortage::asked() - before;
        });
        opened(&mut |company| {
            let save = offered_save(company);
            let before = watch_shortage::asked();
            assert_eq!(status_of(company, save), "saved");
            counts[1] = watch_shortage::asked() - before;
        });
        restore(&original);
        assert!(counts.iter().all(|count| *count > 1));

        for allowed in 0..=counts[0] {
            opened(&mut |company| {
                watch_shortage::refuse_after(allowed);
                let answer = status_of(company, preparation(company));
                watch_shortage::lift();
                names_the_visit(company, &answer);
                if allowed < counts[0] {
                    assert!(
                        answer == "watch_limit" || answer == "watch_limit_closed",
                        "preparation with {allowed} file watches answered {answer}"
                    );
                } else {
                    assert_eq!(answer, "ready", "preparation with {allowed} file watches");
                }
                assert!(read() == original, "a preparation wrote");
            });
        }

        // With room for only a few more, the watches are free again by the
        // time of the answer, and the refusal is still named.
        let mut short = 0;
        for room in [1, 4, 8, 16, 24, 40] {
            opened(&mut |company| {
                watch_shortage::hold_at_most(watch_shortage::held() + room);
                let answer = status_of(company, preparation(company));
                watch_shortage::lift();
                names_the_visit(company, &answer);
                assert!(
                    matches!(
                        answer.as_str(),
                        "watch_limit" | "watch_limit_closed" | "ready"
                    ),
                    "preparation with room for {room} answered {answer}"
                );
                short += usize::from(answer != "ready");
            });
        }
        assert!(short > 1);

        let mut seen = Seen::default();
        for allowed in 0..=counts[1] {
            opened(&mut |company| {
                let save = offered_save(company);
                let check = check_of(save.clone());
                watch_shortage::refuse_after(allowed);
                let answer = status_of(company, save.clone());
                watch_shortage::lift();
                let unchanged = read() == original;
                names_the_visit(company, &answer);
                match answer.as_str() {
                    "watch_limit" | "watch_limit_closed" => {
                        assert!(unchanged, "nothing written, and the store changed");
                        seen.unwritten += 1;
                        // The request cannot be written. A visit which stayed open
                        // reads the company again, as the screen does, and
                        // prepares a new one.
                        assert_ne!(status_of(company, save), "saved");
                        assert!(read() == original);
                        if answer == "watch_limit" {
                            company.read_again();
                            assert_eq!(status_of(company, preparation(company)), "ready");
                            seen.prepared_again += 1;
                        } else {
                            seen.closed += 1;
                        }
                    }
                    "unconfirmed" => {
                        assert!(!unchanged, "an unwritten draft stayed unconfirmed");
                        seen.unconfirmed += 1;
                        assert_eq!(status_of(company, check), "saved");
                    }
                    "saved" => {
                        assert!(!unchanged);
                        seen.saved += 1;
                    }
                    other => panic!("a save with {allowed} file watches answered {other}"),
                }
            });
            restore(&original);
        }
        assert!(seen.unwritten > 1 && seen.prepared_again > 0 && seen.closed > 0);
        assert!(seen.unconfirmed > 0 && seen.saved > 0);

        // The change of a file before the first write says so too, and a
        // save which the shortage did not cause is not named after it.
        opened(&mut |company| {
            let save = offered_save(company);
            let documents = profile.join("career-documents.sqlite3");
            let away = documents.with_extension("away");
            let (copied, kept) = (documents.clone(), away.clone());
            let (answer, admitted) = route_checks::answer_to_a_change_of(
                Waits::Admission,
                Between::RouteAndOwnFacts,
                move || {
                    std::fs::rename(&copied, &kept).unwrap();
                    std::fs::copy(&kept, &copied).unwrap();
                },
                || status_of(company, save),
            );
            std::fs::rename(away, documents).unwrap();
            assert!(!admitted);
            assert_eq!(answer, "not_saved");
            assert!(read() == original);
        });

        // Watches refused just after the first write was allowed.
        opened(&mut |company| {
            let save = offered_save(company);
            let check = check_of(save.clone());
            let (answer, admitted) = route_checks::answer_to_a_change_of(
                Waits::Admission,
                Between::OwnFactsAndRoute,
                || watch_shortage::refuse_after(0),
                || status_of(company, save),
            );
            watch_shortage::lift();
            assert!(admitted);
            assert_eq!(answer, "unconfirmed");
            assert_eq!(status_of(company, check), "saved");
        });
        restore(&original);

        // The watch needed after the write is open before it begins, so no
        // further one has to be free from the first change on.
        opened(&mut |company| {
            let save = offered_save(company);
            let (answer, admitted) = route_checks::answer_to_a_change_of(
                Waits::Admission,
                Between::OwnFactsAndRoute,
                || watch_shortage::hold_at_most(watch_shortage::held()),
                || status_of(company, save),
            );
            watch_shortage::lift();
            assert!(admitted);
            assert_eq!(answer, "saved", "with no further watch free");
        });
        restore(&original);

        // After the write, another program takes the watch which the writer
        // gives back. Only the held one is then free, and it reads the
        // receipt. With one less, Check gives the answer.
        for (taken, expected) in [(1, "saved"), (2, "unconfirmed")] {
            opened(&mut |company| {
                let save = offered_save(company);
                let check = check_of(save.clone());
                let (answer, _) = route_checks::answer_to_a_change_of(
                    Waits::Written,
                    Between::OwnFactsAndRoute,
                    move || watch_shortage::hold_at_most(watch_shortage::held() - taken),
                    || status_of(company, save),
                );
                watch_shortage::lift();
                assert_eq!(answer, expected, "with {taken} watches taken");
                assert_eq!(status_of(company, check), "saved");
            });
            restore(&original);
        }
    }
}
