use super::super::company_shelf::company_shelf_input;
use super::*;

#[test]
fn company_shelf_requires_exact_main_caller_and_envelope() {
    use serde_json::json;
    use tauri::ipc::InvokeBody;
    let child = Uuid::new_v4();
    let valid = json!({"input": {"entry": child.to_string()}});
    assert_eq!(
        company_shelf_input("main", &InvokeBody::Json(valid.clone())),
        Ok(child)
    );
    for payload in [
        json!([{"entry":child}]),
        json!({"input":[child]}),
        json!([[child]]),
        json!({"entry": child.to_string()}),
        json!({"input": {"entry": child.to_string(), "goal": child.to_string()}}),
        json!({"input": {"entry": child.to_string()}, "purpose": "read"}),
        json!({"input": {"entry": Uuid::nil().to_string()}}),
        json!({"input": {"entry": 0}}),
        json!({"input": {"entry": "not-an-entry"}}),
    ] {
        assert_eq!(
            company_shelf_input("main", &InvokeBody::Json(payload)),
            Err(FollowedCompanyShelfError::StaleParent)
        );
    }
    assert_eq!(
        company_shelf_input("secondary", &InvokeBody::Json(valid)),
        Err(FollowedCompanyShelfError::StaleParent)
    );
    assert_eq!(
        company_shelf_input("main", &InvokeBody::Raw(vec![])),
        Err(FollowedCompanyShelfError::StaleParent)
    );
    assert_eq!(
        serde_json::to_value(FollowedCompanyShelf::Unavailable).unwrap(),
        json!({"status":"unavailable"})
    );
    assert_eq!(
        serde_json::to_value(FollowedCompanyShelfError::StaleParent).unwrap(),
        json!("stale_parent")
    );
}

/// What one action of a stopped list answered and what the shelf read after it.
type ShelfAction = (Result<(), serde_json::Value>, serde_json::Value);

/// Read the shelf through the registered main IPC, then press one action of a
/// stopped list and read it again. Without an action the shelf is read once.
pub(crate) fn company_shelf_and_action(
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    action: Option<&str>,
) -> (serde_json::Value, Option<ShelfAction>) {
    use serde_json::{Value, json};
    use tauri::{
        WebviewUrl, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let entries = Arc::new(Entries::default());
    let app = mock_builder()
        .manage(Arc::clone(&entries))
        .invoke_handler(tauri::generate_handler![
            read_followed_companies_shelf,
            set_up_followed_companies_again,
            finish_followed_companies_save
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    let caller = Caller::from_window(&main).unwrap();
    let parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
        .unwrap();
    let child = entries
        .change_feature(
            &caller,
            parent,
            SavedGoalFeature::FollowedCompanies,
            false,
            issuer,
        )
        .unwrap();
    let invoke = |command: &str| {
        get_ipc_response(
            &main,
            InvokeRequest {
                cmd: command.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(json!({"input": {"entry": child}})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let shelf = || invoke("read_followed_companies_shelf").unwrap();
    let before = shelf();
    let acted = action.map(|command| (invoke(command).map(|_| ()), shelf()));
    (before, acted)
}

/// Drive the actual passive command through its registered local main IPC
/// under the ordinary synthetic first owner and exact current saved goal.
pub(crate) fn assert_company_shelf_wire(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    expected: serde_json::Value,
    first_review: bool,
) {
    check_company_shelf_wire(profile, issuer, goal, expected, first_review, None);
}

pub(crate) fn assert_company_shelf_fresh_child(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    expected: serde_json::Value,
    originals: &[Uuid],
    detail: &serde_json::Value,
) {
    check_company_shelf_wire(
        profile,
        issuer,
        goal,
        expected,
        false,
        Some((originals, detail)),
    );
}

fn check_company_shelf_wire(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    expected: serde_json::Value,
    first_review: bool,
    fresh_child: Option<(&[Uuid], &serde_json::Value)>,
) {
    use crate::applicant_enrollment_bootstrap::linux::{
        company_lifecycle::ShelfAttestation, company_shelf::PendingCompanyRead,
    };
    use serde_json::{Value, json};
    use std::collections::HashSet;
    use tauri::{
        WebviewUrl, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    let entries = Arc::new(Entries::default());
    let app = mock_builder()
        .manage(Arc::clone(&entries))
        .invoke_handler(tauri::generate_handler![
            read_followed_companies_shelf,
            crate::saved_goal_entries::read_followed_company,
            crate::saved_goal_entries::check_saved_company_follow
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    let caller = Caller::from_window(&main).unwrap();
    assert_eq!(caller.profile, profile);
    let parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
        .unwrap();
    let enter = |parent| {
        entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap()
    };
    let leave = |child| {
        entries
            .change_feature(
                &caller,
                child,
                SavedGoalFeature::FollowedCompanies,
                true,
                issuer,
            )
            .unwrap()
    };
    let child = enter(parent);
    entries
        .with_company_shelf_for(&caller, child, issuer, |root, goal, check, _| {
            assert_eq!(
                matches!(&root.attestation, ShelfAttestation::Unextended)
                    && PendingCompanyRead::read(root, goal, check).first_review_eligible(),
                first_review
            );
            Ok(())
        })
        .unwrap();
    let invoke = |command: &str, body: Value| {
        get_ipc_response(
            &main,
            InvokeRequest {
                cmd: command.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let shelf = |entry| {
        invoke(
            "read_followed_companies_shelf",
            json!({"input": {"entry": entry}}),
        )
    };
    let company_request = |command, entry, company: Uuid| {
        invoke(
            command,
            json!({"input": {"entry": entry, "company": company}}),
        )
    };
    let detail = |entry, company| company_request("read_followed_company", entry, company);
    let check = |entry, company| company_request("check_saved_company_follow", entry, company);
    let read = |entry, parent| {
        let mut reply = shelf(entry).unwrap();
        let mut tokens = Vec::new();
        let mut unique = HashSet::new();
        if expected["status"] == "available" {
            let companies = reply["companies"]
                .as_array_mut()
                .expect("available company rows");
            assert!(!companies.is_empty());
            for row in companies {
                let company = row
                    .as_object_mut()
                    .expect("exact company object")
                    .remove("company")
                    .expect("opaque company token");
                let text = company.as_str().expect("string company token");
                let token = Uuid::parse_str(text).expect("native company UUID");
                assert_eq!(token.to_string(), text);
                assert_eq!(token.get_version_num(), 4);
                assert_eq!(token.get_variant(), uuid::Variant::RFC4122);
                assert!(![parent, entry, goal].contains(&token));
                assert!(!fresh_child.is_some_and(|(ids, _)| ids.contains(&token)));
                assert!(unique.insert(token), "duplicate company token");
                tokens.push(token);
            }
        }
        assert_eq!(reply, expected);
        tokens
    };
    let assert_departed = |entry, tokens: &[Uuid]| {
        assert_eq!(shelf(entry), Err(json!("stale_parent")));
        for &token in tokens {
            assert_eq!(detail(entry, token), Err(json!("stale_parent")));
            assert_eq!(check(entry, token), Err(json!("stale_parent")));
        }
    };
    let tokens = read(child, parent);
    assert!(entries.get(&caller, child).unwrap().applicant.is_some());
    let restored = leave(child);
    assert_departed(child, &tokens);

    // Keep repeated live reads away from the single-visit counter assertions.
    if let Some((_, wanted)) = fresh_child {
        assert!(!tokens.is_empty());
        let next = enter(restored);
        let fresh = read(next, restored);
        assert!(
            tokens.iter().all(|token| !fresh.contains(token)),
            "a fresh child reused an old company token"
        );
        let index = expected["companies"]
            .as_array()
            .unwrap()
            .iter()
            .position(|label| label == &wanted["company"])
            .expect("the detail belongs to an exact listed company");
        let token = fresh[index];
        let mut details = (*wanted).clone();
        details["company"]["company"] = json!(token);
        let saved = json!({"status": "saved", "company": details["company"]});
        let mut handles = HashSet::new();
        for _ in 0..2 {
            let mut observed = detail(next, token).expect("authorized detail");
            let evidence = observed
                .as_object_mut()
                .unwrap()
                .remove("evidence")
                .expect("current source handle");
            let text = evidence.as_str().unwrap();
            let id = Uuid::parse_str(text).unwrap();
            assert_eq!(id.to_string(), text);
            assert_eq!(id.get_version_num(), 4);
            assert!(!fresh.contains(&id));
            assert!(handles.insert(id));
            assert_eq!(observed, details);
        }
        assert_eq!(check(next, token), Ok(saved));
        for &old in &tokens {
            assert_eq!(detail(next, old), Err(json!("stale_parent")));
            assert_eq!(check(next, old), Err(json!("stale_parent")));
        }
        leave(next);
        assert_departed(next, &fresh);
    }
}
