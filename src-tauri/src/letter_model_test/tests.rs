//! Exercise only the command grammar and a private registry with a controlled clock.
use super::*;
use tauri::ipc::InvokeBody;

fn visit(n: u32) -> Uuid {
    Uuid::from_u128(0xabcdef00_1234_4000_8000_000000000000 | u128::from(n))
}

fn command(row: Value) -> InvokeBody {
    InvokeBody::Json(json!({"input":row}))
}

#[test]
fn accepts_only_the_four_closed_command_shapes() {
    let v = visit(1);
    let id = visit(2);
    let start = json!({"version":1,"action":"start","visitId":v});
    assert_eq!(parse(&command(start.clone())), Ok((v, Action::Start)));
    for (name, action) in [
        ("status", Action::Status(id)),
        ("stop", Action::Stop(Some(id))),
    ] {
        let row = json!({"version":1,"action":name,"visitId":v,"operationId":id});
        assert_eq!(parse(&command(row)), Ok((v, action)));
    }
    let stop = json!({"version":1,"action":"stop","visitId":v});
    assert_eq!(parse(&command(stop)), Ok((v, Action::Stop(None))));

    for body in [
        InvokeBody::Raw(vec![1]),
        InvokeBody::Json(start.clone()),
        InvokeBody::Json(json!({"input":start,"extra":null})),
        InvokeBody::Json(json!([start])),
        command(json!([1, "start", v])),
        command(json!({"version":1,"action":"status","visitId":v})),
        command(json!({"version":1,"action":"start","visitId":v,"operationId":id})),
        command(json!({"version":1,"action":"stop","visitId":v,"operationId":null})),
        command(json!({"version":1,"action":"stop","operationId":id})),
        command(json!({"version":1,"action":"check","visitId":v})),
        command(json!({"version":1,"action":"start","visitId":v,"model":"other"})),
    ] {
        assert_eq!(parse(&body), Err(INVALID));
    }
    for version in [json!(0), json!(2), json!(1.0), json!("1"), json!(true)] {
        assert_eq!(
            parse(&command(
                json!({"version":version,"action":"start","visitId":v})
            )),
            Err(INVALID)
        );
    }
}

#[test]
fn both_identifiers_require_canonical_lowercase_version_four() {
    let id = visit(1);
    for invalid in [
        Value::Null,
        json!(1),
        json!(id.to_string().to_uppercase()),
        json!(id.simple().to_string()),
        json!(id.braced().to_string()),
        json!(id.to_string().replace("-4000-", "-5000-")),
        json!(id.to_string().replace("-8000-", "-0000-")),
    ] {
        for key in ["visitId", "operationId"] {
            let mut row =
                json!({"version":1,"action":"status","visitId":id,"operationId":visit(2)});
            row[key] = invalid.clone();
            assert_eq!(parse(&command(row)), Err(INVALID));
        }
    }
}

fn reserve(state: &mut Tests, v: Uuid, now: Instant) -> Uuid {
    let (answer, start) = state.transition(v, Action::Start, now).unwrap();
    let test = start.unwrap();
    let id = test.operation;
    assert_eq!(test.visit, v);
    assert_eq!(identifier(&answer["operationId"]), Ok(id));
    assert_eq!(
        answer,
        json!({"version":1,"visitId":v,"operationId":id,"status":"checking"})
    );
    assert_eq!(test.lease, now + Duration::from_secs(10));
    assert_eq!(test.deadline, now + Duration::from_secs(230));
    id
}

fn expect(
    state: &mut Tests,
    now: Instant,
    v: Uuid,
    action: Action,
    operation: Option<Uuid>,
    status: &str,
) {
    let (answer, start) = state.transition(v, action, now).unwrap();
    assert!(start.is_none());
    assert_eq!(
        answer,
        json!({"version":1,"visitId":v,"operationId":operation,"status":status})
    );
}

#[test]
fn a_stop_overtaking_the_start_permanently_spends_that_visit_only() {
    let mut state = Tests::default();
    let now = Instant::now();
    expect(
        &mut state,
        now,
        visit(1),
        Action::Stop(None),
        None,
        "cancelled",
    );
    expect(&mut state, now, visit(1), Action::Start, None, "busy");
    assert!(state.current.is_none());
    let id = reserve(&mut state, visit(2), now);
    expect(
        &mut state,
        now,
        visit(3),
        Action::Stop(None),
        None,
        "cancelled",
    );
    expect(&mut state, now, visit(3), Action::Start, None, "busy");
    assert!(state.progress(id, None, now));
}

#[test]
fn a_lost_start_acknowledgement_can_cancel_but_never_renew_or_restart() {
    let mut state = Tests::default();
    let now = Instant::now();
    let v = visit(1);
    let id = reserve(&mut state, v, now);
    let later = now + Duration::from_secs(5);
    expect(
        &mut state,
        later,
        v,
        Action::Stop(None),
        Some(id),
        "stopping",
    );
    assert_eq!(state.current.unwrap().lease, now + LEASE);
    assert!(!state.progress(id, Some(Status::Loading), later));
    expect(&mut state, later, visit(2), Action::Start, None, "busy");
    expect(
        &mut state,
        later,
        v,
        Action::Status(id),
        Some(id),
        "stopping",
    );
    assert_eq!(state.current.unwrap().lease, now + LEASE);
    state.finish(id, Status::Cancelled, later);
    expect(
        &mut state,
        later,
        v,
        Action::Status(id),
        Some(id),
        "cancelled",
    );
    expect(&mut state, later, v, Action::Start, None, "busy");
    expect(&mut state, later, visit(2), Action::Start, None, "busy");
}

#[test]
fn an_acknowledged_operation_requires_the_pair_even_while_stopping() {
    for stopping in [false, true] {
        let mut state = Tests::default();
        let now = Instant::now();
        let v = visit(1);
        let id = reserve(&mut state, v, now);
        if stopping {
            expect(
                &mut state,
                now,
                v,
                Action::Stop(Some(id)),
                Some(id),
                "stopping",
            );
        } else {
            expect(&mut state, now, v, Action::Status(id), Some(id), "checking");
        }
        assert!(matches!(
            state.transition(v, Action::Stop(None), now),
            Err(LOST)
        ));
        assert_eq!(state.progress(id, None, now), !stopping);
    }
}

#[test]
fn stale_ids_and_late_worker_callbacks_cannot_touch_a_successor() {
    let mut state = Tests::default();
    let now = Instant::now();
    let prior = reserve(&mut state, visit(1), now);
    state.finish(prior, Status::Missing, now);
    let id = reserve(&mut state, visit(2), now);
    assert_ne!(prior, id);
    let later = now + Duration::from_secs(9);
    for (v, operation) in [(visit(1), prior), (visit(1), id), (visit(2), prior)] {
        for action in [Action::Status(operation), Action::Stop(Some(operation))] {
            assert!(matches!(state.transition(v, action, later), Err(LOST)));
        }
    }
    assert!(matches!(
        state.transition(visit(1), Action::Stop(None), later),
        Err(LOST)
    ));
    assert!(!state.progress(prior, Some(Status::Loading), later));
    state.finish(prior, Status::Unconfirmed, later);
    assert_eq!(state.current.unwrap().lease, now + LEASE);
    expect(
        &mut state,
        later,
        visit(2),
        Action::Status(id),
        Some(id),
        "checking",
    );
    assert_eq!(state.current.unwrap().lease, later + LEASE);
}

#[test]
fn worker_progress_detects_expiry_without_another_view_request() {
    let mut state = Tests::default();
    let now = Instant::now();
    let id = reserve(&mut state, visit(1), now);
    assert!(state.progress(
        id,
        Some(Status::Loading),
        now + LEASE - Duration::from_millis(1)
    ));
    assert!(!state.progress(id, None, now + LEASE));
    expect(
        &mut state,
        now + LEASE,
        visit(1),
        Action::Status(id),
        Some(id),
        "stopping",
    );
    state.finish(id, Status::Startup, now + LEASE);
    expect(
        &mut state,
        now + LEASE,
        visit(1),
        Action::Status(id),
        Some(id),
        "cancelled",
    );
}

#[test]
fn matching_activity_cannot_extend_the_absolute_deadline() {
    let mut state = Tests::default();
    let now = Instant::now();
    let id = reserve(&mut state, visit(1), now);
    for seconds in (9..230).step_by(9) {
        expect(
            &mut state,
            now + Duration::from_secs(seconds),
            visit(1),
            Action::Status(id),
            Some(id),
            "checking",
        );
    }
    assert_eq!(state.current.unwrap().lease, now + WORK);
    assert!(!state.progress(id, None, now + WORK));
    state.finish(id, Status::Cancelled, now + WORK);
    expect(
        &mut state,
        now + WORK,
        visit(1),
        Action::Status(id),
        Some(id),
        "timeout",
    );
}

#[test]
fn ordered_progress_publishes_success_only_after_retirement() {
    let mut state = Tests::default();
    let now = Instant::now();
    let id = reserve(&mut state, visit(1), now);
    for (phase, label) in [
        (Status::Loading, "loading"),
        (Status::Verifying, "verifying"),
        (Status::Stopping, "stopping"),
    ] {
        assert!(state.progress(id, Some(phase), now));
        expect(
            &mut state,
            now,
            visit(1),
            Action::Status(id),
            Some(id),
            label,
        );
    }
    state.finish(id, Status::Passed, now);
    assert!(!state.progress(id, None, now));
    expect(
        &mut state,
        now,
        visit(1),
        Action::Status(id),
        Some(id),
        "passed",
    );
}

#[test]
fn skipped_repeated_or_premature_terminal_updates_cancel_progress() {
    for invalid in [Status::Checking, Status::Verifying, Status::Passed] {
        let mut state = Tests::default();
        let now = Instant::now();
        let id = reserve(&mut state, visit(1), now);
        assert!(!state.progress(id, Some(invalid), now));
        assert!(!state.progress(id, Some(Status::Loading), now));
        state.finish(id, Status::Cancelled, now);
        expect(
            &mut state,
            now,
            visit(1),
            Action::Status(id),
            Some(id),
            "incompatible",
        );
    }
}

#[test]
fn a_success_result_cannot_replace_the_verification_and_shutdown_signals() {
    for phases in [
        vec![],
        vec![Status::Loading],
        vec![Status::Loading, Status::Stopping],
        vec![Status::Loading, Status::Verifying],
    ] {
        let mut state = Tests::default();
        let now = Instant::now();
        let id = reserve(&mut state, visit(1), now);
        for phase in phases {
            assert!(state.progress(id, Some(phase), now));
        }
        state.finish(id, Status::Passed, now);
        expect(
            &mut state,
            now,
            visit(1),
            Action::Status(id),
            Some(id),
            "incompatible",
        );
    }
}

#[test]
fn a_cold_remount_must_still_warn_when_retirement_was_uncertain() {
    let now = Instant::now();
    for result in [Status::Unconfirmed, Status::Stopping] {
        let mut state = Tests::default();
        let id = reserve(&mut state, visit(1), now);
        expect(
            &mut state,
            now,
            visit(1),
            Action::Stop(Some(id)),
            Some(id),
            "stopping",
        );
        state.finish(id, result, now);
        let later = now + WORK + LEASE;
        state.finish(id, Status::Cancelled, later);
        expect(
            &mut state,
            later,
            visit(2),
            Action::Start,
            None,
            "unconfirmed",
        );
        expect(
            &mut state,
            later,
            visit(1),
            Action::Status(id),
            Some(id),
            "unconfirmed",
        );
    }
}

#[test]
fn a_lost_acknowledgement_after_retirement_cannot_hide_uncertainty() {
    let now = Instant::now();
    let mut state = Tests::default();
    let id = reserve(&mut state, visit(1), now);
    state.finish(id, Status::Missing, now);
    expect(
        &mut state,
        now,
        visit(1),
        Action::Stop(None),
        None,
        "cancelled",
    );
    let next = reserve(&mut state, visit(2), now);
    state.finish(next, Status::Unconfirmed, now);
    assert!(matches!(
        state.transition(visit(2), Action::Stop(None), now),
        Err(LOST)
    ));
    expect(
        &mut state,
        now,
        visit(3),
        Action::Start,
        None,
        "unconfirmed",
    );
}

#[test]
fn exhausting_the_registry_cannot_evict_a_premature_stop() {
    let mut state = Tests::default();
    let now = Instant::now();
    expect(
        &mut state,
        now,
        visit(1),
        Action::Stop(None),
        None,
        "cancelled",
    );
    state.spent.extend((2..=4096).map(visit));
    expect(&mut state, now, visit(4097), Action::Start, None, "busy");
    expect(&mut state, now, visit(1), Action::Start, None, "busy");
    assert_eq!(state.spent.len(), 4096);
    assert!(state.current.is_none());
}
