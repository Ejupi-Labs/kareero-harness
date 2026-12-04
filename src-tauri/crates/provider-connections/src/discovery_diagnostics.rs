//! Closed, content-free projection of a Responses payload.
use crate::{config::ProviderRoute, generation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    Completed,
    Incomplete,
    Failed,
    InProgress,
    Queued,
    Cancelled,
    #[default]
    Missing,
    Other,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IncompleteReason {
    MaxOutputTokens,
    MaxMessages,
    ContentFilter,
    Steered,
    #[default]
    Missing,
    Other,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRelation {
    Exact,
    KnownAlias,
    Other,
    #[default]
    Missing,
    Invalid,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Default,
    Auto,
    Flex,
    Scale,
    Priority,
    Fast,
    Ultrafast,
    #[default]
    Missing,
    Other,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageState {
    Valid,
    #[default]
    Missing,
    Invalid,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartialReason {
    UnfinishedSearchItems,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalMessagePhase {
    FinalAnswer,
    Unspecified,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PartialValidation {
    pub phase: FinalMessagePhase,
    pub commentary_messages: u16,
    pub output_text: u16,
    pub citations: u16,
    pub outside_scope: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeState {
    Consistent,
    Conflict,
    MissingFields,
    NotCompleted,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InvalidReason {
    ResponseTooLarge,
    MalformedJson,
    ProviderStatus,
    EnvelopeConflict,
    EnvelopeMissing,
    ModelIdentity,
    Usage,
    UsageLimit,
    OutputMissing,
    ToolIncomplete,
    ToolCount,
    MessageShape,
    ContentShape,
    Refusal,
    AnnotationShape,
    Citation,
    TextMissing,
    UnexpectedOutputItem,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Counts {
    pub items: u16,
    pub reasoning: u16,
    pub other_items: u16,
    pub web_calls: u16,
    pub web_completed: u16,
    #[serde(default)]
    pub web_completed_search: u16,
    pub web_incomplete: u16,
    pub web_in_progress: u16,
    pub web_searching: u16,
    pub web_failed: u16,
    pub web_missing_status: u16,
    pub web_other_status: u16,
    #[serde(default)]
    pub web_action_search: u16,
    #[serde(default)]
    pub web_action_open_page: u16,
    #[serde(default)]
    pub web_action_find_in_page: u16,
    #[serde(default)]
    pub web_action_missing: u16,
    #[serde(default)]
    pub web_action_other: u16,
    pub assistant_messages: u16,
    pub other_messages: u16,
    pub message_completed: u16,
    pub message_other_status: u16,
    pub output_text: u16,
    pub refusals: u16,
    pub other_content: u16,
    pub citation: u16,
    pub other_annotations: u16,
    pub missing_annotations: u16,
    pub malformed_citations: u16,
    pub malformed_urls: u16,
    pub outside_scope: u16,
    pub offset_scalar_valid: u16,
    pub offset_utf16_valid: u16,
    pub offset_bytes_valid: u16,
    pub offset_invalid: u16,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResponseDiagnostic {
    pub reason: Option<InvalidReason>,
    pub provider_status: ProviderStatus,
    pub incomplete_reason: IncompleteReason,
    pub model_relation: ModelRelation,
    pub tier: Tier,
    pub usage_state: UsageState,
    pub usage: Option<Usage>,
    /// Provider-reported billable searches, not a tool-item or cost count.
    #[serde(default)]
    pub web_search_billing_state: UsageState,
    #[serde(default)]
    pub web_search_billable_requests: Option<u64>,
    /// Set only after the new partial-result validation has completed.
    #[serde(default)]
    pub partial_reason: Option<PartialReason>,
    /// Produced only after final-message citation validation; older receipts
    /// do not acquire this marker on deserialization.
    #[serde(default)]
    pub partial_validation: Option<PartialValidation>,
    pub counts: Counts,
    pub provider_error_present: bool,
    /// None means an older diagnostic did not record envelope consistency.
    #[serde(default)]
    pub envelope_state: Option<EnvelopeState>,
}

fn bump(n: &mut u16) {
    *n = n.saturating_add(1);
}

impl ResponseDiagnostic {
    pub(crate) fn rejected(reason: InvalidReason) -> Self {
        Self {
            reason: Some(reason),
            ..Self::default()
        }
    }
    pub(crate) fn fail(mut self, reason: InvalidReason) -> Self {
        self.reason = Some(reason);
        self
    }

    /// Only an envelope gate; the caller must also validate the receipt,
    /// authority, lead and approved source before any source read.
    pub fn envelope_allows_source_read(&self) -> bool {
        self.partial_reason.is_none()
            && self.partial_validation.is_none()
            && self.consistent_envelope()
            && self.counts.malformed_urls == 0
    }

    fn consistent_envelope(&self) -> bool {
        self.provider_status == ProviderStatus::Completed
            && self.envelope_state == Some(EnvelopeState::Consistent)
            && self.incomplete_reason == IncompleteReason::Missing
            && !self.provider_error_present
            && self.reason.is_none()
    }

    /// The caller must additionally validate the persisted partial outcome,
    /// original reviewed budget, retained lead and source authorization.
    pub fn partial_allows_source_read(&self, reason: PartialReason, max_web_calls: u8) -> bool {
        let Some(final_validation) = &self.partial_validation else {
            return false;
        };
        let expected_messages = final_validation.commentary_messages.checked_add(1);
        self.consistent_envelope()
            && self.partial_reason == Some(reason)
            && (1..=8).contains(&max_web_calls)
            && (1..=u16::from(max_web_calls)).contains(&self.counts.web_completed)
            && self.counts.web_completed_search > 0
            && self.counts.web_completed_search <= self.counts.web_completed
            && self.counts.web_completed_search <= self.counts.web_action_search
            && self.counts.web_searching > 0
            && self.counts.web_incomplete == self.counts.web_searching
            && self
                .counts
                .web_completed
                .checked_add(self.counts.web_searching)
                == Some(self.counts.web_calls)
            && expected_messages == Some(self.counts.assistant_messages)
            && self.counts.other_messages == 0
            && expected_messages == Some(self.counts.message_completed)
            && self.counts.message_other_status == 0
            && self.counts.refusals == 0
            && final_validation.output_text > 0
            && final_validation.output_text <= self.counts.output_text
            && final_validation.citations <= self.counts.citation
            && final_validation.outside_scope <= final_validation.citations
            && (final_validation.phase == FinalMessagePhase::FinalAnswer
                || final_validation.commentary_messages == 0)
            && matches!(
                self.model_relation,
                ModelRelation::Exact | ModelRelation::KnownAlias
            )
            && self.usage_state != UsageState::Invalid
            && self.web_search_billing_state != UsageState::Invalid
            && matches!(
                (
                    self.web_search_billing_state,
                    self.web_search_billable_requests
                ),
                (UsageState::Missing, None) | (UsageState::Valid, Some(_))
            )
    }
}

pub(crate) fn project(
    data: &Value,
    route: &ProviderRoute,
    requested: &str,
    allowed: &[String],
    allowed_url: impl Fn(&str, &[String]) -> bool,
) -> ResponseDiagnostic {
    let provider_status = match data["status"].as_str() {
        Some("completed") => ProviderStatus::Completed,
        Some("incomplete") => ProviderStatus::Incomplete,
        Some("failed") => ProviderStatus::Failed,
        Some("in_progress") => ProviderStatus::InProgress,
        Some("queued") => ProviderStatus::Queued,
        Some("cancelled") => ProviderStatus::Cancelled,
        None if data["status"].is_null() => ProviderStatus::Missing,
        _ => ProviderStatus::Other,
    };
    let incomplete_reason = match data["incomplete_details"]["reason"].as_str() {
        Some("max_output_tokens") => IncompleteReason::MaxOutputTokens,
        Some("max_messages") => IncompleteReason::MaxMessages,
        Some("content_filter") => IncompleteReason::ContentFilter,
        Some("steered") => IncompleteReason::Steered,
        None if data["incomplete_details"]["reason"].is_null() => IncompleteReason::Missing,
        _ => IncompleteReason::Other,
    };
    let model_relation = match data["model"].as_str() {
        None if data["model"].is_null() => ModelRelation::Missing,
        None => ModelRelation::Invalid,
        Some(model) if !crate::config::valid_model(model) => ModelRelation::Invalid,
        Some(model) if model == requested => ModelRelation::Exact,
        Some(model) if generation::matches_model(route, requested, model) => {
            ModelRelation::KnownAlias
        }
        Some(_) => ModelRelation::Other,
    };
    let tier = match data["service_tier"].as_str() {
        None if data["service_tier"].is_null() => Tier::Missing,
        Some("default") => Tier::Default,
        Some("auto") => Tier::Auto,
        Some("flex") => Tier::Flex,
        Some("scale") => Tier::Scale,
        Some("priority") => Tier::Priority,
        Some("fast") => Tier::Fast,
        Some("ultrafast") => Tier::Ultrafast,
        _ => Tier::Other,
    };
    let mut d = ResponseDiagnostic {
        provider_error_present: !data["error"].is_null(),
        provider_status,
        incomplete_reason,
        model_relation,
        tier,
        envelope_state: Some(if provider_status != ProviderStatus::Completed {
            EnvelopeState::NotCompleted
        } else if data
            .get("incomplete_details")
            .is_some_and(|value| !value.is_null())
            || data.get("error").is_some_and(|value| !value.is_null())
        {
            EnvelopeState::Conflict
        } else if data.get("incomplete_details").is_none() || data.get("error").is_none() {
            EnvelopeState::MissingFields
        } else {
            EnvelopeState::Consistent
        }),
        ..ResponseDiagnostic::default()
    };
    if !data["usage"].is_null() {
        match (
            data["usage"]["input_tokens"].as_u64(),
            data["usage"]["output_tokens"].as_u64(),
            data["usage"]["total_tokens"].as_u64(),
        ) {
            (Some(i), Some(o), Some(t)) if i.checked_add(o) == Some(t) => {
                d.usage_state = UsageState::Valid;
                d.usage = Some(Usage {
                    input_tokens: i,
                    output_tokens: o,
                    total_tokens: t,
                });
            }
            _ => d.usage_state = UsageState::Invalid,
        }
    }
    if let Some(usage) = data.get("tool_usage").filter(|v| !v.is_null()) {
        if !usage.is_object() {
            d.web_search_billing_state = UsageState::Invalid;
        } else if let Some(web) = usage.get("web_search").filter(|v| !v.is_null()) {
            match web.get("num_requests").and_then(Value::as_u64) {
                Some(count) => {
                    d.web_search_billing_state = UsageState::Valid;
                    d.web_search_billable_requests = Some(count);
                }
                None => d.web_search_billing_state = UsageState::Invalid,
            }
        }
    }
    if let Some(items) = data["output"].as_array() {
        for item in items {
            bump(&mut d.counts.items);
            match item["type"].as_str() {
                Some("reasoning") => bump(&mut d.counts.reasoning),
                Some("web_search_call") => {
                    bump(&mut d.counts.web_calls);
                    match item["action"]["type"].as_str() {
                        Some("search") => bump(&mut d.counts.web_action_search),
                        Some("open_page") => bump(&mut d.counts.web_action_open_page),
                        Some("find_in_page") => bump(&mut d.counts.web_action_find_in_page),
                        None if item["action"].is_null()
                            || (item["action"].is_object() && item["action"]["type"].is_null()) =>
                        {
                            bump(&mut d.counts.web_action_missing)
                        }
                        _ => bump(&mut d.counts.web_action_other),
                    }
                    match item["status"].as_str() {
                        Some("completed") => {
                            bump(&mut d.counts.web_completed);
                            if item["action"]["type"] == "search" {
                                bump(&mut d.counts.web_completed_search);
                            }
                        }
                        status => {
                            bump(&mut d.counts.web_incomplete);
                            match status {
                                Some("in_progress") => bump(&mut d.counts.web_in_progress),
                                Some("searching") => bump(&mut d.counts.web_searching),
                                Some("failed") => bump(&mut d.counts.web_failed),
                                None => bump(&mut d.counts.web_missing_status),
                                _ => bump(&mut d.counts.web_other_status),
                            }
                        }
                    }
                }
                Some("message") => {
                    if item["role"] == "assistant" {
                        bump(&mut d.counts.assistant_messages);
                    } else {
                        bump(&mut d.counts.other_messages);
                    }
                    if item["status"] == "completed" {
                        bump(&mut d.counts.message_completed);
                    } else {
                        bump(&mut d.counts.message_other_status);
                    }
                    if let Some(content) = item["content"].as_array() {
                        for part in content {
                            match part["type"].as_str() {
                                Some("refusal") => bump(&mut d.counts.refusals),
                                Some("output_text") => {
                                    bump(&mut d.counts.output_text);
                                    let Some(annotations) = part["annotations"].as_array() else {
                                        bump(&mut d.counts.missing_annotations);
                                        continue;
                                    };
                                    let Some(text) = part["text"].as_str() else {
                                        bump(&mut d.counts.malformed_citations);
                                        continue;
                                    };
                                    let scalar_len = text.chars().count() as u64;
                                    let utf16_len = text.encode_utf16().count() as u64;
                                    let byte_len = text.len() as u64;
                                    for annotation in annotations {
                                        if annotation["type"] != "url_citation" {
                                            bump(&mut d.counts.other_annotations);
                                            continue;
                                        }
                                        bump(&mut d.counts.citation);
                                        match (
                                            annotation["url"].as_str(),
                                            annotation["title"].as_str(),
                                            annotation["start_index"].as_u64(),
                                            annotation["end_index"].as_u64(),
                                        ) {
                                            (Some(url), Some(title), Some(start), Some(end)) => {
                                                if title.trim().is_empty()
                                                    || title.len() > 512
                                                    || title.chars().any(char::is_control)
                                                {
                                                    bump(&mut d.counts.malformed_citations);
                                                }
                                                if !allowed_url(url, &[]) {
                                                    bump(&mut d.counts.malformed_urls);
                                                } else if !allowed_url(url, allowed) {
                                                    bump(&mut d.counts.outside_scope);
                                                }
                                                if start < end && end <= scalar_len {
                                                    bump(&mut d.counts.offset_scalar_valid);
                                                } else {
                                                    bump(&mut d.counts.offset_invalid);
                                                }
                                                if start < end && end <= utf16_len {
                                                    bump(&mut d.counts.offset_utf16_valid);
                                                }
                                                if start < end && end <= byte_len {
                                                    bump(&mut d.counts.offset_bytes_valid);
                                                }
                                            }
                                            _ => bump(&mut d.counts.malformed_citations),
                                        }
                                    }
                                }
                                _ => bump(&mut d.counts.other_content),
                            }
                        }
                    } else {
                        bump(&mut d.counts.other_content);
                    }
                }
                _ => bump(&mut d.counts.other_items),
            }
        }
    }
    d
}
