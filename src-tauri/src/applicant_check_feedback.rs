//! Present a verified outcome selected by the renderer. The operation has no
//! access to the applicant, enrollment evidence or a caller-selected target.
use crate::desktop_accessibility::{self, Disposition};
use tauri::{Runtime, WebviewWindow, ipc::InvokeBody};

#[cfg(test)]
mod tests;

fn outcome_message(body: &InvokeBody) -> Result<&'static str, ()> {
    let InvokeBody::Json(payload) = body else {
        return Err(());
    };
    let envelope = payload.as_object().filter(|map| map.len() == 1).ok_or(())?;
    let input = envelope
        .get("input")
        .and_then(|value| value.as_object())
        .filter(|map| map.len() == 1)
        .ok_or(())?;
    match input.get("outcome").and_then(|outcome| outcome.as_str()) {
        Some("current") => Ok("Enrollment confirmed. This applicant is still selected."),
        Some("historical") => Ok("Enrollment confirmed. Your current applicant has not changed."),
        _ => Err(()),
    }
}

#[tauri::command]
pub(crate) fn announce_applicant_check_outcome<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<Disposition, ()> {
    if window.label() != "main" {
        return Err(());
    }

    let message = outcome_message(request.body())?;
    Ok(desktop_accessibility::announce(&window, message))
}
