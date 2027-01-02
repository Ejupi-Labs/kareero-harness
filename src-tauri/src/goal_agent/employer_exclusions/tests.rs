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
    // A legal form, or anything else, written after the whole name.
    for longer in [
        "Acme Bakery Holdings",
        "Acme Bakery, Inc.",
        "Acme Bakery GmbH",
    ] {
        assert_eq!(
            verdict(&list, &employer(longer), REVIEWED),
            Some(NEEDS_ANSWER),
            "{longer}"
        );
    }
    assert_eq!(
        verdict(
            &[exclusion("Acme Bakery Ltd")],
            &employer("Acme Bakery"),
            REVIEWED
        ),
        Some(NEEDS_ANSWER)
    );
    // However short the excluded name is.
    for (short, long) in [
        ("IBM", "IBM Corporation"),
        ("3M", "3M Company"),
        ("H&M", "H & M Hennes"),
    ] {
        assert_eq!(
            verdict(&[exclusion(short)], &employer(long), REVIEWED),
            Some(NEEDS_ANSWER),
            "{long}"
        );
    }
    for alike in ["The Acme Bakery", "AcmeBakeryGroup"] {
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
    for other in ["Coastal Laboratory", "Bakery", "Am"] {
        assert_eq!(verdict(&list, &employer(other), REVIEWED), None, "{other}");
    }
}

#[test]
fn accents_and_letters_often_typed_without_them_still_match() {
    for (row, (typed, named)) in [
        ("Nestle", "Nestl\u{e9}"),
        ("Societe Generale", "Soci\u{e9}t\u{e9} G\u{e9}n\u{e9}rale"),
        ("Muller", "M\u{fc}ller"),
        ("GROSSMANN", "Gro\u{df}mann"),
        ("Orsted", "\u{d8}rsted"),
        ("Lodz Bakery", "\u{141}\u{f3}d\u{17a} Bakery"),
        ("Isik", "I\u{15f}\u{131}k"),
        // Arabic and Hebrew written with and without their points.
        (
            "\u{645}\u{62d}\u{645}\u{62f}",
            "\u{645}\u{64f}\u{62d}\u{64e}\u{645}\u{651}\u{62f}",
        ),
        (
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
            "\u{5e9}\u{5b8}\u{5c1}\u{5dc}\u{5d5}\u{5b9}\u{5dd}",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        for (excluded, employer_name) in [(typed, named), (named, typed)] {
            for contact in [REVIEWED, AUTOMATIC] {
                assert_eq!(
                    verdict(&[exclusion(excluded)], &employer(employer_name), contact),
                    Some(NEEDS_ANSWER),
                    "pair {row}"
                );
            }
        }
    }
    // A mark which makes another letter of the script is kept.
    for (a, b) in [
        ("\u{30ab}\u{30ad}", "\u{30ac}\u{30ad}"),
        ("\u{915}\u{92e}", "\u{915}\u{93e}\u{92e}"),
    ] {
        assert!(!same_name(a, b), "{a} {b}");
    }
}

#[test]
fn a_host_which_many_organisations_share_never_names_an_employer() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    for domain in [
        "hotmail.it",
        "hotmail.co.uk",
        "yahoo.co.uk",
        "yahoo.it",
        "yahoo.fr",
        "outlook.fr",
        "live.it",
        "gmx.at",
        "t-online.de",
        "virgilio.it",
        "co.uk",
        "com.au",
        "co.jp",
        "com.br",
        "uk.linkedin.com",
        "it.indeed.com",
        "indeed.co.uk",
        "tiscali.it",
        "alice.it",
        "sfr.fr",
        "bigpond.com",
        "rogers.com",
        "yandex.kz",
        "mail.ua",
        "ltd.uk",
        "github.io",
    ] {
        assert_eq!(
            execute(root, add_input(GOAL, "Acme", Some(domain), false))
                .unwrap_err()
                .code,
            "employer_domain_shared",
            "{domain}"
        );
    }
    for own in [
        "acme.co.uk",
        "acme.com.au",
        "acme.it",
        "careers.acme.example",
    ] {
        assert!(!shared(own), "{own}");
    }
}

#[test]
fn an_approval_whose_every_domain_is_excluded_is_held() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    for domain in ["first.example", "second.example"] {
        execute(root, add_input(GOAL, domain, Some(domain), false)).unwrap();
    }
    let hold = |domains: &[&str]| {
        let domains: Vec<String> = domains.iter().map(|d| (*d).to_owned()).collect();
        Store::new(root)
            .read_history(|db| Ok(approval_hold(db, GOAL, None, None, Some(&domains))))
            .unwrap()
            .unwrap()
    };
    assert_eq!(
        hold(&["first.example", "jobs.second.example"]),
        Some(EXCLUDED)
    );
    assert_eq!(hold(&["first.example", "third.example"]), None);
    assert_eq!(hold(&[]), Some(NEEDS_DOMAINS));
}

#[test]
fn the_list_says_what_of_a_job_an_entry_matches() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    execute(root, add_input(GOAL, "Acme", Some("acme.example"), false)).unwrap();
    execute(root, add_input(GOAL, "Coastal Laboratory", None, false)).unwrap();
    let listed = execute(
        root,
        Input::List {
            goal_id: GOAL.into(),
            vacancy_id: Some("first".into()),
            recipient: Some("jobs@acme.example".into()),
        },
    )
    .unwrap();
    assert_eq!(listed["entries"][0]["matches"], "domain");
    assert!(listed["entries"][1].get("matches").is_none());
}

/// Senders read the history in the local data folder. On Windows the other data
/// folder is a different place, so nothing may save or read there.
#[test]
fn no_command_opens_another_data_folder_than_the_senders() {
    let mut files = Vec::new();
    let from = Path::new(env!("CARGO_MANIFEST_DIR"));
    read(from, &from.join("src"), &mut files);
    for (name, code) in files {
        for other in [".app_data_dir(", ".data_dir("] {
            assert!(!code.contains(other), "{name} opens {other}");
        }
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
    // The entry stays visible, another can be saved, and removing it lifts the refusal.
    let listed = execute(
        root,
        Input::List {
            goal_id: GOAL.into(),
            vacancy_id: Some("first".into()),
            recipient: None,
        },
    )
    .unwrap();
    assert_eq!(listed["entries"][0]["damaged"], true);
    let saved = execute(root, add_input(GOAL, "Coastal Laboratory", None, false)).unwrap();
    assert_eq!(saved["entries"].as_array().unwrap().len(), 2);
    assert_eq!(
        history::claim_portal(root, &source(GOAL, "first"), &new_id())
            .unwrap_err()
            .code,
        UNREADABLE
    );
    for entry in saved["entries"].as_array().unwrap() {
        execute(
            root,
            Input::Remove {
                goal_id: GOAL.into(),
                id: entry["id"].as_str().unwrap().into(),
            },
        )
        .unwrap();
    }
    history::claim_portal(root, &source(GOAL, "first"), &new_id()).unwrap();
}

#[test]
fn a_stored_entry_which_is_not_text_stays_listed_and_can_be_removed() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    execute(root, add_input(GOAL, "Acme", None, false)).unwrap();
    Connection::open(root.join("goal-agent.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE employer_exclusions SET record=CAST(x'ff00' AS TEXT)",
            [],
        )
        .unwrap();
    let claim = || history::claim_portal(root, &source(GOAL, "first"), &new_id());
    assert_eq!(claim().unwrap_err().code, UNREADABLE);
    let saved = execute(root, add_input(GOAL, "Coastal Laboratory", None, false)).unwrap();
    assert_eq!(saved["entries"][0]["damaged"], true);
    let remove = |index: usize| {
        let id = saved["entries"][index]["id"].as_str().unwrap().into();
        execute(
            root,
            Input::Remove {
                goal_id: GOAL.into(),
                id,
            },
        )
        .unwrap();
    };
    remove(0);
    // Only the other exclusion applies now, to a job which names no employer.
    assert_eq!(claim().unwrap_err().code, UNKNOWN);
    remove(1);
    claim().unwrap();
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

/// Unit tests at the end of a file are not senders. A test module which is only
/// declared there, without its body, ends nothing.
fn without_unit_tests(text: &str) -> &str {
    let end = text
        .match_indices("#[cfg(test)]\n")
        .find(|(at, attribute)| {
            let line = text[at + attribute.len()..].lines().next().unwrap_or("");
            line.trim_start_matches("pub(crate) ").starts_with("mod ") && line.ends_with('{')
        });
    end.map_or(text, |(at, _)| &text[..at])
}

/// Each source file outside the tests, with its code. Paths are read relative to
/// `from`, so the name of the folder which holds the repository does not matter.
fn read(from: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path
            .strip_prefix(from)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if name.split('/').any(|part| part.contains("test")) {
            continue;
        }
        if path.is_dir() {
            read(from, &path, files);
        } else if name.ends_with(".rs") {
            let text = std::fs::read_to_string(&path).unwrap().replace('\r', "");
            let name = name.strip_prefix("src/").unwrap_or(&name).to_owned();
            files.push((name, without_unit_tests(&text).to_owned()));
        }
    }
}

/// Every application leaves through a claim, and only the claim writes the
/// sending record. A new call which can hand something to a provider fails
/// here until the person adding it has looked at the claim before it and
/// counted it.
#[test]
fn nothing_hands_an_application_over_without_claiming_it() {
    let mut files = Vec::new();
    let from = Path::new(env!("CARGO_MANIFEST_DIR"));
    read(from, &from.join("src"), &mut files);
    read(from, &from.join("crates"), &mut files);
    assert!(files.iter().any(|(name, _)| name.starts_with("crates/")));
    let calls = |needle: &str, only: &str| {
        let mut found: Vec<(&str, usize)> = files
            .iter()
            .filter(|(_, code)| code.contains(only))
            .map(|(name, code)| (name.as_str(), code.matches(needle).count()))
            .filter(|(_, count)| *count > 0)
            .collect();
        found.sort_unstable();
        found
    };
    let check = |needle: &str, only: &str, expected: &[(&str, usize)]| {
        assert_eq!(calls(needle, only), expected, "{needle}");
    };
    check(
        "INSERT INTO submission_sources",
        "",
        &[("goal_agent/history.rs", 1)],
    );
    check(
        "claim_application(",
        "",
        &[
            ("goal_agent/companion_application.rs", 1),
            ("goal_agent/delivery.rs", 1),
            ("goal_agent/gmail_mandate/worker.rs", 1),
            ("goal_agent/history.rs", 2),
        ],
    );
    // A browser form claims the reservation made when it was filled, and a
    // person's report keeps one for a form which may already have been sent.
    check(
        "claim_filled_form(",
        "",
        &[
            ("goal_agent/companion_application.rs", 1),
            ("goal_agent/history.rs", 1),
        ],
    );
    check(
        "reserve_form(",
        "",
        &[
            ("goal_agent/companion_application.rs", 1),
            ("goal_agent/history.rs", 2),
        ],
    );
    check(
        "claim_portal(",
        "",
        &[("application_actions.rs", 1), ("goal_agent/history.rs", 1)],
    );
    // A message reaches a mail provider through these calls.
    check(
        "send_claimed",
        "",
        &[
            ("crates/provider-connections/src/gmail.rs", 4),
            ("goal_agent/providers.rs", 4),
        ],
    );
    // Every way to post to a web address: none of these carries an application
    // without a claim before it. They ask a model or search service for text,
    // sign in to Gmail, send the claimed message and speak to the test portal.
    check(
        ".post(",
        "",
        &[
            ("crates/provider-connections/src/discovery.rs", 1),
            ("crates/provider-connections/src/generation.rs", 1),
            ("crates/provider-connections/src/gmail.rs", 3),
            ("crates/provider-connections/src/oauth.rs", 1),
        ],
    );
    check(
        "Method::POST",
        "",
        &[
            ("controlled_portal.rs", 2),
            ("crates/provider-connections/src/gmail.rs", 1),
            (
                "crates/provider-connections/src/gmail_handoff_transport.rs",
                1,
            ),
            ("model_transport.rs", 2),
            ("model_transport/reviewed_letter.rs", 1),
            ("portal_checkpoint.rs", 1),
        ],
    );
    check("Method::PUT", "", &[("portal_checkpoint.rs", 1)]);
    check("::post(", "", &[]);
    check(".method(\"P", "", &[]);
    check("Method::PATCH", "", &[]);
    check(".patch(\"", "", &[]);
    check("Method::from", "", &[]);
    check(
        "send_expiring(",
        "",
        &[
            ("goal_agent/delivery.rs", 2),
            ("goal_agent/providers.rs", 2),
        ],
    );
    check(
        "send_with_existing_timeout(",
        "",
        &[("goal_agent/delivery.rs", 3)],
    );
    check(
        "dispatch(mail,",
        "",
        &[
            ("goal_agent/delivery.rs", 2),
            ("goal_agent/gmail_mandate/worker.rs", 1),
        ],
    );
    check(
        ".send(",
        "Envelope",
        &[
            ("campaign/draft_order_fixture.rs", 2),
            ("goal_agent/delivery.rs", 1),
            ("goal_agent/mail_calibration.rs", 1),
            ("goal_agent/network_mail_journey.rs", 1),
            ("goal_agent/providers.rs", 1),
        ],
    );
    // A portal submission, a filled form and the records of the larger,
    // unavailable exclusion feature.
    check(
        ".submit(",
        "",
        &[
            ("application_actions.rs", 1),
            ("bin/browser_session/application_delivery.rs", 1),
            ("saved_goal_entries/feature/employer_decisions.rs", 1),
            (
                "saved_goal_entries/feature/employer_decisions/history.rs",
                1,
            ),
        ],
    );
    // Personal data is placed in an employer's form.
    check(
        "reserve_placement(",
        "",
        &[
            ("goal_agent/companion_application.rs", 1),
            ("goal_agent/companion_delivery.rs", 1),
        ],
    );
}

#[test]
fn every_address_form_names_the_account_which_official_checks_name() {
    let posting = "0d5a1b2e-3c4f-4a5b-8c6d-7e8f9a0b1c2d";
    for (authority, address) in [
        ("lever", format!("https://jobs.lever.co/Acme/{posting}")),
        (
            "lever_eu",
            format!("https://jobs.eu.lever.co/acme/{posting}"),
        ),
        (
            "lever_eu",
            format!("https://jobs.eu.lever.co/acme/{posting}/apply"),
        ),
        (
            "smartrecruiters",
            "https://jobs.smartrecruiters.com/Acme/744000012-baker".into(),
        ),
        (
            "smartrecruiters",
            "https://jobs.smartrecruiters.com/acme".into(),
        ),
    ] {
        let mut list = [exclusion("Elsewhere")];
        list[0].board = Some(Board {
            authority: authority.into(),
            tenant: "acme".into(),
        });
        let job = Job {
            boards: board_of(&address).into_iter().collect(),
            ..employer("Another name")
        };
        assert_eq!(
            verdict(&list, &job, Contact::FORM),
            Some(EXCLUDED),
            "{address}"
        );
    }
}

#[test]
fn umlauts_written_as_two_letters_still_match_in_both_directions() {
    for (row, (typed, named)) in [
        ("Mueller", "M\u{fc}ller"),
        ("Muller", "M\u{fc}ller"),
        ("Baeckerei Koehler", "B\u{e4}ckerei K\u{f6}hler"),
        ("MUELLERBAU", "M\u{fc}ller Bau"),
        // Written with a letter and combining dots.
        ("Mueller", "Mu\u{308}ller"),
        // Each dotted letter is read on its own.
        ("Mueller Kohler", "M\u{fc}ller K\u{f6}hler"),
        ("Muller Koehler", "M\u{fc}ller K\u{f6}hler"),
        ("Baeckerei Muller", "B\u{e4}ckerei M\u{fc}ller"),
        ("M\u{fc}ller B\u{e4}ckerei", "Mueller Baeckerei"),
        ("MuellerKohler", "M\u{fc}ller K\u{f6}hler"),
        ("Muellerkohlerbau", "M\u{fc}ller K\u{f6}hler Bau"),
        // The next word begins with `e`, after the one the dots stand for.
        ("Malmoe", "Malm\u{f6} Energi"),
        ("Jyvaeskylae", "Jyv\u{e4}skyl\u{e4} Energia"),
        ("Aloe", "Al\u{f6} Energy"),
    ]
    .into_iter()
    .enumerate()
    {
        for (excluded, employer_name) in [(typed, named), (named, typed)] {
            for contact in [REVIEWED, AUTOMATIC] {
                assert_eq!(
                    verdict(&[exclusion(excluded)], &employer(employer_name), contact),
                    Some(NEEDS_ANSWER),
                    "pair {row}"
                );
            }
        }
    }
    // A dotted letter may also lie inside another name, as either spelling.
    for (row, (excluded, employer_name)) in [
        ("M\u{fc}ller", "Stadtmueller Kontor"),
        ("Mueller Kohler", "Gebr\u{fc}der M\u{fc}ller K\u{f6}hler"),
        ("eller Kontor", "M\u{fc}ller Kontor"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            verdict(&[exclusion(excluded)], &employer(employer_name), AUTOMATIC),
            Some(NEEDS_ANSWER),
            "inside {row}"
        );
    }
    // The two letters are never read as one letter: ordinary words stay apart.
    for (excluded, other) in [
        ("Mueller", "Muller"),
        ("Blue Harbour", "Blu Harbour"),
        ("Shoe House", "Sho House"),
        ("Aero", "Aro"),
        ("M\u{fc}ller Blue Yard", "Mueller Blu Yard"),
        ("M\u{fc}ller", "Mueeller"),
        // Neither side has the dots of the second word.
        ("M\u{fc}ller Backerei", "Mueller Baeckerei"),
    ] {
        for (excluded, other) in [(excluded, other), (other, excluded)] {
            for contact in [REVIEWED, AUTOMATIC] {
                assert_eq!(
                    verdict(&[exclusion(excluded)], &employer(other), contact),
                    None,
                    "{excluded} {other}"
                );
            }
        }
    }
}

/// Every way a short name can be spelled out, as its words.
fn spellings(name: &str) -> Vec<Vec<String>> {
    let mut all = vec![vec![String::new()]];
    for c in name.chars() {
        if c == ' ' {
            all.iter_mut().for_each(|words| words.push(String::new()));
            continue;
        }
        let ways: &[&str] = match c {
            '\u{f6}' => &["o", "oe"],
            'o' => &["o"],
            'e' => &["e"],
            _ => &["x"],
        };
        all = all
            .iter()
            .flat_map(|words| {
                ways.iter().map(move |way| {
                    let mut words = words.clone();
                    words.last_mut().unwrap().push_str(way);
                    words
                })
            })
            .collect();
    }
    all
}

#[test]
fn short_names_compare_as_every_spelling_of_them_does() {
    let mut names = vec![String::new()];
    let mut from = 0;
    for _ in 0..4 {
        let to = names.len();
        for at in from..to {
            for c in ['o', '\u{f6}', 'e', 'x', ' '] {
                names.push(format!("{}{c}", names[at]));
            }
        }
        from = to;
    }
    names.retain(|name| !name.starts_with(' ') && !name.ends_with(' ') && !name.contains("  "));
    names.remove(0);
    let spelled: Vec<_> = names.iter().map(|name| spellings(name)).collect();
    // Whether the whole of `a` is the first words of `b`.
    let begins = |a: &[String], b: &[String]| {
        let whole = a.concat();
        (1..=b.len()).any(|words| b[..words].concat() == whole)
    };
    for (a, a_spelled) in names.iter().zip(&spelled) {
        for (b, b_spelled) in names.iter().zip(&spelled) {
            let any = |test: &dyn Fn(&[String], &[String]) -> bool| {
                a_spelled
                    .iter()
                    .any(|a| b_spelled.iter().any(|b| test(a, b)))
            };
            assert_eq!(
                same_name(a, b),
                any(&|a, b| a.concat() == b.concat()),
                "same {a:?} {b:?}"
            );
            assert_eq!(
                leading_name(a, b),
                any(&|a, b| begins(a, b) || begins(b, a)),
                "leading {a:?} {b:?}"
            );
        }
    }
}

#[test]
fn a_name_typed_without_its_space_is_asked_about_in_a_reviewed_send() {
    for (row, (excluded, employer_name)) in [
        ("AcmeBakery", "Acme Bakery GmbH"),
        ("Acme Bakery", "AcmeBakery GmbH"),
        ("Acme Bakery GmbH", "AcmeBakery"),
        ("AcmeBakery Holdings", "Acme Bakery"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            verdict(&[exclusion(excluded)], &employer(employer_name), REVIEWED),
            Some(NEEDS_ANSWER),
            "pair {row}"
        );
    }
    // Only whole words of the longer name count.
    assert_eq!(
        verdict(
            &[exclusion("Acme Bake")],
            &employer("Acme Bakery"),
            REVIEWED
        ),
        None
    );
}

#[test]
fn only_a_company_page_or_a_posting_names_a_smartrecruiters_account() {
    for address in [
        "https://jobs.smartrecruiters.com/Acme",
        "https://jobs.smartrecruiters.com/Acme/",
        "https://jobs.smartrecruiters.com/Acme/744000012-baker",
        "https://jobs.smartrecruiters.com/Acme/744000012-baker/",
    ] {
        assert_eq!(
            board_of(address).map(|board| board.tenant),
            Some("acme".into()),
            "{address}"
        );
    }
    let mut saved = [exclusion("Elsewhere")];
    for address in [
        "https://jobs.smartrecruiters.com/oneclick-ui/company/Acme/publication/1",
        "https://jobs.smartrecruiters.com/ni/Acme/0d5a1b2e-3c4f-4a5b-8c6d-7e8f9a0b1c2d-baker",
        "https://jobs.smartrecruiters.com/oneclick-ui/company",
    ] {
        assert_eq!(board_of(address), None, "{address}");
        // So an exclusion saved from such a page refuses no other employer.
        saved[0].board = board_of(address);
        let other = Job {
            boards: board_of(address).into_iter().collect(),
            ..employer("Another name")
        };
        assert_eq!(verdict(&saved, &other, Contact::FORM), None, "{address}");
    }
}
