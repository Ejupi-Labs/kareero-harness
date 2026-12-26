//! Publish only the two Word files from one current, reviewed Browser packet.
use super::{
    checked_captured_documents, local, tools,
    types::{
        AgentError, Attachment, CapturedPacketAttachmentsInput, Result, named_fields, unavailable,
    },
};
use crate::{application_packet::PacketOperation, packet_export, vacancies::VacancyError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use tauri::{
    Manager, Runtime, WebviewWindow,
    ipc::{InvokeBody, Request},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptFields {
    name: String,
    bytes: usize,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct Receipt(#[serde(deserialize_with = "named_fields")] ReceiptFields);

impl Receipt {
    fn matches(&self, native: &Attachment) -> bool {
        self.0.name == native.name && self.0.bytes == native.bytes && self.0.sha256 == native.sha256
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExportInput {
    #[serde(deserialize_with = "named_fields")]
    operation: PacketOperation,
    version: u32,
    attachments: [Receipt; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(deserialize_with = "named_fields")]
    input: ExportInput,
}

#[derive(Serialize)]
pub(crate) struct ExportedReview {
    operation: PacketOperation,
    version: u32,
    attachments: [Attachment; 2],
    folder: String,
}

pub(super) fn request(window: &str, body: &Value) -> Result<ExportInput> {
    if window != "main" {
        return Err(AgentError::new("validation"));
    }
    let envelope: Envelope = named_fields(body).map_err(|_| AgentError::new("validation"))?;
    Ok(envelope.input)
}

pub(super) fn export_reviewed(root: &Path, input: ExportInput) -> Result<ExportedReview> {
    export_reviewed_checked(root, input, || {})
}

pub(super) fn export_reviewed_checked(
    root: &Path,
    input: ExportInput,
    staged: impl FnOnce(),
) -> Result<ExportedReview> {
    let selection = CapturedPacketAttachmentsInput {
        operation: input.operation,
        version: input.version,
    };
    let (documents, attachments) = checked_captured_documents(root, &selection, || {})?;
    if !input
        .attachments
        .iter()
        .zip(&attachments)
        .all(|(expected, native)| expected.matches(native))
    {
        return Err(AgentError::new("stale_packet"));
    }
    let folder = packet_export::export_reviewed(root, &documents, || {
        staged();
        tools::recheck_documents(root, &documents.version)
            .map_err(|error| VacancyError::new(error.code))
    })
    .map_err(|error| AgentError::new(error.code))?;
    Ok(ExportedReview {
        operation: documents.version.operation,
        version: documents.version.version,
        attachments,
        folder,
    })
}

#[tauri::command]
pub(crate) async fn export_captured_packet_attachments<R: Runtime>(
    window: WebviewWindow<R>,
    message: Request<'_>,
) -> Result<ExportedReview> {
    let InvokeBody::Json(body) = message.body() else {
        return Err(AgentError::new("validation"));
    };
    let input = request(window.label(), body)?;
    let root = window
        .app_handle()
        .path()
        .app_local_data_dir()
        .map_err(|_| unavailable())?;
    local(move || export_reviewed(&root, input)).await
}
