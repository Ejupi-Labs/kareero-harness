//! Reopen the exact personal receipt in a process with no live review or source.
use super::{
    ApplicantPurpose, Caller, CampaignError, Entries, FirstApplicantAuthority, SavedGoalFeature,
    Uuid, Value, assess_request, check_request, json, local_letter_test_owner, personal_request,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, stdin};

const MAX_HANDOFF_BYTES: usize = 8 * 1024;
const READ_COMPLETE: &str = "PROTECTED_ASSESSMENT_COLD_REPLAY_CONFIRMED";
const CAMPAIGN_FILE: &str = "campaigns.sqlite3";
const POLICY_FILE: &str = "applicant-enrollment/employer-exclusions.owner";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Handoff {
    goal: Uuid,
    other_goal: Uuid,
    original: Value,
    receipt: [u8; 32],
    history: [u8; 32],
}

fn digest(value: &Value) -> [u8; 32] {
    let bytes = serde_json::to_vec(value).expect("encode the typed cold observation");
    Sha256::digest(bytes).into()
}

fn history_request() -> Value {
    json!({"action":"history","continuation":null})
}

#[test]
#[ignore = "launched from the protected employer discovery fixture using a private handoff"]
fn reopen_the_exact_protected_assessment_without_live_employer_owners() {
    let (profile, config) = local_letter_test_owner::isolated_location()
        .expect("cold replay requires a marked disposable account");
    assert!(
        std::fs::symlink_metadata(profile.join(CAMPAIGN_FILE))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    );
    assert!(
        std::fs::symlink_metadata(config.join(POLICY_FILE))
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    );

    let mut bytes = Vec::new();
    stdin()
        .lock()
        .take(MAX_HANDOFF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .expect("read the private cold handoff");
    assert!(!bytes.is_empty() && bytes.len() <= MAX_HANDOFF_BYTES);
    let Handoff {
        goal,
        other_goal,
        original,
        receipt,
        history,
    } = serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("the cold handoff was invalid"));
    assert!(!goal.is_nil() && !other_goal.is_nil() && goal != other_goal);

    let issuer = FirstApplicantAuthority::new(config);
    let entries = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile,
    };
    let feature = SavedGoalFeature::VerifiedOpenings;
    let open = |goal| {
        let parent = entries
            .begin_open()
            .expect("start a fresh saved goal visit");
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
            .expect("open the original goal under the enrolled person");
        entries
            .change_feature(&caller, parent, feature, false, &issuer)
            .expect("enter verified openings under the enrolled person")
    };
    let personal = |child, request| personal_request(&entries, &caller, &issuer, child, request);
    let child = open(goal);
    let earlier = personal(child, history_request()).expect("read the original assessment history");
    assert!(earlier["rows"].as_array().is_some_and(|rows| {
        rows.len() == 2 && rows.iter().filter(|row| row["request"] == original).count() == 1
    }));
    assert!(earlier["next"].is_null() && digest(&earlier) == history);
    let checked = personal(child, check_request(&original)).expect("check the exact cold receipt");
    assert!(digest(&checked) == receipt && checked["decision"]["request"] == original);

    let stale_reference = original["review"]["reference"]
        .as_str()
        .expect("retained opening reference");
    entries
        .with_feature_purpose_for(
            &caller,
            child,
            feature,
            ApplicantPurpose::EmployerDiscovery,
            &issuer,
            |held| {
                assert!(held.with_employer_decisions(|_| Ok(())).is_err());
                for request in [
                    json!({"action":"search","terms":"rail engineer","continuation":null}),
                    json!({"action":"preview","reference":stale_reference}),
                ] {
                    assert!(
                        crate::campaign::ComputedPublicRead::compute_json(held, request).is_err()
                    );
                }
                Ok(())
            },
        )
        .expect("admit the discovery purpose before withholding its unavailable data");

    let replayed =
        personal(child, assess_request(&original)).expect("replay the exact cold receipt");
    assert!(digest(&replayed) == receipt);
    let mut changed = original.clone();
    let conflicting_digest = if original["reviewDigest"] == json!("ab".repeat(32)) {
        "cd"
    } else {
        "ab"
    };
    changed["reviewDigest"] = json!(conflicting_digest.repeat(32));
    assert!(matches!(
        personal(child, assess_request(&changed)),
        Err(CampaignError::RequestConflict)
    ));
    assert!(matches!(
        personal(child, check_request(&changed)),
        Err(CampaignError::RequestConflict)
    ));
    let after = personal(child, history_request())
        .expect("read history after exact and conflicting replay");
    assert!(digest(&after) == history);

    let other = open(other_goal);
    assert!(matches!(
        personal(other, check_request(&original)),
        Ok(Value::Null)
    ));
    assert!(matches!(
        personal(other, assess_request(&original)),
        Err(CampaignError::StaleRevision)
    ));
    let other_history =
        personal(other, history_request()).expect("read the separate destination history");
    assert!(
        other_history["rows"].as_array().is_some_and(Vec::is_empty)
            && other_history["next"].is_null()
    );
    println!("{READ_COMPLETE}");
}
