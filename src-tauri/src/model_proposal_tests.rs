use crate::{
    goal_store::GoalStore,
    goals::CreateGoalInput,
    model_proposals::*,
    model_transport::{ModelServer, generate},
};
use serde_json::{Value, json};
use std::thread;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
const FIRST: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const SECOND: &str = "8be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";

fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let store = GoalStore::new(dir.path());
    for id in [FIRST, SECOND] {
        store
            .create_goal(CreateGoalInput {
                id: id.into(),
                title: "Environmental research internship".into(),
                aim: Some("Private GIS research aim".into()),
            })
            .unwrap();
    }
    dir
}

pub(crate) fn serve(replies: Vec<(&'static str, Value)>) -> (u16, thread::JoinHandle<Vec<Value>>) {
    serve_with_close(replies, None)
}
fn serve_with_close(
    replies: Vec<(&'static str, Value)>,
    close_after: Option<usize>,
) -> (u16, thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = thread::spawn(move || {
        let mut bodies = vec![];
        let mut connection = None;
        for (index, (path, value)) in replies.into_iter().enumerate() {
            if path.starts_with("/v1/models") {
                let end = Instant::now() + Duration::from_secs(8);
                let socket = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < end =>
                        {
                            thread::sleep(Duration::from_millis(5))
                        }
                        Err(e) => panic!("missing {path}: {e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                connection = Some(socket);
            }
            let socket = connection.as_mut().unwrap();
            let mut buf = Vec::new();
            let pos = loop {
                let mut part = [0u8; 1024];
                let n = socket.read(&mut part).unwrap();
                assert!(n > 0);
                buf.extend_from_slice(&part[..n]);
                assert!(buf.len() < 8192);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break i + 4;
                }
            };
            let headers = std::str::from_utf8(&buf[..pos]).unwrap();
            assert_eq!(
                headers.lines().next().unwrap().split_whitespace().nth(1),
                Some(path)
            );
            let size = headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, n)| n.trim().parse::<usize>().unwrap());
            assert!(size < 8000);
            let mut body = buf[pos..].to_vec();
            if body.len() < size {
                let prior = body.len();
                body.resize(size, 0);
                socket.read_exact(&mut body[prior..]).unwrap();
            }
            if !body.is_empty() {
                bodies.push(serde_json::from_slice(&body).unwrap())
            }
            let output = value.to_string();
            let closing = close_after == Some(index);
            let keep_alive = if closing { "close" } else { "keep-alive" };
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: {keep_alive}\r\nContent-Length: {}\r\n\r\n{output}",output.len()).unwrap();
            if closing {
                drop(connection.take());
            }
        }
        if close_after.is_some() {
            thread::sleep(Duration::from_millis(250));
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        bodies
    });
    (port, thread)
}
pub(crate) fn metadata(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "/v1/models?autoload=false",
            json!({"data":[{"id":name,"owned_by":"llamacpp","object":"model","meta":{"n_params":135000000}}]}),
        ),
        (
            "/props?autoload=false",
            json!({"model_alias":name,"model_path":"models/synthetic.gguf","build_info":"test-build","total_slots":1,"default_generation_settings":{},"is_sleeping":false}),
        ),
    ]
}
fn runtime<T>(f: impl std::future::Future<Output = T>) -> T {
    tauri::async_runtime::block_on(f)
}

#[test]
fn closing_the_verified_connection_never_redials_to_send_private_goal_text() {
    let dir = profile();
    let mut replies = metadata("selected");
    replies.extend(metadata("selected"));
    let (port, server) = serve_with_close(replies, Some(3));
    let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
    store_choice(dir.path(), FIRST, model).unwrap();
    let state = ModelReviews::default();
    let review = state.prepare(dir.path(), FIRST, true).unwrap();
    assert_eq!(
        runtime(generate(dir.path(), &state, FIRST, &review.review_id)).unwrap_err(),
        "unavailable"
    );
    assert!(server.join().unwrap().is_empty());
}

#[test]
#[ignore = "requires an explicitly provisioned test-only llama.cpp server and GGUF"]
fn installed_model_proposes_cited_terms_from_a_synthetic_saved_goal() {
    let port = std::env::var("KAREERO_TEST_MODEL_PORT")
        .expect("supply the test-owned numeric loopback port")
        .parse::<u16>()
        .unwrap();
    let dir = profile();
    let model = runtime(ModelServer::new(port).unwrap().inspect()).expect("awake direct model");
    // The operator binds this alias to the checked public model bytes in a disposable session.
    assert_eq!(model.name, "kareero-test-smollm");
    store_choice(dir.path(), FIRST, model.clone()).unwrap();
    let reviews = ModelReviews::default();
    let review = reviews.prepare(dir.path(), FIRST, false).unwrap();
    let answer = runtime(generate(dir.path(), &reviews, FIRST, &review.review_id))
        .expect("grounded model completion");
    assert_eq!(answer.goal_id, FIRST);
    assert!(answer.phrases.iter().all(|p| p.field == Field::Title));
    assert!(!answer.terms.is_empty());
    assert_eq!(answer.phrases.len(), 1);
}

#[test]
fn router_sleeping_unloaded_and_ambiguous_workers_withhold_completion() {
    let dir = profile();
    for (field, value) in [
        ("role", json!("router")),
        ("is_sleeping", json!(true)),
        ("is_sleeping", Value::Null),
        ("model_path", json!("none")),
        ("model_alias", json!("different")),
    ] {
        let mut replies = metadata("local");
        let mut changed = metadata("local");
        changed[1].1[field] = value;
        replies.extend(changed);
        let (port, server) = serve(replies);
        let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
        store_choice(dir.path(), FIRST, model).unwrap();
        let state = ModelReviews::default();
        let review = state.prepare(dir.path(), FIRST, true).unwrap();
        assert_eq!(
            runtime(generate(dir.path(), &state, FIRST, &review.review_id)).unwrap_err(),
            "incompatible_model"
        );
        assert!(server.join().unwrap().is_empty());
    }
}

#[test]
fn optional_aim_can_be_unused_but_each_phrase_requires_its_own_exact_citation() {
    let dir = profile();
    store_choice(
        dir.path(),
        FIRST,
        LocalModel {
            name: "sample".into(),
            port: 8080,
            identity: "a".repeat(64),
        },
    )
    .unwrap();
    let review = ModelReviews::default()
        .prepare(dir.path(), FIRST, true)
        .unwrap();
    assert_eq!(review.fields.len(), 2);
    let title_only = Phrase {
        field: Field::Title,
        quote: "research internship".into(),
    };
    assert_eq!(
        grounded(&review, vec![title_only.clone()]).unwrap().terms,
        "research internship"
    );
    let multiple = grounded(
        &review,
        vec![
            title_only,
            Phrase {
                field: Field::Aim,
                quote: "GIS".into(),
            },
        ],
    )
    .unwrap();
    assert_eq!(multiple.terms, "research internship GIS");
    for phrase in [
        json!({"quote":"research internship"}),
        json!({"field":"aim","quote":"research internship"}),
        json!({"field":"source","quote":"research"}),
    ] {
        if let Ok(phrase) = serde_json::from_value::<Phrase>(phrase) {
            assert_eq!(
                grounded(&review, vec![phrase]).unwrap_err(),
                "unusable_output"
            );
        }
    }
}

#[test]
fn completion_from_a_different_model_is_unusable_even_with_a_valid_quote() {
    let dir = profile();
    let mut replies = metadata("selected");
    replies.extend(metadata("selected"));
    replies.push(("/v1/chat/completions?autoload=false",json!({"model":"other","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":r#"{"choice":[2,1]}"#}}]})));
    let (port, server) = serve(replies);
    store_choice(
        dir.path(),
        FIRST,
        runtime(ModelServer::new(port).unwrap().inspect()).unwrap(),
    )
    .unwrap();
    let state = ModelReviews::default();
    let review = state.prepare(dir.path(), FIRST, true).unwrap();
    assert_eq!(
        runtime(generate(dir.path(), &state, FIRST, &review.review_id)).unwrap_err(),
        "unusable_output"
    );
    assert_eq!(server.join().unwrap().len(), 1);
}

#[test]
fn explicit_goal_choice_survives_reopen_and_one_review_sends_only_its_displayed_evidence() {
    let dir = profile();
    assert_eq!(preference(dir.path(), FIRST).unwrap(), None);
    let mut replies = metadata("test-local");
    replies.extend(metadata("test-local"));
    replies.push(("/v1/chat/completions?autoload=false",json!({"model":"test-local","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":r#"{"choice":[2,2]}"#}}]})));
    let (port, server) = serve(replies);
    let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
    store_choice(dir.path(), FIRST, model.clone()).unwrap();
    assert_eq!(preference(dir.path(), FIRST).unwrap(), Some(model));
    assert_eq!(preference(dir.path(), SECOND).unwrap(), None);
    let reviews = ModelReviews::default();
    let review = reviews.prepare(dir.path(), FIRST, false).unwrap();
    assert_eq!(review.fields.len(), 1);
    assert_eq!(
        reviews.take(SECOND, &review.review_id).unwrap_err(),
        "stale_review"
    );
    let proposal = runtime(generate(dir.path(), &reviews, FIRST, &review.review_id)).unwrap();
    assert_eq!(proposal.terms, "research internship");
    assert_eq!(proposal.phrases[0].field, Field::Title);
    assert_eq!(
        runtime(generate(dir.path(), &reviews, FIRST, &review.review_id)).unwrap_err(),
        "stale_review"
    );
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 1);
    let payload = &requests[0];
    assert_eq!(payload["stream"], false);
    let input: Value =
        serde_json::from_str(payload["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(input["fields"], json!(review.fields));
    assert_eq!(
        input["wordIndex"],
        json!([{"field":"title","words":"1=Environmental 2=research 3=internship"}])
    );
    let schema = &payload["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["required"], json!(["choice"]));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["properties"]["choice"]["anyOf"][0],
        json!({"const":[0,0]})
    );
    let widths = schema["properties"]["choice"]["anyOf"].as_array().unwrap();
    assert_eq!(widths.len(), 4);
    assert_eq!(widths[2]["prefixItems"][1], json!({"const":2}));
    for withheld in [FIRST, SECOND, "Private GIS research aim", &review.review_id] {
        assert!(!payload.to_string().contains(withheld));
    }
}
#[test]
fn opt_in_aim_is_exact_and_a_replaced_or_unavailable_server_never_receives_goal_evidence() {
    let dir = profile();
    let mut replies = metadata("original");
    replies.extend(metadata("replaced"));
    let (port, server) = serve(replies);
    let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
    store_choice(dir.path(), FIRST, model).unwrap();
    let state = ModelReviews::default();
    let review = state.prepare(dir.path(), FIRST, true).unwrap();
    assert_eq!(
        review.fields[1],
        Evidence {
            field: Field::Aim,
            text: "Private GIS research aim".into()
        }
    );
    assert_eq!(
        runtime(generate(dir.path(), &state, FIRST, &review.review_id)).unwrap_err(),
        "model_changed"
    );
    assert!(server.join().unwrap().is_empty());
    let review = state.prepare(dir.path(), FIRST, true).unwrap();
    assert_eq!(
        runtime(generate(dir.path(), &state, FIRST, &review.review_id)).unwrap_err(),
        "unavailable"
    );
    assert_eq!(
        goal(dir.path(), FIRST).unwrap().aim.unwrap(),
        "Private GIS research aim"
    );
}
#[test]
fn cited_phrases_must_be_contiguous_words_from_their_selected_fields() {
    let dir = profile();
    store_choice(
        dir.path(),
        FIRST,
        LocalModel {
            name: "sample".into(),
            port: 8080,
            identity: "a".repeat(64),
        },
    )
    .unwrap();
    let r = ModelReviews::default()
        .prepare(dir.path(), FIRST, false)
        .unwrap();
    for invalid in [
        json!([]),
        json!([{"field":"aim","quote":"research"}]),
        json!([{"field":"title","quote":"search"}]),
        json!([{"field":"title","quote":"nurse"}]),
        json!([{"field":"title","quote":"research"},{"field":"title","quote":"research"}]),
    ] {
        assert_eq!(
            grounded(&r, serde_json::from_value(invalid).unwrap()).unwrap_err(),
            "unusable_output"
        );
    }
}

#[test]
fn offered_phrases_observe_the_same_word_boundaries_as_returned_citations() {
    let response = json!({
        "choices": [{"finish_reason": "stop", "index": 0, "message": {
            "role": "assistant", "content": r#"{"choice":[3,2]}"#
        }}],
        "created": 1796205801, "model": "test-local", "system_fingerprint": "b12648-44d50873b",
        "object": "chat.completion", "id": "synthetic-selected-choice",
        "usage": {"completion_tokens": 0, "prompt_tokens": 0, "total_tokens": 0,
                  "prompt_tokens_details": {"cached_tokens": 0}}
    });
    for (title, has_complete_phrase) in [
        ("research_ops internship", false),
        ("research_ops internship, ops internship", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        GoalStore::new(dir.path())
            .create_goal(CreateGoalInput {
                id: FIRST.into(),
                title: title.into(),
                aim: None,
            })
            .unwrap();
        let mut replies = metadata("test-local");
        replies.extend(metadata("test-local"));
        replies.push(("/v1/chat/completions?autoload=false", response.clone()));
        let (port, server) = serve(replies);
        let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
        store_choice(dir.path(), FIRST, model).unwrap();
        let state = ModelReviews::default();
        let review = state.prepare(dir.path(), FIRST, false).unwrap();
        let result = runtime(generate(dir.path(), &state, FIRST, &review.review_id));
        if has_complete_phrase {
            assert_eq!(result.unwrap().terms, "ops internship");
        } else {
            assert_eq!(result.unwrap_err(), "unusable_output");
        }
        let requests = server.join().unwrap();
        let input: Value =
            serde_json::from_str(requests[0]["messages"][1]["content"].as_str().unwrap()).unwrap();
        let labels = input["wordIndex"][0]["words"].as_str().unwrap();
        assert!(labels.starts_with("1=research_ops 2=internship"));
        assert_eq!(labels.contains("3=ops 4=internship"), has_complete_phrase);
    }
}

#[test]
fn no_role_proposal_request_holds_the_contact_details() {
    let dir = profile();
    crate::contact_details::marker::save(dir.path());
    let mut replies = metadata("test-local");
    replies.extend(metadata("test-local"));
    replies.push(("/v1/chat/completions?autoload=false",json!({"model":"test-local","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":r#"{"choice":[2,2]}"#}}]})));
    let (port, server) = serve(replies);
    let model = runtime(ModelServer::new(port).unwrap().inspect()).unwrap();
    store_choice(dir.path(), FIRST, model).unwrap();
    let reviews = ModelReviews::default();
    let review = reviews.prepare(dir.path(), FIRST, true).unwrap();
    runtime(generate(dir.path(), &reviews, FIRST, &review.review_id)).unwrap();
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 1);
    crate::contact_details::marker::assert_absent(&requests[0].to_string());
}
