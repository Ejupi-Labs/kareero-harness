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
) {
    check_company_shelf_wire(profile, issuer, goal, expected, false, Some(originals));
}

fn check_company_shelf_wire(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
    expected: serde_json::Value,
    first_review: bool,
    originals: Option<&[Uuid]>,
) {
    use crate::{
        applicant_enrollment_bootstrap::linux::{
            company_lifecycle::ShelfAttestation, company_shelf::PendingCompanyRead,
        },
        saved_goal_entries::read_followed_company,
    };
    use std::collections::HashSet;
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
            read_followed_company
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
    let shelf = |entry| invoke("read_followed_companies_shelf", json!({"input": {"entry": entry}}));
    let detail = |entry, company| {
        invoke("read_followed_company", json!({"input": {"entry": entry, "company": company}}))
    };
    let read = |entry, parent| {
        let mut reply = shelf(entry).unwrap();
        let mut tokens = HashSet::new();
        if expected["status"] == "available" {
            let companies = reply["companies"].as_array_mut().expect("available company rows");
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
                assert!(!originals.is_some_and(|ids| ids.contains(&token)));
                assert!(tokens.insert(token), "duplicate company token");
            }
        }
        assert_eq!(reply, expected);
        tokens
    };
    let assert_departed = |entry, tokens: &HashSet<Uuid>| {
        assert_eq!(shelf(entry), Err(json!("stale_parent")));
        for token in tokens {
            assert_eq!(detail(entry, token), Err(json!("stale_parent")));
        }
    };
    let tokens = read(child, parent);
    assert!(entries.get(&caller, child).unwrap().applicant.is_some());
    let restored = leave(child);
    assert_departed(child, &tokens);

    // Keep repeated live reads away from the single-visit counter assertions.
    if originals.is_some() {
        assert!(!tokens.is_empty());
        let next = enter(restored);
        let fresh = read(next, restored);
        assert!(tokens.is_disjoint(&fresh), "a fresh child reused an old company token");
        for token in &tokens {
            assert_eq!(detail(next, token), Err(json!("stale_parent")));
        }
        leave(next);
        assert_departed(next, &fresh);
    }
}
