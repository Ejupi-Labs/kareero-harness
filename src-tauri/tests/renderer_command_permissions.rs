use serde_json::Value;
use std::collections::BTreeSet;

const RENDERER: &str = include_str!("../../src/local-search-schedule.ts");
const HOST: &str = include_str!("../src/lib.rs");

fn compiled_acl() -> (Value, Value) {
    let capabilities =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/capabilities.json"))).unwrap();
    let manifests = serde_json::from_str(include_str!(concat!(
        env!("OUT_DIR"),
        "/acl-manifests.json"
    )))
    .unwrap();
    (capabilities, manifests)
}

fn permission_ids(capabilities: &Value) -> BTreeSet<&str> {
    let cap = &capabilities["main-window"];
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    assert_eq!(cap["local"], true);
    assert!(cap.get("remote").is_none());
    cap["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .or_else(|| entry["identifier"].as_str())
                .expect("generated permission has an identifier")
        })
        .collect()
}

fn allow<'a>(manifests: &'a Value, permission: &str) -> impl Iterator<Item = &'a str> {
    manifests["__app-acl__"]["permissions"][permission]["commands"]["allow"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|command| command.as_str().unwrap())
}

fn registered_main_commands() -> BTreeSet<&'static str> {
    let (_, after_open) = HOST.split_once("tauri::generate_handler![").unwrap();
    let (body, _) = after_open.split_once("])").unwrap();
    body.split(',')
        .map(str::trim)
        .filter(|handler| !handler.is_empty())
        .map(|handler| handler.rsplit("::").next().unwrap())
        .collect()
}

#[test]
fn registered_main_commands_have_bundled_permissions() {
    let (capabilities, manifests) = compiled_acl();
    let granted: BTreeSet<_> = permission_ids(&capabilities)
        .into_iter()
        .flat_map(|permission| allow(&manifests, permission))
        .collect();
    let registered = registered_main_commands();
    assert!(!registered.is_empty());
    let missing: Vec<_> = registered.difference(&granted).collect();
    assert!(
        missing.is_empty(),
        "Missing main-window commands: {missing:?}"
    );
}

#[test]
fn campaign_cv_draft_commands_are_local_and_scoped_to_material_review() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-campaign-reviewed-materials";
    assert!(permission_ids(&capabilities).contains(permission));
    let commands = BTreeSet::from([
        "read_campaign_narrative",
        "read_campaign_material_origin",
        "review_campaign_material",
        "list_campaign_materials",
        "present_campaign_material",
        "save_campaign_material",
        "check_campaign_material",
        "read_campaign_cv_draft",
        "take_over_campaign_cv_draft",
        "read_campaign_cv_save_recovery",
        "stage_campaign_cv_order_save",
        "save_campaign_cv_order",
        "check_campaign_cv_order_save",
        "present_campaign_cv_draft_export",
        "save_campaign_cv_draft_export",
        "check_campaign_cv_draft_export",
    ]);
    assert_eq!(commands, allow(&manifests, permission).collect());
    assert!(commands.is_subset(&registered_main_commands()));
}

#[test]
fn schedule_renderer_calls_match_the_bundled_schedule_permission() {
    let (capabilities, manifests) = compiled_acl();
    let granted = permission_ids(&capabilities);
    let schedule_permission = "allow-local-search-schedule";
    assert!(granted.contains(schedule_permission));
    let names: BTreeSet<_> = ["call(", "perform("]
        .into_iter()
        .flat_map(|function| RENDERER.split(function).skip(1))
        .filter_map(|args| args.trim_start().strip_prefix('\'')?.split_once('\''))
        .map(|(command, _)| command)
        .collect();
    assert_eq!(names.len(), 6, "schedule calls must remain discoverable");
    assert_eq!(names, allow(&manifests, schedule_permission).collect());
    assert!(names.is_subset(&registered_main_commands()));
    for (permission, command) in [("allow-listen", "listen"), ("allow-unlisten", "unlisten")] {
        assert!(granted.contains(format!("core:event:{permission}").as_str()));
        assert_eq!(
            manifests["core:event"]["permissions"][permission]["commands"]["allow"],
            serde_json::json!([command]),
        );
    }
    assert!(!granted.contains("core:event:allow-emit"));
}

#[test]
fn agent_renderer_receives_only_the_typed_session_and_mandate_commands() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-goal-agent-session";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(
        allowed,
        BTreeSet::from([
            "get_goal_agent_session",
            "get_goal_agent_choices",
            "update_goal_agent_session",
            "run_goal_agent_turn",
            "control_goal_agent_turn",
            "send_goal_agent_application",
            "reconcile_goal_agent_application",
            "authorize_and_send_goal_agent_applications",
            "stop_goal_agent_application_batch",
            "get_companion_application_context",
            "get_companion_application_status",
            "manage_companion_connection",
            "manage_companion_application",
        ])
    );
    assert!(allowed.is_subset(&registered_main_commands()));
}

#[test]
fn manual_listing_permission_grants_only_the_bundled_listing_commands() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-manual-listings";
    assert!(permission_ids(&capabilities).contains(permission));
    let granted: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(
        granted,
        BTreeSet::from([
            "save_manual_listing",
            "get_manual_listing",
            "get_goal_manual_listing",
            "list_unassigned_manual_listings",
            "list_goal_manual_listings",
            "link_manual_listing",
        ])
    );
    assert!(granted.is_subset(&registered_main_commands()));
}

#[test]
fn provider_status_permission_exposes_only_local_catalog_reads() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-provider-connection-status";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(
        allowed,
        BTreeSet::from(["list_provider_connections", "get_provider_catalog_state"])
    );
    assert!(allowed.is_subset(&registered_main_commands()));
}

#[test]
fn provider_action_permission_only_exposes_typed_settings_operations() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-provider-connection-actions";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(
        allowed,
        BTreeSet::from([
            "configure_provider_connection",
            "connect_gmail_account",
            "disconnect_provider_connection",
            "revoke_google_grant",
            "prepare_provider_legacy_reconnection",
            "read_provider_connection_action",
            "acknowledge_provider_connection_action",
            "list_provider_models",
        ])
    );
    assert!(allowed.is_subset(&registered_main_commands()));
}
