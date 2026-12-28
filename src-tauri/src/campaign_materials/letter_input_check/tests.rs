use super::*;
use crate::campaign_materials_commands::MaterialInput;
use serde_json::{Value, json};

fn base() -> Value {
    let id = Uuid::new_v4();
    json!({
        "action": "check_letter_inputs",
        "request": {
            "campaignId": id, "assessmentId": id,
            "selection": {"goalId":id, "vacancyId":"synthetic", "postingIndex":null, "revision":"original"},
            "kind":"letter", "language":"it", "facts":[], "narrative":null
        },
        "publication":{
            "identity":{"authority":"greenhouse", "tenant":"synthetic", "postingId":"42"},
            "verificationId":id, "responseSha256":"a".repeat(64), "contentSha256":"b".repeat(64),
            "textSha256":"c".repeat(64)
        }
    })
}

#[test]
fn material_command_requires_the_dedicated_exact_letter_input_envelope() {
    assert!(matches!(
        serde_json::from_value(base()),
        Ok(MaterialInput::LetterInputs(_))
    ));
    for (object, field, value) in [
        ("request", "operationId", Value::Null),
        ("request", "operationId", json!(Uuid::new_v4())),
        ("request", "pantaContextId", Value::Null),
        ("request", "identity", json!("authority")),
        ("request", "kind", json!("cv")),
        ("publication", "organization", json!("Synthetic")),
    ] {
        let mut input = base();
        input[object][field] = value;
        assert!(
            serde_json::from_value::<MaterialInput>(input).is_err(),
            "{field}"
        );
    }
    for field in ["narrative", "facts", "selection"] {
        let mut input = base();
        input["request"].as_object_mut().unwrap().remove(field);
        assert!(serde_json::from_value::<MaterialInput>(input).is_err());
    }
    let mut input = base();
    input["request"]["selection"]
        .as_object_mut()
        .unwrap()
        .remove("postingIndex");
    assert!(serde_json::from_value::<MaterialInput>(input).is_err());
    let mut input = base();
    input["publication"]["identity"]["route"] = json!("manual");
    assert!(serde_json::from_value::<MaterialInput>(input).is_err());
    let mut input = base();
    input["intent"] = Value::Null;
    assert!(serde_json::from_value::<MaterialInput>(input).is_err());
}

#[test]
fn no_verified_owner_returns_no_source_status_and_does_not_create_any_store() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("unopened-profile");
    let config = directory.path().join("unopened-config");
    let input: Input = serde_json::from_value(base()).unwrap();
    for config in [None, Some(config.as_path())] {
        assert_eq!(
            json!(check(config, &root, &input.request, &input.publication)),
            json!({"status":"applicant_unavailable"})
        );
    }
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[cfg(target_os = "linux")]
mod ordinary {
    use super::*;
    use crate::{
        campaign::{self, Error, draft_order_fixture},
        campaign_document_packet::Scope,
        campaign_materials::Reviews,
        career_documents::{DocumentStore, inspect},
        goal_store::GoalStore,
        goals::CreateGoalInput,
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult},
    };
    use std::{collections::BTreeMap, fs, sync::Arc};
    use tauri::{
        Manager, WebviewUrl, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };

    const WORDS: &str = "Vérifié douze livraisons.";
    const QUOTE: &str = "Équipe 🔎\r\n• matin";

    fn record_fact(root: &Path, contribution: &str) -> Value {
        let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: contribution.into(),
                source: "Synthetic evidence".into(),
            })
            .unwrap()
        else {
            panic!("expected confirmation");
        };
        json!({"id":current_fact.id, "revision":current_fact.revision, "wording":current_fact.contribution})
    }

    fn import(root: &Path, source: &str, excerpt: &str) -> Value {
        let inspected = inspect("synthetic-excerpt.txt", source.as_bytes().to_vec()).unwrap();
        let saved = DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        json!({"fileVersionId":saved.file_version_id, "contentDigest":saved.content_digest, "excerpt":excerpt})
    }

    fn fixture(root: &Path, panta: bool, fact: Value) -> (Value, usize) {
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Same synthetic goal title".into(),
                aim: None,
            })
            .unwrap();
        let adoption = tauri::async_runtime::block_on(async {
            if panta {
                draft_order_fixture::panta_with_letter_employer(root, goal, "Équipe de quai").await
            } else {
                draft_order_fixture::campaign_with_letter_employer(root, goal, "Équipe de quai")
                    .await
            }
        });
        let observation =
            campaign::with_draft_evidence(root, adoption.scope, adoption.assessment, |source| {
                Ok(source.observation)
            })
            .unwrap();
        let vacancy_bytes =
            observation.title.len() + observation.organization.as_ref().unwrap().len();
        let mut input = base();
        let request = input["request"].as_object_mut().unwrap();
        match adoption.scope {
            Scope::Campaign(id) => {
                request.insert("campaignId".into(), json!(id));
            }
            Scope::Panta { context, .. } => {
                request.remove("campaignId");
                request.insert("pantaContextId".into(), json!(context));
            }
        }
        request.insert("assessmentId".into(), json!(adoption.assessment));
        request.insert("selection".into(), json!(adoption.selection));
        request.insert("language".into(), json!("fr-CH"));
        request.insert("facts".into(), json!([fact]));
        input["publication"] = json!({"identity":observation.identity, "verificationId":observation.verification_id,
            "responseSha256":observation.response_sha256, "contentSha256":observation.content_sha256,
            "textSha256":observation.text_sha256});
        (input, vacancy_bytes)
    }

    fn bytes(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let item = entry.unwrap();
                (
                    item.file_name().into_string().unwrap(),
                    fs::read(item.path()).unwrap(),
                )
            })
            .collect()
    }

    fn sources(root: &Path, wire: Value) -> Result<Reply, Error> {
        let input: Input = serde_json::from_value(wire).unwrap();
        linux::check_sources(root, &input.request, &input.publication, || true)
    }

    #[test]
    fn exact_campaign_and_panta_inputs_count_saved_multibyte_words_without_creating_materials() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fact = record_fact(root, WORDS);
        let quote = import(root, &format!("Avant\r\n{QUOTE}\r\nAprès"), QUOTE);
        let repeated = import(root, "ééé", "éé");
        let (mut campaign_input, campaign_bytes) = fixture(root, false, fact.clone());
        let (mut panta_input, panta_bytes) = fixture(root, true, fact);
        let before = bytes(root);
        for (input, vacancy_bytes) in [
            (&mut campaign_input, campaign_bytes),
            (&mut panta_input, panta_bytes),
        ] {
            input["request"]["narrative"] = quote.clone();
            assert_eq!(
                sources(root, input.clone()),
                Ok(Reply::Checked {
                    fact_count: 1,
                    selected_bytes: WORDS.len() + QUOTE.len() + vacancy_bytes,
                })
            );
            let mut crossed = input.clone();
            crossed["publication"]["verificationId"] = json!(Uuid::new_v4());
            assert_eq!(sources(root, crossed), Err(Error::StaleRevision));

            let mut changed = input.clone();
            changed["request"]["facts"][0]["wording"] = json!("Different words");
            assert_eq!(sources(root, changed), Err(Error::StaleRevision));

            let mut duplicate = input.clone();
            let fact = duplicate["request"]["facts"][0].clone();
            duplicate["request"]["facts"]
                .as_array_mut()
                .unwrap()
                .push(fact);
            assert_eq!(sources(root, duplicate), Err(Error::StaleRevision));

            let mut ambiguous = input.clone();
            ambiguous["request"]["narrative"] = repeated.clone();
            assert_eq!(sources(root, ambiguous), Ok(Reply::AmbiguousExcerpt));

            let mut normalized = input.clone();
            normalized["request"]["narrative"]["excerpt"] = json!(QUOTE.replace("\r\n", "\n"));
            assert_eq!(sources(root, normalized), Err(Error::StaleRevision));

            let parsed: Input = serde_json::from_value(input.clone()).unwrap();
            assert_eq!(
                linux::check_sources(root, &parsed.request, &parsed.publication, || false),
                Err(Error::StaleRevision)
            );
        }
        let mut crossed = campaign_input.clone();
        crossed["request"]["selection"] = panta_input["request"]["selection"].clone();
        assert!(sources(root, crossed).is_err());
        assert_eq!(bytes(root), before);
        assert!(!root.join(crate::campaign_materials::FILE).exists());
    }

    #[test]
    fn exact_fact_excerpt_and_combined_utf8_limits_are_inclusive() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let long = record_fact(root, &"é".repeat(1000));
        let oversized = record_fact(root, &"é".repeat(1001));
        let literal = "é".repeat(1200);
        let oversized_literal = "é".repeat(1201);
        let (mut input, vacancy_bytes) = fixture(root, false, long.clone());
        assert_eq!(
            sources(root, input.clone()),
            Ok(Reply::Checked {
                fact_count: 1,
                selected_bytes: 2000 + vacancy_bytes,
            })
        );
        input["request"]["facts"] = json!([oversized]);
        assert_eq!(sources(root, input.clone()), Ok(Reply::FactSize));
        input["request"]["facts"] = json!([long]);
        input["request"]["narrative"] = import(root, &oversized_literal, &oversized_literal);
        assert_eq!(sources(root, input.clone()), Ok(Reply::ExcerptSize));
        input["request"]["narrative"] = import(root, &literal, &literal);
        assert_eq!(
            sources(root, input.clone()),
            Ok(Reply::Checked {
                fact_count: 1,
                selected_bytes: 2000 + 2400 + vacancy_bytes,
            })
        );
        let lengths = [
            1900,
            1900,
            1900,
            1900,
            1900,
            12288 - 5 * 1900 - 2400 - vacancy_bytes,
        ];
        let tail = lengths[5];
        let facts: Vec<_> = lengths
            .into_iter()
            .enumerate()
            .map(|(index, len)| record_fact(root, &format!("{index}{}", "x".repeat(len - 1))))
            .collect();
        input["request"]["facts"] = json!(facts);
        assert_eq!(
            sources(root, input.clone()),
            Ok(Reply::Checked {
                fact_count: 6,
                selected_bytes: 12288
            })
        );
        input["request"]["facts"][5] = record_fact(root, &"x".repeat(tail + 1));
        assert_eq!(sources(root, input.clone()), Ok(Reply::SelectionSize));
        input["request"]["facts"] = json!([]);
        assert_eq!(sources(root, input), Ok(Reply::FactCount));
    }

    #[test]
    fn exact_command_returns_only_counts_or_refusal_under_an_original_applicant() {
        let Some(applicant) =
            crate::applicant_enrollment_review::local_letter_test_owner::initialized()
        else {
            return;
        };
        let root = &applicant.root;
        let fact = record_fact(root, WORDS);
        let app = mock_builder()
            .manage(Arc::new(Reviews::default()))
            .invoke_handler(tauri::generate_handler![
                crate::campaign_materials_commands::review_campaign_material
            ])
            .build(tauri::generate_context!())
            .unwrap();
        assert_eq!(app.path().app_config_dir().unwrap(), applicant.config);
        assert_eq!(app.path().app_local_data_dir().unwrap(), *root);
        let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .data_directory(root.parent().unwrap().join("check-letter-inputs-webview"))
            .build()
            .unwrap();
        for panta in [false, true] {
            let (wire, vacancy_bytes) = fixture(root, panta, fact.clone());
            let invoke = |input| {
                get_ipc_response(
                    &main,
                    InvokeRequest {
                        cmd: "review_campaign_material".into(),
                        callback: CallbackFn(0),
                        error: CallbackFn(1),
                        url: "tauri://localhost".parse().unwrap(),
                        body: InvokeBody::Json(json!({"input":input})),
                        headers: Default::default(),
                        invoke_key: INVOKE_KEY.into(),
                    },
                )
            };
            assert_eq!(
                invoke(wire.clone())
                    .unwrap()
                    .deserialize::<Value>()
                    .unwrap(),
                json!({"status":"checked","factCount":1,"selectedBytes":WORDS.len() + vacancy_bytes})
            );
            let mut crossed = wire.clone();
            crossed["publication"]["verificationId"] = json!(Uuid::new_v4());
            assert_eq!(
                invoke(crossed).unwrap().deserialize::<Value>().unwrap(),
                json!({"status":"source_changed"})
            );
            let mut malformed = wire;
            malformed["request"]["operationId"] = Value::Null;
            assert!(invoke(malformed).is_err());
        }
    }
}
