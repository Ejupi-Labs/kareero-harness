use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant, Version};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileFact {
    pub id: String,
    pub kind: String,
    pub contribution: String,
    pub source: String,
    pub revision: String,
    pub confirmed_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmationReceipt {
    pub request_id: String,
    pub fact_id: String,
    pub base_revision: Option<String>,
    pub result_revision: String,
    pub confirmed_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileList {
    pub facts: Vec<ProfileFact>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileGet {
    pub fact: Option<ProfileFact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ConfirmationResult {
    Committed {
        receipt: ConfirmationReceipt,
        current_fact: ProfileFact,
    },
    NoReceipt {
        base_matches: bool,
        current_fact: Option<ProfileFact>,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetProfileFactInput {
    pub fact_id: String,
}

fn required_option<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfirmationInput {
    pub request_id: String,
    #[serde(deserialize_with = "required_option")]
    pub fact_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
    pub expected_revision: Option<String>,
    pub kind: String,
    pub contribution: String,
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileErrorCode {
    Validation,
    StoreUnavailable,
    SaveNotWritten,
    SaveOutcomeUnknown,
    RequestConflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileField {
    RequestId,
    FactId,
    ExpectedRevision,
    Kind,
    Contribution,
    Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileError {
    pub code: ProfileErrorCode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<ProfileField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled_request_id: Option<String>,
}

impl ProfileError {
    pub fn code(code: ProfileErrorCode) -> Self {
        Self {
            code,
            field: None,
            settled_request_id: None,
        }
    }
    pub fn validation(field: ProfileField) -> Self {
        Self {
            code: ProfileErrorCode::Validation,
            field: Some(field),
            settled_request_id: None,
        }
    }
    pub fn settled(mut self, request_id: &str) -> Self {
        self.settled_request_id = Some(request_id.to_owned());
        self
    }
}

pub fn validate_uuid(value: &str, field: ProfileField) -> Result<(), ProfileError> {
    let id = Uuid::parse_str(value).map_err(|_| ProfileError::validation(field))?;
    if id.to_string() != value
        || id.get_version() != Some(Version::Random)
        || id.get_variant() != Variant::RFC4122
    {
        return Err(ProfileError::validation(field));
    }
    Ok(())
}

pub fn normalize(mut input: ConfirmationInput) -> Result<ConfirmationInput, ProfileError> {
    validate_uuid(&input.request_id, ProfileField::RequestId)?;
    match (&input.fact_id, &input.expected_revision) {
        (None, None) => (),
        (Some(id), Some(revision)) => {
            validate_uuid(id, ProfileField::FactId)?;
            validate_uuid(revision, ProfileField::ExpectedRevision)?;
        }
        (None, Some(_)) => return Err(ProfileError::validation(ProfileField::FactId)),
        (Some(_), None) => return Err(ProfileError::validation(ProfileField::ExpectedRevision)),
    }
    if !matches!(input.kind.as_str(), "project" | "employment") {
        return Err(ProfileError::validation(ProfileField::Kind));
    }
    input.contribution = input
        .contribution
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned();
    if input.contribution.is_empty()
        || input.contribution.chars().count() > 2000
        || input.contribution.contains('\0')
    {
        return Err(ProfileError::validation(ProfileField::Contribution));
    }
    input.source = input.source.trim().to_owned();
    if input.source.is_empty()
        || input.source.chars().count() > 200
        || input
            .source
            .chars()
            .any(|c| matches!(c, '\0' | '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}'))
    {
        return Err(ProfileError::validation(ProfileField::Source));
    }
    Ok(input)
}

pub fn payload_digest(kind: &str, contribution: &str, source: &str) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"kareero-profile-fact-v1\0");
    for field in [kind, contribution, source] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    hash.finalize().into()
}

impl ConfirmationInput {
    pub fn target_id(&self) -> &str {
        self.fact_id.as_deref().unwrap_or(&self.request_id)
    }
    pub fn digest(&self) -> [u8; 32] {
        payload_digest(&self.kind, &self.contribution, &self.source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "11111111-1111-4111-8111-111111111111";
    fn good() -> ConfirmationInput {
        ConfirmationInput {
            request_id: ID.into(),
            fact_id: None,
            expected_revision: None,
            kind: "project".into(),
            contribution: "  One\r\nTwo\rThree  ".into(),
            source: "  source  ".into(),
        }
    }
    #[test]
    fn exact_json_envelope_requires_both_nullable_fields_and_rejects_unknown() {
        let value = serde_json::json!({"requestId":ID,"factId":null,"expectedRevision":null,
            "kind":"project","contribution":"text","source":"source"});
        assert!(serde_json::from_value::<ConfirmationInput>(value.clone()).is_ok());
        let mut missing = value.clone();
        missing.as_object_mut().unwrap().remove("factId");
        assert!(serde_json::from_value::<ConfirmationInput>(missing).is_err());
        let mut unknown = value;
        unknown["extra"] = true.into();
        assert!(serde_json::from_value::<ConfirmationInput>(unknown).is_err());
    }
    #[test]
    fn normalizes_exact_text_and_rejects_invalid_values_and_pairing() {
        let input = normalize(good()).unwrap();
        assert_eq!(input.contribution, "One\nTwo\nThree");
        assert_eq!(input.source, "source");
        let mut invalid = good();
        invalid.source = "two\nlines".into();
        assert_eq!(
            normalize(invalid).unwrap_err().field,
            Some(ProfileField::Source)
        );
        let mut invalid = good();
        invalid.contribution = "x".repeat(2001);
        assert_eq!(
            normalize(invalid).unwrap_err().field,
            Some(ProfileField::Contribution)
        );
        let mut valid = good();
        valid.contribution = "😀".repeat(2000);
        assert!(normalize(valid).is_ok());
        let mut invalid = good();
        invalid.fact_id = Some(ID.into());
        assert_eq!(
            normalize(invalid).unwrap_err().field,
            Some(ProfileField::ExpectedRevision)
        );
        let mut invalid = good();
        invalid.request_id = ID.to_uppercase();
        // A digits-only UUID is unchanged by case; an alphabetic UUID proves canonical spelling.
        invalid.request_id = "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA".into();
        assert_eq!(
            normalize(invalid).unwrap_err().field,
            Some(ProfileField::RequestId)
        );
        let mut invalid = good();
        invalid.kind = "other".into();
        assert_eq!(
            normalize(invalid).unwrap_err().field,
            Some(ProfileField::Kind)
        );
    }
    #[test]
    fn digest_is_framed_and_binds_all_canonical_fields() {
        assert_ne!(
            payload_digest("project", "ab", "c"),
            payload_digest("project", "a", "bc")
        );
        assert_ne!(
            payload_digest("project", "a", "b"),
            payload_digest("employment", "a", "b")
        );
        assert_eq!(
            normalize(good()).unwrap().digest(),
            payload_digest("project", "One\nTwo\nThree", "source")
        );
    }

    #[test]
    fn response_and_error_json_match_the_profile_contract() {
        let fact = ProfileFact {
            id: ID.into(),
            kind: "project".into(),
            contribution: "work".into(),
            source: "source".into(),
            revision: ID.into(),
            confirmed_at: "2026-12-01T10:00:00.000Z".into(),
        };
        let receipt = ConfirmationReceipt {
            request_id: ID.into(),
            fact_id: ID.into(),
            base_revision: None,
            result_revision: ID.into(),
            confirmed_at: fact.confirmed_at.clone(),
        };
        let result = serde_json::to_value(ConfirmationResult::Committed {
            receipt,
            current_fact: fact,
        })
        .unwrap();
        assert_eq!(result["outcome"], "committed");
        assert_eq!(result["receipt"]["requestId"], ID);
        assert!(result["receipt"]["baseRevision"].is_null());
        assert_eq!(result["currentFact"]["revision"], ID);
        let empty = serde_json::to_value(ConfirmationResult::NoReceipt {
            base_matches: true,
            current_fact: None,
        })
        .unwrap();
        assert_eq!(
            empty,
            serde_json::json!({"outcome":"no_receipt","baseMatches":true,"currentFact":null})
        );
        let error =
            serde_json::to_value(ProfileError::code(ProfileErrorCode::SaveNotWritten)).unwrap();
        assert_eq!(error, serde_json::json!({"code":"save_not_written"}));
        let settled =
            serde_json::to_value(ProfileError::code(ProfileErrorCode::SaveNotWritten).settled(ID))
                .unwrap();
        assert_eq!(
            settled,
            serde_json::json!({"code":"save_not_written","settledRequestId":ID})
        );
    }
}
