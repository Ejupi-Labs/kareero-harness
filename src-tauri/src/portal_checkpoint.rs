use crate::{application_actions::ApprovedPortalAction, controlled_portal::ControlledPortal};
pub(crate) use ::controlled_portal::{Action, Failure};
use ::controlled_portal::{Binding, PortalConnection, State, Status, checkpoint};
use serde::Serialize;
use serde_json::{Value, json};
use zeroize::Zeroize;

#[cfg(all(test, windows))]
mod platform_journey;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    attempt_id: String,
    preview_id: String,
    state: State,
}

fn decode(value: Value) -> Result<Status, Failure> {
    serde_json::from_value(value).map_err(|_| Failure::StatusUnavailable)
}

struct ApprovedConnection<'a> {
    profile: &'a std::path::Path,
    receiver: &'a ControlledPortal,
    generation: i64,
}

impl PortalConnection for ApprovedConnection<'_> {
    async fn authorize(&self, b: &Binding) -> Result<(), Failure> {
        let profile = self.profile.to_path_buf();
        let b = b.clone();
        let generation = self.generation;
        let destination_id = self.receiver.destination_id().to_owned();
        tauri::async_runtime::spawn_blocking(move || {
            let current =
                crate::application_actions::approved(&profile, b.attempt_id(), b.preview_id())
                    .map_err(|_| Failure::ApprovalMismatch)?;
            if current.payload_sha256() != b.payload_sha256()
                || current.destination_id() != destination_id
                || current.generation() != generation
            {
                return Err(Failure::ApprovalMismatch);
            }
            Ok(())
        })
        .await
        .map_err(|_| Failure::ApprovalMismatch)?
    }

    async fn status(&self, b: &Binding) -> Result<Status, Failure> {
        decode(
            self.receiver
                .checkpoint_request(reqwest::Method::GET, b.attempt_id(), "status", None)
                .await
                .map_err(|_| Failure::StatusUnavailable)?,
        )
    }

    async fn enroll(&self, b: &Binding, verifier: &str) -> Result<Status, Failure> {
        let body = json!({"previewId":b.preview_id(),"payloadSha256":b.payload_sha256(),"verifier":verifier});
        decode(
            self.receiver
                .checkpoint_request(
                    reqwest::Method::PUT,
                    b.attempt_id(),
                    "enrollment",
                    Some(&body),
                )
                .await
                .map_err(|_| Failure::OutcomeUnknown)?,
        )
    }

    async fn verify(&self, b: &Binding, proof: &str) -> Result<Status, Failure> {
        let mut body = SensitiveBody(
            json!({"previewId":b.preview_id(),"payloadSha256":b.payload_sha256(),"proof":proof}),
        );
        let result = self
            .receiver
            .checkpoint_request(
                reqwest::Method::POST,
                b.attempt_id(),
                "verify",
                Some(&body.0),
            )
            .await;
        // Drop also clears a suspended request that is cancelled.
        body.clear();
        decode(result.map_err(|_| Failure::OutcomeUnknown)?)
    }
}

struct SensitiveBody(Value);
impl SensitiveBody {
    fn clear(&mut self) {
        if let Some(Value::String(proof)) = self.0.get_mut("proof") {
            proof.zeroize();
        }
    }
}
impl Drop for SensitiveBody {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(crate) async fn approved_portal_checkpoint(
    profile: &std::path::Path,
    approval: &ApprovedPortalAction,
    receiver: &ControlledPortal,
    action: Action,
) -> Result<View, Failure> {
    if approval.destination_id() != receiver.destination_id() || !receiver.requires_checkpoint() {
        return Err(Failure::ApprovalMismatch);
    }
    let b = Binding::from_approved_parts(
        approval.attempt_id(),
        approval.preview_id(),
        approval.payload_sha256(),
        approval.destination_id(),
    )
    .ok_or(Failure::ApprovalMismatch)?;
    let connection = ApprovedConnection {
        profile,
        receiver,
        generation: approval.generation(),
    };
    let state = checkpoint(&connection, &b, action).await?;
    Ok(View {
        attempt_id: b.attempt_id().into(),
        preview_id: b.preview_id().into(),
        state,
    })
}
