//! Interactive native setup, for systems without a protected GUI entry.
//! The key is read from the controlling terminal without echo, never argv.
use std::{path::PathBuf, process::ExitCode};

use provider_connections::{
    config::{ProviderConnection, ProviderRoute, ProviderStore},
    vault::{SecretRef, SystemVault, Vault},
};
use uuid::Uuid;
use zeroize::Zeroizing;

fn main() -> ExitCode {
    if run().is_ok() {
        ExitCode::SUCCESS
    } else {
        eprintln!("Unable to configure the connection. No secret was printed.");
        ExitCode::FAILURE
    }
}

fn run() -> Result<(), ()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 7
        && args[0] == "disconnect"
        && args[1] == "--store"
        && args[3] == "--id"
        && args[5] == "--generation"
    {
        let id = Uuid::parse_str(args[4].to_str().ok_or(())?).map_err(|_| ())?;
        let generation = Uuid::parse_str(args[6].to_str().ok_or(())?).map_err(|_| ())?;
        let mut store = ProviderStore::open(&PathBuf::from(&args[2])).map_err(|_| ())?;
        store
            .disconnect_provider(id, generation, &SystemVault::default())
            .map_err(|_| ())?;
        println!("Disconnected");
        return Ok(());
    }
    if args.len() != 5 || args[0] != "add-openai" || args[1] != "--store" || args[3] != "--model" {
        eprintln!(
            "Usage: kareero-connection-secret add-openai --store ABSOLUTE_PATH --model MODEL_ID"
        );
        eprintln!(
            "       kareero-connection-secret disconnect --store ABSOLUTE_PATH --id ID --generation GENERATION"
        );
        return Err(());
    }
    let path = PathBuf::from(&args[2]);
    let model = args[4].to_str().ok_or(())?.to_owned();
    let reference = SecretRef::fresh();
    let connection = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::OpenAiApi {
            model,
            credential_ref: reference.id(),
        },
    };
    connection.validate().map_err(|_| ())?;
    let mut store = ProviderStore::open(&path).map_err(|_| ())?;
    let vault = SystemVault::default();
    let key = Zeroizing::new(
        rpassword::prompt_password("OpenAI API key (input hidden): ").map_err(|_| ())?,
    );
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(());
    }
    vault.put(&reference, key.as_bytes()).map_err(|_| ())?;
    if store.save(&connection, None).is_err() {
        vault.remove(&reference).map_err(|_| ())?;
        return Err(());
    }
    // Both values are opaque, non-secret connection identifiers.
    println!(
        "{}",
        serde_json::json!({"id":connection.id,"generation":connection.generation})
    );
    Ok(())
}
