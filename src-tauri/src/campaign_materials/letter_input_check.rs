//! Check the exact selected letter input without obtaining model or write authority.
use super::{FactChoice, NarrativeChoice, present_field, required_option};
use crate::vacancy_assessment::{Selection, official_observation::OfficialIdentity};
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    #[serde(rename = "action")]
    _action: Action,
    pub(crate) request: Box<Request>,
    pub(crate) publication: Publication,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    CheckLetterInputs,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "This closed wire type is shared by the fail-closed platform response"
    )
)]
pub(crate) struct Request {
    #[serde(default, deserialize_with = "present_field")]
    campaign_id: Option<Uuid>,
    #[serde(default, deserialize_with = "present_field")]
    panta_context_id: Option<Uuid>,
    assessment_id: Uuid,
    #[serde(deserialize_with = "strict_selection")]
    selection: Selection,
    #[serde(rename = "kind")]
    _kind: Letter,
    language: String,
    facts: Vec<FactChoice>,
    #[serde(deserialize_with = "required_option")]
    narrative: Option<NarrativeChoice>,
}

fn strict_selection<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Selection, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Fields {
        goal_id: String,
        vacancy_id: String,
        #[serde(deserialize_with = "required_option")]
        posting_index: Option<usize>,
        revision: String,
    }
    let Fields {
        goal_id,
        vacancy_id,
        posting_index,
        revision,
    } = Fields::deserialize(deserializer)?;
    Ok(Selection {
        goal_id,
        vacancy_id,
        posting_index,
        revision,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Letter {
    Letter,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "This closed wire type is shared by the fail-closed platform response"
    )
)]
pub(crate) struct Publication {
    identity: OfficialIdentity,
    verification_id: Uuid,
    response_sha256: String,
    content_sha256: String,
    text_sha256: String,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "This closed wire type is shared by the fail-closed platform response"
    )
)]
pub(crate) enum Reply {
    Checked {
        fact_count: usize,
        selected_bytes: usize,
    },
    ApplicantUnavailable,
    SourceUnavailable,
    SourceChanged,
    AmbiguousExcerpt,
    FactCount,
    FactSize,
    ExcerptSize,
    VacancySize,
    SelectionSize,
}

#[cfg(target_os = "linux")]
mod linux;

pub(crate) fn check(
    config: Option<&Path>,
    root: &Path,
    request: &Request,
    publication: &Publication,
) -> Reply {
    #[cfg(target_os = "linux")]
    if let Some(config) = config {
        return linux::check(config, root, request, publication);
    }
    let _ = (config, root, request, publication);
    Reply::ApplicantUnavailable
}

#[cfg(test)]
mod tests;
