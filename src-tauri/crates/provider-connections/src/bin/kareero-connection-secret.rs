//! Interactive native setup. Secrets are read from the terminal without echo.
//! Machine-readable results go to standard output, sentences to standard error.
use provider_connections::actions::{
    self, ConfigureInput, ConfigureRoute, ConnectGmailInput, ConnectionAction, ConnectionKind,
    DisconnectInput, ReadInput,
};
use provider_connections::config::ProviderStore;
use provider_connections::connection_setup::{ConnectFailure, EnteredSecret};
use provider_connections::oauth;
use provider_connections::vault::SecretPurpose;
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
};
use uuid::Uuid;
use zeroize::Zeroizing;

/// The desktop app's identifier, which names its data folder. A test compares it
/// with the app's configuration.
const APP_IDENTIFIER: &str = "com.ejupilabs.kareero";
const CATALOG: &str = "provider-connections.sqlite3";

const USAGE: &str = "Usage: kareero-connection-secret add-openai --model MODEL_ID
       kareero-connection-secret connect-gmail --client-id CLIENT_ID
       kareero-connection-secret disconnect --id ID --generation GENERATION
       kareero-connection-secret status
       kareero-connection-secret acknowledge --request-id ID
Add --store ABSOLUTE_PATH to use a catalog outside the usual data folder.
Acknowledge an unknown operation only after reviewing the current connections.";

const BAD_ID: &str = "That is not an ID Kareero uses. Copy it again. Nothing was changed.";
const UNREADABLE_CATALOG: &str = "Kareero could not read its saved connections, so nothing was changed. Open Kareero and check Settings, Connections.";
const UNREADABLE_STATE: &str = "Kareero could not check for other connection changes in its data folder, so it did nothing. Open Kareero and check Settings, Connections.";

/// The sentence for standard error. An error also fails the program.
type Said = Result<Option<String>, String>;

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let program = args.next().map_or_else(
        || "kareero-connection-secret".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let said = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(run(program, args.collect())),
        Err(_) => Err("Kareero could not start. Run the command again.".to_owned()),
    };
    match said {
        Ok(sentence) => {
            if let Some(sentence) = sentence {
                eprintln!("{sentence}");
            }
            ExitCode::SUCCESS
        }
        Err(sentence) => {
            eprintln!("{sentence}");
            ExitCode::FAILURE
        }
    }
}

/// A command with its named values, each given once.
struct Command {
    name: String,
    options: Vec<(String, OsString)>,
}

impl Command {
    fn parse(args: Vec<OsString>) -> Option<Self> {
        let mut args = args.into_iter();
        let name = args.next()?.into_string().ok()?;
        let wanted: &[&str] = match name.as_str() {
            "add-openai" => &["--model"],
            "connect-gmail" => &["--client-id"],
            "disconnect" => &["--id", "--generation"],
            "status" => &[],
            "acknowledge" => &["--request-id"],
            _ => return None,
        };
        let mut options: Vec<(String, OsString)> = Vec::new();
        while let Some(option) = args.next() {
            let option = option.into_string().ok()?;
            let known = option == "--store" || wanted.contains(&option.as_str());
            if !known || options.iter().any(|(given, _)| *given == option) {
                return None;
            }
            options.push((option, args.next()?));
        }
        let complete = wanted
            .iter()
            .all(|name| options.iter().any(|(given, _)| given == name));
        complete.then_some(Self { name, options })
    }

    fn get(&self, name: &str) -> Option<&OsString> {
        self.options
            .iter()
            .find(|(given, _)| given == name)
            .map(|(_, value)| value)
    }

    fn text(&self, name: &str) -> String {
        self.get(name)
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_owned()
    }
}

fn app_catalog(data: PathBuf) -> PathBuf {
    data.join(APP_IDENTIFIER).join(CATALOG)
}

/// Only Kareero's own catalog in a folder which exists. Anything else would
/// report success for a connection the app never reads.
fn usable_catalog(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.file_name() != Some(CATALOG.as_ref()) {
        return Err(format!(
            "The store must be the file {CATALOG} in Kareero's data folder, given as a full path. Leave out --store to use the usual place. Nothing was saved."
        ));
    }
    let Some(folder) = path.parent().filter(|folder| !folder.is_dir()) else {
        return Ok(());
    };
    let data_home = if cfg!(target_os = "linux") {
        " If Kareero is started with another XDG_DATA_HOME, set the same value here."
    } else {
        ""
    };
    Err(format!(
        "Kareero has no data folder at {}. Open Kareero once as this user, then run this command again.{data_home} Nothing was saved.",
        folder.display()
    ))
}

/// How this program was run, so a command it prints can be run as it is.
struct Invocation {
    program: String,
    given_store: Option<String>,
    path: PathBuf,
}

fn shell_word(value: &str) -> String {
    let plain = !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:\\".contains(&b));
    if plain {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', r"'\''"))
    }
}

impl Invocation {
    fn acknowledge_command(&self, request_id: &str) -> String {
        let store = self.given_store.as_ref().map_or_else(String::new, |store| {
            format!(" --store {}", shell_word(store))
        });
        format!(
            "{} acknowledge{store} --request-id {}",
            shell_word(&self.program),
            shell_word(request_id)
        )
    }

    /// The ID which `status` reports, when a change is marked.
    fn marked(&self) -> Option<String> {
        let input = ReadInput { request_id: None };
        actions::read_action(&self.path, input).ok()?.request_id
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Service {
    OpenAi,
    Gmail,
}

/// The sentence of an outcome which says what happened, so that nothing is left
/// to review. `None` for every other outcome.
fn clear_failure(outcome: &str, service: Service) -> Option<String> {
    let gmail = service == Service::Gmail;
    let minutes = oauth::LIFETIME.as_secs() / 60;
    Some(match outcome {
        "cancelled" => "The sign-in was stopped. Nothing was connected. Run the command again when you are ready.".to_owned(),
        "secret_unusable" if gmail => "The client secret was too long, was the client ID, or had a space or a character that cannot be used. Nothing was connected. Run the command again.".to_owned(),
        "secret_unusable" => "The key was empty, too long, or had a space or a character that cannot be used. Nothing was connected. Run the command again.".to_owned(),
        "entry_unavailable" => "Kareero could not read from this terminal, so nothing was connected. Run the command in a terminal window.".to_owned(),
        "store_missing" => "Kareero found no password store it can use, so it asked for nothing. On Linux this means your desktop's password store is not running or has no default keyring. Set that up, then run the command again.".to_owned(),
        "store_locked" => "Your computer's password store stayed locked or refused Kareero, so it asked for nothing. Unlock the store, then run the command again.".to_owned(),
        "store_timeout" => "Your computer's password store did not answer in time, so Kareero asked for nothing. Run the command again.".to_owned(),
        "not_stored" if gmail => "Kareero could not confirm that your computer's password store saved what Gmail needs, so Gmail was not connected. A permission you already gave may remain in your Google Account. Check that the store is unlocked, then run the command again.".to_owned(),
        "not_stored" => "Kareero could not confirm that your computer's password store saved the key, so OpenAI was not connected. Check that the store is unlocked, then run the command again.".to_owned(),
        "no_browser" => "Kareero could not open your web browser, so Gmail was not connected. Choose a default browser, then run the command again.".to_owned(),
        "expired" => format!("The sign-in was not finished within {minutes} minutes. Gmail was not connected. If Google showed an error, follow what its page says. Then run the command again."),
        "refused" if gmail => "Google did not give Kareero the permission, so Gmail was not connected. Run the command again.".to_owned(),
        "refused" => "Kareero refused this setup, so OpenAI was not connected. Run the command again.".to_owned(),
        "client_refused" => "Google refused to finish the sign-in, so Gmail was not connected. Check that the client is a Desktop app, that the client ID is complete, and that you entered its client secret. If you no longer have the secret, add a new one on the client's page at Google. Then run the command again.".to_owned(),
        "google_unreachable" => "Google could not be reached or could not finish the sign-in just now. Gmail was not connected. Check your internet connection, then run the command again.".to_owned(),
        "unsupported" => "Kareero cannot make this connection on this computer.".to_owned(),
        _ => return None,
    })
}

/// Print the result, then clear this program's own marker when the result says
/// enough, or say how to clear it after a review.
fn conclude(
    invocation: &Invocation,
    result: ConnectionAction,
    success: &str,
    disconnected_id: Option<Uuid>,
    service: Service,
) -> Said {
    let outcome = result.outcome;
    let request_id = result.request_id.clone();
    if publish_and_ack(&invocation.path, result, success, disconnected_id).is_ok() {
        let done = if success == "disconnected" {
            "Disconnected"
        } else {
            "Connected"
        };
        return Ok(Some(format!(
            "{done}. In Kareero, open Settings, then Connections, and choose Refresh status."
        )));
    }
    let review = |lead: &str, id: &str| {
        format!(
            "{lead} Review the connections in Settings, Connections, then run: {}",
            invocation.acknowledge_command(id)
        )
    };
    if outcome == "busy" {
        return Err(match invocation.marked() {
            Some(id) => format!(
                "Another connection change is open or waits for your review. Finish it in Kareero under Settings, Connections. If none is open, review the connections, then run: {}",
                invocation.acknowledge_command(&id)
            ),
            None => "Another connection change is open. Finish it, then run this command again."
                .to_owned(),
        });
    }
    if let Some(sentence) = clear_failure(outcome, service) {
        let input = ReadInput {
            request_id: Some(request_id.clone()),
        };
        let cleared = actions::acknowledge_action(&invocation.path, input)
            .is_ok_and(|status| status.state == "none");
        return Err(if cleared {
            sentence
        } else {
            review(&sentence, &request_id)
        });
    }
    let lead = if outcome == "connection_changed" {
        "The connection changed since you read its ID and generation."
    } else {
        "Kareero could not find out why this failed."
    };
    Err(if invocation.marked().as_deref() == Some(&request_id) {
        review(lead, &request_id)
    } else {
        format!("{lead} Nothing was saved. Run the command again.")
    })
}

fn publish_and_ack(
    path: &std::path::Path,
    result: ConnectionAction,
    success: &str,
    disconnected_id: Option<Uuid>,
) -> Result<(), ()> {
    let encoded = serde_json::to_string(&result).map_err(|_| ())?;
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{encoded}").map_err(|_| ())?;
    stdout.flush().map_err(|_| ())?;
    if result.outcome != success {
        return Err(());
    }
    let inventory = ProviderStore::read_snapshot(path).map_err(|_| ())?;
    let matches_inventory = match success {
        "configured" | "connected" => result.connection.as_ref().is_some_and(|expected| {
            inventory.iter().any(|row| {
                row.id == expected.id
                    && row.generation == expected.generation
                    && row.kind == expected.kind
                    && row.model == expected.model
                    && row.endpoint == expected.endpoint
                    && row.account_label == expected.account_label
            })
        }),
        "disconnected" => {
            disconnected_id.is_some_and(|id| !inventory.iter().any(|row| row.id == id))
        }
        _ => false,
    };
    if !matches_inventory {
        return Err(());
    }
    let status = actions::acknowledge_action(
        path,
        ReadInput {
            request_id: Some(result.request_id),
        },
    )
    .map_err(|_| ())?;
    if status.state != "none" {
        return Err(());
    }
    Ok(())
}

/// The kind of a saved connection, which decides what a disconnection removes.
fn saved_kind(path: &Path, id: Uuid) -> Result<ConnectionKind, String> {
    let rows = ProviderStore::read_snapshot(path).map_err(|_| UNREADABLE_CATALOG.to_owned())?;
    match rows.iter().find(|row| row.id == id) {
        Some(row) if row.kind == "gmailSend" => Ok(ConnectionKind::Gmail),
        Some(_) => Ok(ConnectionKind::Provider),
        None => {
            Err("Kareero has no saved connection with that ID. Nothing was changed.".to_owned())
        }
    }
}

/// Ask without echo. No secret comes from an argument, a variable or a pipe.
fn hidden_prompt(purpose: SecretPurpose) -> EnteredSecret {
    let prompt = match purpose {
        SecretPurpose::OpenAiApiKey => "OpenAI API key (input hidden): ",
        SecretPurpose::GoogleClientSecret => {
            "Google client secret (input hidden, press Enter if you have none): "
        }
    };
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(|_| ConnectFailure::EntryUnavailable)
}

/// Ctrl+C, listened to only from the first time this is awaited.
async fn interrupted() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn not_started(code: &str, unusable: &str) -> String {
    if code == "invalid_input" {
        unusable.to_owned()
    } else {
        UNREADABLE_STATE.to_owned()
    }
}

async fn run(program: String, args: Vec<OsString>) -> Said {
    let Some(command) = Command::parse(args) else {
        return Err(USAGE.to_owned());
    };
    let given = command.get("--store").map(PathBuf::from);
    let path = match &given {
        Some(path) => path.clone(),
        None => app_catalog(dirs::data_local_dir().ok_or_else(|| {
            "Kareero could not find your data folder. Give its catalog with --store. Nothing was saved."
                .to_owned()
        })?),
    };
    usable_catalog(&path)?;
    let invocation = Invocation {
        program,
        given_store: given.map(|store| store.to_string_lossy().into_owned()),
        path: path.clone(),
    };
    let request_id = Uuid::new_v4().to_string();
    match command.name.as_str() {
        "status" => {
            let status = actions::read_action(&path, ReadInput { request_id: None })
                .map_err(|_| UNREADABLE_STATE.to_owned())?;
            println!(
                "{}",
                serde_json::to_string(&status).map_err(|_| UNREADABLE_STATE.to_owned())?
            );
            Ok(None)
        }
        "acknowledge" => {
            let input = ReadInput {
                request_id: Some(command.text("--request-id")),
            };
            let status = actions::acknowledge_action(&path, input)
                .map_err(|code| not_started(code, BAD_ID))?;
            println!(
                "{}",
                serde_json::to_string(&status).map_err(|_| UNREADABLE_STATE.to_owned())?
            );
            if status.state == "none" {
                Ok(None)
            } else {
                Err("Kareero did not clear that request. Finish any open change, then run status to see the marked ID.".to_owned())
            }
        }
        "disconnect" => {
            let id = Uuid::parse_str(&command.text("--id")).map_err(|_| BAD_ID.to_owned())?;
            let input = DisconnectInput {
                request_id,
                id: command.text("--id"),
                generation: command.text("--generation"),
                kind: saved_kind(&path, id)?,
            };
            let service = match input.kind {
                ConnectionKind::Gmail => Service::Gmail,
                ConnectionKind::Provider => Service::OpenAi,
            };
            let result = actions::disconnect(path, input)
                .await
                .map_err(|code| not_started(code, BAD_ID))?;
            conclude(&invocation, result, "disconnected", Some(id), service)
        }
        "add-openai" => {
            let input = ConfigureInput {
                request_id,
                route: ConfigureRoute::ApiKey {
                    model: command.text("--model"),
                },
            };
            let result = actions::configure(path, input, hidden_prompt)
                .await
                .map_err(|code| {
                    not_started(code, "That model name cannot be used. Copy the model's identifier and run the command again. Nothing was saved.")
                })?;
            conclude(&invocation, result, "configured", None, Service::OpenAi)
        }
        _ => {
            let input = ConnectGmailInput {
                request_id,
                client_id: command.text("--client-id"),
                use_native_client_secret: true,
            };
            let result =
                actions::connect_gmail_from_terminal(path, input, hidden_prompt, interrupted())
                    .await
                    .map_err(|code| {
                        not_started(code, "That is not a Google client ID. A client ID ends in .apps.googleusercontent.com. Copy it again and run the command again. Nothing was saved.")
                    })?;
            conclude(&invocation, result, "connected", None, Service::Gmail)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_connections::gmail::GmailAccount;
    use provider_connections::vault::SecretRef;

    /// The library admits one change at a time in a process.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn words(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn profile() -> (tempfile::TempDir, Invocation) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CATALOG);
        let invocation = Invocation {
            program: "kareero-connection-secret".into(),
            given_store: None,
            path,
        };
        (folder, invocation)
    }

    async fn local(path: &Path) -> ConnectionAction {
        let input = ConfigureInput {
            request_id: Uuid::new_v4().to_string(),
            route: ConfigureRoute::LocalServer {
                port: 4321,
                model: "fixture".into(),
            },
        };
        actions::configure(path.to_owned(), input, |_| unreachable!())
            .await
            .unwrap()
    }

    fn marked(path: &Path) -> Option<String> {
        actions::read_action(path, ReadInput { request_id: None })
            .unwrap()
            .request_id
    }

    #[test]
    fn the_usual_catalog_is_in_the_folder_of_the_app_identifier() {
        let app: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tauri.conf.json")).unwrap();
        assert_eq!(app["identifier"], APP_IDENTIFIER);
        assert_eq!(
            app_catalog(PathBuf::from("data")),
            Path::new("data").join(APP_IDENTIFIER).join(CATALOG)
        );
    }

    #[test]
    fn options_are_named_once_and_the_store_may_be_left_out() {
        let parsed = Command::parse(words(&["add-openai", "--model", "fixture"])).unwrap();
        assert_eq!(parsed.text("--model"), "fixture");
        assert!(parsed.get("--store").is_none());
        assert!(
            Command::parse(words(&[
                "connect-gmail",
                "--store",
                "x",
                "--client-id",
                "y"
            ]))
            .is_some()
        );
        assert!(Command::parse(words(&["status"])).is_some());
        for refused in [
            &["add-openai"][..],
            &["add-openai", "--model"],
            &["add-openai", "--model", "a", "--model", "b"],
            &["add-openai", "--model", "a", "--key", "b"],
            &["status", "--id", "a"],
            &["unknown"],
            &[],
        ] {
            assert!(Command::parse(words(refused)).is_none(), "{refused:?}");
        }
    }

    #[tokio::test]
    async fn another_folder_or_file_name_is_refused_and_nothing_is_created() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("absent").join(CATALOG);
        let other = folder.path().join("connections.sqlite3");
        for (store, start) in [
            (missing.as_path(), "Kareero has no data folder at "),
            (other.as_path(), "The store must be the file "),
            (Path::new(CATALOG), "The store must be the file "),
        ] {
            let args = vec![
                "add-openai".into(),
                "--model".into(),
                "fixture".into(),
                "--store".into(),
                store.into(),
            ];
            // A refused store ends before anything could be asked.
            let said = run("helper".into(), args).await.unwrap_err();
            assert!(said.starts_with(start), "{said}");
            assert!(said.ends_with("Nothing was saved."), "{said}");
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
        assert!(usable_catalog(&folder.path().join(CATALOG)).is_ok());
    }

    #[tokio::test]
    async fn only_expected_success_with_matching_inventory_clears_marker() {
        let _gate = ONE_AT_A_TIME.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.sqlite3");
        let request_id = Uuid::new_v4().to_string();
        let input = ConfigureInput {
            request_id: request_id.clone(),
            route: ConfigureRoute::LocalServer {
                port: 4321,
                model: "fixture".into(),
            },
        };
        let result = actions::configure(path.clone(), input, |_| unreachable!())
            .await
            .unwrap();
        let mut uncertain = result.clone();
        uncertain.outcome = "unavailable";
        uncertain.connection = None;
        assert!(publish_and_ack(&path, uncertain, "configured", None).is_err());
        assert_eq!(
            actions::read_action(&path, ReadInput { request_id: None })
                .unwrap()
                .state,
            "settled"
        );
        let mut mismatched = result.clone();
        mismatched.connection.as_mut().unwrap().model = Some("other".into());
        assert!(publish_and_ack(&path, mismatched, "configured", None).is_err());
        assert_eq!(
            actions::read_action(&path, ReadInput { request_id: None })
                .unwrap()
                .state,
            "settled"
        );
        assert!(publish_and_ack(&path, result, "configured", None).is_ok());
        assert_eq!(
            actions::read_action(&path, ReadInput { request_id: None })
                .unwrap()
                .state,
            "none"
        );
    }

    #[tokio::test]
    async fn a_clear_failure_is_cleared_and_an_unclear_one_prints_the_marked_id() {
        let _gate = ONE_AT_A_TIME.lock().await;
        let (_folder, invocation) = profile();
        let path = invocation.path.as_path();
        let fail = |mut result: ConnectionAction, outcome| {
            result.outcome = outcome;
            result.connection = None;
            conclude(&invocation, result, "configured", None, Service::OpenAi)
        };
        let said = fail(local(path).await, "not_stored").unwrap_err();
        assert!(said.starts_with("Kareero could not confirm"), "{said}");
        assert!(!said.contains("acknowledge"), "{said}");
        assert_eq!(marked(path), None);

        let next = local(path).await;
        assert_eq!(next.outcome, "configured");
        let id = next.request_id.clone();
        let said = fail(next, "unavailable").unwrap_err();
        assert_eq!(marked(path).as_deref(), Some(id.as_str()));
        let command = format!("kareero-connection-secret acknowledge --request-id {id}");
        assert!(said.ends_with(&command), "{said}");

        let busy = local(path).await;
        assert_eq!(busy.outcome, "busy");
        let said = fail(busy, "busy").unwrap_err();
        assert!(said.ends_with(&command), "{said}");

        // A request which ended before it was recorded has nothing to clear.
        let (_other, unmarked) = profile();
        let result = ConnectionAction {
            request_id: Uuid::new_v4().to_string(),
            outcome: "unavailable",
            connection: None,
        };
        let said = conclude(&unmarked, result, "configured", None, Service::OpenAi).unwrap_err();
        assert!(
            said.ends_with("Nothing was saved. Run the command again."),
            "{said}"
        );
    }

    #[test]
    fn a_printed_command_names_the_program_and_store_as_they_were_given() {
        let invocation = Invocation {
            program: "/opt/Some App/helper".into(),
            given_store: Some("/a folder/it's here".into()),
            path: PathBuf::new(),
        };
        assert_eq!(
            invocation.acknowledge_command("synthetic-id"),
            r"'/opt/Some App/helper' acknowledge --store '/a folder/it'\''s here' --request-id synthetic-id"
        );
    }

    #[test]
    fn a_disconnection_takes_its_kind_from_the_saved_list() {
        let (_folder, invocation) = profile();
        let account = GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "synthetic-subject".into(),
            label: "person@example.invalid".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        };
        ProviderStore::open(&invocation.path)
            .unwrap()
            .save_gmail(&account, None)
            .unwrap();
        assert!(matches!(
            saved_kind(&invocation.path, account.id),
            Ok(ConnectionKind::Gmail)
        ));
        assert!(saved_kind(&invocation.path, Uuid::new_v4()).is_err());
    }
}
