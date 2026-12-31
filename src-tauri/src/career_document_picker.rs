//! Native ownership of one explicitly selected document snapshot.
use crate::{
    career_documents::{self, DocumentStore, InspectedDocument, StoredDocument},
    vacancies::VacancyError,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
};

mod photo_source;
#[cfg(test)]
mod photo_tests;

const MAX_SOURCE: u64 = 16 * 1024 * 1024;
fn invalid() -> VacancyError {
    VacancyError::new("document_invalid")
}
fn conflict() -> VacancyError {
    VacancyError::new("document_conflict")
}

#[derive(Default)]
struct State {
    generation: u64,
    choosing: Option<u64>,
    photo_choosing: bool,
    selected: Option<InspectedDocument>,
}
#[derive(Default)]
pub(crate) struct SelectionOwner(Mutex<State>);
struct ChoiceGuard {
    owner: Arc<SelectionOwner>,
    generation: u64,
}
struct PhotoChoiceGuard {
    owner: Arc<SelectionOwner>,
}
impl Drop for PhotoChoiceGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = self.owner.0.lock() {
            state.photo_choosing = false;
        }
    }
}
impl Drop for ChoiceGuard {
    fn drop(&mut self) {
        let _ = self.owner.finish(self.generation, None);
    }
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum Duplicate {
    None,
    Unavailable,
    Match {
        #[serde(rename = "fileVersionId")]
        file_version_id: String,
        filename: String,
    },
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inspection {
    token: String,
    filename: String,
    format: String,
    content_digest: String,
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    duplicate: Duplicate,
}
#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub(crate) enum Choice {
    Inspected { document: Inspection },
    CancelledOrUnavailable,
    Unsupported,
    Unavailable,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ImportInput {
    token: String,
    content_digest: String,
    interpretation: String,
    parent_version_id: Option<String>,
    operation_id: String,
}

impl SelectionOwner {
    fn is_current(&self, generation: u64) -> bool {
        self.0
            .lock()
            .is_ok_and(|state| state.choosing == Some(generation) && state.generation == generation)
    }
    fn begin(&self) -> Result<u64, VacancyError> {
        let mut state = self.0.lock().map_err(|_| VacancyError::store())?;
        if state.choosing.is_some() || state.photo_choosing {
            return Err(conflict());
        }
        state.generation = state.generation.checked_add(1).ok_or_else(conflict)?;
        state.selected = None;
        state.choosing = Some(state.generation);
        Ok(state.generation)
    }
    fn finish(
        &self,
        generation: u64,
        item: Option<InspectedDocument>,
    ) -> Result<bool, VacancyError> {
        let mut state = self.0.lock().map_err(|_| VacancyError::store())?;
        if state.choosing != Some(generation) {
            return Err(conflict());
        }
        state.choosing = None;
        if state.generation != generation {
            return Ok(false);
        }
        state.selected = item;
        Ok(true)
    }
    pub(crate) fn abandon(&self) -> Result<(), VacancyError> {
        let mut state = self.0.lock().map_err(|_| VacancyError::store())?;
        state.generation = state.generation.checked_add(1).ok_or_else(conflict)?;
        state.selected = None;
        Ok(())
    }
    fn begin_photo(self: &Arc<Self>) -> Result<PhotoChoiceGuard, VacancyError> {
        let mut state = self.0.lock().map_err(|_| VacancyError::store())?;
        if state.choosing.is_some() || state.photo_choosing {
            return Err(conflict());
        }
        state.photo_choosing = true;
        Ok(PhotoChoiceGuard {
            owner: Arc::clone(self),
        })
    }
    fn accept_path(&self, root: &Path, generation: u64, path: Option<&Path>) -> Choice {
        if !self.is_current(generation) {
            let _ = self.finish(generation, None);
            return Choice::Unavailable;
        }
        let Some(path) = path else {
            return if self.finish(generation, None).unwrap_or(false) {
                Choice::CancelledOrUnavailable
            } else {
                Choice::Unavailable
            };
        };
        let inspected =
            read_selected(path).and_then(|(name, bytes)| career_documents::inspect(&name, bytes));
        let inspected = match inspected {
            Ok(value) => value,
            Err(error) => {
                let _ = self.finish(generation, None);
                return if error.code == "document_unsupported" {
                    Choice::Unsupported
                } else {
                    Choice::Unavailable
                };
            }
        };
        if !self.is_current(generation) {
            let _ = self.finish(generation, None);
            return Choice::Unavailable;
        }
        let duplicate = match DocumentStore::new(root).find_duplicate(&inspected) {
            Ok(Some(value)) => Duplicate::Match {
                file_version_id: value.file_version_id,
                filename: value.filename,
            },
            Ok(None) => Duplicate::None,
            Err(_) => Duplicate::Unavailable,
        };
        let meta = inspected.metadata();
        let view = Inspection {
            token: meta.token.clone(),
            filename: meta.filename.clone(),
            format: meta.format.clone(),
            content_digest: meta.content_digest.clone(),
            byte_length: meta.byte_length,
            text: inspected.text().map(str::to_owned),
            duplicate,
        };
        if self.finish(generation, Some(inspected)).unwrap_or(false) {
            Choice::Inspected { document: view }
        } else {
            Choice::Unavailable
        }
    }
    fn import(&self, root: &Path, input: ImportInput) -> Result<StoredDocument, VacancyError> {
        let state = self.0.lock().map_err(|_| VacancyError::store())?;
        if state.choosing.is_some() {
            return Err(conflict());
        }
        let selected = state.selected.as_ref().ok_or_else(conflict)?;
        let valid_id = |id: &str| {
            uuid::Uuid::parse_str(id).is_ok_and(|value| {
                value.get_version_num() == 4
                    && value.get_variant() == uuid::Variant::RFC4122
                    && value.hyphenated().to_string() == id
            })
        };
        let metadata = selected.metadata();
        let valid_role = match metadata.format.as_str() {
            "pdf" | "docx" => input.interpretation == "document",
            "text" | "markdown" => matches!(
                input.interpretation.as_str(),
                "narrative" | "fact_candidate"
            ),
            _ => false,
        };
        if input.token != metadata.token
            || input.content_digest != metadata.content_digest
            || !valid_id(&input.operation_id)
            || input
                .parent_version_id
                .as_deref()
                .is_some_and(|id| !valid_id(id))
            || !valid_role
        {
            return Err(conflict());
        }
        if input.parent_version_id.is_some() && !root.exists() {
            return Err(conflict());
        }
        crate::data_folder::create(root).map_err(|_| VacancyError::store())?;
        DocumentStore::new(root).import(
            selected,
            &input.token,
            &input.content_digest,
            &input.interpretation,
            input.parent_version_id.as_deref(),
            &input.operation_id,
        )
    }
}

fn read_selected(path: &Path) -> Result<(String, Vec<u8>), VacancyError> {
    if !fs::symlink_metadata(path)
        .map_err(|_| invalid())?
        .file_type()
        .is_file()
    {
        return Err(invalid());
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(invalid)?
        .to_owned();
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file: File = options.open(path).map_err(|_| invalid())?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
            GetFileInformationByHandle, GetFileType,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let handle = file.as_raw_handle();
        if !unsafe {
            GetFileType(handle) == FILE_TYPE_DISK
                && GetFileInformationByHandle(handle, &mut info) != 0
        } || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(invalid());
        }
    }
    let before = file.metadata().map_err(|_| invalid())?;
    if !before.is_file() || before.len() == 0 || before.len() > MAX_SOURCE {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    let after = file.metadata().map_err(|_| invalid())?;
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_SOURCE
        || bytes.len() as u64 != before.len()
        || before.len() != after.len()
        || before.modified().map_err(|_| invalid())? != after.modified().map_err(|_| invalid())?
    {
        return Err(invalid());
    }
    Ok((name, bytes))
}

#[derive(Clone, Copy)]
enum PickerKind {
    Document,
    Photo,
}

impl PickerKind {
    fn title(self) -> &'static str {
        match self {
            Self::Document => "Choose a career document",
            Self::Photo => "Choose a CV photo",
        }
    }
}

#[cfg(target_os = "linux")]
async fn native_choice(
    window: tauri::WebviewWindow,
    kind: PickerKind,
    is_current: impl Fn() -> bool + Send + Sync + 'static,
) -> Option<std::path::PathBuf> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let main_window = window.clone();
    if window
        .run_on_main_thread(move || {
            use gtk::prelude::*;
            let path = (|| {
                if !is_current() {
                    return None;
                }
                let parent = main_window.gtk_window().ok()?;
                let dialog = gtk::FileChooserNative::new(
                    Some(kind.title()),
                    Some(&parent),
                    gtk::FileChooserAction::Open,
                    Some("Open"),
                    Some("Cancel"),
                );
                dialog.set_modal(true);
                if matches!(kind, PickerKind::Photo) {
                    dialog.set_select_multiple(false);
                    dialog.set_local_only(true);
                    let filter = gtk::FileFilter::new();
                    filter.set_name(Some("JPEG or PNG"));
                    filter.add_mime_type("image/jpeg");
                    filter.add_mime_type("image/png");
                    dialog.add_filter(filter);
                }
                let attached = dialog
                    .transient_for()
                    .is_some_and(|value| value == *parent.upcast_ref::<gtk::Window>());
                let result =
                    if attached && is_current() && dialog.run() == gtk::ResponseType::Accept {
                        dialog.filename()
                    } else {
                        None
                    };
                dialog.destroy();
                result
            })();
            let _ = sender.send(path);
        })
        .is_err()
    {
        return None;
    }
    receiver.await.ok().flatten()
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
async fn native_choice(
    window: tauri::WebviewWindow,
    kind: PickerKind,
    is_current: impl Fn() -> bool + Send + Sync + 'static,
) -> Option<std::path::PathBuf> {
    if !is_current() {
        return None;
    }
    let dialog = rfd::AsyncFileDialog::new()
        .set_title(kind.title())
        .set_parent(&window);
    let dialog = match kind {
        PickerKind::Document => dialog.add_filter("Documents", &["pdf", "docx", "txt", "md"]),
        PickerKind::Photo => dialog.add_filter("JPEG or PNG", &["jpg", "jpeg", "png"]),
    };
    if !is_current() {
        return None;
    }
    dialog.pick_file().await.map(|file| file.path().to_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
async fn native_choice(
    _window: tauri::WebviewWindow,
    _kind: PickerKind,
    _is_current: impl Fn() -> bool + Send + Sync + 'static,
) -> Option<std::path::PathBuf> {
    None
}

#[tauri::command]
pub(crate) async fn choose_career_document(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, std::sync::Arc<SelectionOwner>>,
) -> Result<Choice, VacancyError> {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    use tauri::Manager;
    if window.label() != "main"
        || window.window_handle().is_err()
        || window.display_handle().is_err()
    {
        return Err(conflict());
    }
    let root = window
        .app_handle()
        .path()
        .app_local_data_dir()
        .map_err(|_| VacancyError::store())?;
    let owner = state.inner().clone();
    let generation = owner.begin()?;
    let guard = ChoiceGuard { owner, generation };
    // Keep ownership until the native dialog actually closes, even if the caller disappears.
    tauri::async_runtime::spawn(async move {
        let path = native_choice(window, PickerKind::Document, || true).await;
        crate::vacancy_commands::local(move || {
            Ok(guard
                .owner
                .accept_path(&root, guard.generation, path.as_deref()))
        })
        .await
    })
    .await
    .map_err(|_| VacancyError::store())?
}

fn live_main_window(window: &tauri::WebviewWindow) -> bool {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    use tauri::Manager;
    if window.label() != "main" {
        return false;
    }
    let Some(main) = window.app_handle().get_webview_window("main") else {
        return false;
    };
    matches!((window.window_handle(), main.window_handle()), (Ok(old), Ok(current)) if old.as_raw() == current.as_raw())
        && matches!((window.display_handle(), main.display_handle()), (Ok(old), Ok(current)) if old.as_raw() == current.as_raw())
}

/// One provisional image. The calling composition owns all staging and
/// persistence. A cancelled invocation cannot release its reservation while
/// the actual native dialog or bounded worker is still running.
pub(crate) async fn choose_cv_photo(
    window: tauri::WebviewWindow,
    owner: Arc<SelectionOwner>,
    is_current: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<Option<cv_photo::Asset>, VacancyError> {
    if !live_main_window(&window) || !is_current() {
        return Ok(None);
    }
    let guard = owner.begin_photo()?;
    let checked_window = window.clone();
    let current = Arc::new(move || live_main_window(&checked_window) && is_current());
    let delivery_current = Arc::clone(&current);
    let result = tauri::async_runtime::spawn(async move {
        let dialog_current = Arc::clone(&current);
        let path = native_choice(window, PickerKind::Photo, move || dialog_current()).await;
        let Some(path) = path.filter(|_| current()) else {
            return Ok(None);
        };
        let worker_current = Arc::clone(&current);
        let captured = crate::vacancy_commands::local(move || {
            let _reservation = guard;
            if !worker_current() {
                return Ok(None);
            }
            let captured = photo_source::with_photo_bytes(
                &path,
                || worker_current(),
                |_| Ok(()),
                |bytes| cv_photo::Asset::capture(bytes).map_err(|_| photo_source::unavailable()),
            );
            if !worker_current() {
                return Ok(None);
            }
            captured.map(Some)
        })
        .await;
        if current() { captured } else { Ok(None) }
    })
    .await
    .map_err(|_| VacancyError::store())?;
    if delivery_current() { result } else { Ok(None) }
}
#[tauri::command]
pub(crate) async fn import_career_document(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<SelectionOwner>>,
    input: ImportInput,
) -> Result<StoredDocument, VacancyError> {
    use tauri::Manager;
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|_| VacancyError::store())?;
    let owner = state.inner().clone();
    crate::vacancy_commands::local(move || owner.import(&root, input)).await
}
#[tauri::command]
pub(crate) async fn abandon_career_document_selection(
    state: tauri::State<'_, std::sync::Arc<SelectionOwner>>,
) -> Result<(), VacancyError> {
    state.abandon()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::career_documents::DocumentMember;
    use std::io::{Cursor, Write};
    use uuid::Uuid;
    fn request(view: &Inspection) -> ImportInput {
        ImportInput {
            token: view.token.clone(),
            content_digest: view.content_digest.clone(),
            interpretation: "document".into(),
            parent_version_id: None,
            operation_id: Uuid::new_v4().to_string(),
        }
    }
    fn member(item: &StoredDocument) -> DocumentMember {
        DocumentMember {
            file_version_id: item.file_version_id.clone(),
            filename: item.filename.clone(),
            content_digest: item.content_digest.clone(),
        }
    }
    #[test]
    fn empty_profile_cancel_and_explicit_import_keep_exact_snapshots_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let writer_root = std::env::var_os("KAREERO_SYNTHETIC_DOCUMENT_WRITE_ROOT");
        let workspace = writer_root.as_deref().map(Path::new).unwrap_or(dir.path());
        let root = workspace.join("profile");
        let owner = SelectionOwner::default();
        let generation = owner.begin().unwrap();
        assert!(owner.begin().is_err());
        assert!(matches!(
            owner.accept_path(&root, generation, None),
            Choice::CancelledOrUnavailable
        ));
        assert!(!root.exists());
        let pdf = b"%PDF-1.7\nSynthetic source";
        let source = workspace.join("original.pdf");
        fs::write(&source, pdf).unwrap();
        let view = match owner.accept_path(&root, owner.begin().unwrap(), Some(&source)) {
            Choice::Inspected { document } => document,
            _ => panic!("expected inspection"),
        };
        assert!(!root.exists());
        let mut wrong = request(&view);
        wrong.token = Uuid::new_v4().to_string();
        assert!(owner.import(&root, wrong).is_err());
        assert!(!root.exists());
        fs::write(&source, b"%PDF-1.7\nChanged after inspection").unwrap();
        let saved = owner.import(&root, request(&view)).unwrap();
        assert_eq!(
            DocumentStore::new(&root)
                .read_verified_members(&[member(&saved)])
                .unwrap()[0]
                .bytes,
            pdf
        );
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file("[Content_Types].xml", options).unwrap();
        archive.write_all(b"<Types/>").unwrap();
        archive.start_file("word/document.xml", options).unwrap();
        archive
            .write_all(b"<document>synthetic</document>")
            .unwrap();
        let docx = archive.finish().unwrap().into_inner();
        let path = workspace.join("original.docx");
        fs::write(&path, &docx).unwrap();
        let view = match owner.accept_path(&root, owner.begin().unwrap(), Some(&path)) {
            Choice::Inspected { document } => document,
            _ => panic!("expected inspection"),
        };
        let second = owner.import(&root, request(&view)).unwrap();
        let reopened = DocumentStore::new(&root);
        let members = reopened
            .read_verified_members(&[member(&saved), member(&second)])
            .unwrap();
        assert_eq!(members[0].bytes, pdf);
        assert_eq!(members[1].bytes, docx);
        assert_eq!(reopened.list_documents(None).unwrap().documents.len(), 2);
        if writer_root.is_some() {
            let receipt = serde_json::json!({"pdfId":saved.file_version_id,"pdfDigest":saved.content_digest,"docxId":second.file_version_id,"docxDigest":second.content_digest});
            fs::write(
                workspace.join("synthetic-receipt.json"),
                serde_json::to_vec(&receipt).unwrap(),
            )
            .unwrap();
            return;
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "career_document_picker::tests::cold_document_reader_child",
                "--nocapture",
            ])
            .env("KAREERO_SYNTHETIC_DOCUMENT_ROOT", &root)
            .env("KAREERO_SYNTHETIC_DOCUMENT_PDF_ID", &saved.file_version_id)
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_PDF_DIGEST",
                &saved.content_digest,
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_DOCX_ID",
                &second.file_version_id,
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_DOCX_DIGEST",
                &second.content_digest,
            )
            .env("KAREERO_SYNTHETIC_DOCUMENT_DOCX_SOURCE", &path)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
    #[test]
    fn exact_document_bytes_survive_writer_exit_and_read_only_cold_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let writer = std::process::Command::new(&exe)
            .args(["--exact", "career_document_picker::tests::empty_profile_cancel_and_explicit_import_keep_exact_snapshots_after_reopen", "--nocapture"])
            .env("KAREERO_SYNTHETIC_DOCUMENT_WRITE_ROOT", dir.path())
            .output().unwrap();
        assert!(writer.status.success());
        assert!(String::from_utf8_lossy(&writer.stdout).contains("1 passed"));
        let receipt: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join("synthetic-receipt.json")).unwrap())
                .unwrap();
        let profile = dir.path().join("profile");
        let database = profile.join("career-documents.sqlite3");
        let before = fs::read(&database).unwrap();
        let reader = std::process::Command::new(exe)
            .args([
                "--exact",
                "career_document_picker::tests::cold_document_reader_child",
                "--nocapture",
            ])
            .env("KAREERO_SYNTHETIC_DOCUMENT_ROOT", &profile)
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_PDF_ID",
                receipt["pdfId"].as_str().unwrap(),
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_PDF_DIGEST",
                receipt["pdfDigest"].as_str().unwrap(),
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_DOCX_ID",
                receipt["docxId"].as_str().unwrap(),
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_DOCX_DIGEST",
                receipt["docxDigest"].as_str().unwrap(),
            )
            .env(
                "KAREERO_SYNTHETIC_DOCUMENT_DOCX_SOURCE",
                dir.path().join("original.docx"),
            )
            .output()
            .unwrap();
        assert!(reader.status.success());
        assert!(String::from_utf8_lossy(&reader.stdout).contains("1 passed"));
        assert_eq!(fs::read(&database).unwrap(), before);
    }
    #[test]
    fn cold_document_reader_child() {
        let Some(root) = std::env::var_os("KAREERO_SYNTHETIC_DOCUMENT_ROOT") else {
            return;
        };
        let pdf = DocumentMember {
            file_version_id: std::env::var("KAREERO_SYNTHETIC_DOCUMENT_PDF_ID").unwrap(),
            filename: "original.pdf".into(),
            content_digest: std::env::var("KAREERO_SYNTHETIC_DOCUMENT_PDF_DIGEST").unwrap(),
        };
        let docx = DocumentMember {
            file_version_id: std::env::var("KAREERO_SYNTHETIC_DOCUMENT_DOCX_ID").unwrap(),
            filename: "original.docx".into(),
            content_digest: std::env::var("KAREERO_SYNTHETIC_DOCUMENT_DOCX_DIGEST").unwrap(),
        };
        let members = DocumentStore::new(Path::new(&root))
            .read_verified_members(&[pdf, docx])
            .unwrap();
        assert_eq!(members[0].bytes, b"%PDF-1.7\nSynthetic source");
        assert_eq!(
            members[1].bytes,
            fs::read(std::env::var_os("KAREERO_SYNTHETIC_DOCUMENT_DOCX_SOURCE").unwrap()).unwrap()
        );
    }
    #[test]
    fn abandoned_dialog_and_invalid_file_do_not_authorize_import() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("profile");
        let owner = SelectionOwner::default();
        let old = owner.begin().unwrap();
        owner.abandon().unwrap();
        let source = dir.path().join("sample.pdf");
        fs::write(&source, b"%PDF-1.7\nsynthetic").unwrap();
        assert!(matches!(
            owner.accept_path(&root, old, Some(&source)),
            Choice::Unavailable
        ));
        let invalid = dir.path().join("bad.pdf");
        fs::write(&invalid, b"not a PDF").unwrap();
        assert!(matches!(
            owner.accept_path(&root, owner.begin().unwrap(), Some(&invalid)),
            Choice::Unavailable
        ));
        let unsupported = dir.path().join("source.exe");
        fs::write(&unsupported, b"synthetic").unwrap();
        assert!(matches!(
            owner.accept_path(&root, owner.begin().unwrap(), Some(&unsupported)),
            Choice::Unsupported
        ));
        let large = dir.path().join("large.pdf");
        File::create(&large)
            .unwrap()
            .set_len(MAX_SOURCE + 1)
            .unwrap();
        assert!(matches!(
            owner.accept_path(&root, owner.begin().unwrap(), Some(&large)),
            Choice::Unavailable
        ));
        assert!(!root.exists());
    }
}
