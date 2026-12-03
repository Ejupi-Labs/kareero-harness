use serde::{Deserialize, Serialize};
use uuid::{Uuid, Variant, Version};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub aim: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
}

impl From<Goal> for GoalSummary {
    fn from(goal: Goal) -> Self {
        Self {
            id: goal.id,
            title: goal.title,
            created_at: goal.created_at,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub recent_goal: Option<GoalSummary>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetGoalInput {
    pub id: String,
}

fn optional_nonnull<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListSavedGoalsInput {
    #[serde(default, deserialize_with = "optional_nonnull")]
    pub after_goal_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedGoalPage {
    pub goals: Vec<GoalSummary>,
    pub next_goal_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateGoalInput {
    pub id: String,
    pub title: String,
    pub aim: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Validation,
    GoalNotFound,
    StoreUnavailable,
    SaveNotWritten,
    SaveOutcomeUnknown,
    RequestConflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    Id,
    Title,
    Aim,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoalError {
    pub code: ErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
}

impl GoalError {
    pub fn code(code: ErrorCode) -> Self {
        Self { code, field: None }
    }
    fn validation(field: Field) -> Self {
        Self {
            code: ErrorCode::Validation,
            field: Some(field),
        }
    }
}

pub fn validate_id(id: &str) -> Result<(), GoalError> {
    let value = Uuid::parse_str(id).map_err(|_| GoalError::validation(Field::Id))?;
    if value.to_string() != id
        || value.get_version() != Some(Version::Random)
        || value.get_variant() != Variant::RFC4122
    {
        return Err(GoalError::validation(Field::Id));
    }
    Ok(())
}

pub fn normalize_input(input: CreateGoalInput) -> Result<CreateGoalInput, GoalError> {
    validate_id(&input.id)?;
    let title = input.title.trim().to_owned();
    if title.is_empty()
        || title.chars().count() > 200
        || title
            .chars()
            .any(|c| matches!(c, '\0' | '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}'))
    {
        return Err(GoalError::validation(Field::Title));
    }
    let aim = input.aim.map(|value| {
        value
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .trim()
            .to_owned()
    });
    if aim
        .as_ref()
        .is_some_and(|value| value.chars().count() > 2000 || value.contains('\0'))
    {
        return Err(GoalError::validation(Field::Aim));
    }
    Ok(CreateGoalInput {
        id: input.id,
        title,
        aim: aim.filter(|value| !value.is_empty()),
    })
}
