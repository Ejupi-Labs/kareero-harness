//! A person can press a second action of the company page before the first has
//! answered. Each command waits its turn and the page stays open.
use super::*;
use std::{path::Path, sync::mpsc, time::Duration};
use tauri::ipc::InvokeResponse;

const REPLY: Duration = Duration::from_secs(30);
/// Long enough for one command to take its place before the next is sent.
const ARRIVAL: Duration = Duration::from_millis(200);

type Reply = mpsc::Receiver<Result<Value, Value>>;

/// Send one command and return before it answers.
fn send(main: &WebviewWindow<MockRuntime>, (command, input): Call) -> Reply {
    let (answered, reply) = mpsc::channel();
    let webview: &tauri::Webview<MockRuntime> = main.as_ref();
    webview.clone().on_message(
        native_request(command, input),
        Box::new(move |_, _, response, _, _| {
            let _ = answered.send(match response {
                InvokeResponse::Ok(body) => Ok(body.deserialize::<Value>().unwrap()),
                InvokeResponse::Err(InvokeError(error)) => Err(error),
            });
        }),
    );
    reply
}

fn answer(reply: &Reply) -> Value {
    reply
        .recv_timeout(REPLY)
        .expect("a command did not answer")
        .unwrap_or_else(|error| panic!("a command was refused: {error}"))
}

impl Entries {
    /// Send the commands which the screen sends, as they are registered, while
    /// one before them has not answered.
    pub(crate) fn answer_overlapping_company_commands(
        profile: &Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
    ) {
        import_cv(profile);
        let entries = Arc::new(Entries::default());
        let app = mock_builder()
            .manage(Arc::clone(&entries))
            .invoke_handler(tauri::generate_handler![
                read_followed_companies_shelf,
                super::super::super::commands::read_followed_company,
                super::super::super::open_application::visit_open_application,
                super::super::super::priorities::visit_company_priorities,
                super::super::super::super::employer_decisions::experience::visit_company_note
            ])
            .build(employer_context_and(&["read_followed_company"]))
            .unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .build()
            .unwrap();
        let caller = Caller::from_window(&main).unwrap();
        assert_eq!(caller.profile, profile);
        let parent = enter(&entries, &caller, issuer, goal);
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let shelf = answer(&send(
            &main,
            ("read_followed_companies_shelf", json!({"entry":entry})),
        ));
        let company = shelf["companies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                entries
                    .with_company_records(&caller, entry, |records| {
                        let row = records
                            .selected(entry, row["company"].as_str().unwrap().parse().unwrap())?;
                        Ok(row.saved.original_receipt().receipt().request == follow)
                    })
                    .unwrap()
            })
            .expect("the followed company")["company"]
            .clone();
        let read = || {
            (
                "read_followed_company",
                json!({"entry":entry,"company":company}),
            )
        };
        let note = |evidence: &Value| {
            (
                COMPANY_NOTE,
                json!({"entry":entry,"action":"open-company","evidence":evidence}),
            )
        };
        let prepare = |evidence: &Value| {
            (
                DRAFT_COMMAND,
                json!({"operation":"prepare","entry":entry,"evidence":evidence}),
            )
        };
        let priorities = |evidence: &Value| {
            (
                PRIORITIES,
                json!({"operation":"read","entry":entry,"evidence":evidence}),
            )
        };
        let open = || entries.current_company_child(&caller, entry).is_ok();
        let mut evidence = answer(&send(&main, read()))["evidence"].clone();

        for note_first in [true, false] {
            let held = tauri::async_runtime::block_on(entries.company_turn()).unwrap();
            let mut calls = [note(&evidence), prepare(&evidence)];
            if !note_first {
                calls.reverse();
            }
            let replies: Vec<Reply> = calls
                .into_iter()
                .chain([priorities(&evidence), read()])
                .map(|call| {
                    let reply = send(&main, call);
                    std::thread::sleep(ARRIVAL);
                    reply
                })
                .collect();
            assert!(replies.iter().all(|reply| reply.try_recv().is_err()));
            drop(held);
            assert_eq!(answer(&replies[0])["status"], "ready");
            assert_eq!(answer(&replies[1])["status"], "ready");
            // The priorities answered too, or `answer` would have stopped here.
            answer(&replies[2]);
            evidence = answer(&replies[3])["evidence"].clone();
            assert!(open(), "the company page was closed");
        }

        // Nothing holds the turn here: the second arrives while the first runs.
        for _ in 0..4 {
            let replies = [
                send(&main, note(&evidence)),
                send(&main, prepare(&evidence)),
            ];
            for reply in &replies {
                assert_eq!(answer(reply)["status"], "ready");
            }
            assert!(open(), "the company page was closed");
        }

        // A command whose turn does not come is not run.
        entries.wait_for_the_turn_at_most(Duration::from_millis(50));
        let held = tauri::async_runtime::block_on(entries.company_turn()).unwrap();
        for call in [
            note(&evidence),
            prepare(&evidence),
            priorities(&evidence),
            read(),
        ] {
            let refused = send(&main, call).recv_timeout(REPLY).unwrap();
            assert_eq!(refused, Err(json!("busy")));
        }
        drop(held);
        assert!(open(), "the company page was closed");
        assert_eq!(answer(&send(&main, prepare(&evidence)))["status"], "ready");
    }
}
