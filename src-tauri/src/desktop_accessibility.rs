use serde::Serialize;
use tauri::{Runtime, WebviewWindow};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(all(test, target_os = "linux"))]
mod tests;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Disposition {
    Unsupported,
    #[cfg(target_os = "linux")]
    Retired,
    #[cfg(target_os = "linux")]
    Dispatched,
}

pub(crate) fn announce<R: Runtime>(window: &WebviewWindow<R>, message: &str) -> Disposition {
    #[cfg(target_os = "linux")]
    return linux::announce(window, message);

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, message);
        Disposition::Unsupported
    }
}
