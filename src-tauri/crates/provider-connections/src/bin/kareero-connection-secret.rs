//! Interactive native setup. Secrets are read from the terminal without echo.
use provider_connections::actions::{
    self, ConfigureInput, ConfigureRoute, ConnectionAction, ConnectionKind, DisconnectInput,
    ReadInput,
};
use provider_connections::config::ProviderStore;
use provider_connections::connection_setup::ConnectFailure;
use std::{io::Write, path::PathBuf, process::ExitCode};
use uuid::Uuid;
use zeroize::Zeroizing;

fn main() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return ExitCode::FAILURE,
    };
    if runtime.block_on(run()).is_ok() {
        ExitCode::SUCCESS
    } else {
        eprintln!("Unable to complete the connection operation. No secret was printed.");
        ExitCode::FAILURE
    }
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
        "configured" => result.connection.as_ref().is_some_and(|expected| {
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

async fn run() -> Result<(), ()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 3 && args[0] == "status" && args[1] == "--store" {
        let path = PathBuf::from(&args[2]);
        let status = actions::read_action(&path, ReadInput { request_id: None }).map_err(|_| ())?;
        println!("{}", serde_json::to_string(&status).map_err(|_| ())?);
        return Ok(());
    }
    if args.len() == 5
        && args[0] == "acknowledge"
        && args[1] == "--store"
        && args[3] == "--request-id"
    {
        let path = PathBuf::from(&args[2]);
        let status = actions::acknowledge_action(
            &path,
            ReadInput {
                request_id: Some(args[4].to_str().ok_or(())?.to_owned()),
            },
        )
        .map_err(|_| ())?;
        println!("{}", serde_json::to_string(&status).map_err(|_| ())?);
        return if status.state == "none" {
            Ok(())
        } else {
            Err(())
        };
    }
    if args.len() == 7
        && args[0] == "disconnect"
        && args[1] == "--store"
        && args[3] == "--id"
        && args[5] == "--generation"
    {
        let path = PathBuf::from(&args[2]);
        let input = DisconnectInput {
            request_id: Uuid::new_v4().to_string(),
            id: args[4].to_str().ok_or(())?.to_owned(),
            generation: args[6].to_str().ok_or(())?.to_owned(),
            kind: ConnectionKind::Provider,
        };
        let disconnected_id = Uuid::parse_str(&input.id).map_err(|_| ())?;
        let result = actions::disconnect(path.clone(), input)
            .await
            .map_err(|_| ())?;
        return publish_and_ack(&path, result, "disconnected", Some(disconnected_id));
    }
    if args.len() == 5 && args[0] == "add-openai" && args[1] == "--store" && args[3] == "--model" {
        let path = PathBuf::from(&args[2]);
        let input = ConfigureInput {
            request_id: Uuid::new_v4().to_string(),
            route: ConfigureRoute::ApiKey {
                model: args[4].to_str().ok_or(())?.to_owned(),
            },
        };
        let result = actions::configure(path.clone(), input, |_| {
            rpassword::prompt_password("OpenAI API key (input hidden): ")
                .map(Zeroizing::new)
                .map_err(|_| ConnectFailure::Unavailable)
        })
        .await
        .map_err(|_| ())?;
        return publish_and_ack(&path, result, "configured", None);
    }
    eprintln!("Usage: kareero-connection-secret add-openai --store ABSOLUTE_PATH --model MODEL_ID");
    eprintln!(
        "       kareero-connection-secret disconnect --store ABSOLUTE_PATH --id ID --generation GENERATION"
    );
    eprintln!("       kareero-connection-secret status --store ABSOLUTE_PATH");
    eprintln!("       kareero-connection-secret acknowledge --store ABSOLUTE_PATH --request-id ID");
    eprintln!("Acknowledge an unknown operation only after reviewing the current connections.");
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_expected_success_with_matching_inventory_clears_marker() {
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
}
