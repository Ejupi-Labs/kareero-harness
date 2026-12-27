use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use tauri::ipc::Origin;
use tauri::utils::{
    acl::{
        APP_ACL_KEY, ExecutionContext, capability::Capability, get_capabilities,
        manifest::Manifest, resolved::Resolved,
    },
    config::{Config, parse::read_from},
    platform::Target,
};

const RENDERER: &str = include_str!("../../src/local-search-schedule.ts");
const HOST: &str = include_str!("../src/lib.rs");
const WRITING_COMMAND: &str = "manage_writing_preference";
const WRITING_PERMISSION: &str = "allow-manage-writing-preference";
const WRITING_CAPABILITY: &str = "personal-writing-linux";
const EMAIL_COMMAND: &str = "read_prior_campaign_email";
const REPLIES_COMMAND: &str = "read_prior_campaign_replies";
const EMAIL_PERMISSION: &str = "allow-read-prior-campaign-email";
const EMAIL_CAPABILITY: &str = "prior-campaign-email-linux";
const RESPONSE_PERMISSION: &str = "allow-prior-application-report-responses";
const RESPONSE_CAPABILITY: &str = "prior-application-report-responses-linux";
const RESPONSE_COMMANDS: [&str; 4] = [
    "read_prior_application_report_responses",
    "offer_prior_application_report_response",
    "save_prior_application_report_response",
    "check_prior_application_report_response",
];

const COMPANY_CAPABILITY: &str = "followed-companies-linux";
const COMPANY_PERMISSIONS: [(&str, &[&str]); 10] = [
    (
        "allow-open-saved-company",
        &[
            "read_followed_company",
            "read_followed_company_history",
            "check_saved_company_follow",
            "check_company_follow",
        ],
    ),
    (
        "allow-review-company-source",
        &["review_company_source", "retire_company_review"],
    ),
    ("allow-confirm-company-follow", &["submit_company_follow"]),
    (
        "allow-check-saved-official-source",
        &["check_company_official_source"],
    ),
    (
        "allow-open-company-source-website",
        &["open_company_source_website"],
    ),
    (
        "allow-retire-company-evidence",
        &["retire_company_evidence"],
    ),
    ("allow-visit-open-application", &["visit_open_application"]),
    (
        "allow-visit-my-application-history",
        &["visit_my_application_history"],
    ),
    (
        "allow-visit-company-priorities",
        &["visit_company_priorities"],
    ),
    ("allow-visit-company-note", &["visit_company_note"]),
];
fn direct_company_commands() -> impl Iterator<Item = &'static str> {
    COMPANY_PERMISSIONS
        .into_iter()
        .flat_map(|(_, commands)| commands.iter().copied())
}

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

fn main_handler_entries() -> impl Iterator<Item = &'static str> {
    let (_, after_open) = HOST.split_once("tauri::generate_handler![").unwrap();
    let (body, _) = after_open.split_once("])").unwrap();
    body.split(',')
        .map(str::trim)
        .filter(|handler| !handler.is_empty())
}

fn registered_main_commands() -> BTreeSet<&'static str> {
    main_handler_entries()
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
    let mut registered = registered_main_commands();
    assert!(!registered.is_empty());
    // These commands have separate Linux-only registration and access checks.
    registered.remove(WRITING_COMMAND);
    registered.remove(EMAIL_COMMAND);
    registered.remove(REPLIES_COMMAND);
    for command in direct_company_commands().chain(RESPONSE_COMMANDS) {
        assert!(registered.remove(command));
        assert!(!granted.contains(command));
    }
    let missing: Vec<_> = registered.difference(&granted).collect();
    assert!(
        missing.is_empty(),
        "Missing main-window commands: {missing:?}"
    );
}

#[test]
fn the_shared_company_shelf_is_passive_and_direct_actions_are_separate() {
    let (capabilities, manifests) = compiled_acl();
    let permissions = permission_ids(&capabilities);
    let passive = "allow-read-followed-companies-shelf";
    assert!(permissions.contains(passive));
    assert_eq!(
        allow(&manifests, passive).collect::<Vec<_>>(),
        ["read_followed_companies_shelf"]
    );
    let grants = permissions
        .into_iter()
        .flat_map(|permission| allow(&manifests, permission));
    let is_company = |command: &&str| {
        command.contains("followed_compan")
            || command.contains("follow_company")
            || command.contains("company_")
            || command.ends_with("_company")
            || *command == "visit_open_application"
            || *command == "visit_my_application_history"
    };
    let expected = BTreeSet::from([
        "enter_followed_companies",
        "return_from_followed_companies",
        "read_followed_companies_shelf",
    ]);
    assert_eq!(grants.filter(is_company).collect::<BTreeSet<_>>(), expected);
    let mut expected = expected;
    expected.extend(direct_company_commands());
    assert_eq!(
        registered_main_commands()
            .into_iter()
            .filter(is_company)
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn the_selected_company_has_exact_local_linux_grants() {
    let (capabilities, manifests) = compiled_acl();
    let company = &capabilities[COMPANY_CAPABILITY];
    assert_eq!(company["identifier"], COMPANY_CAPABILITY);
    assert_eq!(company["platforms"], serde_json::json!(["linux"]));
    assert_eq!(company["windows"], serde_json::json!(["main"]));
    assert_eq!(company["local"], true);
    assert!(company.get("remote").is_none() && company.get("webviews").is_none());
    assert_eq!(
        company["permissions"],
        serde_json::json!(COMPANY_PERMISSIONS.map(|(key, _)| key))
    );
    let mut context: tauri::Context<tauri::test::MockRuntime> = tauri::generate_context!();
    let authority = context.runtime_authority_mut();
    let remote = Origin::Remote {
        url: "https://example.test/".parse().unwrap(),
    };
    for (permission, commands) in COMPANY_PERMISSIONS {
        assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), commands);
        assert!(!permission_ids(&capabilities).contains(permission));
        for &command in commands {
            let handler = format!("#[cfg(target_os = \"linux\")]\nsaved_goal_entries::{command}");
            assert_eq!(
                main_handler_entries()
                    .filter(|item| item.rsplit("::").next() == Some(command))
                    .map(|item| item.lines().map(str::trim).collect::<Vec<_>>().join("\n"))
                    .collect::<Vec<_>>(),
                [handler]
            );
            assert_eq!(
                authority
                    .resolve_access(command, "main", "main", &Origin::Local)
                    .is_some(),
                cfg!(target_os = "linux")
            );
            assert!(
                authority
                    .resolve_access(command, "other", "main", &Origin::Local)
                    .is_none()
            );
            assert!(
                authority
                    .resolve_access(command, "main", "main", &remote)
                    .is_none()
            );
        }
    }

    let capabilities: BTreeMap<String, Capability> = serde_json::from_value(capabilities).unwrap();
    let manifests: BTreeMap<String, Manifest> = serde_json::from_value(manifests).unwrap();
    let app = &manifests[APP_ACL_KEY];
    for (permission, commands) in COMPANY_PERMISSIONS {
        for &command in commands {
            let owners = app
                .permissions
                .iter()
                .filter(|(_, p)| p.commands.allow.iter().any(|c| c == command))
                .map(|(key, _)| key.as_str())
                .collect::<Vec<_>>();
            assert_eq!(owners, [permission]);
        }
    }
    for target in [
        Target::Linux,
        Target::Windows,
        Target::MacOS,
        Target::Android,
        Target::Ios,
    ] {
        let (config, _) = read_from(target, Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        let config: Config = serde_json::from_value(config).unwrap();
        let selected = get_capabilities(&config, capabilities.clone(), None).unwrap();
        for candidate in [selected, capabilities.clone()] {
            let resolved = Resolved::resolve(&manifests, candidate, target).unwrap();
            for command in direct_company_commands() {
                assert!(!resolved.denied_commands.contains_key(command));
                let grants = resolved.allowed_commands.get(command);
                if target == Target::Linux {
                    let grants = grants.unwrap();
                    assert_eq!(grants.len(), 1);
                    assert_eq!(grants[0].context, ExecutionContext::Local);
                    assert_eq!(
                        grants[0]
                            .windows
                            .iter()
                            .map(|pattern| pattern.as_str())
                            .collect::<Vec<_>>(),
                        ["main"]
                    );
                    assert!(grants[0].webviews.is_empty() && grants[0].scope_id.is_none());
                } else {
                    assert!(grants.is_none());
                }
            }
        }
    }
}

#[test]
fn personal_writing_registration_is_only_for_linux() {
    let entries: Vec<_> = main_handler_entries()
        .filter(|entry| entry.rsplit("::").next() == Some(WRITING_COMMAND))
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "Expected one writing command registration"
    );
    let lines: Vec<_> = entries[0].lines().map(str::trim).collect();
    assert_eq!(
        lines,
        [
            "#[cfg(target_os = \"linux\")]",
            "applicant_enrollment_review::manage_writing_preference"
        ]
    );
    assert_eq!(HOST.matches(WRITING_COMMAND).count(), 1);
}

fn assert_linux_capabilities_selected(entries: &Value) {
    let entries = entries.as_array().unwrap();
    let expected = BTreeSet::from([
        "main-window",
        WRITING_CAPABILITY,
        COMPANY_CAPABILITY,
        EMAIL_CAPABILITY,
        RESPONSE_CAPABILITY,
    ]);
    assert_eq!(entries.len(), expected.len());
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        expected
    );
}

#[test]
fn personal_writing_permission_only_grants_the_local_linux_main_window() {
    let (capabilities, manifests) = compiled_acl();
    let capability = &capabilities[WRITING_CAPABILITY];
    assert_eq!(capability["identifier"], WRITING_CAPABILITY);
    assert_eq!(capability["platforms"], serde_json::json!(["linux"]));
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    assert_eq!(capability["local"], true);
    assert!(capability.get("remote").is_none());
    assert!(capability.get("webviews").is_none());
    assert_eq!(
        capability["permissions"],
        serde_json::json!([WRITING_PERMISSION])
    );
    assert!(!permission_ids(&capabilities).contains(WRITING_PERMISSION));

    let capabilities: BTreeMap<String, Capability> = serde_json::from_value(capabilities).unwrap();
    let manifests: BTreeMap<String, Manifest> = serde_json::from_value(manifests).unwrap();
    let app = &manifests[APP_ACL_KEY];
    let permission = &app.permissions[WRITING_PERMISSION];
    assert_eq!(permission.commands.allow, [WRITING_COMMAND]);
    assert!(permission.commands.deny.is_empty());
    let direct_grants: Vec<_> = app
        .permissions
        .iter()
        .filter(|(_, permission)| {
            permission
                .commands
                .allow
                .iter()
                .any(|command| command == WRITING_COMMAND)
        })
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(direct_grants, [WRITING_PERMISSION]);

    let base: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_linux_capabilities_selected(&base["app"]["security"]["capabilities"]);
    for target in [
        Target::Linux,
        Target::Windows,
        Target::MacOS,
        Target::Android,
        Target::Ios,
    ] {
        let (config, _) = read_from(target, Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_linux_capabilities_selected(&config["app"]["security"]["capabilities"]);
        let config: Config = serde_json::from_value(config).unwrap();
        let selected = get_capabilities(&config, capabilities.clone(), None).unwrap();

        // Resolve both the configured capabilities and all compiled capability files.
        // Permission sets or additional capabilities must not introduce another grant.
        for candidate in [selected, capabilities.clone()] {
            let resolved = Resolved::resolve(&manifests, candidate, target).unwrap();
            assert!(resolved.has_app_acl);
            for command in [WRITING_COMMAND, EMAIL_COMMAND]
                .into_iter()
                .chain(RESPONSE_COMMANDS)
            {
                assert!(!resolved.denied_commands.contains_key(command));
                let grants = resolved.allowed_commands.get(command);
                if target == Target::Linux {
                    let grants = grants.expect("Missing Linux grant");
                    assert_eq!(grants.len(), 1);
                    assert_eq!(grants[0].context, ExecutionContext::Local);
                    assert_eq!(
                        grants[0]
                            .windows
                            .iter()
                            .map(|pattern| pattern.as_str())
                            .collect::<Vec<_>>(),
                        ["main"]
                    );
                    assert!(grants[0].webviews.is_empty());
                    assert!(grants[0].scope_id.is_none());
                } else {
                    assert!(grants.is_none(), "Unexpected grant on {target}");
                }
            }
        }
    }
}

#[test]
fn built_context_limits_personal_writing_to_the_linux_local_main_caller() {
    let mut context: tauri::Context<tauri::test::MockRuntime> = tauri::generate_context!();
    assert_linux_capabilities_selected(
        &serde_json::to_value(&context.config().app.security.capabilities).unwrap(),
    );
    let authority = context.runtime_authority_mut();
    assert_eq!(
        authority
            .resolve_access(WRITING_COMMAND, "main", "main", &Origin::Local)
            .is_some(),
        cfg!(target_os = "linux")
    );
    for (window, webview) in [("other", "other"), ("other", "main")] {
        assert!(
            authority
                .resolve_access(WRITING_COMMAND, window, webview, &Origin::Local)
                .is_none()
        );
    }
    let remote = Origin::Remote {
        url: "https://example.test/".parse().unwrap(),
    };
    assert!(
        authority
            .resolve_access(WRITING_COMMAND, "main", "main", &remote)
            .is_none()
    );
}

#[test]
fn campaign_material_commands_are_local_and_scoped_to_material_review() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-campaign-reviewed-materials";
    assert!(permission_ids(&capabilities).contains(permission));
    let commands = BTreeSet::from([
        "read_campaign_narrative",
        "read_campaign_material_origin",
        "review_campaign_material",
        "list_campaign_materials",
        "read_campaign_standalone_letter",
        "save_campaign_letter_draft",
        "read_campaign_letter_draft_saves",
        "check_campaign_letter_draft_save",
        "continue_campaign_letter_draft_save",
        "read_campaign_letter_file_view",
        "retire_campaign_letter_file_review",
        "review_campaign_letter_file",
        "save_campaign_letter_file",
        "continue_campaign_letter_file_save",
        "check_campaign_letter_file_save",
        "finish_campaign_letter_file_save",
        "present_campaign_material",
        "save_campaign_material",
        "check_campaign_material",
        "read_campaign_cv_draft",
        "take_over_campaign_cv_draft",
        "read_campaign_cv_save_recovery",
        "stage_campaign_cv_order_save",
        "save_campaign_cv_order",
        "check_campaign_cv_order_save",
        "campaign_cv_wording",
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
            "get_captured_packet_attachments",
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

#[test]
fn cv_order_feedback_has_one_bundled_local_main_command() {
    assert_local_presentation_command(
        "allow-announce-cv-order-outcome",
        "announce_cv_order_outcome",
    );
}

#[test]
fn applicant_check_feedback_has_one_separate_bundled_local_main_command() {
    assert_local_presentation_command(
        "allow-announce-applicant-check-outcome",
        "announce_applicant_check_outcome",
    );
}

fn assert_local_presentation_command(permission: &str, command: &str) {
    let (capabilities, manifests) = compiled_acl();
    assert!(permission_ids(&capabilities).contains(permission));
    assert!(registered_main_commands().contains(command));
    assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), [command]);
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(
                cap["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|item| { item != permission && item["identifier"] != permission })
            );
        }
    }
    let others = manifests["__app-acl__"]["permissions"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|id| *id != permission && allow(&manifests, id).any(|name| name == command));
    assert_eq!(others.collect::<Vec<_>>(), Vec::<&String>::new());
}

#[test]
fn saved_cv_binding_has_one_local_main_read_permission() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-read-saved-campaign-cv-binding";
    let command = "read_saved_campaign_cv_binding";
    assert!(permission_ids(&capabilities).contains(permission));
    assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), [command]);
    let grants = manifests["__app-acl__"]["permissions"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|id| allow(&manifests, id).any(|name| name == command))
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(grants, [permission]);
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(
                cap["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|entry| { entry != permission && entry["identifier"] != permission })
            );
        }
    }
    assert!(registered_main_commands().contains(command));
    assert_eq!(HOST.matches(command).count(), 1);
}

#[test]
fn saved_cv_text_comparison_has_one_local_main_read_permission() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-compare-saved-campaign-cv-text";
    let command = "compare_saved_campaign_cv_text";
    assert!(permission_ids(&capabilities).contains(permission));
    assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), [command]);
    let grants = manifests["__app-acl__"]["permissions"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|id| allow(&manifests, id).any(|name| name == command))
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert_eq!(grants, [permission]);
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(
                cap["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|entry| { entry != permission && entry["identifier"] != permission })
            );
        }
    }
    assert!(registered_main_commands().contains(command));
    assert_eq!(HOST.matches(command).count(), 1);
}

#[test]
fn the_bundled_window_receives_only_the_person_route_and_passive_retained_search_commands() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-person-retained-search";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(
        allowed,
        BTreeSet::from([
            "enter_agent_panta_search",
            "list_retained_panta_collections"
        ])
    );
    assert!(allowed.is_subset(&registered_main_commands()));
    let navigation = "allow-person-goal-navigation";
    assert!(permission_ids(&capabilities).contains(navigation));
    let routes: BTreeSet<_> = allow(&manifests, navigation).collect();
    assert_eq!(
        routes,
        BTreeSet::from([
            "open_saved_goal_entry",
            "enter_person_agent",
            "suspend_person_agent_view",
            "leave_saved_goal_entry",
            "enter_verified_openings",
            "return_from_verified_openings",
            "enter_prior_application_history",
            "read_prior_application_posting",
            "read_prior_application_history",
            "read_previous_application_report_saves",
            "offer_prior_application_report",
            "return_from_prior_application_history",
            "enter_followed_companies",
            "return_from_followed_companies"
        ])
    );
    assert!(routes.is_disjoint(&allowed));
    assert!(routes.is_subset(&registered_main_commands()));
}

#[test]
fn campaign_email_has_one_local_linux_main_read_and_no_other_grant() {
    let (capabilities, manifests) = compiled_acl();
    let cap = &capabilities[EMAIL_CAPABILITY];
    assert_eq!(cap["identifier"], EMAIL_CAPABILITY);
    assert_eq!(cap["platforms"], serde_json::json!(["linux"]));
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    assert_eq!(cap["local"], true);
    assert!(cap.get("remote").is_none() && cap.get("webviews").is_none());
    assert_eq!(cap["permissions"], serde_json::json!([EMAIL_PERMISSION]));
    assert_eq!(
        allow(&manifests, EMAIL_PERMISSION).collect::<Vec<_>>(),
        [EMAIL_COMMAND, REPLIES_COMMAND]
    );
    assert!(!permission_ids(&capabilities).contains(EMAIL_PERMISSION));
    for command in [EMAIL_COMMAND, REPLIES_COMMAND] {
        let grants = manifests["__app-acl__"]["permissions"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|id| allow(&manifests, id).any(|allowed| allowed == command))
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(grants, [EMAIL_PERMISSION]);
        let handler = format!("#[cfg(target_os = \"linux\")]\nsaved_goal_entries::{command}");
        assert_eq!(
            main_handler_entries()
                .filter(|item| item.rsplit("::").next() == Some(command))
                .map(|item| item.lines().map(str::trim).collect::<Vec<_>>().join("\n"))
                .collect::<Vec<_>>(),
            [handler]
        );
        let mut context: tauri::Context<tauri::test::MockRuntime> = tauri::generate_context!();
        let authority = context.runtime_authority_mut();
        assert_eq!(
            authority
                .resolve_access(command, "main", "main", &Origin::Local)
                .is_some(),
            cfg!(target_os = "linux")
        );
        for (window, webview) in [("other", "other"), ("other", "main")] {
            assert!(
                authority
                    .resolve_access(command, window, webview, &Origin::Local)
                    .is_none()
            );
        }
        let remote = Origin::Remote {
            url: "https://example.test/".parse().unwrap(),
        };
        assert!(
            authority
                .resolve_access(command, "main", "main", &remote)
                .is_none()
        );
    }
}

#[test]
fn personal_report_responses_are_registered_only_for_the_local_linux_main_window() {
    let (capabilities, manifests) = compiled_acl();
    let cap = &capabilities[RESPONSE_CAPABILITY];
    assert_eq!(cap["identifier"], RESPONSE_CAPABILITY);
    assert_eq!(cap["platforms"], serde_json::json!(["linux"]));
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    assert_eq!(cap["local"], true);
    assert!(cap.get("remote").is_none() && cap.get("webviews").is_none());
    assert_eq!(cap["permissions"], serde_json::json!([RESPONSE_PERMISSION]));
    assert_eq!(
        allow(&manifests, RESPONSE_PERMISSION).collect::<Vec<_>>(),
        RESPONSE_COMMANDS
    );
    assert!(!permission_ids(&capabilities).contains(RESPONSE_PERMISSION));

    let mut context: tauri::Context<tauri::test::MockRuntime> = tauri::generate_context!();
    let authority = context.runtime_authority_mut();
    let remote = Origin::Remote {
        url: "https://example.test/".parse().unwrap(),
    };
    for command in RESPONSE_COMMANDS {
        let grants = manifests["__app-acl__"]["permissions"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|id| allow(&manifests, id).any(|allowed| allowed == command))
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(grants, [RESPONSE_PERMISSION]);
        let handler = format!("#[cfg(target_os = \"linux\")]\nsaved_goal_entries::{command}");
        assert_eq!(
            main_handler_entries()
                .filter(|item| item.rsplit("::").next() == Some(command))
                .map(|item| item.lines().map(str::trim).collect::<Vec<_>>().join("\n"))
                .collect::<Vec<_>>(),
            [handler]
        );
        assert_eq!(
            authority
                .resolve_access(command, "main", "main", &Origin::Local)
                .is_some(),
            cfg!(target_os = "linux")
        );
        for (window, webview) in [("other", "other"), ("other", "main")] {
            assert!(
                authority
                    .resolve_access(command, window, webview, &Origin::Local)
                    .is_none()
            );
        }
        assert!(
            authority
                .resolve_access(command, "main", "main", &remote)
                .is_none()
        );
    }
}

#[test]
fn personal_report_commands_have_one_distinct_local_main_permission() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-prior-application-reports";
    let commands = BTreeSet::from([
        "read_personal_application_reports",
        "return_from_personal_application_history",
        "save_prior_application_report",
        "check_prior_application_report",
        "prepare_prior_application_report_retry",
        "retry_prior_application_report",
        "read_prior_application_report_changes",
        "offer_prior_application_report_change",
        "save_prior_application_report_change",
        "check_prior_application_report_change",
    ]);
    assert!(permission_ids(&capabilities).contains(permission));
    assert_eq!(
        allow(&manifests, permission).collect::<BTreeSet<_>>(),
        commands
    );
    assert!(commands.is_disjoint(&allow(&manifests, "allow-person-goal-navigation").collect()));
    assert!(commands.is_subset(&registered_main_commands()));
    for command in commands {
        let grants = manifests["__app-acl__"]["permissions"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|id| allow(&manifests, id).any(|name| name == command))
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(grants, [permission]);
        let registrations = main_handler_entries()
            .filter(|entry| entry.rsplit("::").next() == Some(command))
            .count();
        assert_eq!(registrations, 1, "Expected one registration for {command}");
    }
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(
                cap["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|entry| entry != permission && entry["identifier"] != permission)
            );
        }
    }
}

#[test]
fn the_personal_history_return_is_only_available_to_the_local_main_window() {
    let mut context: tauri::Context<tauri::test::MockRuntime> = tauri::generate_context!();
    let authority = context.runtime_authority_mut();
    let command = "return_from_personal_application_history";
    assert!(
        authority
            .resolve_access(command, "main", "main", &Origin::Local)
            .is_some()
    );
    for (window, webview) in [("other", "other"), ("other", "main")] {
        assert!(
            authority
                .resolve_access(command, window, webview, &Origin::Local)
                .is_none()
        );
    }
    let remote = Origin::Remote {
        url: "https://example.test/".parse().unwrap(),
    };
    assert!(
        authority
            .resolve_access(command, "main", "main", &remote)
            .is_none()
    );
}

#[test]
fn applicant_enrollment_permission_only_grants_passive_check_to_the_main_window() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-applicant-enrollment-check";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(allowed, BTreeSet::from(["check_applicant_enrollment"]));
    assert!(allowed.is_subset(&registered_main_commands()));
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            let entries = cap["permissions"].as_array().unwrap();
            assert!(entries.iter().all(|entry| {
                entry.as_str().or_else(|| entry["identifier"].as_str()) != Some(permission)
            }));
        }
    }
}

#[test]
fn applicant_confirmation_and_its_passive_check_are_separate_main_window_permissions() {
    let (capabilities, manifests) = compiled_acl();
    for (permission, command) in [
        (
            "allow-applicant-enrollment-confirmation",
            "confirm_local_applicant",
        ),
        ("allow-check-local-applicant", "check_local_applicant"),
    ] {
        assert!(permission_ids(&capabilities).contains(permission));
        let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
        assert_eq!(allowed, BTreeSet::from([command]));
        assert!(allowed.is_subset(&registered_main_commands()));
        for (name, cap) in capabilities.as_object().unwrap() {
            if name != "main-window" {
                assert!(cap["permissions"].as_array().unwrap().iter().all(|entry| {
                    entry.as_str().or_else(|| entry["identifier"].as_str()) != Some(permission)
                }));
            }
        }
    }
}

#[test]
fn applicant_preparation_permission_only_grants_the_reviewed_registry_command_to_the_main_window() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-applicant-registry-preparation";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(allowed, BTreeSet::from(["prepare_applicant_registry"]));
    assert!(allowed.is_subset(&registered_main_commands()));
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            let entries = cap["permissions"].as_array().unwrap();
            assert!(entries.iter().all(|entry| {
                entry.as_str().or_else(|| entry["identifier"].as_str()) != Some(permission)
            }));
        }
    }
}

#[test]
fn review_permission_only_grants_the_main_window_non_authorizing_applicant_review() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-local-applicant-review";
    assert!(permission_ids(&capabilities).contains(permission));
    let allowed: BTreeSet<_> = allow(&manifests, permission).collect();
    assert_eq!(allowed, BTreeSet::from(["review_local_applicant"]));
    assert!(allowed.is_subset(&registered_main_commands()));
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(cap["permissions"].as_array().unwrap().iter().all(|entry| {
                entry.as_str().or_else(|| entry["identifier"].as_str()) != Some(permission)
            }));
        }
    }
}

#[test]
fn employer_exclusion_is_limited_to_local_main_window_access_status() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-employer-exclusion-access";
    assert!(permission_ids(&capabilities).contains(permission));
    assert_eq!(
        allow(&manifests, permission).collect::<Vec<_>>(),
        ["get_employer_exclusion_access"]
    );
    assert!(registered_main_commands().contains("get_employer_exclusion_access"));
}

#[test]
fn vacancy_source_trial_permission_grants_only_the_bundled_preview() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-vacancy-source-trial";
    let command = "preview_vacancy_source";
    assert!(permission_ids(&capabilities).contains(permission));
    assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), [command]);
    assert!(registered_main_commands().contains(command));
    assert_eq!(
        HOST.matches("vacancy_source_trial::preview_vacancy_source")
            .count(),
        1
    );
    for (id, capability) in capabilities.as_object().unwrap() {
        if id != "main-window" {
            assert!(
                !capability["permissions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| {
                        entry.as_str().or_else(|| entry["identifier"].as_str()) == Some(permission)
                    })
            );
        }
    }
}
