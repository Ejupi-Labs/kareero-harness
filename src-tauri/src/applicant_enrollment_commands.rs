//! The native entry for a passive applicant enrollment check.

use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};
use tauri::{Manager, Runtime, WebviewWindow};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum EnrollmentCheck {
    Current {},
    Original {
        #[serde(rename = "operationId")]
        operation_id: Uuid,
        #[serde(rename = "recoveryContextId")]
        recovery_context_id: Uuid,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnrollmentCheckInput {
    version: u8,
    target: EnrollmentCheck,
}

impl EnrollmentCheckInput {
    fn validate(self) -> Result<EnrollmentCheck, CheckRefusal> {
        match (self.version, self.target) {
            (1, EnrollmentCheck::Current {}) => Ok(self.target),
            (
                1,
                EnrollmentCheck::Original {
                    operation_id,
                    recovery_context_id,
                },
            ) if !operation_id.is_nil() && !recovery_context_id.is_nil() => Ok(self.target),
            _ => Err(CheckRefusal::InvalidRequest),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CheckRefusal {
    MainWindowRequired,
    InvalidRequest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HeldReason {
    AuthorityUnavailable,
    StoreUnavailable,
    OriginalReceiptUnconfirmed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnrollmentReceipt {
    pub(crate) operation_id: Uuid,
    pub(crate) applicant_id: Uuid,
    pub(crate) enrollment_generation: Uuid,
    pub(crate) selection_generation: Uuid,
}

impl EnrollmentReceipt {
    fn for_check(self, target: EnrollmentCheck) -> Result<Self, HeldReason> {
        if let EnrollmentCheck::Original { operation_id, .. } = target
            && self.operation_id != operation_id
        {
            return Err(HeldReason::OriginalReceiptUnconfirmed);
        }
        Ok(self)
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum EnrollmentCheckResult {
    Held { reason: HeldReason },
    Confirmed { receipt: EnrollmentReceipt },
}

type ReadEnrollment =
    dyn Fn(&Path, EnrollmentCheck) -> Result<EnrollmentReceipt, HeldReason> + Send + Sync;

/// Supplied by the native enrollment owner, after there is a qualified
/// ordinary reader. Resolving the app workspace and checking the request
/// requires this state. There is deliberately no fallback store opener.
pub(crate) struct ApplicantEnrollmentReader {
    /// Resolve Current in the native active scope. For Original, join the
    /// recovery context to its original owner and exact operation before
    /// touching storage. A matching operation ID alone proves no authority.
    /// Use the held private workspace and original store witnesses through
    /// the non-initializing snapshot and repeat authority checks before release.
    pub(crate) check: Arc<ReadEnrollment>,
}

#[tauri::command]
pub(crate) async fn check_applicant_enrollment<R: Runtime>(
    window: WebviewWindow<R>,
    input: EnrollmentCheckInput,
) -> Result<EnrollmentCheckResult, CheckRefusal> {
    if window.label() != "main" {
        return Err(CheckRefusal::MainWindowRequired);
    }
    let target = input.validate()?;
    let Some(reader) = window.try_state::<ApplicantEnrollmentReader>() else {
        return Ok(EnrollmentCheckResult::Held {
            reason: HeldReason::AuthorityUnavailable,
        });
    };
    let check = Arc::clone(&reader.check);
    let unavailable = EnrollmentCheckResult::Held {
        reason: HeldReason::StoreUnavailable,
    };
    let Ok(workspace) = window.path().app_local_data_dir() else {
        return Ok(unavailable);
    };
    if !workspace.is_absolute() {
        return Ok(unavailable);
    }
    let result =
        tauri::async_runtime::spawn_blocking(move || check(&workspace, target)?.for_check(target))
            .await;
    Ok(match result {
        Ok(Ok(receipt)) => EnrollmentCheckResult::Confirmed { receipt },
        Ok(Err(reason)) => EnrollmentCheckResult::Held { reason },
        Err(_) => unavailable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn original_enrollment_check_requires_an_operation_and_native_recovery_context() {
        let operation_id = Uuid::new_v4();
        let recovery_context_id = Uuid::new_v4();
        let input: EnrollmentCheckInput = serde_json::from_value(json!({
            "version": 1,
            "target": {
                "action": "original",
                "operationId": operation_id,
                "recoveryContextId": recovery_context_id,
            },
        }))
        .unwrap();
        assert!(matches!(input.validate(), Ok(EnrollmentCheck::Original {
            operation_id: operation, recovery_context_id: context,
        }) if operation == operation_id && context == recovery_context_id));
        let input: EnrollmentCheckInput = serde_json::from_value(json!({
            "version": 1,
            "target": {
                "action": "original",
                "operationId": operation_id,
                "recoveryContextId": Uuid::nil(),
            },
        }))
        .unwrap();
        assert_eq!(input.validate().err(), Some(CheckRefusal::InvalidRequest));
        assert!(
            serde_json::from_value::<EnrollmentCheckInput>(json!({
                "version": 1, "target": { "action": "original", "operationId": operation_id }
            }))
            .is_err()
        );
    }

    #[test]
    fn a_crossed_original_receipt_cannot_leave_the_enrollment_command() {
        let target = EnrollmentCheck::Original {
            operation_id: Uuid::new_v4(),
            recovery_context_id: Uuid::new_v4(),
        };
        let receipt = EnrollmentReceipt {
            operation_id: Uuid::new_v4(),
            applicant_id: Uuid::new_v4(),
            enrollment_generation: Uuid::new_v4(),
            selection_generation: Uuid::new_v4(),
        };
        assert_eq!(
            receipt.for_check(target).err(),
            Some(HeldReason::OriginalReceiptUnconfirmed)
        );
    }

    #[test]
    fn enrollment_check_accepts_no_renderer_workspace_or_owner_fields() {
        for target in [
            json!({"action": "current", "workspace": "/copied-workspace"}),
            json!({"action": "current", "applicantId": Uuid::new_v4()}),
            json!({
                "action": "original",
                "operationId": Uuid::new_v4(),
                "recoveryContextId": Uuid::new_v4(),
                "applicantId": Uuid::new_v4()
            }),
        ] {
            assert!(
                serde_json::from_value::<EnrollmentCheckInput>(json!({
                    "version": 1, "target": target,
                }))
                .is_err()
            );
        }
        let input: EnrollmentCheckInput = serde_json::from_value(json!({
            "version": 2, "target": {"action": "current"},
        }))
        .unwrap();
        assert_eq!(input.validate().err(), Some(CheckRefusal::InvalidRequest));
    }
}
