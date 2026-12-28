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
        .filter(|handler| {
            cfg!(kareero_letter_model) || !handler.starts_with("#[cfg(kareero_letter_model)]")
        })
        .map(|handler| handler.rsplit("::").next().unwrap())
        .collect()
}

#[test]
fn the_foreground_model_command_is_granted_only_on_linux_arm64() {
    let permission = "allow-test-local-letter-model";
    let command = "test_local_letter_model";
    let supported = cfg!(all(target_os = "linux", target_arch = "aarch64"));
    assert_eq!(cfg!(kareero_letter_model), supported);
    let (capabilities, manifests) = compiled_acl();
    assert_eq!(registered_main_commands().contains(command), supported);
    assert_eq!(
        permission_ids(&capabilities).contains(permission),
        supported
    );
    if supported {
        assert_local_presentation_command(permission, command);
    } else {
        for cap in capabilities.as_object().unwrap().values() {
            for entry in cap["permissions"].as_array().unwrap() {
                let id = entry
                    .as_str()
                    .or_else(|| entry["identifier"].as_str())
                    .unwrap();
                assert_ne!(id, permission);
                assert!(!allow(&manifests, id).any(|name| name == command));
            }
        }
    }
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
fn reviewed_word_export_has_only_the_local_packet_permission() {
    let (capabilities, manifests) = compiled_acl();
    let command = "export_captured_packet_attachments";
    let all = permission_ids(&capabilities);
    let grants: Vec<_> = all
        .into_iter()
        .filter(|permission| allow(&manifests, permission).any(|name| name == command))
        .collect();
    assert_eq!(grants, vec!["allow-application-packets"]);
    assert!(registered_main_commands().contains(command));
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
fn saved_local_model_has_one_separate_local_main_window_read() {
    assert_local_presentation_command("allow-check-saved-local-model", "check_saved_local_model");
}

#[test]
fn scheduled_search_activity_has_one_passive_command_in_the_local_main_window() {
    assert_local_presentation_command("allow-read-campaign-activity", "read_campaign_activity");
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

#[test]
fn source_library_has_its_own_local_main_only_permission() {
    let (capabilities, manifests) = compiled_acl();
    let command = "visit_saved_vacancy_sources";
    let permission = "allow-saved-vacancy-sources";
    assert_eq!(allow(&manifests, permission).collect::<Vec<_>>(), [command]);
    assert!(registered_main_commands().contains(command));
    for (id, capability) in capabilities.as_object().unwrap() {
        let grants = capability["permissions"].as_array().unwrap();
        assert_eq!(
            grants.iter().any(|entry| {
                entry.as_str().or_else(|| entry["identifier"].as_str()) == Some(permission)
            }),
            id == "main-window"
        );
        if id == "main-window" {
            assert!(
                capability
                    .get("remote")
                    .is_none_or(serde_json::Value::is_null)
            );
        }
    }
}

#[test]
fn saved_panta_criteria_has_only_the_two_local_main_commands() {
    let (capabilities, manifests) = compiled_acl();
    let permission = "allow-saved-panta-criteria";
    assert!(permission_ids(&capabilities).contains(permission));
    let commands = BTreeSet::from(["read_panta_search_criteria", "change_panta_search_criteria"]);
    assert_eq!(commands, allow(&manifests, permission).collect());
    assert!(commands.is_subset(&registered_main_commands()));
    for (name, cap) in capabilities.as_object().unwrap() {
        if name != "main-window" {
            assert!(cap["permissions"].as_array().unwrap().iter().all(|entry| {
                entry.as_str().or_else(|| entry["identifier"].as_str()) != Some(permission)
            }));
        }
    }
    for command in commands {
        assert_eq!(
            manifests["__app-acl__"]["permissions"]
                .as_object()
                .unwrap()
                .keys()
                .filter(|id| allow(&manifests, id).any(|name| name == command))
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [permission]
        );
    }
}
