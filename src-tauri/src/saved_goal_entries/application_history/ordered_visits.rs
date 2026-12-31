//! Application history does its storage work on a worker, one visit at a time.
//! A command takes its place when its task first runs, so a second press never
//! overlaps a save which is still running. Two commands dispatched almost
//! together can change places.
use super::*;

/// One accepted command with the window and caller which sent it.
pub(super) struct HistoryVisit<R: tauri::Runtime> {
    pub(super) window: WebviewWindow<R>,
    pub(super) entries: Arc<Entries>,
    pub(super) caller: Caller,
}

impl<R: tauri::Runtime> HistoryVisit<R> {
    pub(super) fn issuer(&self) -> Result<Arc<dyn ApplicantAuthority>, Unavailable> {
        applicant_issuer(&self.window, ApplicantPurpose::PriorApplicationHistory).ok_or(Unavailable)
    }
}

/// Run `visit` on a worker and release its value only while the entry named by
/// `shown` is still in view. The turn lasts until that check, and also until
/// the worker ends when nobody waits for its reply any more.
pub(super) async fn visit_in_order<R: tauri::Runtime, T: Send + 'static>(
    window: &WebviewWindow<R>,
    state: &Arc<Entries>,
    visit: impl FnOnce(&HistoryVisit<R>) -> Result<T, Unavailable> + Send + 'static,
    shown: impl FnOnce(&T) -> Uuid,
) -> Result<T, Unavailable> {
    let caller = Caller::from_window(window)?;
    let turn = Arc::new(Arc::clone(&state.1).lock_owned().await);
    let accepted = HistoryVisit {
        window: window.clone(),
        entries: Arc::clone(state),
        caller: caller.clone(),
    };
    let working = Arc::clone(&turn);
    let value = tauri::async_runtime::spawn_blocking(move || {
        let _turn = working;
        // The window may have changed while this visit waited for its turn.
        if Caller::from_window(&accepted.window)? != accepted.caller {
            return Err(Unavailable);
        }
        visit(&accepted)
    })
    .await
    .map_err(|_| Unavailable)??;
    // Retire a reply whose entry was left while the worker was running. After
    // an uncertain save the page can still check the original result.
    if Caller::from_window(window)? != caller || state.get(&caller, shown(&value)).is_err() {
        return Err(Unavailable);
    }
    drop(turn);
    Ok(value)
}
