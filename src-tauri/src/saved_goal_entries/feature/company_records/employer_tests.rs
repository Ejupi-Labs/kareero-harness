//! Exercise the real registered command with an enrolled account and two
//! identically named employers. Only the local application runtime is a mock.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::route_checks, company_shelf::follow::SourceCheckResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{
    App, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody, InvokeError, InvokeResponse, InvokeResponseBody},
    test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

mod application_history_visit;
mod open_application_visit;
mod priority_visit;
mod renumbered_visit;

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct FollowIdentity {
    request: Uuid,
    goal: Uuid,
    company: Uuid,
    association: Uuid,
    observation: Uuid,
}

impl From<FollowReceipt> for FollowIdentity {
    fn from(receipt: FollowReceipt) -> Self {
        assert!(receipt.outcome == FollowOutcome::Saved);
        Self {
            request: receipt.request,
            goal: receipt.goal,
            company: receipt.company,
            association: receipt.association,
            observation: receipt.observation,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CompanySubject {
    handle: Uuid,
    original: FollowIdentity,
    label: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ColdEvidence {
    goal: Uuid,
    employer: CompanySubject,
    namesake: CompanySubject,
    owner: Value,
    opening: Value,
    broader: Value,
    closure: Value,
    retired_entry: Uuid,
    retired_original: Value,
    retired_review: Value,
    draft_history_digest: [u8; 32],
    application_history_digest: [u8; 32],
}

const PERSONAL_EXPERIENCE: &str = "I met the workshop team. Ask about part-time schedules.";
const PRIVATE_COMMAND: &str = "visit_private_experience";
const DRAFT_COMMAND: &str = "visit_open_application";
const APPLICATION_HISTORY: &str = "visit_my_application_history";
const PRIORITIES: &str = "visit_company_priorities";
const COMPANY_NOTE: &str = "visit_company_note";
const COMPANY_SHELF: &str = "read_followed_companies_shelf";
const DISPATCH_PROBE: &str = "company_note_dispatch_probe";

#[tauri::command]
fn company_note_dispatch_probe() -> bool {
    true
}

const DISTINCT_EXPERIENCE: &str = "Ask the other workshop about evening shifts.";

/// The shipping commands answer on a worker, where a test can neither count
/// nor change anything. These run their work on the thread of the test, under
/// the same names. The turn and the worker have cases of their own. A command
/// can only be registered beside its definition, so the others are here too.
mod on_this_thread {
    use super::*;

    #[tauri::command]
    fn visit_open_application(
        window: WebviewWindow<MockRuntime>,
        state: tauri::State<'_, Arc<Entries>>,
        request: tauri::ipc::Request<'_>,
    ) -> Result<Value, FollowedCompanyShelfError> {
        use super::super::open_application as draft;
        let (caller, action) = draft::accept_draft_command(&window, request.body())?;
        draft::answer_draft_command(&window, &state, &caller, action)
    }

    #[tauri::command]
    fn visit_company_priorities(
        window: WebviewWindow<MockRuntime>,
        state: tauri::State<'_, Arc<Entries>>,
        request: tauri::ipc::Request<'_>,
    ) -> Result<Value, FollowedCompanyShelfError> {
        use super::super::priorities;
        let (caller, action) = priorities::accept_priorities_command(&window, request.body())?;
        priorities::answer_priorities_command(&window, &state, &caller, action)
    }

    pub(super) fn commands()
    -> impl Fn(tauri::ipc::Invoke<MockRuntime>) -> bool + Send + Sync + 'static {
        tauri::generate_handler![
            read_followed_companies_shelf,
            super::super::super::employer_decisions::visit_employer_decisions,
            super::super::super::employer_decisions::experience::visit_private_experience,
            visit_open_application,
            super::super::application_history::visit_my_application_history,
            visit_company_priorities,
            super::super::super::employer_decisions::experience::visit_company_note,
            super::company_note_dispatch_probe
        ]
    }
}

fn employer_window(
    profile: &std::path::Path,
) -> (
    App<MockRuntime>,
    Arc<Entries>,
    WebviewWindow<MockRuntime>,
    Caller,
) {
    let entries = Arc::new(Entries::default());
    let app = mock_builder()
        .manage(Arc::clone(&entries))
        .invoke_handler(on_this_thread::commands())
        .build(employer_context())
        .unwrap();
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    let caller = Caller::from_window(&main).unwrap();
    assert_eq!(caller.profile, profile);
    (app, entries, main, caller)
}

fn enter(entries: &Entries, caller: &Caller, issuer: &dyn ApplicantAuthority, goal: Uuid) -> Uuid {
    let parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(caller, parent, goal, Some(issuer))
        .unwrap();
    parent
}

fn native_request(command: &str, input: Value) -> InvokeRequest {
    let envelope = if matches!(command, DRAFT_COMMAND | PRIORITIES | APPLICATION_HISTORY) {
        json!({"request":input})
    } else {
        json!({"input":input})
    };
    InvokeRequest {
        cmd: command.into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: InvokeBody::Json(envelope),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    }
}

fn native_response(
    main: &WebviewWindow<MockRuntime>,
    command: &str,
    input: Value,
) -> Result<InvokeResponseBody, Value> {
    let call = || get_ipc_response(main, native_request(command, input));
    // These commands answer on a worker, where nothing is counted. The stores
    // of the note and the history are counted directly.
    if matches!(command, COMPANY_NOTE | APPLICATION_HISTORY | COMPANY_SHELF) {
        return route_checks::none_on_this_thread(call);
    }
    // A command which answers on this thread also shows its route checks.
    route_checks::few_in_each_answer_unless_refused(call)
}

fn save_note_while_dispatch_stays_live(
    main: &WebviewWindow<MockRuntime>,
    company: Uuid,
    input: Value,
) -> Value {
    use crate::applicant_enrollment_bootstrap::linux::anchor::report_store::experience_store;
    use std::{sync::mpsc, thread, time::Duration};

    const DISPATCH_LIMIT: Duration = Duration::from_secs(3);
    const WORK_LIMIT: Duration = Duration::from_secs(15);
    let (entered, entered_rx) = mpsc::channel();
    let (permit_probe, permit_probe_rx) = mpsc::channel();
    let (release, release_rx) = mpsc::channel();
    let (returned, returned_rx) = mpsc::channel();
    let (saved, saved_rx) = mpsc::channel();
    let (probed, probed_rx) = mpsc::channel();
    let (finished, finished_rx) = mpsc::channel();

    experience_store::with_write_pause(
        company,
        move || {
            if entered.send(()).is_ok() && permit_probe.send(()).is_ok() {
                let _ = release_rx.recv_timeout(WORK_LIMIT);
            }
        },
        || {
            let webview: &tauri::Webview<MockRuntime> = main.as_ref();
            let webview = webview.clone();
            let dispatch = thread::spawn(move || {
                webview.clone().on_message(
                    native_request(COMPANY_NOTE, input),
                    Box::new(move |_, _, reply, _, _| {
                        let _ = saved.send(reply);
                    }),
                );
                let _ = returned.send(());
                // Only the writer inside the verified store can enable this probe.
                if permit_probe_rx.recv_timeout(WORK_LIMIT).is_err() {
                    let _ = finished.send(());
                    return;
                }
                let mut probe = native_request(DISPATCH_PROBE, Value::Null);
                probe.callback = CallbackFn(2);
                probe.error = CallbackFn(3);
                webview.on_message(
                    probe,
                    Box::new(move |_, _, reply, _, _| {
                        let _ = probed.send(reply);
                    }),
                );
                let _ = finished.send(());
            });
            let work_entered = entered_rx.recv_timeout(WORK_LIMIT);
            let dispatch_returned = returned_rx.recv_timeout(DISPATCH_LIMIT);
            let independent_reply = if dispatch_returned.is_ok() {
                probed_rx.recv_timeout(DISPATCH_LIMIT).ok()
            } else {
                None
            };
            let premature_reply = saved_rx.try_recv();
            let work_released = release.send(());
            let save_reply = saved_rx.recv_timeout(WORK_LIMIT);
            if finished_rx.recv_timeout(DISPATCH_LIMIT).is_ok() {
                dispatch.join().expect("The controlled dispatcher failed");
            } else {
                panic!("The controlled dispatcher did not retire");
            }
            // The synchronous baseline can finish normally after release,
            // while still failing its earlier dispatch proof.
            assert!(
                work_entered.is_ok(),
                "Save did not reach the protected write"
            );
            assert!(
                dispatch_returned.is_ok(),
                "The real Save blocked desktop IPC dispatch"
            );
            assert!(matches!(premature_reply, Err(mpsc::TryRecvError::Empty)));
            assert!(
                work_released.is_ok(),
                "Save exited the protected pause before release"
            );
            let independent_ok = match independent_reply {
                Some(InvokeResponse::Ok(body)) => body.deserialize::<bool>().ok() == Some(true),
                _ => false,
            };
            assert!(
                independent_ok,
                "Independent IPC did not finish on the same dispatcher while Save was pending"
            );
            let reply = match save_reply.expect("Save did not settle after release") {
                InvokeResponse::Ok(body) => Ok(body),
                InvokeResponse::Err(InvokeError(value)) => Err(value),
            };
            decode_employer_reply(COMPANY_NOTE, reply)
        },
    )
}

fn native_reply(main: &WebviewWindow<MockRuntime>, command: &str, input: Value) -> Value {
    decode_employer_reply(command, native_response(main, command, input))
}

fn resolve_company(
    entries: &Entries,
    caller: &Caller,
    child: Uuid,
    published: &Value,
) -> CompanySubject {
    let handle = Uuid::parse_str(published["company"].as_str().unwrap()).unwrap();
    entries
        .with_company_records(caller, child, |records| {
            let row = records.selected(child, handle)?;
            assert_eq!(
                serde_json::to_value(row.summary(handle)).unwrap(),
                *published
            );
            Ok(CompanySubject {
                handle,
                original: (*row.saved.original_receipt().receipt()).into(),
                label: serde_json::to_value(row.saved.label()).unwrap(),
            })
        })
        .unwrap()
}

/// Remove the database and journal which a set up of private notes created.
fn remove_note_pair(folder: &std::path::Path) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            remove_note_pair(&entry.path());
        } else if entry
            .file_name()
            .to_string_lossy()
            .starts_with("private-employer-experiences.sqlite3")
        {
            std::fs::remove_file(entry.path()).unwrap();
        }
    }
}

impl Entries {
    pub(crate) fn prove_original_employer_choice<T: Eq>(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        follows: [FollowReceipt; 2],
        private_reason: &str,
        unchanged: impl Fn(),
        policy_owner: &std::path::Path,
        snapshot: impl Fn(bool) -> T,
    ) -> Value {
        let goal = follows[0].goal;
        assert_eq!(follows[1].goal, goal);
        let (_app, entries, main, caller) = employer_window(profile);
        let enter = || enter(&entries, &caller, issuer, goal);
        let request = |command: &str, input: Value| {
            let value = native_reply(&main, command, input);
            assert!(!value.to_string().contains(private_reason));
            if !matches!(command, PRIVATE_COMMAND | COMPANY_NOTE) {
                assert!(!value.to_string().contains(PERSONAL_EXPERIENCE));
                assert!(!value.to_string().contains(DISTINCT_EXPERIENCE));
            }
            value
        };
        let visit = |input| request("visit_employer_decisions", input);
        let history = |entry: Uuid| visit(json!({"entry":entry,"action":"shelf","after":null}));
        let parent = enter();
        let initial = history(parent);
        assert_eq!(initial["status"], "available");
        assert_eq!(initial["decisions"], json!([]));
        assert_eq!(initial["originals"], json!([]));
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let companies = request("read_followed_companies_shelf", json!({"entry":entry}));
        let rows = companies["companies"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let subject = |domain| {
            let row = rows
                .iter()
                .find(|row| row["officialDomain"] == domain)
                .unwrap();
            resolve_company(&entries, &caller, entry, row)
        };
        let employer = subject("alder.example");
        let namesake_subject = subject("other-alder.example");
        assert!(employer.original == follows[0].into());
        assert!(namesake_subject.original == follows[1].into());
        let choose = |company| {
            let key = entries
                .select_company_detail(&caller, Selected { entry, company })
                .unwrap();
            let detail = entries.read_current_company(&main, key).unwrap();
            assert_eq!(detail.evidence, key.evidence);
            key
        };
        let first = choose(employer.handle);
        let open_note = |evidence: Uuid| {
            request(
                COMPANY_NOTE,
                json!({
                    "entry":entry, "action":"open-company", "evidence":evidence,
                }),
            )
        };
        let write_note = |editor: &Value, text: &str| {
            request(
                COMPANY_NOTE,
                json!({
                    "entry":entry, "action":"save", "location":"company", "editor":editor, "text":text,
                }),
            )
        };
        // The ordinary command rejects every selector outside this company.
        for input in [
            json!({"entry":entry,"action":"open-company","evidence":first.evidence,"note":main.label()}),
            json!({"entry":entry,"action":"identify","evidence":first.evidence}),
            json!({"entry":entry,"action":"shelf","after":null}),
            json!({"entry":entry,"action":"open-company","evidence":first.evidence,"text":"not allowed"}),
        ] {
            assert!(request(COMPANY_NOTE, input).is_null());
        }
        // A current child can hold an unavailable individual action.
        assert_eq!(
            native_response(
                &main,
                COMPANY_NOTE,
                json!({
                    "entry":entry,"action":"open-company","evidence":Uuid::new_v4(),
                })
            )
            .err(),
            Some(json!("unavailable"))
        );
        // A first save which stopped right after its marker: the ordinary command
        // reports it, completes it once asked and reads the note again.
        let account = policy_owner.parent().unwrap();
        let record = account.join("private-employer-experiences.owner");
        let marker = account.join("private-employer-experiences.spent");
        let untouched = std::fs::read(&record).unwrap();
        std::os::unix::fs::OpenOptionsExt::mode(
            std::fs::OpenOptions::new().create_new(true).write(true),
            0o600,
        )
        .open(&marker)
        .unwrap();
        assert_eq!(open_note(first.evidence), json!({"status":"set-up-again"}));
        for action in ["set-up", "set-up", "finish-save"] {
            let shown = request(
                COMPANY_NOTE,
                json!({"entry":entry, "action":action, "evidence":first.evidence}),
            );
            assert_eq!(shown["status"], "ready");
            assert!(shown["text"].is_null());
        }
        // The rest of this visit starts from the unused store again.
        std::fs::remove_file(&marker).unwrap();
        std::fs::write(&record, &untouched).unwrap();
        remove_note_pair(profile);
        let original_note = open_note(first.evidence);
        assert_eq!(original_note["status"], "ready");
        assert!(original_note["text"].is_null());
        let stale_note = open_note(first.evidence);
        let editor = &original_note["editor"];
        assert_ne!(editor, &stale_note["editor"]);
        assert_eq!(write_note(editor, "   ")["status"], "invalid");
        let saved = save_note_while_dispatch_stays_live(
            &main,
            employer.original.company,
            json!({"entry":entry,"action":"save","location":"company",
                   "editor":editor,"text":PERSONAL_EXPERIENCE}),
        );
        assert_eq!(saved["status"], "recorded");
        assert_ne!(editor, &saved["editor"]);
        assert!(saved.get("text").is_none());
        assert_eq!(
            write_note(&stale_note["editor"], "lost draft")["status"],
            "conflict"
        );
        assert!(write_note(editor, "second submission").is_null());
        let check_note = |editor: &Value| {
            request(
                COMPANY_NOTE,
                json!({
                    "entry":entry, "action":"check", "editor":editor, "location":"company",
                }),
            )
        };
        let recovered = check_note(editor);
        assert_eq!(recovered["text"], PERSONAL_EXPERIENCE);
        assert_eq!(recovered["editor"], saved["editor"]);
        assert_eq!(check_note(editor), recovered);
        let same_words = write_note(&recovered["editor"], PERSONAL_EXPERIENCE);
        assert_eq!(same_words["status"], "recorded");
        assert_ne!(same_words["editor"], recovered["editor"]);
        assert!(same_words.get("text").is_none());
        assert!(check_note(editor).is_null());
        let corrected = write_note(
            &same_words["editor"],
            "My original appointment was on Thursday.",
        );
        assert_eq!(corrected["status"], "recorded");
        let removed = request(
            COMPANY_NOTE,
            json!({
                "entry":entry,"action":"remove","location":"company","editor":corrected["editor"],
            }),
        );
        assert_eq!(removed["status"], "recorded");
        assert!(removed.get("text").is_none());
        let absent = check_note(&corrected["editor"]);
        assert_eq!(absent["status"], "ready");
        assert!(absent["text"].is_null());
        assert_eq!(absent["editor"], removed["editor"]);
        let restored = write_note(&absent["editor"], PERSONAL_EXPERIENCE);
        assert_eq!(restored["status"], "recorded");
        assert_eq!(open_note(first.evidence)["text"], PERSONAL_EXPERIENCE);
        unchanged();
        let review = |evidence: Uuid| {
            visit(json!({"action":"review-exclusion","entry":entry,"evidence":evidence}))
        };
        let confirm = |review: &Value, scope: &str| {
            visit(json!({"action":"confirm-exclusion","entry":entry,"review":review,"scope":scope}))
        };
        let old = review(first.evidence);
        assert_eq!(old["status"], "ready");
        assert_eq!(old["applicableCoverage"], json!([]));
        assert_eq!(old["employer"]["officialDomain"], "alder.example");
        assert_eq!(old["owner"], initial["owner"]);
        let namesake = choose(namesake_subject.handle);
        assert_ne!(namesake.company, first.company);
        assert!(check_note(editor).is_null());
        // A real, distinct organization on the second host must be individually reviewable.
        let other_review = review(namesake.evidence);
        assert_eq!(other_review["status"], "ready");
        assert_eq!(
            other_review["employer"]["officialCue"],
            "other-alder.example/works"
        );
        let separate_note = open_note(namesake.evidence);
        assert_eq!(separate_note["status"], "ready");
        assert!(separate_note["text"].is_null());
        assert!(write_note(&restored["editor"], "must not move across companies").is_null());
        let distinct = write_note(&separate_note["editor"], DISTINCT_EXPERIENCE);
        assert_eq!(distinct["status"], "recorded");
        assert_eq!(open_note(namesake.evidence)["text"], DISTINCT_EXPERIENCE);
        assert_ne!(confirm(&old["review"], "this-goal")["status"], "excluded");
        assert_ne!(review(first.evidence)["status"], "ready");
        let key = choose(employer.handle);
        let identified = visit(json!({"entry":entry,"action":"identify","evidence":key.evidence}));
        assert_eq!(identified["status"], "verified");
        assert_eq!(identified["employer"], old["employer"]);
        assert!(identified.get("applicableCoverage").is_none());
        let abandoned = review(key.evidence);
        assert_eq!(abandoned["status"], "ready");
        visit(json!({"action":"leave-exclusion","entry":entry,"review":abandoned["review"]}));
        assert_ne!(
            confirm(&abandoned["review"], "all-goals")["status"],
            "excluded"
        );
        let one = review(key.evidence);
        assert_eq!(one["status"], "ready");
        assert_ne!(one["review"], one["original"]);
        assert_ne!(confirm(&one["original"], "this-goal")["status"], "excluded");
        unchanged();
        let draft_history_digest = open_application_visit::record(
            &main,
            profile,
            policy_owner,
            employer.handle,
            namesake_subject.handle,
            &choose,
            &snapshot,
        );
        priority_visit::record(
            &main,
            &entries,
            &caller,
            employer.handle,
            namesake_subject.handle,
            &choose,
            &snapshot,
        );
        let application_history_digest = application_history_visit::record(
            &main,
            employer.handle,
            namesake_subject.handle,
            &choose,
            &snapshot,
        );
        // Deliberate writes changed the company shelf pair. Issue a
        // fresh review before continuing the original employer decision journey.
        let key = choose(employer.handle);
        let one = review(key.evidence);
        assert_eq!(one["status"], "ready");
        let result = confirm(&one["review"], "this-goal");
        assert_eq!(result["status"], "excluded");
        assert_eq!(result["decision"]["scope"], "this-goal");
        assert_eq!(result["decision"]["employer"], old["employer"]);
        assert_ne!(confirm(&one["review"], "all-goals")["status"], "excluded");
        let check = |entry: Uuid, original: &Value| {
            visit(json!({"entry":entry,"action":"check","original":original}))
        };
        assert_eq!(check(entry, &one["original"]), result);
        let duplicate = review(key.evidence);
        assert_eq!(duplicate["applicableCoverage"], json!(["this-goal"]));
        // A forged selection of the disabled scope cannot even append an
        // already-excluded receipt. The original list below must still have two entries.
        assert!(confirm(&duplicate["review"], "this-goal").is_null());
        let all = review(key.evidence);
        assert_eq!(all["status"], "ready");
        assert_eq!(all["applicableCoverage"], json!(["this-goal"]));
        let wide = confirm(&all["review"], "all-goals");
        assert_eq!(wide["status"], "excluded");
        assert_eq!(wide["decision"]["scope"], "all-goals");
        let both = review(key.evidence);
        assert_eq!(
            both["applicableCoverage"],
            json!(["this-goal", "all-goals"])
        );
        assert!(confirm(&both["review"], "all-goals").is_null());
        let excluded = choose(employer.handle);
        open_application_visit::assert_excluded(&main, excluded);
        let other = choose(namesake_subject.handle);
        assert_eq!(review(other.evidence)["applicableCoverage"], json!([]));
        let key = choose(employer.handle);
        let pending = entries.begin_official_check(&main, key).unwrap();
        entries
            .finish_official_check(&main, pending, SourceCheckResponse::WrongPublisher)
            .unwrap();
        let withdrawn = choose(employer.handle);
        assert_ne!(review(withdrawn.evidence)["status"], "ready");

        // A fresh Direct entry must recover the original from storage, even
        // after withdrawal. None of the previous view's handles remain valid.
        let returned = enter();
        assert_ne!(check(returned, &one["original"])["status"], "excluded");
        let page = history(returned);
        assert_eq!(page["status"], "available");
        assert_eq!(page["decisions"].as_array().unwrap().len(), 2);
        let originals = page["originals"].as_array().unwrap();
        assert_eq!(originals.len(), 2);
        let original = originals
            .iter()
            .find(|op| op["scope"] == "this-goal")
            .unwrap();
        let receipt = check(returned, &original["selector"]);
        assert_eq!(receipt["status"], "excluded");
        assert_eq!(receipt["decision"], result["decision"]);
        let row = page["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["scope"] == "this-goal")
            .unwrap();
        assert_eq!(row["employer"], old["employer"]);
        let undo = visit(
            json!({"entry":returned,"action":"review-reinstatement","decision":row["selector"]}),
        );
        assert_eq!(undo["status"], "ready");
        assert_eq!(undo["remaining"], json!(["all-goals"]));
        let reinstate = || {
            visit(
                json!({"entry":returned,"action":"confirm-reinstatement","review":undo["review"]}),
            )
        };
        let closed = reinstate();
        assert_eq!(closed["status"], "reinstated");
        assert_eq!(closed["decision"]["state"], "closed");
        assert_eq!(closed["applicableCoverage"], json!(["all-goals"]));
        assert_ne!(reinstate()["status"], "reinstated");
        let fresh = enter();
        let final_page = history(fresh);
        assert_eq!(final_page["originals"].as_array().unwrap().len(), 3);
        let rows = final_page["decisions"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .any(|row| row["state"] == "active" && row["scope"] == "all-goals")
        );
        assert!(rows.iter().any(|row| row["state"] == "closed"
            && row["scope"] == "this-goal"
            && row.get("selector").is_none()));
        // All deliberate edits belong to the writer. The new reader can
        // only confirm the current note against the immutable original files.
        {
            let broader = rows.iter().find(|row| row["state"] == "active").unwrap();
            let closed = rows.iter().find(|row| row["state"] == "closed").unwrap();
            let private = |input| native_reply(&main, PRIVATE_COMMAND, input);
            let from_history = |note: &Value| {
                private(json!({
                    "entry":fresh, "action":"open-history", "note":note,
                }))
            };
            assert!(from_history(&broader["selector"]).is_null());
            let current = from_history(&closed["note"]);
            assert_eq!(current["status"], "ready");
            assert_eq!(current["text"], PERSONAL_EXPERIENCE);
            // Even a genuine, currently usable history selector, editor and
            // revision never authorize the ordinary saved-company command.
            for forged in [
                json!({"entry":fresh,"action":"open-history","note":closed["note"]}),
                json!({"entry":fresh,"action":"save","location":"history","editor":current["editor"],"text":"wrong location"}),
                json!({"entry":fresh,"action":"remove","location":"history","editor":current["editor"]}),
                json!({"entry":fresh,"action":"check","location":"history","editor":current["editor"]}),
            ] {
                assert!(native_reply(&main, COMPANY_NOTE, forged).is_null());
            }
            for action in ["save", "check"] {
                let mut input = json!({"entry":fresh, "action":action,
                    "location":"company", "editor":current["editor"]});
                if action == "save" {
                    input["text"] = json!("wrong editor");
                }
                // The original company child is gone. A real Direct parent
                // handle cannot extend that private visit or retain its text.
                assert_eq!(
                    native_response(&main, COMPANY_NOTE, input).err(),
                    Some(json!("stale_parent"))
                );
            }
            let edited = private(json!({
                "entry":fresh, "action":"save", "editor":current["editor"], "location":"history",
                "text":"I spoke with the team again.",
            }));
            assert_eq!(edited["status"], "recorded");
            assert!(edited.get("text").is_none());
            assert!(native_reply(&main, COMPANY_NOTE, json!({
                "entry":fresh,"action":"check","location":"history","editor":current["editor"],
            })).is_null());
            assert_eq!(
                from_history(&broader["note"])["text"],
                "I spoke with the team again."
            );
            let unrelated = private(json!({
                "entry":fresh, "action":"remove", "editor":edited["editor"], "location":"history",
                "text":"unrelated",
            }));
            assert!(unrelated.is_null());
            let removed = private(json!({
                "entry":fresh, "action":"remove", "editor":edited["editor"], "location":"history",
            }));
            assert_eq!(removed["status"], "recorded");
            assert!(removed.get("text").is_none());
            let recovered = private(json!({
                "entry":fresh, "action":"check", "editor":edited["editor"], "location":"history",
            }));
            assert_eq!(recovered["status"], "ready");
            assert!(recovered["text"].is_null());
            assert_ne!(
                private(json!({
                    "entry":fresh, "action":"check", "editor":current["editor"], "location":"history",
                }))["status"],
                "ready"
            );
            let again = private(json!({
                "entry":fresh, "action":"save", "editor":recovered["editor"], "location":"history",
                "text":PERSONAL_EXPERIENCE,
            }));
            assert_eq!(again["status"], "recorded");
            assert!(again.get("text").is_none());
        }
        // A note opened from History holds no company files, so only the visit
        // itself can refuse a change of the goal in the note store's answer.
        {
            let note = &rows.iter().find(|row| row["state"] == "closed").unwrap()["note"];
            let input = json!({"entry":fresh,"action":"open-history","note":note});
            let open = || get_ipc_response(&main, native_request(PRIVATE_COMMAND, input.clone()));
            let (reply, questions) = route_checks::questions(open);
            assert!(reply.is_ok() && questions > 1);
            let journal = profile.join("goals.sqlite3-journal");
            let pass_a_journal_by = move || {
                std::fs::File::create_new(&journal).unwrap();
                std::fs::remove_file(&journal).unwrap();
            };
            let (reply, allowed) = route_checks::answer_to_a_later_change(
                questions - 1,
                route_checks::Between::RouteAndOwnFacts,
                pass_a_journal_by,
                open,
            );
            assert!(!allowed, "a note was read beside a new goal journal");
            assert!(reply.is_err());
        }
        application_history_visit::refuse_agent(&entries, &main, &caller, issuer, goal);
        serde_json::to_value(ColdEvidence {
            goal,
            employer,
            namesake: namesake_subject,
            owner: initial["owner"].clone(),
            opening: result["decision"].clone(),
            broader: wide,
            closure: closed,
            retired_entry: returned,
            retired_original: original["selector"].clone(),
            retired_review: undo["review"].clone(),
            draft_history_digest,
            application_history_digest,
        })
        .unwrap()
    }

    pub(crate) fn prove_cold_employer_choice(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        handoff: Value,
    ) {
        let expected: ColdEvidence = serde_json::from_value(handoff).unwrap();
        let (_app, entries, main, caller) = employer_window(profile);
        let visit = |input| native_reply(&main, "visit_employer_decisions", input);
        let page = |entry| visit(json!({"entry":entry,"action":"shelf","after":null}));
        let check = |entry, original: &Value| {
            visit(json!({"entry":entry,"action":"check","original":original}))
        };
        // Only a new Direct goal entry can issue this process's selectors.
        // Old capabilities are passed exclusively to negative probes.
        let fresh = enter(&entries, &caller, issuer, expected.goal);
        assert_ne!(fresh, expected.retired_entry);
        assert!(page(expected.retired_entry).is_null());
        assert!(check(fresh, &expected.retired_original).is_null());
        assert!(check(fresh, &expected.retired_review).is_null());

        let history = page(fresh);
        assert_eq!(history["status"], "available");
        assert_eq!(history["owner"], expected.owner);
        assert!(history["next"].is_null());
        let decisions = history["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 2);
        let broader = decisions
            .iter()
            .find(|row| row["scope"] == "all-goals")
            .unwrap();
        let closed = decisions
            .iter()
            .find(|row| row["scope"] == "this-goal")
            .unwrap();
        assert_eq!(broader["state"], "active");
        assert_eq!(closed["state"], "closed");
        assert!(closed.get("selector").is_none());
        assert!(!history.to_string().contains(PERSONAL_EXPERIENCE));
        assert_ne!(closed["note"], broader["note"]);
        assert_ne!(broader["note"], broader["selector"]);
        let private = |input| native_reply(&main, PRIVATE_COMMAND, input);
        let from_history = |note: &Value| {
            private(json!({
                "entry":fresh, "action":"open-history", "note":note,
            }))
        };
        assert!(from_history(&broader["selector"]).is_null());
        let current = from_history(&closed["note"]);
        assert_eq!(current["status"], "ready");
        assert_eq!(current["text"], PERSONAL_EXPERIENCE);
        assert_eq!(from_history(&broader["note"])["text"], PERSONAL_EXPERIENCE);
        assert_eq!(closed["employer"], expected.opening["employer"]);
        assert_eq!(closed["committedAt"], expected.opening["committedAt"]);
        assert_eq!(closed["closedAt"], expected.closure["decision"]["closedAt"]);
        assert_eq!(closed["applicableCoverage"], json!(["all-goals"]));

        let originals = history["originals"].as_array().unwrap();
        assert_eq!(originals.len(), 3);
        let read = |kind: &str, scope: &str| {
            let mut matching = originals
                .iter()
                .filter(|item| item["kind"] == kind && item["scope"] == scope);
            let original = matching
                .next()
                .expect("the applicable original was retained");
            assert!(matching.next().is_none());
            assert_eq!(original["employer"], expected.opening["employer"]);
            assert_ne!(original["selector"], expected.retired_original);
            assert_ne!(original["selector"], expected.retired_review);
            check(fresh, &original["selector"])
        };
        let opening = read("exclusion", "this-goal");
        assert_eq!(opening["status"], "excluded");
        assert_eq!(opening["decision"], expected.closure["decision"]);
        assert_eq!(opening["applicableCoverage"], json!(["all-goals"]));
        assert_eq!(
            read("exclusion", "all-goals"),
            expected.broader_with_current_coverage()
        );
        assert_eq!(read("reinstatement", "this-goal"), expected.closure);

        // The account still has both saved namesakes. The withdrawn
        // original remains the one checked above, under its distinct cue.
        let company_entry = entries
            .change_feature(
                &caller,
                fresh,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let companies = native_reply(
            &main,
            "read_followed_companies_shelf",
            json!({"entry":company_entry}),
        );
        let companies = companies["companies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|published| resolve_company(&entries, &caller, company_entry, published))
            .collect::<Vec<_>>();
        assert_eq!(companies.len(), 2);
        let selected = companies
            .iter()
            .find(|row| row.original == expected.employer.original)
            .unwrap();
        let namesake = companies
            .iter()
            .find(|row| row.original == expected.namesake.original)
            .unwrap();
        assert_ne!(selected.handle, namesake.handle);
        for fresh in [selected, namesake] {
            assert_ne!(fresh.handle, expected.employer.handle);
            assert_ne!(fresh.handle, expected.namesake.handle);
        }
        assert_eq!(selected.label, expected.employer.label);
        assert_eq!(namesake.label, expected.namesake.label);
        assert_eq!(selected.label["name"], namesake.label["name"]);
        assert_ne!(
            selected.label["officialDomain"],
            namesake.label["officialDomain"]
        );
        assert_eq!(
            selected.label["officialDomain"],
            expected.opening["employer"]["officialDomain"]
        );
        let key = entries
            .select_company_detail(
                &caller,
                Selected {
                    entry: company_entry,
                    company: selected.handle,
                },
            )
            .unwrap();
        let detail = entries.read_current_company(&main, key).unwrap();
        assert_eq!(detail.check_status, "wrong_publisher");
        let company_note = |evidence: Uuid| {
            native_reply(
                &main,
                COMPANY_NOTE,
                json!({
                    "entry":company_entry,"action":"open-company","evidence":evidence,
                }),
            )
        };
        assert!(company_note(key.evidence).is_null());
        let withdrawn =
            visit(json!({"entry":company_entry,"action":"identify","evidence":key.evidence}));
        assert_ne!(withdrawn["status"], "verified");
        priority_visit::read_cold(&main, key);
        application_history_visit::read_cold(&main, key, expected.application_history_digest);
        open_application_visit::read_cold(
            &entries,
            &main,
            &caller,
            key,
            namesake.handle,
            expected.draft_history_digest,
        );

        // A new process still sees only the note of the other, verified original.
        let other = entries
            .select_company_detail(
                &caller,
                Selected {
                    entry: company_entry,
                    company: namesake.handle,
                },
            )
            .unwrap();
        let other_detail = entries.read_current_company(&main, other).unwrap();
        assert_eq!(other_detail.evidence, other.evidence);
        let reopened = company_note(other.evidence);
        assert_eq!(reopened["status"], "ready");
        assert_eq!(reopened["text"], DISTINCT_EXPERIENCE);
        assert!(!reopened.to_string().contains(PERSONAL_EXPERIENCE));
        assert!(company_note(key.evidence).is_null());
    }
}

impl ColdEvidence {
    fn broader_with_current_coverage(&self) -> Value {
        let mut receipt = self.broader.clone();
        receipt["applicableCoverage"] = json!(["all-goals"]);
        receipt
    }
}

fn employer_context() -> tauri::Context<MockRuntime> {
    employer_context_and(&[])
}

/// The same authority for a fixture which registers further commands.
fn employer_context_and(further: &[&str]) -> tauri::Context<MockRuntime> {
    use tauri::utils::acl::{
        ExecutionContext,
        resolved::{Resolved, ResolvedCommand},
    };

    // Keep the installed configuration and profile lookup. Give only this
    // fixture its own local main-window authority for the registered handlers.
    let mut context = tauri::generate_context!();
    assert_production_employer_permissions(&mut context);
    let local_main = ResolvedCommand {
        context: ExecutionContext::Local,
        windows: vec!["main".parse().unwrap()],
        ..Default::default()
    };
    let resolved = Resolved {
        has_app_acl: true,
        allowed_commands: [
            "read_followed_companies_shelf",
            "visit_employer_decisions",
            PRIVATE_COMMAND,
            DRAFT_COMMAND,
            APPLICATION_HISTORY,
            PRIORITIES,
            COMPANY_NOTE,
            DISPATCH_PROBE,
        ]
        .into_iter()
        .chain(further.iter().copied())
        .map(|command| (command.into(), vec![local_main.clone()]))
        .collect(),
        ..Default::default()
    };
    *context.runtime_authority_mut() = tauri::runtime_authority!(Default::default(), resolved);
    context
}

fn decode_employer_reply(command: &str, response: Result<InvokeResponseBody, Value>) -> Value {
    match response {
        Ok(body) => body
            .deserialize::<Value>()
            .unwrap_or_else(|_| panic!("Invalid employer fixture IPC response body")),
        // Only the two controlled commands have a unit error. A retired
        // ordinary visit and all foreign transport errors must be explicit.
        Err(Value::Null) if matches!(command, "visit_employer_decisions" | PRIVATE_COMMAND) => {
            Value::Null
        }
        Err(Value::String(reason))
            if matches!(command, DRAFT_COMMAND | PRIORITIES | APPLICATION_HISTORY)
                && matches!(reason.as_str(), "unavailable" | "stale_parent") =>
        {
            Value::Null
        }
        Err(Value::String(reason)) if command == COMPANY_NOTE && reason == "unavailable" => {
            Value::Null
        }
        Err(_) => panic!("Unexpected employer fixture IPC response"),
    }
}

#[test]
fn production_employer_permissions_keep_both_controlled_commands_closed() {
    let mut context: tauri::Context<MockRuntime> = tauri::generate_context!();
    assert_production_employer_permissions(&mut context);
}

fn assert_production_employer_permissions(context: &mut tauri::Context<MockRuntime>) {
    let authority = context.runtime_authority_mut();
    assert!(
        authority
            .resolve_access(COMPANY_NOTE, "main", "main", &tauri::ipc::Origin::Local)
            .is_some()
    );
    assert!(
        authority
            .resolve_access(PRIORITIES, "main", "main", &tauri::ipc::Origin::Local)
            .is_some()
    );
    for (window, origin) in [
        ("main", tauri::ipc::Origin::Local),
        ("other", tauri::ipc::Origin::Local),
        (
            "main",
            tauri::ipc::Origin::Remote {
                url: "https://example.test/".parse().unwrap(),
            },
        ),
    ] {
        let expected = window == "main" && matches!(origin, tauri::ipc::Origin::Local);
        assert_eq!(
            authority
                .resolve_access(APPLICATION_HISTORY, window, window, &origin)
                .is_some(),
            expected
        );
    }
    for command in ["visit_employer_decisions", PRIVATE_COMMAND, DISPATCH_PROBE] {
        assert!(
            authority
                .resolve_access(command, "main", "main", &tauri::ipc::Origin::Local)
                .is_none()
        );
    }
    assert!(
        authority
            .resolve_access(
                "read_followed_companies_shelf",
                "main",
                "main",
                &tauri::ipc::Origin::Local
            )
            .is_some()
    );
    assert!(
        authority
            .resolve_access(DRAFT_COMMAND, "main", "main", &tauri::ipc::Origin::Local)
            .is_some()
    );
}

#[test]
fn controlled_employer_fixture_permissions_cover_only_its_local_main_handlers() {
    use tauri::ipc::Origin;
    let mut context = employer_context();
    assert_eq!(
        context.config().identifier,
        env!("KAREERO_DESKTOP_IDENTIFIER")
    );
    let authority = context.runtime_authority_mut();
    let remote = Origin::Remote {
        url: "https://example.test/".parse().unwrap(),
    };
    for command in [
        "read_followed_companies_shelf",
        "visit_employer_decisions",
        PRIVATE_COMMAND,
        DRAFT_COMMAND,
        APPLICATION_HISTORY,
        PRIORITIES,
        COMPANY_NOTE,
    ] {
        assert!(
            authority
                .resolve_access(command, "main", "main", &Origin::Local)
                .is_some()
        );
        assert!(
            authority
                .resolve_access(command, "other", "other", &Origin::Local)
                .is_none()
        );
        assert!(
            authority
                .resolve_access(command, "main", "main", &remote)
                .is_none()
        );
    }
    assert!(
        authority
            .resolve_access("read_followed_company", "main", "main", &Origin::Local)
            .is_none()
    );
}

#[test]
fn controlled_employer_fixture_preserves_a_native_unavailable_refusal() {
    let native = serde_json::to_value(Unavailable).unwrap();
    assert!(decode_employer_reply("visit_employer_decisions", Err(native.clone())).is_null());
    assert!(decode_employer_reply(COMPANY_NOTE, Err(json!("unavailable"))).is_null());
    assert!(decode_employer_reply(PRIVATE_COMMAND, Err(native)).is_null());
}

#[test]
#[should_panic(expected = "Unexpected employer fixture IPC response")]
fn controlled_employer_fixture_stops_on_a_transport_rejection() {
    decode_employer_reply(
        "visit_employer_decisions",
        Err(json!("Not registered in this test host")),
    );
}

// A company choice can change future eligibility but cannot retire an
// earlier application. Check the original while excluded and once restored.
#[cfg(feature = "protected-employer-discovery")]
impl Entries {
    pub(crate) fn with_interview_employer_evidence<T>(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        action: impl FnOnce(
            &DiscoveryEvidence,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let entries = Self::default();
        let caller = Caller {
            window: "main".into(),
            profile: profile.to_owned(),
        };
        let parent = enter(&entries, &caller, issuer, goal);
        let feature = SavedGoalFeature::VerifiedOpenings;
        let child = entries.change_feature(&caller, parent, feature, false, issuer)?;
        entries.with_feature_purpose_for(
            &caller,
            child,
            feature,
            ApplicantPurpose::EmployerDiscovery,
            issuer,
            |held| held.with_current_employer_decisions(action),
        )
    }

    pub(crate) fn restore_employer_under_original_goal(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        follows: [FollowReceipt; 2],
        [official_cue, other_cue]: [&str; 2],
        accepted_at: &str,
        unchanged: impl Fn(&dyn Fn()),
        (check_application, checkpoint): (impl Fn(bool), impl Fn()),
    ) {
        let [selected, namesake] = follows;
        let goal = selected.goal;
        assert_eq!(namesake.goal, goal);
        let (_app, entries, main, caller) = employer_window(profile);
        let enter = || enter(&entries, &caller, issuer, goal);
        let visit = |input| native_reply(&main, "visit_employer_decisions", input);
        let history = |entry: Uuid| visit(json!({"entry":entry,"action":"shelf","after":null}));
        let initial = history(enter());
        assert_eq!(initial["status"], "available");
        assert_eq!(initial["decisions"], json!([]));
        assert_eq!(initial["originals"], json!([]));

        let exclude = |receipt: FollowReceipt, cue: &str, scope: &str| {
            let entry = entries
                .change_feature(
                    &caller,
                    enter(),
                    SavedGoalFeature::FollowedCompanies,
                    false,
                    issuer,
                )
                .unwrap();
            let companies = native_reply(
                &main,
                "read_followed_companies_shelf",
                json!({"entry":entry}),
            );
            let [first, second] = companies["companies"].as_array().unwrap().as_slice() else {
                panic!("expected both followed publishing employers");
            };
            let subjects =
                [first, second].map(|company| resolve_company(&entries, &caller, entry, company));
            assert_eq!(subjects[0].label["name"], subjects[1].label["name"]);
            assert_eq!(
                subjects[0].label["officialDomain"],
                subjects[1].label["officialDomain"]
            );
            assert_ne!(subjects[0].handle, subjects[1].handle);
            assert!(
                subjects
                    .iter()
                    .any(|company| company.original == selected.into())
            );
            assert!(
                subjects
                    .iter()
                    .any(|company| company.original == namesake.into())
            );
            let employer = subjects
                .iter()
                .find(|company| company.original == receipt.into())
                .expect("exact originally followed publisher");
            let key = entries
                .select_company_detail(
                    &caller,
                    Selected {
                        entry,
                        company: employer.handle,
                    },
                )
                .unwrap();
            assert_eq!(
                entries.read_current_company(&main, key).unwrap().evidence,
                key.evidence
            );
            let review =
                visit(json!({"action":"review-exclusion","entry":entry,"evidence":key.evidence}));
            assert_eq!(review["status"], "ready");
            assert_eq!(review["owner"], initial["owner"]);
            assert_eq!(review["employer"]["name"], employer.label["name"]);
            assert_eq!(
                review["employer"]["officialDomain"],
                employer.label["officialDomain"]
            );
            assert_eq!(review["employer"]["officialCue"], cue);
            assert_eq!(review["applicableCoverage"], json!([]));
            let excluded = visit(json!({
                "action":"confirm-exclusion","entry":entry,"review":review["review"],"scope":scope
            }));
            assert_eq!(excluded["status"], "excluded");
            assert_eq!(excluded["decision"]["scope"], scope);
            assert_eq!(excluded["decision"]["employer"], review["employer"]);
            assert_eq!(excluded["applicableCoverage"], json!([scope]));
            assert_eq!(
                visit(json!({"entry":entry,"action":"check","original":review["original"]})),
                excluded
            );
            excluded
        };
        let original = exclude(selected, official_cue, "all-goals");
        check_application(true);
        checkpoint();
        let peer = exclude(namesake, other_cue, "this-goal");
        let returned = enter();
        let page = history(returned);
        assert_eq!(page["owner"], initial["owner"]);
        assert_eq!(page["originals"].as_array().unwrap().len(), 2);
        let row = fixture_decision(&page, official_cue, "active");
        assert_eq!(row["scope"], "all-goals");
        assert_eq!(row["employer"], original["decision"]["employer"]);
        let other = fixture_decision(&page, other_cue, "active");
        assert_eq!(other["scope"], "this-goal");
        unchanged(&|| {
            assert_earlier_fixture(&visit, returned, row, Some(accepted_at));
            assert_earlier_fixture(&visit, returned, other, None);
            assert_eq!(
                visit(
                    json!({"action":"earlier-application","entry":Uuid::new_v4(),"history":row["history"]})
                ),
                Value::Null
            );
        });
        checkpoint();
        let restore = |entry, row: &Value, earlier: &Value| {
            let undo = visit(json!({
                "entry":entry,"action":"review-reinstatement","decision":row["selector"]
            }));
            assert_eq!(undo["status"], "ready");
            assert_eq!(undo["remaining"], json!([]));
            let result = visit(json!({
                "entry":entry,"action":"confirm-reinstatement","review":undo["review"]
            }));
            assert_eq!(result["status"], "reinstated");
            assert_eq!(result["decision"]["state"], "closed");
            assert_eq!(
                result["decision"]["employer"],
                earlier["decision"]["employer"]
            );
            assert_eq!(
                result["decision"]["committedAt"],
                earlier["decision"]["committedAt"]
            );
            assert_eq!(result["applicableCoverage"], json!([]));
        };
        restore(returned, other, &peer);
        let fresh = enter();
        let page = history(fresh);
        let row_fresh = fixture_decision(&page, official_cue, "active");
        assert_ne!(row_fresh["history"], row["history"]);
        unchanged(&|| {
            assert_eq!(
                visit(
                    json!({"action":"earlier-application","entry":fresh,"history":row["history"]})
                ),
                Value::Null
            );
            assert_earlier_fixture(&visit, fresh, row_fresh, Some(accepted_at));
        });
        checkpoint();
        restore(fresh, row_fresh, &original);
        check_application(false);
        checkpoint();
    }

    pub(crate) fn verify_returned_employer(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        [selected, namesake]: [crate::saved_goal_entries::ProposalEmployer; 2],
        [official_cue, other_cue]: [&str; 2],
        accepted_at: Option<&str>,
        unchanged: impl Fn(&dyn Fn()),
    ) {
        let (_app, entries, main, caller) = employer_window(profile);
        let entry = enter(&entries, &caller, issuer, goal);
        let visit = |input| native_reply(&main, "visit_employer_decisions", input);
        let page = visit(json!({"entry":entry,"action":"shelf","after":null}));
        assert_eq!(page["status"], "available");
        assert!(page["next"].is_null());
        let closed = fixture_decision(&page, official_cue, "closed");
        let other = fixture_decision(&page, other_cue, "closed");
        assert_eq!(page["decisions"].as_array().unwrap().len(), 2);
        let originals = page["originals"].as_array().unwrap();
        assert_eq!(originals.len(), 4);
        for (row, scope, selected) in [(closed, "all-goals", true), (other, "this-goal", false)] {
            assert_eq!(row["scope"], scope);
            assert!(row.get("selector").is_none());
            assert_eq!(row["applicableCoverage"], json!([]));
            if let Some(accepted_at) = accepted_at {
                unchanged(&|| {
                    assert_earlier_fixture(&visit, entry, row, selected.then_some(accepted_at));
                });
            }
            let check = |kind: &str| {
                let item = originals
                    .iter()
                    .find(|item| item["kind"] == kind && item["employer"] == row["employer"])
                    .unwrap();
                assert_eq!(item["scope"], scope);
                let result =
                    visit(json!({"action":"check","entry":entry,"original":item["selector"]}));
                assert_eq!(result["decision"]["state"], "closed");
                assert_eq!(result["decision"]["employer"], row["employer"]);
                assert_eq!(result["decision"]["committedAt"], row["committedAt"]);
                assert_eq!(result["decision"]["closedAt"], row["closedAt"]);
                assert_eq!(result["applicableCoverage"], json!([]));
                result
            };
            let earlier = check("exclusion");
            let later = check("reinstatement");
            assert_eq!(earlier["status"], "excluded");
            assert_eq!(later["status"], "reinstated");
            assert_eq!(earlier["decision"], later["decision"]);
        }

        let company_entry = entries
            .change_feature(
                &caller,
                entry,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let companies = native_reply(
            &main,
            "read_followed_companies_shelf",
            json!({"entry":company_entry}),
        );
        let [first, second] = companies["companies"].as_array().unwrap().as_slice() else {
            panic!("a fresh visit must find both original publishing employers")
        };
        let companies = [first, second]
            .map(|company| resolve_company(&entries, &caller, company_entry, company));
        for publisher in [selected, namesake] {
            assert!(companies.iter().any(|company| {
                company.original.goal == goal
                    && company.original.company == publisher.company
                    && company.original.association == publisher.association
                    && company.original.observation == publisher.observation
            }));
        }
        assert_eq!(companies[0].label["name"], companies[1].label["name"]);
        assert_eq!(
            companies[0].label["officialDomain"],
            closed["employer"]["officialDomain"]
        );
        assert_eq!(
            companies[1].label["officialDomain"],
            closed["employer"]["officialDomain"]
        );
        if accepted_at.is_some() {
            let open = || {
                let entry = enter(&entries, &caller, issuer, goal);
                let page = visit(json!({"entry":entry,"action":"shelf","after":null}));
                let row = fixture_decision(&page, official_cue, "closed");
                json!({"action":"earlier-application","entry":entry,"history":row["history"]})
            };
            unchanged(&|| {
                refuse_a_passing_goal_journal_during_earlier_application(&main, &open, profile)
            });
        }
    }
}

#[cfg(feature = "protected-employer-discovery")]
fn fixture_decision<'a>(page: &'a Value, cue: &str, state: &str) -> &'a Value {
    assert_eq!(page["status"], "available");
    let mut matches = page["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["employer"]["officialCue"] == cue && row["state"] == state);
    let row = matches.next().expect("exact retained employer decision");
    assert!(matches.next().is_none());
    row
}

#[cfg(feature = "protected-employer-discovery")]
fn assert_earlier_fixture(
    visit: &dyn Fn(Value) -> Value,
    entry: Uuid,
    row: &Value,
    accepted_at: Option<&str>,
) {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let history =
        Uuid::parse_str(row["history"].as_str().expect("native history selector")).unwrap();
    assert_eq!(history.get_version_num(), 4);
    let result = visit(json!({
        "action":"earlier-application","entry":entry,"history":history
    }));
    if let Some(accepted_at) = accepted_at {
        let cutoff = OffsetDateTime::parse(row["committedAt"].as_str().unwrap(), &Rfc3339).unwrap();
        let accepted = OffsetDateTime::parse(accepted_at, &Rfc3339).unwrap();
        assert!(accepted < cutoff);
        assert_eq!(
            result,
            json!({"status":"accepted","history":history,"title":"Synthetic bakery posting",
                   "acceptedAt":accepted_at})
        );
    } else {
        assert_eq!(result, Value::Null);
    }
}

/// A goal journal which passes refuses the answer of SQLite during which it
/// happens, among the first, middle and last answers of an earlier mail read.
#[cfg(feature = "protected-employer-discovery")]
fn refuse_a_passing_goal_journal_during_earlier_application(
    main: &WebviewWindow<MockRuntime>,
    open: &dyn Fn() -> Value,
    profile: &std::path::Path,
) {
    use crate::applicant_enrollment_bootstrap::linux::anchor::route_checks::{self, Between};
    let read = |input: Value| {
        let request = native_request("visit_employer_decisions", input);
        get_ipc_response(main, request).is_ok_and(|body| {
            body.deserialize::<Value>()
                .is_ok_and(|reply| reply["status"] == "accepted")
        })
    };
    let input = open();
    let (accepted, questions) = route_checks::flat_questions(|| read(input));
    assert!(accepted && !questions.is_empty());
    let sample = [0, questions.len() / 2, questions.len() - 1].map(|at| questions[at]);
    for question in sample {
        for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
            let journal = profile.join("goals.sqlite3-journal");
            let change = move || {
                std::fs::File::create_new(&journal).unwrap();
                std::fs::remove_file(&journal).unwrap();
            };
            // Each refusal ends the visit, so each one opens another.
            let input = open();
            let (accepted, allowed) =
                route_checks::answer_to_a_later_change(question, between, change, || read(input));
            assert!(
                !allowed,
                "a new goal journal was accepted {between:?} by question {question}"
            );
            assert!(
                !accepted,
                "earlier mail was shown beside a new goal journal"
            );
        }
    }
    assert!(read(open()));
}
