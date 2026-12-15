use super::Disposition;
use gtk::glib::{Type, subclass::SignalId};
use gtk::prelude::*;
use tauri::{Manager, Runtime, WebviewWindow};

/// A changed owner retires the action even if the notification was unavailable.
pub(super) fn deliver<Emit: FnOnce()>(
    current: impl Fn() -> bool,
    prepare: impl FnOnce() -> Option<Emit>,
) -> Disposition {
    if !current() {
        return Disposition::Retired;
    }
    let emit = prepare();
    if !current() {
        return Disposition::Retired;
    }
    let Some(emit) = emit else {
        return Disposition::Unsupported;
    };
    emit();
    Disposition::Dispatched
}

pub(super) fn compatible(result: Type, args: &[Type]) -> bool {
    result == Type::UNIT && args == [Type::STRING, Type::I32]
}

fn bundled(url: &tauri::Url) -> bool {
    matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    ) && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "" | "/" | "/index.html")
}

pub(super) fn announce<R: Runtime>(window: &WebviewWindow<R>, message: &str) -> Disposition {
    // WebKitGTK invokes this synchronous command on the UI thread. Never queue
    // an outcome for a later window or deliver from a different thread.
    if !gtk::is_initialized() {
        return Disposition::Unsupported;
    }
    if !gtk::is_initialized_main_thread() {
        return Disposition::Retired;
    }
    let Ok(parent) = window.gtk_window() else {
        return Disposition::Retired;
    };
    deliver(
        || {
            window.url().is_ok_and(|url| bundled(&url))
                && window
                    .get_webview_window("main")
                    .and_then(|current| current.gtk_window().ok())
                    .as_ref()
                    == Some(&parent)
                && !parent.in_destruction()
                && parent.is_visible()
                && parent.is_mapped()
                && parent.is_active()
                && parent.has_toplevel_focus()
        },
        || {
            let accessible = parent.accessible()?;
            // Older ATK deployments can lack this signal. Check the actual
            // object signature without linking a newer ATK entry point.
            let signal = SignalId::lookup("notification", accessible.type_())?;
            let query = signal.query();
            let args = query
                .param_types()
                .iter()
                .map(|arg| arg.type_())
                .collect::<Vec<_>>();
            if !compatible(query.return_type().type_(), &args) {
                return None;
            }
            const ATK_LIVE_POLITE: i32 = 1;
            Some(move || accessible.emit::<()>(signal, &[&message, &ATK_LIVE_POLITE]))
        },
    )
}
