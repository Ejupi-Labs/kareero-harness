use super::*;
use serde_json::{Value, json};

#[test]
fn retained_request_keeps_the_exact_renderer_envelope() {
    fn invoke_shape<T: serde::de::DeserializeOwned>(input: Value) -> T {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Invocation<T> {
            input: T,
        }
        serde_json::from_value::<Invocation<Object<T>>>(json!({ "input": input }))
            .unwrap()
            .input
            .0
    }
    let entry = Uuid::new_v4().to_string();
    let collection = Uuid::new_v4().to_string();
    let consent = Uuid::new_v4().to_string();
    let probe: EntryRequest = invoke_shape(json!({ "entry": entry }));
    assert_eq!(probe.entry, entry);
    let review: ReviewRequest = invoke_shape(json!({
        "entry": entry,
        "brief": {"terms":"water engineer","canton":"ZH","location":"physical","internshipOnly":false}
    }));
    assert_eq!(review.entry, entry);
    assert_eq!(review.brief.terms, "water engineer");
    assert_eq!(review.brief.canton.as_deref(), Some("ZH"));
    assert_eq!(review.brief.location, Some(SwissLocation::Physical));
    assert!(!review.brief.internship_only);
    let confirm: ConsentRequest = invoke_shape(json!({ "entry": entry, "consent": consent }));
    assert_eq!(
        (confirm.entry, confirm.consent),
        (entry.clone(), consent.clone())
    );
    let open: OpenRequest =
        invoke_shape(json!({ "entry": entry, "collection": collection, "originalRead": consent }));
    assert_eq!(
        (open.entry, open.collection, open.original_read),
        (entry, collection, consent)
    );
}

#[test]
fn retained_request_rejects_noncanonical_authority_and_missing_explicit_filters() {
    let entry = "10000000-0000-4000-8000-00000000000a";
    assert!(request_id(entry).is_ok());
    for id in [
        "10000000-0000-4000-8000-00000000000A",
        "1000000000004000800000000000000a",
        "10000000-0000-4000-7000-00000000000a",
        "10000000-0000-1000-8000-00000000000a",
    ] {
        assert!(request_id(id).is_err());
    }
    for unauthorized in ["profile", "goal", "route", "time", "receiver", "url"] {
        let mut input = json!({"entry":entry,"brief":{
            "terms":"water engineer","canton":null,"location":null,"internshipOnly":false
        }});
        input[unauthorized] = json!("synthetic");
        assert!(serde_json::from_value::<Object<ReviewRequest>>(input.clone()).is_err());
        input.as_object_mut().unwrap().remove(unauthorized);
        input["brief"][unauthorized] = json!("synthetic");
        assert!(serde_json::from_value::<Object<ReviewRequest>>(input).is_err());
    }
    for unavailable in ["canton", "location", "internshipOnly"] {
        let mut brief =
            json!({"terms":"water engineer","canton":null,"location":null,"internshipOnly":false});
        brief.as_object_mut().unwrap().remove(unavailable);
        assert!(serde_json::from_value::<BriefRequest>(brief).is_err());
    }
}

#[test]
fn retained_review_uses_the_canonical_outbound_fields_and_keeps_location_local() {
    let brief = ReviewedBrief::new(
        " water + engineer ",
        Some("ZH"),
        Some(SwissLocation::Physical),
        true,
    )
    .unwrap();
    let collection = Uuid::new_v4();
    let consent = Uuid::new_v4();
    assert_eq!(
        serde_json::to_value(ReviewReply::new(collection, consent, brief)).unwrap(),
        json!({
            "collection": collection, "consent": consent,
            "brief": {"terms":"water + engineer","canton":"ZH","location":"physical","internshipOnly":true},
            "fields": [{"name":"q","value":"water + engineer"},{"name":"limit","value":"5"},
                       {"name":"region","value":"ZH"},{"name":"engagement","value":"internship"}]
        })
    );
}

#[tokio::test]
async fn retained_native_review_confirm_and_passive_open_use_each_original_person_entry() {
    use crate::{goal_store::GoalStore, goals::CreateGoalInput};
    use std::{
        io::{BufRead, BufReader, Write},
        time::Duration,
    };
    use tauri::ipc::{InvokeResponseBody, IpcResponse};
    for agent in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let caller = Caller {
            window: "main".into(),
            profile: directory.path().join("com.ejupilabs.kareero"),
        };
        let goal = Uuid::new_v4();
        GoalStore::new(&caller.profile)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic goal".into(),
                aim: None,
            })
            .unwrap();
        let entries = Arc::new(Entries::default());
        let direct = entries.begin_open().unwrap();
        entries.accept_goal(&caller, direct, goal).unwrap();
        let handle = if agent {
            let parent = entries
                .transition(&caller, direct, Move::OpenAgent, |root, goal| {
                    crate::goal_agent::original_person_session(root, &goal.to_string())
                        .map(|_| ())
                        .map_err(|_| Unavailable)
                })
                .unwrap();
            Uuid::parse_str(
                &entries
                    .transition(
                        &caller,
                        Uuid::parse_str(&parent).unwrap(),
                        Move::OpenSearch,
                        |_, _| Err(Unavailable),
                    )
                    .unwrap(),
            )
            .unwrap()
        } else {
            direct
        };
        let input = |terms| {
            serde_json::from_value::<Object<ReviewRequest>>(json!({
                "entry": handle,
                "brief": {
                    "terms": terms,
                    "canton": "ZH",
                    "location": null,
                    "internshipOnly": false
                }
            }))
            .unwrap()
            .0
        };
        let provider = caller.profile.join("swiss-listing-access");
        let probe = entries
            .compute_retained_eligibility(&caller, handle)
            .unwrap();
        assert_eq!(
            serde_json::to_value(
                entries
                    .release_retained_eligibility(&caller, handle, probe)
                    .unwrap()
            )
            .unwrap(),
            "fresh"
        );
        let retired = input("synthetic previous")
            .review(&entries, &caller, || Ok(caller.clone()))
            .unwrap();
        let reviewed = input("synthetic engineer")
            .review(&entries, &caller, || Ok(caller.clone()))
            .unwrap();
        assert!(
            input("")
                .review(&entries, &caller, || Ok(caller.clone()))
                .is_err()
        );
        let dismiss = |consent: Uuid| ConsentRequest {
            entry: handle.to_string(),
            consent: consent.to_string(),
        };
        assert!(dismiss(retired.consent).dismiss(&entries, &caller).is_err());
        assert!(!provider.exists());
        let foreign = Caller {
            window: "other".into(),
            profile: caller.profile.clone(),
        };
        assert!(
            input("synthetic blocked")
                .review(&entries, &caller, || Ok(foreign))
                .is_err()
        );
        assert!(
            dismiss(reviewed.consent)
                .dismiss(&entries, &caller)
                .is_err()
        );
        assert!(!provider.exists());
        let reviewed = input("synthetic engineer")
            .review(&entries, &caller, || Ok(caller.clone()))
            .unwrap();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = listener.local_addr().unwrap();
        let (entry, consent) = dismiss(reviewed.consent).selection().unwrap();
        assert!(
            entries
                .confirm_retained_fixture(&caller, entry, retired.consent, endpoint)
                .is_err()
        );
        let original = entries.get(&caller, handle).unwrap();
        let wait = entries
            .confirm_retained_fixture(&caller, entry, consent, endpoint)
            .unwrap();
        assert!(
            entries
                .confirm_retained_fixture(&caller, entry, consent, endpoint)
                .is_err()
        );
        let (socket, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .unwrap()
            .unwrap();
        let socket = socket.into_std().unwrap();
        let (seen, arrived) = tokio::sync::oneshot::channel();
        let (reply, release) = std::sync::mpsc::channel();
        let receiver = std::thread::spawn(move || {
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(
                line,
                "GET /api/v1/jobs?q=synthetic+engineer&limit=5&region=ZH HTTP/1.1\r\n"
            );
            while line != "\r\n" {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            }
            seen.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(4)).unwrap();
            (&socket)
                .write_all(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });
        tokio::time::timeout(Duration::from_secs(4), arrived)
            .await
            .unwrap()
            .unwrap();
        let request = || OpenRequest {
            entry: handle.to_string(),
            collection: reviewed.collection.to_string(),
            original_read: reviewed.consent.to_string(),
        };
        let passive = request().compute(&entries, &caller).unwrap();
        let wrong = Caller {
            window: "other".into(),
            profile: caller.profile.clone(),
        };
        assert!(request().compute(&entries, &wrong).is_err());
        let InvokeResponseBody::Json(body) =
            passive.release(&entries, &caller).unwrap().body().unwrap()
        else {
            panic!("expected native JSON response")
        };
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 2);
        assert_eq!(
            value["header"]["collection"],
            reviewed.collection.to_string()
        );
        assert_eq!(
            value["header"]["originalRead"],
            reviewed.consent.to_string()
        );
        assert_eq!(value["result"], json!({"status":"unresolvedDebit"}));
        let stale = request().compute(&entries, &caller).unwrap();
        let abandoned = agent;
        if abandoned {
            entries.leave(&caller, handle).unwrap();
        }
        reply.send(()).unwrap();
        let status = wait.wait().await;
        receiver.join().unwrap();
        assert_eq!(status, RetainedDispatchStatus::Settled);
        if abandoned {
            assert!(release_confirmation(&entries, &caller, &original, handle, status).is_err());
            assert!(stale.release(&entries, &caller).is_err());
        } else {
            let status =
                release_confirmation(&entries, &caller, &original, handle, status).unwrap();
            assert_eq!(serde_json::to_value(status).unwrap(), "settled");
            // A changed retained result cannot release a stale in-flight projection.
            assert!(stale.release(&entries, &caller).is_err());
            let response = request()
                .compute(&entries, &caller)
                .unwrap()
                .release(&entries, &caller)
                .unwrap();
            let InvokeResponseBody::Json(body) = response.body().unwrap() else {
                panic!("expected native JSON response")
            };
            let value: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(value["result"]["status"], "responseFailure");
            let prior = input("synthetic translator")
                .review(&entries, &caller, || Ok(caller.clone()))
                .unwrap();
            let guard = std::fs::File::open(&provider).unwrap();
            guard.try_lock().unwrap();
            assert!(
                input("synthetic welder")
                    .review(&entries, &caller, || Ok(caller.clone()))
                    .is_err()
            );
            guard.unlock().unwrap();
            assert!(dismiss(prior.consent).dismiss(&entries, &caller).is_err());
            assert!(
                entries
                    .confirm_retained_fixture(&caller, handle, prior.consent, endpoint)
                    .is_err()
            );
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
    }
    assert_eq!(
        serde_json::to_value(ConfirmReply::Uncertain).unwrap(),
        "uncertain"
    );
}

#[test]
fn retained_requests_reject_positional_arrays_and_object_location() {
    let entry = Uuid::new_v4().to_string();
    let consent = Uuid::new_v4().to_string();
    let collection = Uuid::new_v4().to_string();
    let brief =
        json!({"terms":"water engineer","canton":null,"location":null,"internshipOnly":false});
    assert!(serde_json::from_value::<Object<EntryRequest>>(json!([entry])).is_err());
    assert!(serde_json::from_value::<Object<ConsentRequest>>(json!([entry, consent])).is_err());
    assert!(
        serde_json::from_value::<Object<OpenRequest>>(json!([entry, collection, consent])).is_err()
    );
    assert!(serde_json::from_value::<Object<ReviewRequest>>(json!([entry, brief])).is_err());
    assert!(
        serde_json::from_value::<Object<ReviewRequest>>(json!({
            "entry":entry,"brief":["water engineer",null,null,false]
        }))
        .is_err()
    );
    assert!(serde_json::from_value::<Object<ReviewRequest>>(json!({
        "entry":entry,"brief":{"terms":"water engineer","canton":null,"location":{"physical":null},"internshipOnly":false}
    })).is_err());
}
