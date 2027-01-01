use kareero_lib::{
    campaign::{self, Command as CampaignCommand, Error as CampaignError},
    goal_draft_store::GoalDraftStore,
    goal_drafts::{DraftCode, DraftError, parse},
};
use serde_json::json;
use std::{
    ffi::OsString,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

#[cfg(any(windows, test))]
mod browser_session;

fn profile() -> Option<PathBuf> {
    dirs::data_local_dir().map(|directory| directory.join(env!("KAREERO_DESKTOP_IDENTIFIER")))
}

fn write_reply(exit: u8, reply: serde_json::Value) -> ExitCode {
    let mut output = io::stdout().lock();
    let written = serde_json::to_writer(&mut output, &reply).is_ok()
        && writeln!(output).is_ok()
        && output.flush().is_ok();
    ExitCode::from(if written { exit } else { 5 })
}

fn run_campaign(arguments: &[OsString]) -> ExitCode {
    if matches!(arguments, [_, command] if command == "launcher") {
        return match campaign::execute_installed_launcher(io::stdin().lock()) {
            Ok(reply) => write_reply(0, reply),
            Err(error) => {
                let code = match error {
                    "invalid_request" => 2,
                    "stale_review" | "stale_revision" | "foreign_registration" | "busy" => 4,
                    _ => 5,
                };
                write_reply(code, json!({"version":1,"status":error}))
            }
        };
    }
    let result = (|| {
        let [_, command] = arguments else {
            return Err(CampaignError::InvalidRequest);
        };
        let command = command
            .to_str()
            .and_then(CampaignCommand::from_name)
            .ok_or(CampaignError::InvalidRequest)?;
        let root = profile().ok_or(CampaignError::StoreUnavailable)?;
        tauri::async_runtime::block_on(campaign::execute(
            &root,
            command,
            io::stdin().lock(),
            |request| campaign::production_discovery(&root, request),
        ))
    })();
    match result {
        Ok(reply) => write_reply(0, reply),
        Err(error) => {
            let exit = match error {
                CampaignError::InvalidRequest => 2,
                CampaignError::StaleRevision
                | CampaignError::ReviewUnavailable
                | CampaignError::RequestConflict => 4,
                _ => 5,
            };
            write_reply(exit, json!({"version":1,"status":error}))
        }
    }
}

fn main() -> ExitCode {
    kareero_lib::mail_request_observer::start();
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(target_os = "linux")]
    if let Some(code) = kareero_lib::linux_package_diagnostic(arguments.iter().cloned(), None) {
        return ExitCode::from(code);
    }
    // A save which a stopped process left unfinished is ended before any command reads it.
    if let Some(profile) = profile() {
        kareero_lib::recover_stopped_application_history(&profile);
        kareero_lib::recover_stopped_follow_up_and_password_saves(&profile);
    }
    #[cfg(windows)]
    if let Some(result) = browser_session::handle(&arguments) {
        return result;
    }
    if arguments == ["--help"] || arguments == ["-h"] {
        println!(
            "Kareero CLI {}\n\nUsage: kareero-cli setup draft-goal\nRead a versioned JSON goal draft from standard input. Review it in the Kareero desktop app before saving.\n\nkareero-cli campaign review|authorize|run-due|status|review-candidates|advance-candidates|candidate-status|verify-lead|posting|review-companion-read|companion-read-status|review-browser|review-browser-application|assess|assess-semantic|assessment|eligibility|adopt-vacancy|review-history|stage-history|history-status|review-history-draft|stage-history-draft|history-draft-status|control|worker|launcher\nUse versioned JSON on stdin to review a plan, authorize a reviewed plan, run one due search, read its saved result, or verify one retained citation.\nUse campaign control to enable background work or pause a campaign. The worker runs without a desktop window. On Windows, campaign launcher configures or reads the per-user sign-in worker.\nUse campaign review-auto-companion-read, authorize-auto-companion-read, control-auto-companion-read or auto-companion-grant-status for a one-citation browser grant.\nWith campaign status, set includeChoices to true to find goal and model connection IDs.\nOn Windows: kareero-cli browser-session pair EXTENSION_ID | status | unpair [EXTENSION_ID] | read-retained | read-approved | goals [AFTER_GOAL_ID] | read GOAL_ID HTTPS_ORIGIN [VISIBLE_LINK_URL] | receipt OPERATION_ID\nUse --version to show the CLI version.",
            env!("CARGO_PKG_VERSION")
        );
        #[cfg(unix)]
        println!(
            "Manage local portal passwords with kareero-cli portal-passwords <list|add|replace|check|disable|enable|remove>."
        );
        println!("Campaign official posting API: review-official-source, read-official-source.");
        println!(
            "Open the retained posting URL in the default browser: campaign open-retained-source."
        );
        println!("Campaign readback: posting, review-companion-read, companion-read-status.");
        println!(
            "Local evaluation criteria: campaign review-local-context, authorize-local-context, local-context."
        );
        println!(
            "Retain a Panta source locally: campaign review-panta-intake, authorize-panta-intake, panta-intake."
        );
        eprintln!(
            "Review and read an official Panta source: campaign review-panta-official, read-panta-official, panta-official."
        );
        eprintln!(
            "Review and assess locally: campaign review-panta-assessment, authorize-panta-assessment, panta-assessment, review-panta-adoption, adopt-panta."
        );
        #[cfg(windows)]
        println!(
            "Read an approved source with kareero-cli browser-session read-configured GOAL_ID. Use probe-configured GOAL_ID to include witnessed rule options. Recover local evidence with reader-receipt OPERATION_ID."
        );
        #[cfg(windows)]
        println!(
            "Continue one reviewed citation with kareero-cli browser-session read-retained. Supply the reviewed versioned start request on stdin."
        );
        #[cfg(windows)]
        println!(
            "Open one citation admitted by a reviewed browser grant with kareero-cli browser-session read-approved. Supply the versioned grant start request on stdin."
        );
        #[cfg(windows)]
        println!(
            "For an eligible official posting: browser-session review-application-channel | inspect-application-form | application-channel-status (versioned JSON on stdin)."
        );
        return ExitCode::SUCCESS;
    }
    if arguments == ["--version"] {
        println!("kareero-cli {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if arguments
        .first()
        .is_some_and(|argument| argument == "campaign")
    {
        return run_campaign(&arguments);
    }
    #[cfg(unix)]
    if arguments
        .first()
        .is_some_and(|arg| arg == "portal-passwords")
    {
        return portal_passwords(&arguments[1..]);
    }
    let result = (|| {
        if arguments != ["setup", "draft-goal"] {
            return Err(DraftError::from(DraftCode::InvalidRequest));
        }
        let proposal = parse(io::stdin().lock())?;
        let directory = profile().ok_or(DraftCode::Unavailable)?;
        GoalDraftStore::new(directory).stage(proposal)
    })();
    let (exit, reply) = match result {
        Ok(receipt) => (
            0,
            serde_json::to_value(receipt).expect("a draft receipt is serializable"),
        ),
        Err(error) => {
            let code = match error.code {
                DraftCode::InvalidRequest => 2,
                DraftCode::DraftPending => 3,
                DraftCode::RequestConflict => 4,
                DraftCode::Unavailable => 5,
            };
            let mut reply = json!({"version":1,"status":error.code});
            if let Some(field) = error.field {
                reply["field"] = json!(field);
            }
            (code, reply)
        }
    };
    write_reply(exit, reply)
}

#[cfg(unix)]
fn portal_passwords(arguments: &[std::ffi::OsString]) -> std::process::ExitCode {
    use kareero_lib::portal_credentials::{Failure, terminal};

    let result = (|| {
        let [action] = arguments else {
            return Err(Failure::InvalidInput);
        };
        let profile = dirs::data_local_dir()
            .ok_or(Failure::Unavailable)?
            .join(env!("KAREERO_DESKTOP_IDENTIFIER"));
        terminal::run(profile, action.to_str().ok_or(Failure::InvalidInput)?)
    })();
    match result {
        Ok(()) | Err(Failure::Cancelled) => std::process::ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{}", terminal::failure_message(failure));
            std::process::ExitCode::FAILURE
        }
    }
}
