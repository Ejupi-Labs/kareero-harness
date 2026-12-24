use super::{RestartChild, child_failure};
use std::{os::unix::process::ExitStatusExt, process::Output};

const CHOICE: &str = "src/saved_goal_entries/feature/company_records/employer_tests.rs";
const RESTART: &str = concat!(
    "src/applicant_enrollment_review/owner/consent/tests/",
    "settlement/company_shelf/writer/source_check/employer_restart.rs"
);
const SOURCE: &str = concat!(
    "src/applicant_enrollment_review/owner/consent/tests/",
    "settlement/company_shelf/writer/source_check.rs"
);
const RESULT: &str = concat!(
    "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; ",
    "826 filtered out; finished in 0.02s"
);

fn failed(role: RestartChild, body: &str) -> String {
    let selector = role.selector();
    format!(
        concat!(
            "\nrunning 1 test\ntest {selector} ... FAILED\n\nfailures:\n",
            "\n---- {selector} stdout ----\n\n{body}\n\nfailures:\n    {selector}\n\n{result}\n\n"
        ),
        selector = selector,
        body = body,
        result = RESULT,
    )
}

fn captured(stdout: &str, status: i32) -> Output {
    Output {
        status: std::process::ExitStatus::from_raw(status),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

fn panic_at(role: RestartChild, source: &str, line: u16) -> String {
    format!(
        "thread '{}' (401) panicked at {source}:{line}:13:",
        role.selector()
    )
}

#[test]
fn complete_child_failures_report_fixed_role_and_location_only() {
    for (role, source, line, expected) in [
        (
            RestartChild::Writer,
            CHOICE,
            217,
            "EMPLOYER_CHILD_FAILURE writer employer-choice 217",
        ),
        (
            RestartChild::Reader,
            RESTART,
            55,
            "EMPLOYER_CHILD_FAILURE reader employer-restart 55",
        ),
        (
            RestartChild::Writer,
            SOURCE,
            1024,
            "EMPLOYER_CHILD_FAILURE writer source-check 1024",
        ),
    ] {
        for prefix in ["", "src-tauri/"] {
            let body = format!(
                "{}\nprivate assertion with /private/account and a synthetic receipt",
                panic_at(role, &format!("{prefix}{source}"), line),
            );
            let output = captured(&failed(role, &body), 101 << 8);
            assert_eq!(child_failure(&output, role).as_deref(), Some(expected));
        }
    }
    let role = RestartChild::Reader;
    let body = format!("thread '{}' panicked at {RESTART}:1:1:", role.selector());
    let output = captured(&failed(role, &body), 101 << 8);
    assert_eq!(
        child_failure(&output, role).as_deref(),
        Some("EMPLOYER_CHILD_FAILURE reader employer-restart 1")
    );
}

#[test]
fn the_empty_success_sections_of_a_failed_single_test_are_not_successful_visits() {
    let role = RestartChild::Writer;
    let exact = failed(role, &panic_at(role, CHOICE, 217));
    let sections = |prefix: &str| {
        captured(
            &exact.replacen("failures:", &format!("{prefix}failures:"), 1),
            101 << 8,
        )
    };
    let complete = sections("successes:\n\nsuccesses:\n\n");
    assert_eq!(
        child_failure(&complete, role).as_deref(),
        Some("EMPLOYER_CHILD_FAILURE writer employer-choice 217")
    );
    for prefix in [
        "successes:\n",
        "successes:\nsuccesses:\nsuccesses:\n",
        "successes:\n    other\nsuccesses:\n",
        "successes:\nsuccesses:\n    other\n",
    ] {
        assert!(child_failure(&sections(prefix), role).is_none());
    }
}

#[test]
fn malformed_or_competing_child_envelopes_keep_the_failure_unknown() {
    let role = RestartChild::Writer;
    let body = panic_at(role, CHOICE, 217);
    let exact = failed(role, &body);
    let header = format!("---- {} stdout ----", role.selector());
    for changed in [
        exact.replace("running 1 test", "running 2 tests"),
        exact.replace("... FAILED", "... ok"),
        exact.replace(&header, ""),
        exact.replace(&header, &format!("{header}\n{header}")),
        exact
            .replace(&header, "replacement heading")
            .replace(&body, &header)
            .replace("replacement heading", &body),
        exact.replace("    ", "  "),
        exact.replace("1 failed", "11 failed"),
        exact.replace("out; finished", "out; invalid"),
        format!("{exact}private trailing output\n"),
        exact.trim_end().to_owned(),
        failed(RestartChild::Reader, &body),
        failed(role, &panic_at(RestartChild::Reader, CHOICE, 217)),
        failed(role, &format!("{body}\n{body}")),
        failed(
            role,
            &format!("{body}\nthread 'other' panicked at {CHOICE}:3:2:"),
        ),
        failed(
            role,
            &format!("KAREERO_EMPLOYER_STORE_CHECK cold=1\n{body}"),
        ),
        failed(role, &format!("{body}\nEMPLOYER_RESTART_ORIGINALS private")),
        failed(role, &format!("{body}\nEMPLOYER_RESTART_READ_COMPLETE")),
        failed(
            role,
            &format!("EMPLOYER_CHILD_FAILURE writer employer-choice 217\n{body}"),
        ),
    ] {
        assert!(child_failure(&captured(&changed, 101 << 8), role).is_none());
    }
    for output in [
        captured(&exact, 0),
        captured(&exact, 9),
        Output {
            stderr: b"another private failure".to_vec(),
            ..captured(&exact, 101 << 8)
        },
        Output {
            stdout: vec![0xff],
            ..captured(&exact, 101 << 8)
        },
        Output {
            stdout: vec![b'\n'; 1024 * 1024 + 1],
            ..captured(&exact, 101 << 8)
        },
    ] {
        assert!(child_failure(&output, role).is_none());
    }
}

#[test]
fn child_locations_require_a_bounded_line_in_an_exact_fixture_source() {
    let role = RestartChild::Reader;
    let valid = panic_at(role, RESTART, 55);
    for body in [
        panic_at(role, RESTART, 0),
        panic_at(role, RESTART, 1025),
        panic_at(role, "src/private/employer_restart.rs", 55),
        panic_at(role, &format!("/workspace/{RESTART}"), 55),
        valid.replace(":55:", ":0055:"),
        valid.replace(":13:", ":999:"),
        valid.replace("(401)", "(401 raw)"),
        format!("{valid} private text"),
    ] {
        assert!(child_failure(&captured(&failed(role, &body), 101 << 8), role).is_none());
    }
}
