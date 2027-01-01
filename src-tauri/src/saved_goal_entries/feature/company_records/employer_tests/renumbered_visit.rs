//! Records of a followed company, written and read through the shipping commands,
//! so a test can change the disk's device number between the two.
use super::*;

mod overlapping_visit;
mod watch_shortage_visit;

const NOTE: &str = "The workshop answered.";
const SECOND_NOTE: &str = "And a second time.";
const INTRODUCTION: &str = "I would like to contribute.";
/// The file watchers of one review of a company.
const REVIEW_WATCHERS: usize = 20;

struct Company<'a> {
    main: &'a WebviewWindow<MockRuntime>,
    entries: &'a Entries,
    caller: &'a Caller,
    entry: Uuid,
    company: Uuid,
    evidence: Uuid,
}

impl Company<'_> {
    fn call(&self, command: &str, mut input: Value, extra: Value) -> Value {
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        native_reply(self.main, command, input)
    }

    // A saved change replaces the company's files, so each further step reads
    // the company again, as the screen does.
    fn read_again(&mut self) {
        let key = self
            .entries
            .select_company_detail(
                self.caller,
                Selected {
                    entry: self.entry,
                    company: self.company,
                },
            )
            .unwrap();
        self.entries.read_current_company(self.main, key).unwrap();
        self.evidence = key.evidence;
    }

    fn visit(&self, command: &str, operation: &str, extra: Value) -> Value {
        self.call(
            command,
            json!({"operation":operation,"entry":self.entry,"evidence":self.evidence}),
            extra,
        )
    }

    fn note(&self) -> Value {
        self.call(
            COMPANY_NOTE,
            json!({"entry":self.entry,"action":"open-company","evidence":self.evidence}),
            json!({}),
        )
    }

    fn save_note(&self, text: &str) {
        let editor = self.note()["editor"].clone();
        let saved = self.call(
            COMPANY_NOTE,
            json!({"entry":self.entry,"action":"save","location":"company"}),
            json!({"editor":editor,"text":text}),
        );
        assert_eq!(saved["status"], "recorded");
    }

    fn lapsed_editor_saves_nothing(&self) {
        for (action, text) in [("save", Some(SECOND_NOTE)), ("remove", None)] {
            let mut change = json!({"editor":self.note()["editor"]});
            if let Some(text) = text {
                change["text"] = json!(text);
            }
            self.entries
                .with_company_visit(self.caller, self.entry, |visit| {
                    visit.employer_decisions.lapse_note_editors();
                    Ok(())
                })
                .unwrap();
            let request = json!({"entry":self.entry,"action":action,"location":"company"});
            let reply = self.call(COMPANY_NOTE, request, change);
            assert_eq!(reply, json!({"status":"expired"}));
        }
        assert_eq!(self.note()["text"], NOTE);
    }

    fn prepared(&self) -> Value {
        let offer = self.visit(DRAFT_COMMAND, "prepare", json!({}));
        assert_eq!(offer["status"], "ready");
        offer
    }

    fn lapse_note_editors(&self) {
        self.entries
            .with_company_visit(self.caller, self.entry, |visit| {
                visit.employer_decisions.lapse_note_editors();
                Ok(())
            })
            .unwrap();
    }

    // The system allows each person few file watchers, so the note editors and
    // the open application of a company hold one review, which nobody collects
    // while the person moves between companies.
    fn note_and_application_hold_one_review(&mut self, database: &std::path::Path) {
        self.retire();
        let left = watchers();
        self.read_again();
        let shown = watchers();
        self.note();
        let noted = watchers();
        assert_eq!(noted - shown, REVIEW_WATCHERS);
        self.note();
        self.note();
        assert_eq!(watchers(), noted);
        self.prepared();
        assert_eq!(watchers(), noted);
        // A saved note changes none of the reviewed files.
        self.save_note(NOTE);
        self.prepared();
        assert_eq!(watchers(), noted);
        self.read_again();
        assert_eq!(watchers(), shown);
        self.prepared();
        assert_eq!(watchers(), noted);
        self.note();
        assert_eq!(watchers(), noted);
        self.retire();
        assert_eq!(watchers(), left);

        // A changed company file ends the review. It is released before
        // another one is tried, and the offer is answered as stale.
        self.read_again();
        let offer = self.prepared();
        self.note();
        let journal = database.with_file_name("followed-companies.sqlite3-journal");
        let away = journal.with_extension("away");
        std::fs::rename(&journal, &away).unwrap();
        std::fs::rename(&away, &journal).unwrap();
        self.note();
        // Only those of the detail remain, less any which saw the change.
        assert!(watchers() <= shown);
        let draft = json!({
            "requestId":offer["requestId"],
            "fileVersionId":offer["documents"][0]["fileVersionId"],
            "introduction":INTRODUCTION,
        });
        assert_eq!(self.visit(DRAFT_COMMAND, "save", draft)["status"], "stale");
        self.read_again();
        self.prepared();
        assert_eq!(watchers(), noted);

        self.read_again();
        let editor = self.note()["editor"].clone();
        self.lapse_note_editors();
        let reply = self.call(
            COMPANY_NOTE,
            json!({"entry":self.entry,"action":"save","location":"company"}),
            json!({"editor":editor,"text":SECOND_NOTE}),
        );
        assert_eq!(reply, json!({"status":"expired"}));
        assert_eq!(watchers(), shown);
        // An expired editor does not end the review which an offer holds.
        self.prepared();
        self.note();
        self.lapse_note_editors();
        self.prepared();
        assert_eq!(watchers(), noted);

        // A preparation releases the review of an ended editor and keeps its
        // answer, also after the company was read again.
        for read_again in [false, true] {
            self.read_again();
            let editor = self.note()["editor"].clone();
            self.lapse_note_editors();
            self.prepared();
            if read_again {
                self.read_again();
                assert_eq!(watchers(), shown);
            }
            let reply = self.call(
                COMPANY_NOTE,
                json!({"entry":self.entry,"action":"save","location":"company"}),
                json!({"editor":editor,"text":SECOND_NOTE}),
            );
            assert_eq!(reply, json!({"status":"expired"}));
        }
    }

    // A saved note changes none of the reviewed files, so the application is
    // prepared with the same review, which reads the exclusions again.
    fn excluded_meanwhile_refuses_the_application(&self) {
        self.prepared();
        self.save_note(SECOND_NOTE);
        self.prepared();
        let review = self.call(
            "visit_employer_decisions",
            json!({"action":"review-exclusion","entry":self.entry}),
            json!({"evidence":self.evidence}),
        );
        assert_eq!(review["status"], "ready");
        let confirmed = self.call(
            "visit_employer_decisions",
            json!({"action":"confirm-exclusion","entry":self.entry}),
            json!({"review":review["review"],"scope":"all-goals"}),
        );
        assert_eq!(confirmed["status"], "excluded");
        assert_eq!(
            self.visit(DRAFT_COMMAND, "prepare", json!({}))["status"],
            "excluded"
        );
    }

    fn retire(&self) {
        let key = EvidenceKey {
            entry: self.entry,
            company: self.company,
            evidence: self.evidence,
        };
        self.entries.retire_official_page(self.caller, key).unwrap();
    }

    fn input(&self, command: &'static str, operation: &str, extra: Value) -> Call {
        let mut input = json!({"operation":operation,"entry":self.entry,"evidence":self.evidence});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        (command, input)
    }

    /// Review one criterion on the priorities shown and prepare its save.
    fn priorities_save(&self, criterion: &str) -> Call {
        self.visit(PRIORITIES, "read", json!({}));
        let change = json!({"kind":"criteria","criteria":[
            {"text":criterion,"team":null,"importance":2}
        ]});
        let review = self.visit(PRIORITIES, "review", json!({"change":change}));
        self.input(PRIORITIES, "save", json!({"requestId":review["requestId"]}))
    }

    fn drafts(&self) -> Vec<Value> {
        let history = self.visit(DRAFT_COMMAND, "history", json!({"before":null}));
        assert_eq!(history["status"], "history");
        history["drafts"].as_array().unwrap().clone()
    }

    fn events(&self, draft: &Value) -> Value {
        let history = self.visit(APPLICATION_HISTORY, "read", json!({"draft":draft}));
        assert_eq!(history["status"], "history");
        history
    }
}

fn import_cv(profile: &std::path::Path) {
    let store = crate::career_documents::DocumentStore::new(profile);
    let file =
        crate::career_documents::inspect("Synthetic CV.pdf", b"%PDF-1.7\nSynthetic CV".to_vec())
            .unwrap();
    let attributed = file.metadata();
    store
        .import(
            &file,
            &attributed.token,
            &attributed.content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
}

/// One command of the company page with its input.
type Call = (&'static str, Value);

/// Everything of a save before the command which stores it.
type Prepare = fn(&Company<'_>) -> Call;

/// An original which a save of a company page holds.
#[derive(Clone, Copy, Debug)]
enum Changes {
    /// The owner record of the employer decision store, moved away and back.
    DecisionStoreMoved,
    /// The database of the chosen CV, replaced by a copy of itself.
    DocumentsCopied,
    /// A journal beside the saved goal, there and gone again.
    PassingGoalJournal,
}

impl Changes {
    fn made_to(self, original: std::path::PathBuf) -> impl FnOnce() + 'static {
        move || match self {
            Self::DecisionStoreMoved => {
                let away = original.with_extension("away");
                std::fs::rename(&original, &away).unwrap();
                std::fs::rename(&away, &original).unwrap();
            }
            Self::DocumentsCopied => {
                let away = original.with_extension("away");
                std::fs::rename(&original, &away).unwrap();
                std::fs::copy(&away, &original).unwrap();
            }
            Self::PassingGoalJournal => {
                std::fs::File::create_new(&original).unwrap();
                std::fs::remove_file(&original).unwrap();
            }
        }
    }
}

/// The file watchers this process holds. The check runs alone in its process.
fn watchers() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|fd| std::fs::read_link(fd.unwrap().path()).ok())
        .filter(|target| target.as_os_str() == "anon_inode:inotify")
        .count()
}

fn with_company<T>(
    profile: &std::path::Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    follow: Uuid,
    visit: impl FnOnce(Company<'_>) -> T,
) -> T {
    let (_app, entries, main, caller) = employer_window(profile);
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
    let shelf = native_reply(
        &main,
        "read_followed_companies_shelf",
        json!({"entry":entry}),
    );
    let rows = shelf["companies"].as_array().unwrap();
    let company = rows
        .iter()
        .map(|row| resolve_company(&entries, &caller, entry, row))
        .find(|row| row.original.request == follow)
        .unwrap();
    let mut selected = Company {
        main: &main,
        entries: &entries,
        caller: &caller,
        entry,
        company: company.handle,
        evidence: Uuid::nil(),
    };
    selected.read_again();
    let result = visit(selected);
    // A closed window gives up its file watchers, of which there are few.
    entries.teardown("main");
    result
}

fn save_priorities(company: &mut Company<'_>, criterion: &str) {
    company.read_again();
    let change = json!({"kind":"criteria","criteria":[
        {"text":criterion,"team":null,"importance":2}
    ]});
    // A change is reviewed against the priorities on screen.
    company.visit(PRIORITIES, "read", json!({}));
    let review = company.visit(PRIORITIES, "review", json!({"change":change}));
    let request = json!({"requestId":review["requestId"]});
    assert_eq!(
        company.visit(PRIORITIES, "save", request.clone())["kind"],
        "saved"
    );
    assert_eq!(company.visit(PRIORITIES, "check", request)["kind"], "saved");
}

fn save_draft(company: &mut Company<'_>, introduction: &str) {
    company.read_again();
    let offer = company.visit(DRAFT_COMMAND, "prepare", json!({}));
    assert_eq!(offer["status"], "ready");
    let draft = json!({
        "requestId":offer["requestId"],
        "fileVersionId":offer["documents"][0]["fileVersionId"],
        "introduction":introduction,
    });
    assert_eq!(
        company.visit(DRAFT_COMMAND, "save", draft.clone())["status"],
        "saved"
    );
    assert_eq!(
        company.visit(DRAFT_COMMAND, "check", draft)["status"],
        "saved"
    );
}

fn save_outcome(company: &mut Company<'_>, draft: &Value, kind: &str) {
    company.read_again();
    let history = company.events(draft);
    let outcome = json!({
        "requestId":history["requestId"],"report":1,"kind":kind,"date":null,
    });
    assert_eq!(
        company.visit(APPLICATION_HISTORY, "save", outcome.clone())["status"],
        "saved"
    );
    assert_eq!(
        company.visit(APPLICATION_HISTORY, "check", outcome)["status"],
        "saved"
    );
}

impl Entries {
    /// A note editor which lapses, and a company file which changes, refuse
    /// the answer of the note store during which it happens. An application
    /// which shares the note's review reads the exclusions again.
    pub(crate) fn refuse_each_fact_of_a_note_editor(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
        database: &std::path::Path,
    ) {
        use crate::applicant_enrollment_bootstrap::linux::anchor::route_checks::{self, Between};
        use crate::saved_goal_entries::feature::employer_decisions::experience::test_clock;
        use std::{io::Write as _, time::Duration};
        import_cv(profile);
        with_company(profile, issuer, goal, follow, |mut company| {
            let open = |company: &Company<'_>| {
                let input = json!({
                    "entry":company.entry,"action":"open-company","evidence":company.evidence
                });
                get_ipc_response(company.main, native_request(PRIVATE_COMMAND, input))
            };
            // The note store answers only once a note is saved.
            let editor = company.call(
                PRIVATE_COMMAND,
                json!({"entry":company.entry,"action":"open-company","evidence":company.evidence}),
                json!({}),
            )["editor"]
                .clone();
            let saved = company.call(
                PRIVATE_COMMAND,
                json!({"entry":company.entry,"action":"save","location":"company"}),
                json!({"editor":editor,"text":NOTE}),
            );
            assert_eq!(saved["status"], "recorded");
            // The first editor keeps its review, and the note store answers
            // last when another is opened.
            company.read_again();
            assert!(open(&company).is_ok());
            let (reply, questions) = route_checks::questions(|| open(&company));
            assert!(reply.is_ok() && questions > 1);
            for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
                for lapses in [true, false] {
                    let original = std::fs::read(database).unwrap();
                    let changed = database.to_path_buf();
                    let change = move || {
                        if lapses {
                            test_clock::run_ahead(Duration::from_secs(3600));
                        } else {
                            std::fs::OpenOptions::new()
                                .append(true)
                                .open(changed)
                                .unwrap()
                                .write_all(b" ")
                                .unwrap();
                        }
                    };
                    let (reply, allowed) = route_checks::answer_to_a_later_change(
                        questions - 1,
                        between,
                        change,
                        || open(&company),
                    );
                    test_clock::run_ahead(Duration::ZERO);
                    std::fs::write(database, original).unwrap();
                    let what = if lapses {
                        "lapsed editor"
                    } else {
                        "changed company file"
                    };
                    assert!(!allowed, "a {what} was accepted {between:?}");
                    assert!(reply.is_err(), "a note was shown despite a {what}");
                    company.retire();
                    company.read_again();
                    assert!(open(&company).is_ok() && open(&company).is_ok());
                }
            }
            company.excluded_meanwhile_refuses_the_application();
        });
    }

    /// The employer decision store, the chosen CV document and the saved goal
    /// refuse the answer during which they change in the middle of the save of
    /// an open application, and the saved goal that of a priorities save.
    pub(crate) fn refuse_each_fact_of_a_company_page_save(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
        config: &std::path::Path,
        database: &std::path::Path,
    ) {
        use crate::applicant_enrollment_bootstrap::linux::anchor::route_checks::{
            self, Between, Waits,
        };
        import_cv(profile);
        let decisions = config.join("applicant-enrollment/employer-exclusions.owner");
        let documents = profile.join("career-documents.sqlite3");
        let goals = profile.join("goals.sqlite3-journal");
        let journal = database.with_file_name("followed-companies.sqlite3-journal");
        assert!(decisions.is_file() && documents.is_file());
        // A refused save can end its visit, so each save opens its own.
        let opened = |run: &mut dyn FnMut(&mut Company<'_>)| {
            with_company(profile, issuer, goal, follow, |mut company| {
                run(&mut company);
            });
        };
        let send = |company: &Company<'_>, (command, input): Call| match get_ipc_response(
            company.main,
            native_request(command, input),
        ) {
            Ok(body) => body.deserialize::<Value>().unwrap(),
            Err(_) => json!({"status":"refused"}),
        };
        // The application is saved with the review which its note holds.
        let draft: Prepare = |company| {
            company.note();
            let offer = company.visit(DRAFT_COMMAND, "prepare", json!({}));
            assert_eq!(offer["status"], "ready");
            company.input(
                DRAFT_COMMAND,
                "save",
                json!({
                    "requestId":offer["requestId"],
                    "fileVersionId":offer["documents"][0]["fileVersionId"],
                    "introduction":INTRODUCTION
                }),
            )
        };
        let priorities: Prepare = |company| company.priorities_save("Remote work");
        let commute: Prepare = |company| company.priorities_save("Short commute");
        // Require the refusal from the answer during which the original
        // changes, at both of its points, and put every original back.
        let refuse = |change: Changes, waits: Waits, save: Prepare| {
            let original = match change {
                Changes::DecisionStoreMoved => &decisions,
                Changes::DocumentsCopied => &documents,
                Changes::PassingGoalJournal => &goals,
            };
            for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
                opened(&mut |company| {
                    let request = save(company);
                    let stored = [database, &journal].map(|path| std::fs::read(path).unwrap());
                    let (reply, allowed) = route_checks::answer_to_a_change_of(
                        waits,
                        between,
                        change.made_to(original.clone()),
                        || send(company, request),
                    );
                    if matches!(change, Changes::DocumentsCopied) {
                        std::fs::rename(original.with_extension("away"), original).unwrap();
                    }
                    assert!(!allowed, "{change:?} was accepted {between:?} {waits:?}");
                    assert!(
                        reply["status"] != "saved" && reply["kind"] != "saved",
                        "a save went on after {change:?}"
                    );
                    assert!(
                        reply["status"] != "not_saved"
                            || [database, &journal]
                                .into_iter()
                                .zip(&stored)
                                .all(|(path, bytes)| std::fs::read(path).unwrap() == *bytes),
                        "a save which wrote said that it had not, after {change:?}"
                    );
                    for (path, bytes) in [database, &journal].into_iter().zip(stored) {
                        std::fs::write(path, bytes).unwrap();
                    }
                });
            }
        };
        let saved = |save: Prepare| {
            let mut first = 0;
            opened(&mut |company| {
                let request = save(company);
                let (reply, at) = route_checks::first_change(|| send(company, request));
                assert!(reply["status"] == "saved" || reply["kind"] == "saved");
                first = at;
            });
            first
        };
        // A save asks more once something is stored, so count one which
        // starts as the refused saves do, and put the store back. The places
        // are halfway to SQLite's first change, the last question before it
        // and the question which admits it.
        let places = |save: Prepare| {
            let stored = [database, &journal].map(|path| std::fs::read(path).unwrap());
            let first = saved(save);
            for (path, bytes) in [database, &journal].into_iter().zip(stored) {
                std::fs::write(path, bytes).unwrap();
            }
            [
                Waits::After(first / 2),
                Waits::After(first - 1),
                Waits::Admission,
            ]
        };

        saved(draft);
        for waits in places(draft) {
            for change in [
                Changes::DecisionStoreMoved,
                Changes::DocumentsCopied,
                Changes::PassingGoalJournal,
            ] {
                refuse(change, waits, draft);
            }
        }
        saved(draft);

        saved(priorities);
        for waits in places(commute) {
            refuse(Changes::PassingGoalJournal, waits, commute);
        }
        saved(commute);
    }

    /// A note, priorities, a draft and an outcome for the followed company.
    pub(crate) fn save_company_records(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
        database: &std::path::Path,
    ) {
        import_cv(profile);
        with_company(profile, issuer, goal, follow, |mut company| {
            company.save_note(NOTE);
            company.read_again();
            company.lapsed_editor_saves_nothing();
            company.note_and_application_hold_one_review(database);
            save_priorities(&mut company, "Remote work");
            save_draft(&mut company, INTRODUCTION);
            company.read_again();
            let drafts = company.drafts();
            save_outcome(&mut company, &drafts[0], "applied");
        });
    }

    /// Read what `save_company_records` wrote, save each again and read that.
    pub(crate) fn read_and_save_company_records_again(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follow: Uuid,
    ) {
        with_company(profile, issuer, goal, follow, |mut company| {
            assert_eq!(company.note()["text"], NOTE);
            company.save_note(SECOND_NOTE);
            company.read_again();
            let priorities = company.visit(PRIORITIES, "read", json!({}));
            assert_eq!(priorities["assessment"]["criteriaRevision"], 1);
            save_priorities(&mut company, "Short commute");
            company.read_again();
            let drafts = company.drafts();
            assert_eq!(drafts.len(), 1);
            assert_eq!(drafts[0]["introduction"], INTRODUCTION);
            let events = company.events(&drafts[0])["events"].clone();
            assert_eq!(events.as_array().unwrap().len(), 1);
            assert_eq!(events[0]["kind"], "applied");
            save_outcome(&mut company, &drafts[0], "offer");
            save_draft(&mut company, "A second introduction.");
        });
        with_company(profile, issuer, goal, follow, |company| {
            assert_eq!(company.note()["text"], SECOND_NOTE);
            let priorities = company.visit(PRIORITIES, "read", json!({}));
            assert_eq!(priorities["assessment"]["criteriaRevision"], 2);
            let drafts = company.drafts();
            assert_eq!(drafts.len(), 2);
            let events = company.events(&drafts[1])["events"].clone();
            assert_eq!(events.as_array().unwrap().len(), 2);
            assert_eq!(events[1]["kind"], "offer");
        });
    }
}
