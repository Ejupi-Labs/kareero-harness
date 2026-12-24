//! Main-window boundary for the Linux Word copy chooser. The core retains all
//! source, destination and ticket authority.
use crate::campaign_document_packet::saved_cv::word_copy::{Owner, Pending};
use gtk::{FileChooserAction, FileChooserNative, ResponseType, prelude::*};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::{
    AppHandle, Manager, State, Url, WebviewWindow,
    ipc::{InvokeBody, Request},
};
use tokio::sync::oneshot;

const INPUT_LIMIT: usize = 512 * 1024;

#[derive(Default)]
pub(crate) struct CommandOwner {
    native: Owner,
    generation: Arc<AtomicU64>,
}

#[derive(Clone)]
struct Visit {
    generation: Arc<AtomicU64>,
    original: u64,
}

impl Visit {
    fn current(&self) -> bool {
        self.generation.load(Ordering::Acquire) == self.original
    }
}

impl CommandOwner {
    fn visit(&self) -> Visit {
        Visit {
            generation: self.generation.clone(),
            original: self.generation.load(Ordering::Acquire),
        }
    }

    fn retire(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.native.retire();
    }
}

pub(crate) fn retire(app: &AppHandle) {
    if let Some(owner) = app.try_state::<CommandOwner>() {
        owner.retire();
    }
    if gtk::is_initialized() && gtk::is_initialized_main_thread() {
        close_retired_dialog();
    } else {
        let _ = app.run_on_main_thread(close_retired_dialog);
    }
}

struct Budget(usize);

impl Write for Budget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or(io::ErrorKind::InvalidData)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn input<'a>(label: &str, body: &'a InvokeBody) -> Option<&'a Value> {
    let InvokeBody::Json(envelope) = body else {
        return None;
    };
    let outer = envelope.as_object()?;
    if label != "main" || outer.len() != 1 || !outer.get("input")?.is_object() {
        return None;
    }
    serde_json::to_writer(Budget(INPUT_LIMIT), envelope).ok()?;
    Some(envelope)
}

fn local_document(url: &Url, development: bool) -> bool {
    let bundled = matches!(
        (url.scheme(), url.host_str()),
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost"))
    ) && url.port().is_none();
    let dev = development
        && url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port() == Some(1420);
    (bundled || dev)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "" | "/" | "/index.html")
}

fn is_local_main(window: &WebviewWindow) -> bool {
    window.label() == "main"
        && window
            .url()
            .is_ok_and(|url| local_document(&url, cfg!(debug_assertions)))
}

fn job(
    window: &WebviewWindow,
    owner: &CommandOwner,
    request: &Request<'_>,
) -> Option<(Visit, PathBuf, Value)> {
    let visit = owner.visit();
    let envelope = input(window.label(), request.body())?;
    if !is_local_main(window) {
        return None;
    }
    let root = window.app_handle().path().app_local_data_dir().ok()?;
    visit.current().then(|| (visit, root, envelope.clone()))
}

fn unavailable() -> Value {
    json!({"state":"unavailable"})
}

#[derive(Debug, Eq, PartialEq)]
enum Choice {
    Folder(PathBuf),
    Cancelled,
    Failed,
}

fn selection(response: ResponseType, path: Option<PathBuf>) -> Choice {
    match (response, path) {
        (ResponseType::Accept, Some(path)) if path.is_absolute() => Choice::Folder(path),
        (ResponseType::Cancel | ResponseType::DeleteEvent, _) => Choice::Cancelled,
        _ => Choice::Failed,
    }
}

type Pick = (Pending, Option<PathBuf>);

struct ActiveChooser {
    window: WebviewWindow,
    visit: Visit,
    pending: Pending,
    dialog: FileChooserNative,
    response: oneshot::Sender<Option<Pick>>,
}

thread_local! {
    static ACTIVE_CHOOSER: RefCell<Option<ActiveChooser>> = const { RefCell::new(None) };
}

fn current_parent(window: &WebviewWindow) -> Option<gtk::ApplicationWindow> {
    if !is_local_main(window) {
        return None;
    }
    let parent = window.gtk_window().ok()?;
    let main = window.get_webview_window("main")?.gtk_window().ok()?;
    (parent == main && !parent.in_destruction() && parent.is_visible() && parent.is_mapped())
        .then_some(parent)
}

fn parented(dialog: &FileChooserNative, parent: &gtk::ApplicationWindow) -> bool {
    dialog
        .transient_for()
        .is_some_and(|actual| actual == *parent.upcast_ref::<gtk::Window>())
}

fn close_retired_dialog() {
    let retired = ACTIVE_CHOOSER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let stale = slot
            .as_ref()
            .is_some_and(|active| !active.visit.current() || !active.pending.current());
        if stale { slot.take() } else { None }
    });
    if let Some(active) = retired {
        active.dialog.destroy();
        let _ = active.response.send(None);
    }
}

fn resolve_dialog(dialog: &FileChooserNative, reply: ResponseType) {
    let active = ACTIVE_CHOOSER.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|active| active.dialog == *dialog) {
            slot.take()
        } else {
            None
        }
    });
    let Some(active) = active else { return };
    let attached = active.visit.current()
        && active.pending.current()
        && current_parent(&active.window).is_some_and(|parent| parented(dialog, &parent));
    let selected = if attached {
        let path = (reply == ResponseType::Accept)
            .then(|| dialog.filename())
            .flatten();
        match selection(reply, path) {
            Choice::Folder(path) => Some((active.pending, Some(path))),
            Choice::Cancelled => Some((active.pending, None)),
            Choice::Failed => None,
        }
    } else {
        None
    };
    dialog.destroy();
    let _ = active.response.send(selected);
}

fn show_dialog(
    window: WebviewWindow,
    visit: Visit,
    pending: Pending,
    response: oneshot::Sender<Option<Pick>>,
) {
    close_retired_dialog();
    if !visit.current() || !pending.current() || ACTIVE_CHOOSER.with(|slot| slot.borrow().is_some())
    {
        let _ = response.send(None);
        return;
    }
    let Some(parent) =
        current_parent(&window).filter(|parent| parent.is_active() && parent.has_toplevel_focus())
    else {
        let _ = response.send(None);
        return;
    };
    let dialog = FileChooserNative::new(
        Some(&pending.title()),
        Some(&parent),
        FileChooserAction::SelectFolder,
        Some(pending.accept_label()),
        Some("Cancel"),
    );
    dialog.set_modal(true);
    dialog.set_local_only(true);
    dialog.set_select_multiple(false);
    dialog.set_create_folders(false);
    if !parented(&dialog, &parent) || !visit.current() || !pending.current() {
        dialog.destroy();
        let _ = response.send(None);
        return;
    }
    dialog.connect_response(resolve_dialog);
    let _ = ACTIVE_CHOOSER.with(|slot| {
        slot.replace(Some(ActiveChooser {
            window,
            visit,
            pending,
            dialog: dialog.clone(),
            response,
        }))
    });
    dialog.show();
}

async fn native_choice(window: WebviewWindow, visit: Visit, pending: Pending) -> Option<Pick> {
    let (sender, receiver) = oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || show_dialog(parent, visit, pending, sender))
        .ok()?;
    receiver.await.ok().flatten()
}

#[tauri::command]
pub(crate) async fn review_campaign_word_copy(
    window: WebviewWindow,
    state: State<'_, CommandOwner>,
    request: Request<'_>,
) -> Result<Value, ()> {
    let Some((visit, root, envelope)) = job(&window, &state, &request) else {
        return Ok(unavailable());
    };
    let worker = visit.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        if worker.current() {
            Owner::review("main", &root, &envelope)
        } else {
            unavailable()
        }
    })
    .await;
    Ok(if visit.current() {
        reply.unwrap_or_else(|_| unavailable())
    } else {
        unavailable()
    })
}

#[tauri::command]
pub(crate) async fn choose_campaign_word_copy_folder(
    window: WebviewWindow,
    state: State<'_, CommandOwner>,
    request: Request<'_>,
) -> Result<Value, ()> {
    let Some((visit, root, envelope)) = job(&window, &state, &request) else {
        return Ok(unavailable());
    };
    let native = state.native.clone();
    let worker = visit.clone();
    let Ok(Ok(pending)) = tauri::async_runtime::spawn_blocking(move || {
        if worker.current() {
            native.begin("main", &root, &envelope)
        } else {
            Err(())
        }
    })
    .await
    else {
        return Ok(unavailable());
    };
    let Some((pending, path)) = native_choice(window, visit.clone(), pending).await else {
        return Ok(unavailable());
    };
    let worker = visit.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        if worker.current() && pending.current() {
            pending.choose(path.as_deref())
        } else {
            unavailable()
        }
    })
    .await;
    Ok(if visit.current() {
        reply.unwrap_or_else(|_| unavailable())
    } else {
        unavailable()
    })
}

#[tauri::command]
pub(crate) async fn finish_campaign_word_copy(
    window: WebviewWindow,
    state: State<'_, CommandOwner>,
    request: Request<'_>,
) -> Result<Value, ()> {
    let Some((visit, root, envelope)) = job(&window, &state, &request) else {
        return Ok(unavailable());
    };
    let native = state.native.clone();
    let worker = visit.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        if worker.current() {
            native.finish("main", &root, &envelope)
        } else {
            unavailable()
        }
    })
    .await;
    // A worker loss cannot distinguish failure before work from publication.
    if visit.current() {
        Ok(reply.unwrap_or(Value::Null))
    } else {
        Ok(Value::Null)
    }
}

#[cfg(test)]
#[path = "campaign_word_copy_command_tests.rs"]
mod tests;
