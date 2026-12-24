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
    use crate::applicant_enrollment_bootstrap::linux::{
        company_lifecycle::ShelfAttestation, company_shelf::PendingCompanyRead,
    };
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
        .invoke_handler(tauri::generate_handler![read_followed_companies_shelf])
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
    let child = entries
        .change_feature(
            &caller,
            parent,
            SavedGoalFeature::FollowedCompanies,
            false,
            issuer,
        )
        .unwrap();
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
    let response = |entry: Uuid| {
        get_ipc_response(
            &main,
            InvokeRequest {
                cmd: "read_followed_companies_shelf".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: "tauri://localhost".parse().unwrap(),
                body: InvokeBody::Json(json!({"input": {"entry": entry.to_string()}})),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    assert_eq!(response(child), Ok(expected));
    assert!(entries.get(&caller, child).unwrap().applicant.is_some());
    entries
        .change_feature(
            &caller,
            child,
            SavedGoalFeature::FollowedCompanies,
            true,
            issuer,
        )
        .unwrap();
    assert_eq!(response(child), Err(json!("stale_parent")));
}
