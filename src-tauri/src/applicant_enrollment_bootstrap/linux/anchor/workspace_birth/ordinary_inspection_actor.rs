//! The disposable native observer uses the same request owner as the commands.
use super::ordinary::require_disposable_publication_account;
use crate::{
    campaign_materials_commands::inspection::{Offers, inspect_request},
    saved_cv_inspection::contract::sha256,
    saved_goal_entries::{Caller, Entries},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::Arc,
};
use uuid::Uuid;

fn pause(point: &str, binding: Option<&Value>) {
    let digest = binding
        .map(|value| {
            let binding: crate::saved_cv_inspection::contract::SavedBinding =
                serde_json::from_value(value.clone()).unwrap();
            sha256(&serde_json::to_vec(&binding).unwrap())
        })
        .unwrap_or_else(|| "-".to_owned());
    let mut output = io::stdout().lock();
    writeln!(output, "INSPECTION {point} {digest}").unwrap();
    output.flush().unwrap();
    drop(output);
    let mut reply = String::new();
    io::stdin().lock().take(18).read_line(&mut reply).unwrap();
    assert_eq!(reply, "continue\n");
    require_disposable_publication_account().unwrap();
}

fn request(
    root: &Path,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    setup: bool,
    input: Value,
    expected: &str,
) -> Value {
    let reply = tauri::async_runtime::block_on(inspect_request(
        root.to_path_buf(),
        "main",
        entries,
        offers,
        setup,
        &input,
    ));
    let value = serde_json::to_value(reply).unwrap();
    assert_eq!(value["state"], expected);
    value
}

#[test]
#[ignore = "requires the independently admitted disposable ordinary publication account"]
fn inspection_actor() {
    require_disposable_publication_account().unwrap();
    pause("ready", None);
    let root = dirs::data_local_dir()
        .unwrap()
        .join("com.ejupilabs.kareero");
    let receipts: Vec<Value> =
        serde_json::from_reader(std::fs::File::open(root.join("test-receipts.json")).unwrap())
            .unwrap();
    assert_eq!(receipts.len(), 4);
    let goal = receipts[2]["binding"]["scope"]["context"]["selection"]["goalId"]
        .as_str()
        .unwrap();
    let goal_id = Uuid::parse_str(goal).unwrap();
    let entries = Arc::new(Entries::default());
    let offers = Arc::new(Offers::default());
    let caller = Caller {
        window: "main".into(),
        profile: root.clone(),
    };
    let open = || {
        entries
            .accept_goal(&caller, entries.begin_open().unwrap(), goal_id)
            .unwrap();
    };
    open();
    let history = |index: usize| {
        json!({"kind":"history", "goalId":goal,
        "operation": receipts[index]["revision"], "document": receipts[index]["document"]})
    };
    let selected = json!({"kind":"draft_receipt", "goalId":goal, "receipt":receipts[2]});
    let check = |reference: Value, expected: &str| {
        request(&root, &entries, &offers, false, reference, expected)
    };
    let setup = |action: &str, reference: &Value, id: Option<&Value>, expected: &str| {
        let mut input = json!({"action":action, "reference":reference});
        if let Some(id) = id {
            input["confirmationId"] = id.clone();
        }
        request(&root, &entries, &offers, true, input, expected)
    };
    let action = std::env::var("KAREERO_INSPECTION_CASE").unwrap();
    if action == "cold" {
        for (index, point) in [(2, "selected"), (0, "peer"), (1, "different")] {
            let reply = check(history(index), "uninspected");
            pause(point, Some(&reply["binding"]));
        }
        check(history(3), "unconfirmed");
        pause("ordinary", None);
        setup("prepare", &history(2), None, "unconfirmed");
        pause("settled-preparation-refused", None);
    } else {
        assert!(matches!(action.as_str(), "campaign" | "panta"));
        let reply = check(selected.clone(), "setup_available");
        pause("initial", Some(&reply["binding"]));
        check(history(3), "unconfirmed");
        pause("ordinary", None);
        let prepare = |point: &str| {
            let reply = setup("prepare", &selected, None, "prepared");
            pause(point, Some(&reply["binding"]));
            reply["confirmationId"].clone()
        };
        let first = prepare("prepare-cancel");
        setup("cancel", &selected, Some(&first), "cancelled");
        pause("cancelled", None);
        setup("confirm", &selected, Some(&first), "unconfirmed");
        pause("cancelled-refused", None);
        let second = prepare("prepare-withdraw");
        entries.teardown("main");
        pause("withdrawn", None);
        setup("confirm", &selected, Some(&second), "unconfirmed");
        pause("withdrawn-refused", None);
        open();
        let winner = prepare("prepare-winner");
        let reply = setup("confirm", &selected, Some(&winner), "setup_complete");
        if action == "campaign" {
            drop(reply);
            pause("settled-withheld", None);
        } else {
            pause("confirmed", Some(&reply["binding"]));
            setup("confirm", &selected, Some(&winner), "unconfirmed");
            pause("replay-refused", None);
        }
    }
    entries.teardown("main");
    println!("INSPECTION COMPLETE");
}
