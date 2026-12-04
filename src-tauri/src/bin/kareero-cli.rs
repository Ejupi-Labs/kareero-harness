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
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    if arguments == ["--help"] || arguments == ["-h"] {
        println!(
            "Kareero CLI {}\n\nUsage: kareero-cli setup draft-goal\nRead a versioned JSON goal draft from standard input. Review it in the Kareero desktop app before saving.\n\nkareero-cli campaign review|authorize|run-due|status|verify-lead|assess|assess-semantic|assessment|eligibility|adopt-vacancy\nUse versioned JSON on stdin. Assess a verified posting, reopen a saved assessment, or adopt an eligible vacancy for document staging.\nWith campaign status, set includeChoices to true to find goal and model connection IDs.\nUse --version to show the CLI version.",
            env!("CARGO_PKG_VERSION")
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
