use super::preview;
use serde_json::{Value, json};

const DEFINITION: &str =
    include_str!("../../../specs/try-a-vacancy-source/examples/maintenance-definition.json");
const COMMUNITY: &str = include_str!("../../../specs/try-a-vacancy-source/examples/community.json");
const COMMUNITY_INTERRUPTED: &str =
    include_str!("../../../specs/try-a-vacancy-source/examples/community-interrupted.json");
const GENERATED: &str = include_str!("../../../specs/try-a-vacancy-source/examples/generated.json");
const GENERATED_INTERRUPTED: &str =
    include_str!("../../../specs/try-a-vacancy-source/examples/generated-interrupted.json");
const REUSE: &str =
    include_str!("../../../specs/try-a-vacancy-source/examples/generated-reuse.json");
const EMPTY: &str =
    include_str!("../../../specs/try-a-vacancy-source/examples/empty-complete.json");

fn document(source: &str) -> Value {
    serde_json::from_str(source).unwrap()
}

fn supplied(definition: &str, pages: &str) -> Value {
    json!({"input":{"mode":"supplied", "definition": definition, "pages": pages}})
}

fn create(name: &str, pages: &str) -> Value {
    json!({"input":{"mode":"create", "name": name, "pages": pages}})
}

fn compare(request: Value) -> Value {
    serde_json::to_value(preview(&request).unwrap()).unwrap()
}

fn diagnostic(reason: &str, target: &str) -> Value {
    json!({"reason":reason,"target":target})
}

#[test]
fn supplied_preview_preserves_source_claims_and_each_opening_observation() {
    let result = compare(supplied(DEFINITION, COMMUNITY));
    assert_eq!(result["mode"], "supplied");
    assert_eq!(result["state"], "preview");
    assert_eq!(result["definition"], document(DEFINITION));
    assert!(result.get("generatedDefinition").is_none());
    assert_eq!(result["coverage"], "complete");
    assert_eq!(
        result["counts"],
        json!({
            "checkedPages": 2, "openings": 3, "repeats": 1, "conflicts": 1, "closed": 1
        })
    );
    assert!(result.get("diagnostic").is_none());
    assert_eq!(
        result["openings"],
        json!([
            {"id":"MT-101","observations":[{
                "title":"Technicien·ne de maintenance","employer":"Atelier des Cèdres SA",
                "location":"Lausanne, VD","status":"open","positions":[{"page":1,"item":1},{"page":2,"item":1}]
            }]},
            {"id":"MT-102","observations":[{
                "title":"Technicien·ne de maintenance","employer":"Atelier des Cèdres SA",
                "location":"Renens, VD","status":"open","positions":[{"page":1,"item":2}]
            },{
                "title":"Technicien·ne de maintenance","employer":"Atelier des Cèdres SA",
                "location":"Morges, VD","status":"open","positions":[{"page":2,"item":2}]
            }]},
            {"id":"MT-103","observations":[{
                "title":"Mécanicien·ne d’entretien — nuit","employer":"Les Ateliers du Rhône SA",
                "location":"Sion, VS","status":"closed","positions":[{"page":1,"item":3}]
            }]}
        ])
    );
}

#[test]
fn generated_definition_round_trips_as_unverified_on_a_new_sample() {
    let result = compare(create("Hotel openings", GENERATED));
    assert_eq!(result["mode"], "create");
    assert_eq!(result["coverage"], "complete");
    assert_eq!(
        result["counts"],
        json!({
            "checkedPages": 2, "openings": 3, "repeats": 1, "conflicts": 1, "closed": 1
        })
    );
    assert_eq!(
        result["definition"],
        json!({
            "schema": 1,"name":"Hotel openings","platform":"Hotel openings","publisher":"Kareero",
            "version":1,"capability":"preview_examples","fields":{
                "id":"id","title":"title","employer":"employer","location":"location","status":"status"
            }
        })
    );
    let proposal = result["generatedDefinition"].as_str().unwrap();
    assert_eq!(document(proposal), result["definition"]);
    let again = compare(supplied(proposal, REUSE));
    assert_eq!(again["mode"], "supplied");
    assert!(again.get("generatedDefinition").is_none());
    assert_eq!(again["definition"], result["definition"]);
    assert_eq!(
        again["openings"],
        json!([{"id":"H-204","observations":[{
            "title":"Breakfast host / hostess","employer":"Moor & Mallow Lodge","location":"Dublin, Ireland",
            "status":"open","positions":[{"page":1,"item":1}]
        }]}])
    );
}

#[test]
fn a_contributor_can_change_the_mapping_and_version_independently() {
    let revision = DEFINITION
        .replace("\"version\": 1", "\"version\": 2")
        .replace("workplace", "town");
    let revised = compare(supplied(&revision, &COMMUNITY.replace("workplace", "town")));
    assert_eq!(revised["coverage"], "complete");
    assert_eq!(revised["definition"]["version"], 2);
    assert_eq!(revised["definition"]["fields"]["location"], "town");
    assert_eq!(
        revised["openings"],
        compare(supplied(DEFINITION, COMMUNITY))["openings"]
    );
}

#[test]
fn both_interrupted_samples_keep_the_first_page_and_its_explicit_closure() {
    for input in [
        supplied(DEFINITION, COMMUNITY_INTERRUPTED),
        create("Hotel openings", GENERATED_INTERRUPTED),
    ] {
        let result = compare(input);
        assert_eq!(result["coverage"], "partial");
        assert_eq!(
            result["counts"],
            json!({
                "checkedPages": 1, "openings": 3, "repeats": 0, "conflicts": 0, "closed": 1
            })
        );
        assert_eq!(result["openings"][2]["observations"][0]["status"], "closed");
        assert_eq!(
            result["diagnostic"],
            json!({"target":"pages","reason":"page_unavailable","page":2})
        );
    }
}

#[test]
fn bad_later_page_is_atomic_while_unparsable_document_has_no_prefix() {
    let mut broken = document(COMMUNITY);
    broken["pages"][1]["items"][1]
        .as_object_mut()
        .unwrap()
        .remove("workplace");
    let result = compare(supplied(DEFINITION, &broken.to_string()));
    assert_eq!(result["coverage"], "partial");
    assert_eq!(result["counts"]["repeats"], 0);
    assert_eq!(
        result["diagnostic"],
        json!({
            "target":"pages","reason":"item_missing_field","field":"location","page":2,"item":2
        })
    );
    let malformed = compare(supplied(DEFINITION, &COMMUNITY[..COMMUNITY.len() - 3]));
    assert_eq!(
        malformed,
        json!({"mode":"supplied","state":"invalid","diagnostic":diagnostic("invalid_json","pages")})
    );
}

#[test]
fn decoded_duplicate_keys_are_reported_where_they_occur() {
    let duplicate = COMMUNITY.replacen(
        "\"Morges, VD\",",
        "\"Morges, VD\", \"workplac\\u0065\": \"Leaked\",",
        1,
    );
    let result = compare(supplied(DEFINITION, &duplicate));
    assert_eq!(result["coverage"], "partial");
    assert_eq!(result["counts"]["checkedPages"], 1);
    assert_eq!(
        result["diagnostic"],
        json!({"target":"pages","reason":"duplicate_key","page":2,"item":2})
    );
    assert!(!result.to_string().contains("Leaked"));
    let duplicate = DEFINITION.replace("\"schema\": 1,", "\"schema\": 1, \"schem\\u0061\": 1,");
    assert_eq!(
        compare(supplied(&duplicate, COMMUNITY))["diagnostic"],
        diagnostic("duplicate_key", "definition")
    );
}

#[test]
fn a_terminal_tail_and_a_missing_final_page_keep_a_checked_zero_opening_prefix() {
    for (pages, reason) in [
        (
            r#"{"pages":[{"state":"complete","items":[]},17]}"#,
            "terminal_tail",
        ),
        (r#"{"pages":[{"state":"more","items":[]}]}"#, "more_pages"),
    ] {
        let result = compare(supplied(DEFINITION, pages));
        assert_eq!(result["coverage"], "partial");
        assert_eq!(result["counts"]["checkedPages"], 1);
        assert_eq!(result["counts"]["openings"], 0);
        assert_eq!(
            result["diagnostic"],
            json!({"target":"pages","reason":reason,"page":2})
        );
    }
    let first_unavailable = r#"{"pages":[{"state":"unavailable","items":[]}]}"#;
    for input in [
        supplied(DEFINITION, first_unavailable),
        create("Hotel openings", first_unavailable),
    ] {
        let result = compare(input);
        assert_eq!(result["coverage"], "unavailable");
        assert_eq!(result["counts"]["checkedPages"], 0);
        assert!(result.get("generatedDefinition").is_none());
        assert_eq!(
            result["diagnostic"],
            json!({"target":"pages","reason":"page_unavailable","page":1})
        );
    }
    assert_eq!(compare(supplied(DEFINITION, EMPTY))["coverage"], "complete");
    let empty = compare(create("Hotel openings", EMPTY));
    assert_eq!(
        empty["diagnostic"],
        json!({"target":"pages","reason":"example_needed","page":1})
    );
}

#[test]
fn generation_refuses_ambiguous_missing_extra_and_unusable_fields() {
    for (pages, reason, field) in [
        (
            REUSE.replace("\"H-204\",", "\"H-204\",\"jobKey\":\"alternate\","),
            "ambiguous_field",
            Some("id"),
        ),
        (
            REUSE.replace("location", "unknownLocation"),
            "missing_alias",
            Some("location"),
        ),
        (
            REUSE.replace("\"H-204\",", "\"H-204\",\"unknown\":\"extra\","),
            "item_extra_field",
            None,
        ),
        (
            REUSE.replace("\"open\"", "false"),
            "item_value",
            Some("status"),
        ),
    ] {
        let result = compare(create("Hotel openings", &pages));
        assert!(result.get("generatedDefinition").is_none());
        assert_eq!(result["diagnostic"]["reason"], reason);
        assert_eq!(result["diagnostic"]["page"], 1);
        assert_eq!(result["diagnostic"]["item"], 1);
        assert_eq!(result["diagnostic"]["field"].as_str(), field);
    }
}

#[test]
fn status_conflict_in_either_order_never_counts_as_a_confirmed_closure() {
    let baseline = document(REUSE)["pages"][0]["items"][0].clone();
    for (first, second) in [("open", "closed"), ("closed", "open")] {
        let mut a = baseline.clone();
        let mut b = baseline.clone();
        a["status"] = json!(first);
        b["status"] = json!(second);
        let pages = json!({"pages":[{"state":"complete","items":[a,b,a]}]});
        let result = compare(create("Hotel openings", &pages.to_string()));
        assert_eq!(
            result["counts"],
            json!({"checkedPages":1,"openings":1,"repeats":1,"conflicts":1,"closed":0})
        );
        assert_eq!(result["openings"][0]["observations"][0]["status"], first);
        assert_eq!(
            result["openings"][0]["observations"][0]["positions"],
            json!([{"page":1,"item":1},{"page":1,"item":3}])
        );
        assert_eq!(result["openings"][0]["observations"][1]["status"], second);
    }
}

#[test]
fn unsupported_definition_names_only_the_safe_field_and_reason() {
    for (key, value, reason) in [
        ("schema", json!(2), "unsupported_schema"),
        (
            "capability",
            json!("private remote action"),
            "unsupported_capability",
        ),
        ("version", json!(0), "definition_value"),
        ("version", json!(65536), "definition_value"),
        ("name", json!("X\tY"), "definition_value"),
        ("publisher", json!(" leading"), "definition_value"),
        ("platform", json!("trailing "), "definition_value"),
    ] {
        let mut definition = document(DEFINITION);
        definition[key] = value;
        let result = compare(supplied(&definition.to_string(), COMMUNITY));
        assert_eq!(
            result,
            json!({"mode":"supplied","state":"invalid","diagnostic":{"target":"definition","reason":reason,"field":key}})
        );
    }
    for (replacement, reason) in [
        ("position", "repeated_mapping"),
        ("items.workplace", "mapping_value"),
    ] {
        let result = compare(supplied(
            &DEFINITION.replace("workplace", replacement),
            COMMUNITY,
        ));
        assert_eq!(
            result["diagnostic"],
            json!({"target":"definition","reason":reason,"field":"location"})
        );
    }
    let mut unsupported = document(DEFINITION);
    unsupported["secretField"] = json!("decoy payload");
    assert_eq!(
        compare(supplied(&unsupported.to_string(), COMMUNITY))["diagnostic"],
        diagnostic("definition_extra_field", "definition")
    );
}

#[test]
fn total_utf8_bytes_page_and_item_counts_are_bounded_at_the_exact_limits() {
    let pad = |text: &str, limit: usize| format!("{text}{}", " ".repeat(limit - text.len()));
    let mut definition = document(DEFINITION);
    definition["publisher"] = json!("🧭".repeat(80));
    let definition = pad(&definition.to_string(), 4096);
    let pages = pad(EMPTY, 65536);
    assert_eq!(
        compare(supplied(&definition, &pages))["coverage"],
        "complete"
    );
    assert_eq!(
        compare(supplied(&(definition + " "), EMPTY))["diagnostic"],
        diagnostic("definition_too_large", "definition")
    );
    assert_eq!(
        compare(supplied(DEFINITION, &(pages + " ")))["diagnostic"],
        diagnostic("pages_too_large", "pages")
    );
    let item = document(REUSE)["pages"][0]["items"][0].clone();
    let mut pages = vec![json!({"state":"more","items": vec![item.clone(); 12]}); 8];
    pages[7]["state"] = json!("complete");
    assert_eq!(
        compare(create(
            "Hotel openings",
            &json!({"pages":pages}).to_string()
        ))["counts"]["repeats"],
        95
    );
    pages[7]["items"].as_array_mut().unwrap().push(item);
    let too_many_items = compare(create(
        "Hotel openings",
        &json!({"pages":pages}).to_string(),
    ));
    assert_eq!(too_many_items["counts"]["checkedPages"], 7);
    assert_eq!(
        too_many_items["diagnostic"],
        json!({"target":"pages","reason":"item_count","page":8})
    );
    pages.push(json!({"state":"complete","items":[]}));
    assert_eq!(
        compare(create(
            "Hotel openings",
            &json!({"pages":pages}).to_string()
        ))["diagnostic"],
        diagnostic("page_count", "pages")
    );
}

#[test]
fn text_limits_count_unicode_scalars_and_keep_exact_values() {
    let with_bounds = |length| {
        let mut pages = document(REUSE);
        pages["pages"][0]["items"][0]["id"] = json!("é".repeat(80));
        pages["pages"][0]["items"][0]["title"] = json!("🧭".repeat(length));
        pages.to_string()
    };
    let result = compare(create(&"🧭".repeat(80), &with_bounds(200)));
    assert_eq!(result["definition"]["name"], "🧭".repeat(80));
    assert_eq!(result["openings"][0]["id"], "é".repeat(80));
    assert_eq!(
        result["openings"][0]["observations"][0]["title"],
        "🧭".repeat(200)
    );
    assert_eq!(
        compare(create(&"🧭".repeat(81), REUSE))["diagnostic"],
        diagnostic("source_name", "name")
    );
    assert_eq!(
        compare(create("Hotel openings", &with_bounds(201)))["diagnostic"]["field"],
        "title"
    );
    let mut definition = document(DEFINITION);
    definition["version"] = json!(65535);
    definition["fields"]["id"] = json!("Q".repeat(40));
    let pages = COMMUNITY.replace("jobKey", &"Q".repeat(40));
    assert_eq!(
        compare(supplied(&definition.to_string(), &pages))["definition"]["version"],
        65535
    );
    definition["fields"]["id"] = json!("Q".repeat(41));
    assert_eq!(
        compare(supplied(&definition.to_string(), &pages))["diagnostic"]["field"],
        "id"
    );
}

#[test]
fn request_accepts_exactly_one_envelope_with_a_supported_literal_shape() {
    for input in [
        json!({}),
        json!({"input": null}),
        json!({"input":{ "mode":"remote", "pages":"" }}),
        json!({"input":{ "mode":"supplied", "definition":{}, "pages":"" }}),
        json!({"input":{ "mode":"supplied", "definition":"", "pages":"", "name":"Extra" }}),
        json!({"input":{ "mode":"create", "name":"Name", "pages":"", "definition":"Extra" }}),
        json!({"input":{ "mode":"create", "name":"Name", "pages":"" }, "target":"other"}),
        json!({"input":{ "mode":"create", "name":"Name" }}),
    ] {
        assert_eq!(preview(&input).err(), Some("invalid_source_trial_request"));
    }
}

#[test]
fn invalid_page_members_keep_attribution_on_the_checked_prefix() {
    let prefix = r#"{"state":"more","items":[]}"#;
    for (tail, reason, field) in [
        (
            r#"{"state":{"complete":null},"items":[]}"#,
            "page_state",
            Some("state"),
        ),
        (
            r#"{"state":"complete","st\u0061te":"complete","items":[]}"#,
            "duplicate_key",
            None,
        ),
        (
            r#"{"state":"complete","items":{}}"#,
            "page_shape",
            Some("items"),
        ),
        (r#"{"state":"complete"}"#, "page_shape", Some("items")),
        (
            r#"{"state":"unavailable","items":[{}]}"#,
            "unavailable_items",
            None,
        ),
    ] {
        let pages = format!(r#"{{"pages":[{prefix},{tail}]}}"#);
        let result = compare(supplied(DEFINITION, &pages));
        assert_eq!(result["coverage"], "partial");
        assert_eq!(result["counts"]["checkedPages"], 1);
        assert_eq!(result["diagnostic"]["page"], 2);
        assert_eq!(result["diagnostic"]["reason"], reason);
        assert_eq!(result["diagnostic"]["field"].as_str(), field);
    }
    let unavailable_with_tail =
        r#"{"pages":[{"state":"unavailable","items":[]},{"state":"complete","items":[]}]}"#;
    let result = compare(supplied(DEFINITION, unavailable_with_tail));
    assert_eq!(result["coverage"], "unavailable");
    assert_eq!(
        result["diagnostic"],
        json!({"target":"pages","reason":"terminal_tail","page":2})
    );
    assert_eq!(
        compare(supplied(DEFINITION, r#"{"pages":[]}"#))["diagnostic"],
        diagnostic("page_count", "pages")
    );
}

#[test]
fn bundled_vacancy_source_command_accepts_only_the_local_main_caller() {
    use tauri::{
        WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![super::preview_vacancy_source])
        .build(tauri::generate_context!())
        .unwrap();
    let window = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let invoke = |window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: "preview_vacancy_source".into(),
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
    let local = if cfg!(target_os = "windows") {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let request = supplied(DEFINITION, EMPTY);
    assert_eq!(
        invoke(&main, local, InvokeBody::Json(request.clone())).unwrap(),
        json!({
            "mode": "supplied",
            "state": "preview",
            "definition": document(DEFINITION),
            "coverage": "complete",
            "counts": {"checkedPages":1,"openings":0,"repeats":0,"conflicts":0,"closed":0},
            "openings": []
        })
    );
    assert_eq!(
        invoke(
            &main,
            local,
            InvokeBody::Json(
                json!({"input":{"mode":"create","name":"Synthetic source","pages":EMPTY},"extra":true})
            )
        ),
        Err(json!("invalid_source_trial_request"))
    );
    assert!(invoke(&main, local, InvokeBody::Raw(vec![1, 2, 3])).is_err());
    assert!(invoke(&other, local, InvokeBody::Json(request.clone())).is_err());
    assert!(invoke(&main, "https://example.test/", InvokeBody::Json(request)).is_err());
}
