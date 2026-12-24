//! All platforms validate the same IPC input before deciding whether the original reader is available.
use crate::vacancy_assessment::matching::{FactRef, MatchingPlan};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Continuation {
    pub(super) offset: usize,
    pub(super) seal: String,
}

#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "Only the supported reader and portable projection tests inspect this query"
    )
)]
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Search {
    pub(super) terms: String,
    pub(super) continuation: Option<Continuation>,
}

#[cfg_attr(
    not(any(test, target_os = "linux")),
    expect(
        dead_code,
        reason = "Only the supported reader and portable projection tests inspect this query"
    )
)]
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Preview {
    pub(super) reference: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CompletenessConfirmation {
    pub(super) criterion: String,
    pub(super) selected_facts: Vec<FactRef>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewInput {
    pub(super) version: u8,
    pub(super) operation_id: Uuid,
    pub(super) context_id: Uuid,
    pub(super) context_revision: i64,
    pub(super) reference: String,
    pub(super) completeness: Vec<CompletenessConfirmation>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AssessInput {
    pub(super) review: ReviewInput,
    pub(super) review_digest: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryCursor {
    pub(super) after: Uuid,
    pub(super) seal: String,
}

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Platforms without the original Campaign reader reject all four typed requests"
    )
)]
#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Read {
    Search(Search),
    Preview(Preview),
    Check { original: AssessInput },
    History { continuation: Option<HistoryCursor> },
}

/// Personal decisions have a separate child-scoped command. None of these
/// requests can supply an actor, applicant, goal, storage path or grant.
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Other platforms refuse the typed personal request"
    )
)]
#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Personal {
    Facts {
        reference: String,
    },
    Review {
        reference: String,
        criteria: MatchingPlan,
        completeness: Vec<CompletenessConfirmation>,
    },
    Retire {
        original: AssessInput,
    },
    Assess {
        original: AssessInput,
    },
    Check {
        original: AssessInput,
    },
    History {
        continuation: Option<HistoryCursor>,
    },
}

#[cfg(test)]
mod tests {
    use crate::campaign::GoalCampaignSearch;
    use serde_json::{Value, json};
    use uuid::Uuid;

    #[test]
    fn current_opening_search_and_preview_accept_only_the_typed_child_and_the_passive_query() {
        let child = Uuid::new_v4();
        let base = json!({"action":"current_verified_opening","entry":child,
            "request":{"action":"search","terms":"engineer","continuation":null}});
        assert!(serde_json::from_value::<GoalCampaignSearch>(base.clone()).is_ok());
        let mut preview = base.clone();
        preview["request"] = json!({"action":"preview","reference":"ab".repeat(32)});
        assert!(serde_json::from_value::<GoalCampaignSearch>(preview).is_ok());
        for key in [
            "goalId",
            "applicantId",
            "originGoalLabel",
            "parent",
            "feature",
        ] {
            let mut caller_owned = base.clone();
            caller_owned[key] = Value::String(child.to_string());
            assert!(serde_json::from_value::<GoalCampaignSearch>(caller_owned).is_err());
            let mut query_owned = base.clone();
            query_owned["request"][key] = Value::String(child.to_string());
            assert!(serde_json::from_value::<GoalCampaignSearch>(query_owned).is_err());
        }
    }

    #[test]
    fn personal_actions_have_a_distinct_child_scoped_wire() {
        let entry = Uuid::new_v4();
        let reference = "ab".repeat(32);
        let original = json!({"review":{"version":1,"operationId":Uuid::new_v4(),
            "contextId":Uuid::new_v4(),"contextRevision":1,"reference":reference,"completeness":[]},
            "reviewDigest":"cd".repeat(32)});
        let criteria = json!({"criteria":[{"key":"role","label":"Position","mode":"required",
            "rule":{"kind":"metadata","field":"title","accepted":"Engineer",
                "values":{"kind":"choice","terms":["Engineer"],"alternativeSeparator":null}}}],
            "selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":[],
                "obligationMarkers":["Required"],"contextSentences":[],"noRequirementsSentences":[]}});
        let requests = [
            json!({"action":"facts","reference":reference}),
            json!({"action":"review","reference":reference,"criteria":criteria,"completeness":[]}),
            json!({"action":"retire","original":original}),
            json!({"action":"assess","original":original}),
            json!({"action":"check","original":original}),
            json!({"action":"history","continuation":null}),
        ];
        for request in requests {
            let base =
                json!({"action":"personal_opening_assessment","entry":entry,"request":request});
            assert!(
                serde_json::from_value::<GoalCampaignSearch>(base.clone()).is_ok(),
                "{}",
                request["action"]
            );
            let mut passive = base.clone();
            passive["action"] = json!("current_verified_opening");
            if !matches!(request["action"].as_str(), Some("check" | "history")) {
                assert!(serde_json::from_value::<GoalCampaignSearch>(passive).is_err());
            }
            for key in [
                "goalId",
                "applicantId",
                "actor",
                "profile",
                "parent",
                "window",
                "grant",
            ] {
                let mut caller_owned = base.clone();
                caller_owned[key] = json!(entry);
                assert!(serde_json::from_value::<GoalCampaignSearch>(caller_owned).is_err());
                let mut query_owned = base.clone();
                query_owned["request"][key] = json!(entry);
                assert!(serde_json::from_value::<GoalCampaignSearch>(query_owned).is_err());
            }
        }
        let unrelated = json!({"action":"personal_opening_assessment","entry":entry,
            "request":{"action":"search","terms":"Engineer","continuation":null}});
        assert!(serde_json::from_value::<GoalCampaignSearch>(unrelated).is_err());
    }
}
