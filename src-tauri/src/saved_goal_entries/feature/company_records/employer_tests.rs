//! Exercise the real registered command with an enrolled account and two
//! identically named employers. Only the local application runtime is a mock.
use super::super::employer_decisions::visit_employer_decisions;
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::follow::SourceCheckResponse;
use serde_json::{Value, json};
use tauri::{
    WebviewUrl, WebviewWindowBuilder,
    ipc::{CallbackFn, InvokeBody},
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};

impl Entries {
    pub(crate) fn prove_original_employer_choice(
        profile: &std::path::Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        private_reason: &str,
        unchanged: impl Fn(),
    ) {
        let entries = Arc::new(Self::default());
        let app = mock_builder()
            .manage(Arc::clone(&entries))
            .invoke_handler(tauri::generate_handler![
                read_followed_companies_shelf,
                visit_employer_decisions
            ])
            .build(tauri::generate_context!())
            .unwrap();
        let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
            .build()
            .unwrap();
        let caller = Caller::from_window(&main).unwrap();
        assert_eq!(caller.profile, profile);
        let enter = || {
            let parent = entries.begin_open().unwrap();
            entries
                .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
                .unwrap();
            parent
        };
        let request = |command: &str, input: Value| {
            let reply = get_ipc_response(
                &main,
                InvokeRequest {
                    cmd: command.into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: "tauri://localhost".parse().unwrap(),
                    body: InvokeBody::Json(json!({"input":input})),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.into(),
                },
            );
            let value = reply
                .map(|ok| ok.deserialize::<Value>().unwrap())
                .unwrap_or(Value::Null);
            assert!(!value.to_string().contains(private_reason));
            value
        };
        let visit = |input| request("visit_employer_decisions", input);
        let history = |entry: Uuid| visit(json!({"entry":entry,"action":"shelf","after":null}));
        let parent = enter();
        let initial = history(parent);
        assert_eq!(initial["status"], "available");
        assert_eq!(initial["decisions"], json!([]));
        assert_eq!(initial["originals"], json!([]));
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .unwrap();
        let companies = request("read_followed_companies_shelf", json!({"entry":entry}));
        let rows = companies["companies"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let choose = |domain| {
            let row = rows
                .iter()
                .find(|row| row["officialDomain"] == domain)
                .unwrap();
            let company = Uuid::parse_str(row["company"].as_str().unwrap()).unwrap();
            let key = entries
                .select_company_detail(&caller, Selected { entry, company })
                .unwrap();
            let detail = entries.read_current_company(&main, key).unwrap();
            assert_eq!(detail.evidence, key.evidence);
            key
        };
        let first = choose("alder.example");
        let review = |evidence: Uuid| {
            visit(json!({"action":"review-exclusion","entry":entry,"evidence":evidence}))
        };
        let confirm = |review: &Value, scope: &str| {
            visit(json!({"action":"confirm-exclusion","entry":entry,"review":review,"scope":scope}))
        };
        let old = review(first.evidence);
        assert_eq!(old["status"], "ready");
        assert_eq!(old["employer"]["officialDomain"], "alder.example");
        assert_eq!(old["owner"], initial["owner"]);
        let namesake = choose("other-alder.example");
        assert_ne!(namesake.company, first.company);
        assert_ne!(confirm(&old["review"], "this-goal")["status"], "excluded");
        assert_ne!(review(first.evidence)["status"], "ready");
        let key = choose("alder.example");
        let identified = visit(json!({"entry":entry,"action":"identify","evidence":key.evidence}));
        assert_eq!(identified["status"], "verified");
        assert_eq!(identified["employer"], old["employer"]);
        let abandoned = review(key.evidence);
        assert_eq!(abandoned["status"], "ready");
        visit(json!({"action":"leave-exclusion","entry":entry,"review":abandoned["review"]}));
        assert_ne!(
            confirm(&abandoned["review"], "all-goals")["status"],
            "excluded"
        );
        let one = review(key.evidence);
        assert_eq!(one["status"], "ready");
        assert_ne!(one["review"], one["original"]);
        assert_ne!(confirm(&one["original"], "this-goal")["status"], "excluded");
        unchanged();
        let result = confirm(&one["review"], "this-goal");
        assert_eq!(result["status"], "excluded");
        assert_eq!(result["decision"]["scope"], "this-goal");
        assert_eq!(result["decision"]["employer"], old["employer"]);
        assert_ne!(confirm(&one["review"], "all-goals")["status"], "excluded");
        let check = |entry: Uuid, original: &Value| {
            visit(json!({"entry":entry,"action":"check","original":original}))
        };
        assert_eq!(check(entry, &one["original"]), result);
        let all = review(key.evidence);
        assert_eq!(all["status"], "ready");
        let wide = confirm(&all["review"], "all-goals");
        assert_eq!(wide["status"], "excluded");
        assert_eq!(wide["decision"]["scope"], "all-goals");
        let pending = entries.begin_official_check(&main, key).unwrap();
        entries
            .finish_official_check(&main, pending, SourceCheckResponse::WrongPublisher)
            .unwrap();
        let withdrawn = choose("alder.example");
        assert_ne!(review(withdrawn.evidence)["status"], "ready");

        // A fresh Direct entry must recover the original from storage, even
        // after withdrawal. None of the previous view's handles remain valid.
        let returned = enter();
        assert_ne!(check(returned, &one["original"])["status"], "excluded");
        let page = history(returned);
        assert_eq!(page["status"], "available");
        assert_eq!(page["decisions"].as_array().unwrap().len(), 2);
        let originals = page["originals"].as_array().unwrap();
        assert_eq!(originals.len(), 2);
        let original = originals
            .iter()
            .find(|op| op["scope"] == "this-goal")
            .unwrap();
        let receipt = check(returned, &original["selector"]);
        assert_eq!(receipt["status"], "excluded");
        assert_eq!(receipt["decision"], result["decision"]);
        let row = page["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["scope"] == "this-goal")
            .unwrap();
        assert_eq!(row["employer"], old["employer"]);
        let undo = visit(
            json!({"entry":returned,"action":"review-reinstatement","decision":row["selector"]}),
        );
        assert_eq!(undo["status"], "ready");
        assert_eq!(undo["remaining"], json!(["all-goals"]));
        let reinstate = || {
            visit(
                json!({"entry":returned,"action":"confirm-reinstatement","review":undo["review"]}),
            )
        };
        let closed = reinstate();
        assert_eq!(closed["status"], "reinstated");
        assert_eq!(closed["decision"]["state"], "closed");
        assert_eq!(closed["applicableCoverage"], json!(["all-goals"]));
        assert_ne!(reinstate()["status"], "reinstated");
        let final_page = history(enter());
        assert_eq!(final_page["originals"].as_array().unwrap().len(), 3);
        let rows = final_page["decisions"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .any(|row| row["state"] == "active" && row["scope"] == "all-goals")
        );
        assert!(rows.iter().any(|row| row["state"] == "closed"
            && row["scope"] == "this-goal"
            && row.get("selector").is_none()));
    }
}
