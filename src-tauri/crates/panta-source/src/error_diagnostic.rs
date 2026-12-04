//! Bounded, content-free interpretation of a Panta HTTP 400 body.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyState {
    Parsed,
    Missing,
    Malformed,
    NotJson,
    TooLarge,
    TimedOut,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidRequest,
    Other,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorParameter {
    Limit,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDiagnostic {
    pub body_state: BodyState,
    pub code: ErrorCode,
    pub parameter: ErrorParameter,
}

impl ErrorDiagnostic {
    pub(crate) fn unavailable(body_state: BodyState) -> Self {
        Self {
            body_state,
            code: ErrorCode::Missing,
            parameter: ErrorParameter::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    error: Option<ProviderError<'a>>,
}
#[derive(Deserialize)]
struct ProviderError<'a> {
    #[serde(borrow)]
    code: Option<&'a str>,
    #[serde(borrow)]
    message: Option<&'a str>,
}

pub(crate) fn parse(bytes: &[u8]) -> ErrorDiagnostic {
    if bytes.is_empty() {
        return ErrorDiagnostic::unavailable(BodyState::Missing);
    }
    let Ok(envelope) = serde_json::from_slice::<Envelope<'_>>(bytes) else {
        return ErrorDiagnostic::unavailable(BodyState::Malformed);
    };
    let Some(error) = envelope.error else {
        return ErrorDiagnostic::unavailable(BodyState::Malformed);
    };
    let code = match error.code {
        Some("invalid_request") => ErrorCode::InvalidRequest,
        Some(_) => ErrorCode::Other,
        None => ErrorCode::Missing,
    };
    let parameter = if code == ErrorCode::InvalidRequest
        && error.message == Some("limit must be an integer.")
    {
        ErrorParameter::Limit
    } else {
        ErrorParameter::Unknown
    };
    ErrorDiagnostic {
        body_state: BodyState::Parsed,
        code,
        parameter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_documented_exact_pair_is_interpreted() {
        let documented = br#"{"error":{"code":"invalid_request","message":"limit must be an integer.","request_id":"synthetic"}}"#;
        assert_eq!(
            parse(documented),
            ErrorDiagnostic {
                body_state: BodyState::Parsed,
                code: ErrorCode::InvalidRequest,
                parameter: ErrorParameter::Limit
            }
        );
        for value in [
            br#"{"error":{"code":"invalid_request","message":"limit must be an integer. private query"}}"#.as_slice(),
            br#"{"error":{"code":"other","message":"limit must be an integer."}}"#,
            br#"{"error":{"code":"invalid_request","message":"region is invalid"}}"#,
        ] {
            let result = parse(value);
            assert_eq!(result.parameter, ErrorParameter::Unknown);
            assert!(!serde_json::to_string(&result).unwrap().contains("private"));
        }
        assert_eq!(
            parse(
                br#"{"error":{"code":"invalid_request","message":"limit must be an integer.\n"}}"#
            )
            .body_state,
            BodyState::Malformed
        );
        assert_eq!(parse(b"not json").body_state, BodyState::Malformed);
        assert_eq!(parse(b"").body_state, BodyState::Missing);
    }
}
