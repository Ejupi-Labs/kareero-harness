use super::*;
use std::os::unix::ffi::OsStringExt;

#[test]
fn only_the_exact_request_can_open_the_confirmation() {
    let parse = |values: &[&str]| request(values.iter().map(OsString::from));
    assert_eq!(parse(&[]), Request::Ordinary);
    assert_eq!(parse(&["--check-linux-package"]), Request::Ordinary);
    assert_eq!(parse(&[SELECTOR]), Request::Review);
    for args in [
        [SELECTOR, SELECTOR],
        [SELECTOR, "/a/different/location"],
        ["another", SELECTOR],
        [SELECTOR, ""],
    ] {
        assert_eq!(parse(&args), Request::Invalid);
    }
    assert_eq!(parse(&[&format!("{SELECTOR}=/other")]), Request::Invalid);
    assert_eq!(
        request([OsString::from(SELECTOR), OsString::from_vec(vec![0xff])]),
        Request::Invalid
    );
    assert_eq!(request([OsString::from_vec(vec![0xff])]), Request::Ordinary);
}

#[test]
fn the_decision_shows_each_actual_location_and_complete_missing_list() {
    let config = Path::new("/account/Personal & work/<settings>/com.ejupilabs.kareero");
    let workspace = Path::new("/account/Local files/com.ejupilabs.kareero");
    let missing = [
        PathBuf::from("/account/Personal & work"),
        PathBuf::from("/account/Local files"),
    ];
    let choice = locations(config, workspace, &missing).unwrap();
    assert_eq!(choice.configuration, config.to_str().unwrap());
    assert_eq!(choice.workspace, workspace.to_str().unwrap());
    assert_eq!(
        choice.directories,
        ["/account/Personal & work", "/account/Local files"]
    );
    assert!(
        locations(config, workspace, &[])
            .unwrap()
            .directories
            .is_empty()
    );
    assert!(OVERVIEW.contains("empty"));
    assert!(OVERVIEW.contains("application materials"));
    assert!(LATER.contains("Page inspection"));
    assert!(CONTINUING.contains("Today"));
    assert!(INTERRUPTED.contains("files"));
}

#[test]
fn never_confirm_a_partial_or_misleading_display_of_a_location() {
    let clean = Path::new("/account/private");
    for invalid in [
        PathBuf::from("/account/first\nsecond"),
        PathBuf::from("/account/\u{202e}reordered"),
        PathBuf::from("/account/\u{2068}hidden"),
        PathBuf::from("/account/configuration\0suffix"),
        PathBuf::from(OsString::from_vec(vec![b'/', 0xff])),
        PathBuf::from("relative"),
    ] {
        assert!(locations(&invalid, clean, &[]).is_none());
        assert!(locations(clean, &invalid, &[]).is_none());
        assert!(locations(clean, clean, &[invalid]).is_none());
    }
}

#[test]
fn dismissal_timeout_and_default_response_cannot_create_a_workspace() {
    for response in [
        ResponseType::None,
        ResponseType::DeleteEvent,
        ResponseType::Close,
        ResponseType::Cancel,
        ResponseType::Reject,
        ResponseType::Ok,
        ResponseType::Yes,
        ResponseType::Other(1),
    ] {
        assert_eq!(decision(response, false), Choice::Continue);
    }
    assert_eq!(decision(ResponseType::Accept, true), Choice::Unavailable);
    assert_eq!(decision(ResponseType::Cancel, true), Choice::Unavailable);
    assert_eq!(decision(ResponseType::Accept, false), Choice::Create);
}

#[test]
fn no_confirmation_is_replayed_after_a_hold_or_a_failed_creation() {
    let calls = Cell::new(0);
    for (answer, expected, called) in [
        (Choice::Continue, Outcome::Continued, 0),
        (Choice::Unavailable, Outcome::Held, 0),
        (Choice::Create, Outcome::Held, 1),
    ] {
        assert_eq!(
            finish(answer, || {
                calls.set(calls.get() + 1);
                false
            }),
            expected,
        );
        assert_eq!(calls.get(), called);
    }
    assert_eq!(finish(Choice::Create, || true), Outcome::Created);
}
