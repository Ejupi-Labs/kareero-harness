use serde::{Deserialize, Serialize};

fn required_nullable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
fn optional_nonnull<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

pub const TOOL: &str = "local_listing_fixture_v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FixtureInput {
    pub title: String,
    #[serde(deserialize_with = "required_nullable")]
    pub aim: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_nonnull",
        skip_serializing_if = "Option::is_none"
    )]
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LocationDecision {
    Choice(LocationChoice),
    Required(RequiredLocation),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationChoice {
    NeedsLocation,
    Open,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredLocation {
    pub required: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrepareInput {
    pub preparation_id: String,
    pub goal_id: String,
    pub location_decision: LocationDecision,
}
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum WithdrawInput {
    Review(WithdrawReview),
    Preparation(WithdrawPreparation),
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithdrawReview {
    pub review_id: String,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WithdrawPreparation {
    pub goal_id: String,
    pub preparation_id: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartInput {
    pub review_id: String,
    pub run_id: String,
    pub goal_id: String,
    pub tool: String,
    pub fixture_input: FixtureInput,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetSearchInput {
    pub goal_id: String,
    #[serde(default, deserialize_with = "optional_nonnull")]
    pub run_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Reason {
    pub goal: String,
    pub source: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListingObservation {
    pub fixture_ref: String,
    pub title: String,
    pub observed_at: String,
    pub reasons: [Reason; 2],
    pub location: Option<String>,
    pub pay: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchOutcome {
    pub kind: String,
    pub completed_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observation: Option<ListingObservation>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchRun {
    pub run_id: String,
    pub goal_id: String,
    pub review_id: String,
    pub tool: String,
    pub fixture_input: FixtureInput,
    pub authorized_at: String,
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector_entered_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<SearchOutcome>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<SearchRun>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PrepareResult {
    Clarification {
        question: &'static str,
    },
    Review {
        review_id: String,
        goal_id: String,
        tool: &'static str,
        fixture_input: FixtureInput,
    },
}
#[derive(Debug, Serialize)]
pub struct Withdrawal {
    pub status: &'static str,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchErrorCode {
    Validation,
    GoalNotFound,
    StoreUnavailable,
}
#[derive(Debug, Serialize)]
pub struct SearchError {
    pub code: SearchErrorCode,
}
impl SearchError {
    pub fn new(code: SearchErrorCode) -> Self {
        Self { code }
    }
}
