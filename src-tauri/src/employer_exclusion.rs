use serde::{Serialize, Serializer};
use tauri::WebviewWindow;

mod authority;
// The owner suppliers and ordinary access remain unavailable until integration.
#[allow(dead_code)]
mod proposal_history;
use authority::{ExclusionAccess, check_access};
#[cfg(target_os = "linux")]
pub(crate) use proposal_history::native_decisions;

impl Serialize for ExclusionAccess {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

#[derive(Serialize)]
pub(crate) struct EmployerExclusionAccess {
    status: ExclusionAccess,
}

#[tauri::command]
pub(crate) fn get_employer_exclusion_access(window: WebviewWindow) -> EmployerExclusionAccess {
    let access = if window.label() == "main" {
        // Only the shared native owner can lend a current exclusion child.
        // The ordinary goal reader supplies saved data without that authority.
        check_access(None::<&()>, |_| Err::<Option<()>, _>(()), |_| false)
    } else {
        ExclusionAccess::Unavailable
    };
    EmployerExclusionAccess { status: access }
}
