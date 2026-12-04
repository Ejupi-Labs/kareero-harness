use kareero_lib::{
    goal_draft_store::GoalDraftStore,
    goal_drafts::{DraftCode, DraftError, parse},
};
use serde_json::json;
use std::io::{self, Write};

#[cfg(any(windows, test))]
mod browser_session;

fn main() -> std::process::ExitCode {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    #[cfg(windows)]
    if let Some(result) = browser_session::handle(&arguments) {
        return result;
    }
    if arguments == ["--help"] || arguments == ["-h"] {
        println!(
            "Kareero CLI {}\n\nUsage: kareero-cli setup draft-goal\nRead a versioned JSON goal draft from standard input. Review it in the Kareero desktop app before saving.\nOn Windows: kareero-cli browser-session pair EXTENSION_ID | status | unpair | goals [AFTER_GOAL_ID] | read GOAL_ID HTTPS_ORIGIN [VISIBLE_LINK_URL] | receipt OPERATION_ID\nUse --version to show the CLI version.",
            env!("CARGO_PKG_VERSION")
        );
        return std::process::ExitCode::SUCCESS;
    }
    if arguments == ["--version"] {
        println!("kareero-cli {}", env!("CARGO_PKG_VERSION"));
        return std::process::ExitCode::SUCCESS;
    }
    let result = (|| {
        if arguments != ["setup", "draft-goal"] {
            return Err(DraftError::from(DraftCode::InvalidRequest));
        }
        let proposal = parse(io::stdin().lock())?;
        let directory = dirs::data_local_dir()
            .ok_or(DraftCode::Unavailable)?
            .join(env!("KAREERO_DESKTOP_IDENTIFIER"));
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
    let mut output = io::stdout().lock();
    let written = serde_json::to_writer(&mut output, &reply).is_ok()
        && writeln!(output).is_ok()
        && output.flush().is_ok();
    std::process::ExitCode::from(if written { exit } else { 5 })
}
