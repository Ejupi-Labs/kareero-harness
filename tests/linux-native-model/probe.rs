//! Temporary native runner entry point, installed only in the verification checkout.

use super::{
    LiveOperations, providers::Connections, store::Store, tools, turns, types::RunTurnInput,
};
use crate::{
    goal_store::GoalStore,
    goals::CreateGoalInput,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
};
use listing_inbox::{Inbox, Listing, Outcome, Request};
use provider_connections::config::{ProviderConnection, ProviderRoute, ProviderStore};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io, path::Path};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    title: String,
    listing: Listing,
    origin: String,
    port: u16,
    model: String,
    project: Option<Project>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    contribution: String,
    source: String,
}

fn seed(root: &Path) -> Value {
    assert!(root.is_dir() && root.read_dir().unwrap().next().is_none());
    let fixture: Fixture = serde_json::from_reader(io::stdin()).expect("synthetic fixture");
    let store = GoalStore::new(root);
    let goal = store
        .create_goal(CreateGoalInput {
            id: Uuid::new_v4().to_string(),
            title: fixture.title,
            aim: None,
        })
        .expect("goal saved");
    tools::goal(root, &goal.id).expect("goal readable");

    let digest = fixture.listing.digest().expect("listing digest");
    let operation = Uuid::new_v4().to_string();
    let exchange = Uuid::new_v4().to_string();
    let envelope = json!({
        "kind": "SUBMIT", "version": 1, "operationId": operation,
        "exchangeId": exchange, "payloadSha256": digest, "payload": fixture.listing,
    });
    let inbox = Inbox::new(root);
    let request =
        Request::decode(&serde_json::to_vec(&envelope).unwrap()).expect("listing request");
    let result = inbox.exchange(&fixture.origin, &request);
    assert_eq!(result.outcome, Outcome::Committed);
    assert_eq!(result.operation_id, operation);
    assert_eq!(result.payload_sha256, digest);
    assert_eq!(result.exchange_id, exchange);
    let receipt = result.commit_receipt_id.expect("listing receipt");
    inbox
        .assign(&receipt, &operation, &digest, &goal.id)
        .expect("listing linked");

    let connection = ProviderConnection {
        id: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port: fixture.port,
            model: fixture.model,
        },
    };
    ProviderStore::open(&root.join("provider-connections.sqlite3"))
        .expect("provider catalog")
        .save(&connection, None)
        .expect("connection saved");
    let mut seeded = json!({"goal": goal.id, "listing": [receipt, operation, digest],
                           "connection": connection.id, "generation": connection.generation});
    if let Some(project) = fixture.project {
        let input = normalize(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "project".into(),
            contribution: project.contribution,
            source: project.source,
        })
        .expect("project fixture");
        let ConfirmationResult::Committed {
            receipt,
            current_fact,
        } = ProfileFactStore::new(root)
            .confirm(input)
            .expect("project confirmed")
        else {
            panic!("project confirmation unavailable");
        };
        assert_eq!(receipt.fact_id, current_fact.id);
        assert_eq!(receipt.result_revision, current_fact.revision);
        seeded["fact"] = json!([current_fact.id, current_fact.revision]);
    }
    seeded
}

pub fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, root] if cmd == "seed" => seed(Path::new(root)),
        [cmd, root] if cmd == "run" => {
            let root = Path::new(root);
            let input: RunTurnInput = serde_json::from_reader(io::stdin()).expect("guided input");
            let goal = input.goal_id.clone();
            tools::goal(root, &goal).expect("goal readable");
            let model = Connections::new(root, &goal);
            let live = LiveOperations::default();
            let session = tauri::async_runtime::block_on(turns::run(root, &live, &model, input))
                .expect("native turn settled");
            serde_json::to_value(session).unwrap()
        }
        [cmd, root, goal] if cmd == "read" => {
            let root = Path::new(root);
            let goal = goal.to_str().expect("goal identifier");
            tools::goal(root, goal).expect("goal readable");
            serde_json::to_value(Store::new(root).read(goal).expect("native session read")).unwrap()
        }
        _ => panic!("invalid verification command"),
    };
    println!("{}", result);
}
