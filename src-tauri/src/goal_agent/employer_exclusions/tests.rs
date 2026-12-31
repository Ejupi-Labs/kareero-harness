use super::*;
use crate::goal_agent::history;

const GOAL: &str = "11111111-1111-4111-8111-111111111111";
const OTHER_GOAL: &str = "22222222-2222-4222-8222-222222222222";

const REVIEWED: Contact<'static> = Contact::FORM;
const AUTOMATIC: Contact<'static> = Contact {
    recipient: None,
    mode: Mode::Automatic { any_domain: false },
};

fn exclusion(name: &str) -> Exclusion {
    Exclusion {
        id: new_id(),
        goal_id: None,
        name: name.into(),
        domain: None,
        board: None,
        job: None,
        created_at: 1,
    }
}

fn employer(name: &str) -> Job {
    Job {
        names: vec![name.into()],
        ..Job::default()
    }
}

fn verdict(list: &[Exclusion], job: &Job, contact: Contact<'_>) -> Option<&'static str> {
    decide(list, &HashSet::new(), job, GOAL, "vacancy", contact)
}

#[test]
fn a_name_alone_asks_in_a_reviewed_send_and_waits_in_an_automatic_one() {
    let list = [exclusion("Acme Bakery")];
    for same in [
        "acme bakery",
        "ACME-Bakery!",
        "AcmeBakery",
        "Ａｃｍｅ　Ｂａｋｅｒｙ",
    ] {
        for contact in [REVIEWED, AUTOMATIC] {
            assert_eq!(
                verdict(&list, &employer(same), contact),
                Some(NEEDS_ANSWER),
                "{same}"
            );
        }
    }
    // A composed and a decomposed spelling are one name.
    assert_eq!(
        verdict(
            &[exclusion("Caf\u{e9}")],
            &employer("Cafe\u{301}"),
            REVIEWED
        ),
        Some(NEEDS_ANSWER)
    );
    for alike in ["Acme Bakery Holdings", "The Acme Bakery", "AcmeBakeryGroup"] {
        assert_eq!(verdict(&list, &employer(alike), REVIEWED), None, "{alike}");
        assert_eq!(
            verdict(&list, &employer(alike), AUTOMATIC),
            Some(NEEDS_ANSWER),
            "{alike}"
        );
    }
    // Names written without spaces around the company form.
    assert_eq!(
        verdict(
            &[exclusion("アクメ")],
            &employer("株式会社アクメ"),
            AUTOMATIC
        ),
        Some(NEEDS_ANSWER)
    );
    for other in ["Coastal Laboratory", "Acme", "Am"] {
        assert_eq!(verdict(&list, &employer(other), REVIEWED), None, "{other}");
    }
}

#[test]
fn an_unnamed_employer_is_asked_about_or_waited_for_while_an_exclusion_applies() {
    let list = [exclusion("Acme")];
    for contact in [REVIEWED, AUTOMATIC] {
        assert_eq!(verdict(&list, &Job::default(), contact), Some(UNKNOWN));
        assert_eq!(verdict(&[], &Job::default(), contact), None);
    }
}

#[test]
fn a_confirmed_domain_board_or_job_is_refused_whatever_the_name_or_answer() {
    let mut list = [exclusion("Acme")];
    list[0].domain = Some("acme.example".into());
    list[0].board = Some(Board {
        authority: "greenhouse".into(),
        tenant: "acme".into(),
    });
    list[0].job = Some((GOAL.into(), "vacancy".into()));
    let answers = HashSet::from([list[0].id.clone()]);
    let strong = |job: &Job, vacancy: &str, recipient: Option<&str>| {
        let contact = Contact {
            recipient,
            mode: Mode::Reviewed,
        };
        decide(&list, &answers, job, GOAL, vacancy, contact)
    };
    let other = || employer("Somebody else");
    assert_eq!(strong(&other(), "vacancy", None), Some(EXCLUDED));
    assert_eq!(strong(&other(), "second", None), None);
    for mailbox in ["jobs@acme.example", "jobs@careers.Acme.Example"] {
        assert_eq!(strong(&other(), "second", Some(mailbox)), Some(EXCLUDED));
    }
    assert_eq!(
        strong(&other(), "second", Some("jobs@notacme.example")),
        None
    );
    let mut posted = other();
    posted.hosts = vec!["careers.acme.example".into()];
    assert_eq!(strong(&posted, "second", None), Some(EXCLUDED));
    let mut listed = other();
    listed.boards = vec![board_of("https://boards.greenhouse.io/acme/jobs/7").unwrap()];
    assert_eq!(strong(&listed, "second", None), Some(EXCLUDED));
    listed.boards = vec![board_of("https://boards.greenhouse.io/other/jobs/7").unwrap()];
    assert_eq!(strong(&listed, "second", None), None);
}

#[test]
fn an_approval_for_any_domain_waits_while_an_exclusion_applies() {
    let contact = Contact {
        recipient: Some("jobs@other.example"),
        mode: Mode::Automatic { any_domain: true },
    };
    assert_eq!(
        verdict(&[exclusion("Acme")], &employer("Other"), contact),
        Some(NEEDS_DOMAINS)
    );
    assert_eq!(verdict(&[], &employer("Other"), contact), None);
}

fn add_input(goal: &str, name: &str, domain: Option<&str>, all_goals: bool) -> Input {
    Input::Add {
        goal_id: goal.into(),
        name: name.into(),
        domain: domain.map(str::to_owned),
        all_goals,
        vacancy_id: None,
        include_board: false,
    }
}

fn names(root: &Path, goal: &str) -> Vec<String> {
    let listed = execute(
        root,
        Input::List {
            goal_id: goal.into(),
            vacancy_id: None,
            recipient: None,
        },
    )
    .unwrap();
    listed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_list_keeps_each_scope_and_an_entry_is_removed_on_its_own() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    assert!(names(root, GOAL).is_empty());
    execute(
        root,
        add_input(
            GOAL,
            "  Acme  ",
            Some("https://www.Acme.example/careers"),
            false,
        ),
    )
    .unwrap();
    execute(
        root,
        add_input(GOAL, "Acme", Some("jobs@acme.example"), false),
    )
    .unwrap();
    execute(root, add_input(GOAL, "Coastal Laboratory", None, true)).unwrap();
    assert_eq!(names(root, GOAL), ["Acme", "Coastal Laboratory"]);
    assert_eq!(names(root, OTHER_GOAL), ["Coastal Laboratory"]);
    let listed = execute(
        root,
        Input::List {
            goal_id: GOAL.into(),
            vacancy_id: None,
            recipient: None,
        },
    )
    .unwrap();
    assert_eq!(listed["entries"][0]["domain"], "acme.example");
    let id = listed["entries"][0]["id"].as_str().unwrap().to_owned();
    execute(
        root,
        Input::Remove {
            goal_id: GOAL.into(),
            id,
        },
    )
    .unwrap();
    assert_eq!(names(root, GOAL), ["Coastal Laboratory"]);
    for (name, domain, code) in [
        ("  ", None, "validation"),
        ("-", None, "validation"),
        ("Acme", Some("gmail.com"), "employer_domain_shared"),
        ("Acme", Some("jobs.lever.co"), "employer_domain_shared"),
        ("Acme", Some("acme"), "employer_domain_invalid"),
    ] {
        assert_eq!(
            execute(root, add_input(GOAL, name, domain, false))
                .unwrap_err()
                .code,
            code
        );
    }
    // A tenant's own subdomain names one employer.
    execute(
        root,
        add_input(GOAL, "Acme", Some("acme.personio.de"), false),
    )
    .unwrap();
}

fn source(goal: &str, vacancy: &str) -> EvidenceSource {
    EvidenceSource {
        goal_id: goal.into(),
        goal_title: "Fixture goal".into(),
        vacancy_id: vacancy.into(),
        listing_id: vacancy.into(),
        listing_title: "Fixture role".into(),
        provider: "fixture-source".into(),
        posting_index: None,
        source: None,
        observed_at: "2026-01-01T00:00:00Z".into(),
        last_checked_at: None,
        reference_state: "observed".into(),
        advertised_type: None,
        browser_observation: None,
        official_source: None,
        manual_observation: None,
    }
}

fn sending_rows(root: &Path) -> i64 {
    Connection::open(root.join("goal-agent.sqlite3"))
        .unwrap()
        .query_row("SELECT count(*) FROM submission_sources", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn a_form_or_portal_claim_is_refused_without_a_row_and_an_answer_covers_one_job() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    execute(root, add_input(GOAL, "Acme", None, false)).unwrap();
    let claim = |goal: &str, vacancy: &str| {
        history::claim_portal(root, &source(goal, vacancy), &new_id()).map_err(|e| e.code)
    };
    // Neither job names its employer.
    assert_eq!(claim(GOAL, "first"), Err(UNKNOWN));
    assert_eq!(
        check_saved(root, &source(GOAL, "first")).unwrap_err().code,
        UNKNOWN
    );
    assert_eq!(sending_rows(root), 0);
    execute(
        root,
        Input::AllowJob {
            goal_id: GOAL.into(),
            vacancy_id: "first".into(),
        },
    )
    .unwrap();
    claim(GOAL, "first").unwrap();
    assert_eq!(claim(GOAL, "second"), Err(UNKNOWN));
    // The exclusion is for one goal.
    claim(OTHER_GOAL, "third").unwrap();
    // A later exclusion is not covered by the earlier answer.
    execute(
        root,
        Input::AllowJob {
            goal_id: GOAL.into(),
            vacancy_id: "fourth".into(),
        },
    )
    .unwrap();
    execute(root, add_input(GOAL, "Coastal Laboratory", None, true)).unwrap();
    assert_eq!(claim(GOAL, "fourth"), Err(UNKNOWN));
    assert_eq!(sending_rows(root), 2);
}

fn earlier_history(version: i64) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    history::claim_portal(root.path(), &source(GOAL, "earlier"), &new_id()).unwrap();
    Store::new(root.path())
        .write_history(|tx| {
            if version >= 3 {
                store::ensure_mandates(tx)?;
            }
            if version >= 4 {
                store::ensure_employer_replies(tx)?;
            }
            Ok(())
        })
        .unwrap();
    if version == 1 {
        let db = Connection::open(root.path().join("goal-agent.sqlite3")).unwrap();
        db.execute_batch(
            "DROP TABLE submission_sources; DROP TABLE history_reviews;
             DROP TABLE history_requests; DROP TABLE history_rows; PRAGMA user_version=1;",
        )
        .unwrap();
    }
    root
}

fn version(root: &Path) -> i64 {
    Connection::open(root.join("goal-agent.sqlite3"))
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap()
}

#[test]
fn every_earlier_history_gains_exclusions_and_keeps_its_records() {
    for earlier in 1..=4 {
        let root = earlier_history(earlier);
        let root = root.path();
        assert_eq!(version(root), earlier);
        // Below the version which holds them, the list is empty and nothing changes.
        assert!(names(root, GOAL).is_empty());
        check_saved(root, &source(GOAL, "earlier")).unwrap();
        assert_eq!(version(root), earlier);
        execute(root, add_input(GOAL, "Acme", None, false)).unwrap();
        assert_eq!(version(root), 5, "{earlier}");
        assert_eq!(names(root, GOAL), ["Acme"]);
        if earlier > 1 {
            assert_eq!(sending_rows(root), 1);
        }
        let claims: i64 = Connection::open(root.join("goal-agent.sqlite3"))
            .unwrap()
            .query_row("SELECT count(*) FROM sessions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(claims, 0);
    }
}

#[test]
fn a_list_which_cannot_be_read_refuses_to_send() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    execute(root, add_input(GOAL, "Acme", None, false)).unwrap();
    Connection::open(root.join("goal-agent.sqlite3"))
        .unwrap()
        .execute("UPDATE employer_exclusions SET record='{}'", [])
        .unwrap();
    assert_eq!(
        history::claim_portal(root, &source(GOAL, "first"), &new_id())
            .unwrap_err()
            .code,
        UNREADABLE
    );
    assert_eq!(
        execute(
            root,
            Input::List {
                goal_id: GOAL.into(),
                vacancy_id: None,
                recipient: None
            }
        )
        .unwrap_err()
        .code,
        UNREADABLE
    );
}

#[test]
fn a_history_from_a_later_version_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    execute(root, add_input(GOAL, "Acme", None, false)).unwrap();
    Connection::open(root.join("goal-agent.sqlite3"))
        .unwrap()
        .pragma_update(None, "user_version", 6)
        .unwrap();
    assert_eq!(
        history::claim_portal(root, &source(GOAL, "first"), &new_id())
            .unwrap_err()
            .code,
        "store_unavailable"
    );
}

/// Every application leaves through a claim, and only the claim writes the
/// sending record. A new sender which skips either fails here.
#[test]
fn nothing_hands_an_application_over_without_claiming_it() {
    fn read(dir: &Path, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                read(&path, files);
            } else if name.ends_with(".rs") && !name.contains("test") {
                let text = std::fs::read_to_string(&path).unwrap();
                // Unit tests at the end of a file are not senders.
                let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
                let code = code.split("#[cfg(test)]\npub(crate) mod tests").next();
                files.push((name, code.unwrap().to_owned()));
            }
        }
    }
    let mut files = Vec::new();
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let holding = |needle: &str| {
        let mut found: Vec<&str> = files
            .iter()
            .filter(|(_, code)| code.contains(needle))
            .map(|(name, _)| name.rsplit_once("/src/").unwrap().1)
            .collect();
        found.sort_unstable();
        found
    };
    assert_eq!(
        holding("INSERT INTO submission_sources"),
        ["goal_agent/history.rs"]
    );
    // A message is handed to the mail provider beside the claim which admits it.
    assert_eq!(
        holding("dispatch(mail,"),
        [
            "goal_agent/delivery.rs",
            "goal_agent/gmail_mandate/worker.rs"
        ]
    );
    // A portal submission follows its claim.
    assert_eq!(holding("portal.submit("), ["application_actions.rs"]);
    assert_eq!(
        holding("claim_application("),
        [
            "goal_agent/companion_application.rs",
            "goal_agent/delivery.rs",
            "goal_agent/gmail_mandate/worker.rs",
            "goal_agent/history.rs",
        ]
    );
    assert_eq!(holding("claim_portal(")[0], "application_actions.rs");
}
