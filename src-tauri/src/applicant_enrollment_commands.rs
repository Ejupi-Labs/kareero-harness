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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NamedConfirmationInput {
    version: u8,
    review_id: Uuid,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum NamedCheckTarget {
    FirstUse {},
    Original {
        #[serde(rename = "reviewId")]
        review_id: Uuid,
    },
    ReturnEligibility {},
    EnterReturn {
        entry: Uuid,
    },
    CheckReturn {
        choice: Uuid,
    },
    LeaveReturn {
        reference: Uuid,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NamedCheckInput {
    version: u8,
    target: NamedCheckTarget,
}

impl NamedCheckInput {
    fn valid(&self) -> bool {
        match (self.version, self.target) {
            (1, NamedCheckTarget::FirstUse {}) | (2, NamedCheckTarget::ReturnEligibility {}) => {
                true
            }
            (1, NamedCheckTarget::Original { review_id }) => !review_id.is_nil(),
            (2, NamedCheckTarget::EnterReturn { entry }) => !entry.is_nil(),
            (2, NamedCheckTarget::CheckReturn { choice }) => !choice.is_nil(),
            (2, NamedCheckTarget::LeaveReturn { reference }) => !reference.is_nil(),
            _ => false,
        }
    }
}

/// Why a confirmation which certainly stored nothing was refused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SetupRefusal {
    WatchLimit,
    Busy,
    Unverified,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum NamedEnrollmentResult {
    Ready,
    Held,
    Original {
        review_id: Uuid,
    },
    Pending {
        review_id: Uuid,
    },
    NotSetUp {
        review_id: Uuid,
        cause: SetupRefusal,
    },
    Unfinished {
        review_id: Uuid,
    },
    Confirmed {
        review_id: Uuid,
        receipt: EnrollmentReceipt,
        presentation: crate::applicant_enrollment_review::ApplicantReviewPresentation,
        restart_verified: bool,
    },
    ReturnAvailable {
        entry: Uuid,
    },
    ReturnChoice {
        choice: Uuid,
        workspace_code: String,
    },
    Returned {
        choice: Uuid,
        current: bool,
        display_name: String,
        workspace_code: String,
    },
}

impl NamedConfirmationInput {
    fn prepare_writing(&self) -> Option<bool> {
        if self.review_id.is_nil() {
            return None;
        }
        match self.version {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct NamedConfirmationReply {
    #[serde(flatten)]
    enrollment: NamedEnrollmentResult,
    #[serde(rename = "writingPrepared", skip_serializing_if = "Option::is_none")]
    writing_prepared: Option<bool>,
}

impl From<NamedEnrollmentResult> for NamedConfirmationReply {
    fn from(enrollment: NamedEnrollmentResult) -> Self {
        Self {
            enrollment,
            writing_prepared: None,
        }
    }
}

impl NamedConfirmationReply {
    fn for_review(
        expected: Uuid,
        enrollment: NamedEnrollmentResult,
        prepared: Option<bool>,
    ) -> Self {
        let writing_prepared = match &enrollment {
            NamedEnrollmentResult::Confirmed {
                review_id,
                presentation,
                restart_verified: true,
                ..
            } if *review_id == expected && presentation.review_id == expected => prepared,
            _ => None,
        };
        Self {
            enrollment,
            writing_prepared,
        }
    }
}

#[tauri::command]
pub(crate) async fn confirm_local_applicant<R: Runtime>(
    window: WebviewWindow<R>,
    input: NamedConfirmationInput,
) -> NamedConfirmationReply {
    let Some(prepare_writing) = input.prepare_writing() else {
        return NamedEnrollmentResult::Held.into();
    };
    run_named_action(
        window,
        move |_| Some(input.review_id),
        move |reviews, config, workspace, review_id| {
            if prepare_writing {
                let (enrollment, prepared) =
                    reviews.confirm_named_with_writing(config, workspace, review_id);
                NamedConfirmationReply::for_review(review_id, enrollment, prepared)
            } else {
                reviews.confirm_named(config, workspace, review_id).into()
            }
        },
    )
    .await
}

#[tauri::command]
pub(crate) async fn check_local_applicant<R: Runtime>(
    window: WebviewWindow<R>,
    input: NamedCheckInput,
) -> NamedEnrollmentResult {
    if !input.valid() {
        return NamedEnrollmentResult::Held;
    }
    enum AdmittedCheck {
        FirstUse,
        Original(Uuid),
        Return(Uuid),
    }
    run_named_action(
        window,
        move |reviews| match input.target {
            NamedCheckTarget::FirstUse {} => Some(AdmittedCheck::FirstUse),
            NamedCheckTarget::Original { review_id } => Some(AdmittedCheck::Original(review_id)),
            target => reviews.admit_return(target).map(AdmittedCheck::Return),
        },
        |reviews, config, workspace, check| match check {
            AdmittedCheck::FirstUse => reviews.first_use_status(config, workspace),
            AdmittedCheck::Original(review_id) => reviews.check_named(config, workspace, review_id),
            AdmittedCheck::Return(token) => reviews.returning_admitted(config, workspace, token),
        },
    )
    .await
}

#[cfg(target_os = "linux")]
async fn run_named_action<R: Runtime, T: Send + 'static, Reply>(
    window: WebviewWindow<R>,
    admit: impl FnOnce(&crate::applicant_enrollment_review::ApplicantSetupReviews) -> Option<T>,
    action: impl FnOnce(
        &crate::applicant_enrollment_review::ApplicantSetupReviews,
        &Path,
        &Path,
        T,
    ) -> Reply
    + Send
    + 'static,
) -> Reply
where
    Reply: From<NamedEnrollmentResult> + Send + 'static,
{
    use crate::applicant_enrollment_review::ApplicantSetupReviews;
    if window.label() != "main" {
        return NamedEnrollmentResult::Held.into();
    }
    let Some(reviews) = window.try_state::<ApplicantSetupReviews>() else {
        return NamedEnrollmentResult::Held.into();
    };
    let (Ok(config), Ok(workspace)) = (
        window.path().app_config_dir(),
        window.path().app_local_data_dir(),
    ) else {
        return NamedEnrollmentResult::Held.into();
    };
    let reviews = reviews.inner().clone();
    let Some(admitted) = admit(&reviews) else {
        return NamedEnrollmentResult::Held.into();
    };
    tauri::async_runtime::spawn_blocking(move || action(&reviews, &config, &workspace, admitted))
        .await
        .unwrap_or_else(|_| NamedEnrollmentResult::Held.into())
}

#[cfg(not(target_os = "linux"))]
async fn run_named_action<R: Runtime, T: Send + 'static, Reply>(
    _window: WebviewWindow<R>,
    _admit: impl FnOnce(&crate::applicant_enrollment_review::ApplicantSetupReviews) -> Option<T>,
    _action: impl FnOnce(
        &crate::applicant_enrollment_review::ApplicantSetupReviews,
        &Path,
        &Path,
        T,
    ) -> Reply
    + Send
    + 'static,
) -> Reply
where
    Reply: From<NamedEnrollmentResult> + Send + 'static,
{
    NamedEnrollmentResult::Held.into()
}

/// Whether the main window can read the original applicant's records now.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApplicantProfileState {
    Confirmed,
    Needed,
    Unverified,
}

/// A passive read for pages which need a confirmed profile. It creates nothing
/// and discloses no identity.
#[tauri::command]
pub(crate) async fn read_applicant_profile_state<R: Runtime>(
    window: WebviewWindow<R>,
) -> ApplicantProfileState {
    #[cfg(target_os = "linux")]
    if window.label() == "main"
        && let (Ok(config), Ok(workspace)) = (
            window.path().app_config_dir(),
            window.path().app_local_data_dir(),
        )
    {
        return tauri::async_runtime::spawn_blocking(move || {
            applicant_profile_state(&config, &workspace)
        })
        .await
        .unwrap_or(ApplicantProfileState::Unverified);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    ApplicantProfileState::Unverified
}

/// "Needed" only when no original receipt was ever published. Anything else
/// must pass the same checks the applicant pages use.
#[cfg(target_os = "linux")]
pub(crate) fn applicant_profile_state(config: &Path, workspace: &Path) -> ApplicantProfileState {
    use crate::applicant_enrollment_bootstrap::linux::anchor::{
        FirstApplicantAuthority, original_receipt_recorded,
    };
    use crate::saved_goal_entries::ApplicantAuthority;
    match original_receipt_recorded(config) {
        Ok(false) => ApplicantProfileState::Needed,
        Ok(true)
            if FirstApplicantAuthority::new(config.to_owned())
                .with_hold(workspace, Uuid::new_v4(), &mut |held| {
                    held.selection().map(|_| ())
                })
                .is_ok() =>
        {
            ApplicantProfileState::Confirmed
        }
        _ => ApplicantProfileState::Unverified,
    }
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
    fn named_confirmation_requires_only_a_native_review_reference() {
        let review_id = Uuid::new_v4();
        let input: NamedConfirmationInput = serde_json::from_value(json!({
            "version": 1, "reviewId": review_id,
        }))
        .unwrap();
        assert_eq!(input.review_id, review_id);
        for extra in ["displayName", "workspace", "applicantId", "operationId"] {
            let mut input = json!({"version": 1, "reviewId": review_id});
            input[extra] = json!("caller supplied");
            assert!(serde_json::from_value::<NamedConfirmationInput>(input).is_err());
        }
    }

    #[test]
    fn only_a_disclosed_confirmation_can_request_writing_storage() {
        let review_id = Uuid::new_v4();
        for (version, purpose) in [(0, None), (1, Some(false)), (2, Some(true)), (3, None)] {
            let passed = NamedConfirmationInput { version, review_id }.prepare_writing();
            assert_eq!(passed, purpose);
        }
        let empty = NamedConfirmationInput {
            version: 2,
            review_id: Uuid::nil(),
        };
        assert_eq!(empty.prepare_writing(), None);
        for extra in ["writingPrepared", "applicantId", "workspace", "direction"] {
            let mut input = json!({"version": 2, "reviewId": review_id});
            input[extra] = json!(true);
            assert!(serde_json::from_value::<NamedConfirmationInput>(input).is_err());
        }
    }

    #[test]
    fn writing_status_is_separate_from_a_verified_original_enrollment() {
        let review_id = Uuid::new_v4();
        let confirmed = |restart_verified, presented| NamedEnrollmentResult::Confirmed {
            review_id,
            receipt: EnrollmentReceipt {
                operation_id: Uuid::new_v4(),
                applicant_id: Uuid::new_v4(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            },
            presentation: crate::applicant_enrollment_review::ApplicantReviewPresentation {
                review_id: presented,
                display_name: "Mira".into(),
                workspace_code: "aa11bb-cc22dd".into(),
            },
            restart_verified,
        };
        let reply = |expected, result, prepared| {
            serde_json::to_value(NamedConfirmationReply::for_review(
                expected, result, prepared,
            ))
            .unwrap()
        };
        for prepared in [Some(true), Some(false), None] {
            let result = confirmed(true, review_id);
            let mut expected = serde_json::to_value(&result).unwrap();
            if let Some(value) = prepared {
                expected["writingPrepared"] = json!(value);
            }
            assert_eq!(reply(review_id, result, prepared), expected);
        }
        for (expected, result) in [
            (review_id, confirmed(false, review_id)),
            (review_id, confirmed(true, Uuid::new_v4())),
            (Uuid::new_v4(), confirmed(true, review_id)),
            (review_id, NamedEnrollmentResult::Held),
            (review_id, NamedEnrollmentResult::Pending { review_id }),
        ] {
            let unchanged = serde_json::to_value(&result).unwrap();
            assert_eq!(reply(expected, result, Some(true)), unchanged);
        }
        let held: NamedConfirmationReply = NamedEnrollmentResult::Held.into();
        assert_eq!(
            serde_json::to_value(held).unwrap(),
            json!({"status":"held"})
        );
    }

    #[test]
    fn named_check_accepts_only_first_use_or_an_original_review_reference() {
        let review_id = Uuid::new_v4();
        let original: NamedCheckInput = serde_json::from_value(json!({
            "version": 1, "target": { "action": "original", "reviewId": review_id },
        }))
        .unwrap();
        assert!(
            matches!(original.target, NamedCheckTarget::Original { review_id: id } if id == review_id)
        );
        for target in [
            json!({"action": "original"}),
            json!({"action": "original", "reviewId": review_id, "workspace": "/caller"}),
            json!({"action": "first_use", "reviewId": review_id}),
            json!({"action": "continue_original_preparation", "reviewId": review_id}),
        ] {
            assert!(
                serde_json::from_value::<NamedCheckInput>(json!({"version": 1, "target": target}))
                    .is_err()
            );
        }
    }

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
    fn return_actions_require_their_own_version_and_scoped_reference() {
        let token = Uuid::new_v4();
        for target in [
            json!({"action": "return_eligibility"}),
            json!({"action": "enter_return", "entry": token}),
            json!({"action": "check_return", "choice": token}),
            json!({"action": "leave_return", "reference": token}),
        ] {
            for version in [1, 2, 3] {
                let input: NamedCheckInput = serde_json::from_value(json!({
                    "version": version, "target": target,
                }))
                .unwrap();
                assert_eq!(input.valid(), version == 2);
            }
        }
        for target in [
            json!({"action": "enter_return", "choice": token}),
            json!({"action": "check_return", "choice": token, "operationId": token}),
            json!({"action": "return_eligibility", "path": "/caller"}),
        ] {
            assert!(
                serde_json::from_value::<NamedCheckInput>(json!({
                    "version": 2, "target": target,
                }))
                .is_err()
            );
        }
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
