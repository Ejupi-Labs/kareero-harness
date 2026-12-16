use super::*;
use serde_json::{Value, json};

fn body(input: Value) -> InvokeBody {
    InvokeBody::Json(json!({ "input": input }))
}

#[test]
fn closed_messages_describe_the_position_and_the_actual_remaining_work() {
    for (outcome, action) in [
        (
            "moved",
            "Section from position 32 moved to position 1 of 32.",
        ),
        (
            "undone",
            "Move undone. Section from position 32 is now at position 1 of 32.",
        ),
    ] {
        for (order, state) in [
            ("unsaved", "Unsaved order."),
            ("saved_order_restored", "Saved order restored."),
            ("unsaved_restoration", "Unsaved restoration."),
        ] {
            let input = json!({"outcome":outcome,"from":32,"position":1,"count":32,"order":order});
            assert_eq!(
                outcome_message(&body(input)),
                Ok(format!("{action} {state}"))
            );
        }
    }
    let unchanged = json!({"outcome":"unchanged","position":2,"count":2});
    assert_eq!(
        outcome_message(&body(unchanged)).unwrap(),
        "Section stayed at position 2 of 2."
    );
    for (outcome, words) in [
        ("canceled", "Move canceled."),
        ("save_unchanged", "Order unchanged."),
        ("save_pending", "This order save is pending."),
        ("save_refused", "The order was refused."),
        (
            "save_superseded",
            "The saved order changed. Compare both orders.",
        ),
        ("save_unconfirmed", "The order save is unconfirmed."),
    ] {
        assert_eq!(
            outcome_message(&body(json!({"outcome":outcome}))).unwrap(),
            words
        );
        assert!(outcome_message(&body(json!({"outcome":outcome,"revision":3}))).is_err());
    }
    for (outcome, suffix) in [
        ("revision_saved", ""),
        ("revision_superseded", " A newer revision is current."),
        (
            "revision_head_unavailable",
            " The current draft could not be refreshed.",
        ),
    ] {
        for revision in [2, u32::MAX] {
            assert_eq!(
                outcome_message(&body(json!({"outcome":outcome,"revision":revision}))),
                Ok(format!("Saved revision {revision}.{suffix}"))
            );
        }
        for revision in [
            json!(-1),
            json!(0),
            json!(1),
            json!(2.5),
            json!("2"),
            json!(4_294_967_296u64),
        ] {
            assert!(
                outcome_message(&body(json!({"outcome":outcome,"revision":revision}))).is_err()
            );
        }
    }
}

#[test]
fn local_section_decisions_have_bounded_messages_and_only_applicable_fields() {
    for (input, message) in [
        (
            json!({"outcome":"section_omitted"}),
            "Section omitted from this CV. Unsaved change.",
        ),
        (
            json!({"outcome":"section_omission_undone","position":32,"count":32,"order":"unsaved"}),
            "Section returned to position 32 of 32. Unsaved order.",
        ),
        (
            json!({"outcome":"section_omission_undone","position":1,"count":1,"order":"saved_order_restored"}),
            "Section returned to position 1 of 1. Saved order restored.",
        ),
        (
            json!({"outcome":"section_restored","position":1,"count":1}),
            "Section restored to position 1 of 1. Unsaved change.",
        ),
        (
            json!({"outcome":"section_restoration_undone"}),
            "Section remains omitted. Saved order restored.",
        ),
    ] {
        assert_eq!(outcome_message(&body(input.clone())), Ok(message.into()));
        for field in ["text", "source", "actionId", "path", "revision", "window"] {
            let mut forged = input.clone();
            forged[field] = json!("private value");
            assert!(outcome_message(&body(forged)).is_err(), "{field}");
        }
    }
    for invalid in [
        json!({"outcome":"section_omitted","position":1,"count":2}),
        json!({"outcome":"section_restoration_undone","order":"unsaved"}),
        json!({"outcome":"section_restored","position":2,"count":2,"order":"saved_order_restored"}),
        json!({"outcome":"section_restored","position":0,"count":2}),
        json!({"outcome":"section_restored","position":3,"count":2}),
        json!({"outcome":"section_restored","position":1,"count":0}),
        json!({"outcome":"section_restored","position":1,"count":33}),
        json!({"outcome":"section_restored","position":1.5,"count":2}),
        json!({"outcome":"section_restored","position":"1","count":2}),
        json!({"outcome":"section_omission_undone","position":1,"count":2}),
        json!({"outcome":"section_omission_undone","position":1,"count":2,"order":"unsaved_restoration"}),
    ] {
        assert!(
            outcome_message(&body(invalid.clone())).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn positions_must_be_distinct_integers_within_the_included_sections() {
    for outcome in ["moved", "undone", "unchanged"] {
        let mut valid = json!({"outcome":outcome,"position":2,"count":2});
        if outcome != "unchanged" {
            valid["from"] = json!(1);
            valid["order"] = json!("unsaved");
        }
        assert!(outcome_message(&body(valid.clone())).is_ok());
        for field in valid.as_object().unwrap().keys() {
            let mut missing = valid.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(outcome_message(&body(missing)).is_err());
            let mut wrong = valid.clone();
            wrong[field] = Value::Null;
            assert!(outcome_message(&body(wrong)).is_err());
        }
        for (field, value) in [
            ("count", json!(1)),
            ("count", json!(33)),
            ("count", json!(256)),
            ("position", json!(0)),
            ("position", json!(3)),
            ("position", json!(-1)),
            ("position", json!(2.1)),
            ("position", json!("2")),
            ("position", json!(true)),
            ("from", json!(0)),
            ("from", json!(2)),
            ("from", json!(3)),
            ("order", json!("saved")),
            ("window", json!("main")),
            ("revision", json!(2)),
            ("text", json!("A private value")),
            ("source", json!(1)),
        ] {
            let mut wrong = valid.clone();
            wrong[field] = value;
            assert!(outcome_message(&body(wrong)).is_err(), "{outcome} {field}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn bundled_main_rejects_other_requests_before_trying_the_accessible_object() {
    use tauri::{
        WebviewUrl, WebviewWindowBuilder,
        ipc::CallbackFn,
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![announce_cv_order_outcome])
        .build(tauri::generate_context!())
        .unwrap();
    let build = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .build()
            .unwrap()
    };
    let main = build("main");
    let other = build("other");
    let call = |owner: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            owner,
            InvokeRequest {
                cmd: "announce_cv_order_outcome".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body,
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let local = "tauri://localhost";
    let input = json!({"outcome":"canceled"});
    // The test runtime has no GTK parent or accessibility service.
    assert_eq!(
        call(&main, local, body(input.clone())).unwrap(),
        "unsupported"
    );
    assert!(call(&other, local, body(input.clone())).is_err());
    assert!(call(&main, "https://example.invalid", body(input.clone())).is_err());
    for bad in [
        InvokeBody::Raw(vec![]),
        InvokeBody::Json(Value::Null),
        InvokeBody::Json(json!({})),
        InvokeBody::Json(input.clone()),
        InvokeBody::Json(json!({"input":input,"window":"main"})),
        InvokeBody::Json(json!({"input":input,"extra":null})),
        body(json!([input])),
        body(json!({"outcome":"canceled","text":"secret"})),
        body(json!({"outcome":"moved","from":1,"position":1,"count":2,"order":"unsaved"})),
        body(json!({"outcome":"speak"})),
        body(json!({"outcome":"revision_saved","revision":1})),
    ] {
        assert!(call(&main, local, bad).is_err());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_current_owner_can_dispatch_or_choose_web_fallback() {
    use std::cell::Cell;
    let sent = Cell::new(0);
    for (before, at_dispatch, supported, expected) in [
        (false, true, true, Disposition::Retired),
        (true, false, true, Disposition::Retired),
        (true, false, false, Disposition::Retired),
        (true, true, false, Disposition::Unsupported),
        (true, true, true, Disposition::Dispatched),
        (true, true, true, Disposition::Dispatched),
    ] {
        let current = Cell::new(before);
        let result = linux::deliver(
            || current.get(),
            || {
                assert!(before);
                current.set(at_dispatch);
                supported.then_some(|| sent.set(sent.get() + 1))
            },
        );
        assert_eq!(result, expected);
    }
    assert_eq!(sent.get(), 2);
}

#[cfg(target_os = "linux")]
#[test]
fn only_a_string_and_signed_politeness_form_the_supported_notification() {
    use gtk::glib::Type;
    let pair = [Type::STRING, Type::I32];
    assert!(linux::compatible(Type::UNIT, &pair));
    for args in [
        &[][..],
        &pair[..1],
        &[Type::STRING, Type::U32],
        &[Type::I32, Type::STRING],
        &[Type::STRING, Type::I32, Type::BOOL],
    ] {
        assert!(!linux::compatible(Type::UNIT, args));
    }
    assert!(!linux::compatible(Type::BOOL, &pair));
}

#[test]
fn variant_names_are_strings_even_where_the_decoder_accepts_other_enum_forms() {
    for order in [
        json!({"unsaved":null}),
        json!({"unsaved":[]}),
        json!(["unsaved"]),
        json!(0),
    ] {
        let input = json!({"outcome":"moved", "from":1, "position":2, "count":2, "order":order});
        assert!(outcome_message(&body(input)).is_err(), "{order}");
    }
    for outcome in [json!({"canceled":null}), json!(["canceled"]), json!(3)] {
        assert!(
            outcome_message(&body(json!({"outcome":outcome}))).is_err(),
            "{outcome}"
        );
    }
    for input in [
        json!(["canceled"]),
        json!(["moved", 1, 2, 2, "unsaved"]),
        json!(["revision_saved", 2]),
    ] {
        assert!(outcome_message(&body(input.clone())).is_err(), "{input}");
    }
}
