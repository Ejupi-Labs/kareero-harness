//! Explicit local source custody. Paths are read from stdin and are never echoed.
use kareero_lib::{
    career_documents::{self, DocumentMember, DocumentStore, InspectedDocument},
    career_history::{self, HistoryMapping},
    career_history_drafts::{HistoryDraftInput, HistoryDraftStore},
    vacancies::VacancyError,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

const MAX_REQUEST: u64 = 1024 * 1024;
const MAX_SOURCE: u64 = 16 * 1024 * 1024;
fn invalid() -> VacancyError {
    VacancyError::new("invalid_input")
}
fn open_source(path: &Path) -> Result<File, VacancyError> {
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
    let file = options.open(path).map_err(|_| invalid())?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
            GetFileInformationByHandle, GetFileType,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let handle = file.as_raw_handle();
        let ok = unsafe {
            GetFileType(handle) == FILE_TYPE_DISK
                && GetFileInformationByHandle(handle, &mut info) != 0
        };
        if !ok || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid());
        }
    }
    if !file.metadata().map_err(|_| invalid())?.is_file() {
        return Err(invalid());
    }
    Ok(file)
}
#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Identity {
        version: u8,
    },
    Inspect {
        version: u8,
        path: String,
        source_kind: String,
    },
    Import {
        version: u8,
        path: String,
        source_kind: String,
        token: String,
        content_digest: String,
        interpretation: String,
        parent_version_id: Option<String>,
        operation_id: String,
    },
    Check {
        version: u8,
        operation_id: String,
        token: String,
        content_digest: String,
    },
    Verify {
        version: u8,
        file_version_id: String,
        filename: String,
        content_digest: String,
    },
    HistoryPreview {
        version: u8,
        file_version_id: String,
        content_digest: String,
        mapping: HistoryMapping,
    },
    HistoryMap {
        version: u8,
        input: HistoryDraftInput,
    },
    HistoryShow {
        version: u8,
        operation_id: String,
    },
}
fn source(
    path: &str,
    kind: &str,
) -> Result<(InspectedDocument, Option<career_history::HistorySummary>), VacancyError> {
    if path.is_empty() || path.len() > 4096 || path.contains('\0') {
        return Err(invalid());
    }
    let path = Path::new(path);
    if !fs::symlink_metadata(path)
        .map_err(|_| invalid())?
        .file_type()
        .is_file()
    {
        return Err(invalid());
    }
    let file = open_source(path)?;
    let meta = file.metadata().map_err(|_| invalid())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SOURCE {
        return Err(invalid());
    }
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(invalid)?;
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_SOURCE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    let after = file.metadata().map_err(|_| invalid())?;
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_SOURCE
        || bytes.len() as u64 != meta.len()
        || meta.len() != after.len()
        || meta.modified().map_err(|_| invalid())? != after.modified().map_err(|_| invalid())?
    {
        return Err(invalid());
    }
    match kind {
        "document" => Ok((career_documents::inspect(name, bytes)?, None)),
        "history" => {
            let preview = career_history::inspect_history(bytes)?;
            let summary = preview.summary();
            Ok((
                career_documents::inspect_history_document(name, &preview)?,
                Some(summary),
            ))
        }
        _ => Err(invalid()),
    }
}
fn run(request: Request, profile: &Path) -> Result<Value, VacancyError> {
    let store = DocumentStore::new(profile);
    match request {
        Request::Identity { version: 1 } => Ok(
            json!({"version":1,"status":"identity","profileIdentifier":env!("KAREERO_DESKTOP_IDENTIFIER")}),
        ),
        Request::Inspect {
            version: 1,
            path,
            source_kind,
        } => {
            let (item, history) = source(&path, &source_kind)?;
            let duplicate = store.find_duplicate(&item)?;
            Ok(
                json!({"version":1,"status":"inspected","document":item.metadata(),"duplicate":duplicate,"history":history}),
            )
        }
        Request::Import {
            version: 1,
            path,
            source_kind,
            token,
            content_digest,
            interpretation,
            parent_version_id,
            operation_id,
        } => {
            let (item, _) = source(&path, &source_kind)?;
            let item = item.bind_inspection(&token, &content_digest)?;
            fs::create_dir_all(profile).map_err(|_| VacancyError::store())?;
            let saved = store.import(
                &item,
                &token,
                &content_digest,
                &interpretation,
                parent_version_id.as_deref(),
                &operation_id,
            )?;
            Ok(json!({"version":1,"status":"saved","document":saved}))
        }
        Request::Check {
            version: 1,
            operation_id,
            token,
            content_digest,
        } => {
            let result = store.check_import(&operation_id, &token, &content_digest)?;
            Ok(
                json!({"version":1,"status":if result.is_some(){"saved"}else{"not_observed"},"document":result}),
            )
        }
        Request::Verify {
            version: 1,
            file_version_id,
            filename,
            content_digest,
        } => {
            let members = store.read_verified_members(&[DocumentMember {
                file_version_id,
                filename,
                content_digest,
            }])?;
            Ok(
                json!({"version":1,"status":"verified","byteLength":members[0].bytes.len(),"contentDigest":members[0].member.content_digest}),
            )
        }
        Request::HistoryPreview {
            version: 1,
            file_version_id,
            content_digest,
            mapping,
        } => {
            let batch = career_history::map_saved_history(
                &store,
                &file_version_id,
                &content_digest,
                &mapping,
            )?;
            let rows: Vec<_> = batch
                .rows
                .iter()
                .map(|row| json!({"rowId":row.row_id,"outcome":row.outcome,"recordKind":row.record_kind}))
                .collect();
            Ok(
                json!({"version":1,"status":"preview","fileVersionId":batch.file_version_id,"contentDigest":batch.content_digest,"mappingDigest":batch.mapping_digest,"rows":rows}),
            )
        }
        Request::HistoryMap { version: 1, input } => {
            fs::create_dir_all(profile).map_err(|_| VacancyError::store())?;
            let result = HistoryDraftStore::new(profile).save(input)?;
            Ok(json!({"version":1,"status":"draft","draft":result}))
        }
        Request::HistoryShow {
            version: 1,
            operation_id,
        } => {
            let result = HistoryDraftStore::new(profile).get(&operation_id)?;
            Ok(
                json!({"version":1,"status":if result.is_some(){"draft"}else{"not_observed"},"draft":result}),
            )
        }
        _ => Err(invalid()),
    }
}
fn main() -> std::process::ExitCode {
    let result = (|| {
        if std::env::args_os().len() != 1 {
            return Err(invalid());
        }
        let mut bytes = Vec::new();
        io::stdin()
            .lock()
            .take(MAX_REQUEST + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid())?;
        if bytes.len() as u64 > MAX_REQUEST {
            return Err(invalid());
        }
        let request: Request = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let profile = dirs::data_local_dir()
            .ok_or_else(VacancyError::store)?
            .join(env!("KAREERO_DESKTOP_IDENTIFIER"));
        run(request, &profile)
    })();
    let (exit, value) = match result {
        Ok(value) => (0, value),
        Err(error) => (1, json!({"version":1,"status":"refused","code":error.code})),
    };
    let mut out = io::stdout().lock();
    let ok = serde_json::to_writer(&mut out, &value).is_ok()
        && writeln!(out).is_ok()
        && out.flush().is_ok();
    std::process::ExitCode::from(if ok { exit } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    #[test]
    fn snapshot_import_verify_and_history_draft_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        let path = dir.path().join("example.pdf");
        fs::write(&path, b"%PDF-1.7\nsynthetic").unwrap();
        let path = path.to_str().unwrap().to_owned();
        let inspected = run(
            Request::Inspect {
                version: 1,
                path: path.clone(),
                source_kind: "document".into(),
            },
            &profile,
        )
        .unwrap();
        assert!(!profile.exists());
        let token = inspected["document"]["token"].as_str().unwrap().to_owned();
        let content_digest = inspected["document"]["contentDigest"]
            .as_str()
            .unwrap()
            .to_owned();
        let operation_id = Uuid::new_v4().to_string();
        let saved = run(
            Request::Import {
                version: 1,
                path,
                source_kind: "document".into(),
                token: token.clone(),
                content_digest: content_digest.clone(),
                interpretation: "document".into(),
                parent_version_id: None,
                operation_id: operation_id.clone(),
            },
            &profile,
        )
        .unwrap();
        let id = saved["document"]["fileVersionId"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            run(
                Request::Check {
                    version: 1,
                    operation_id,
                    token,
                    content_digest: content_digest.clone()
                },
                &profile
            )
            .unwrap()["status"],
            "saved"
        );
        assert_eq!(
            run(
                Request::Verify {
                    version: 1,
                    file_version_id: id,
                    filename: "example.pdf".into(),
                    content_digest
                },
                &profile
            )
            .unwrap()["byteLength"],
            18
        );
        let rows: Vec<_> = (0..53).map(|i|json!({"source":"sample", "posting":format!("item-{i}"), "status":if i%2==0 {"sent"}else{"waiting"}})).collect();
        let history_path = dir.path().join("history.json");
        fs::write(
            &history_path,
            serde_json::to_vec(&json!({"version":1,"rows":rows})).unwrap(),
        )
        .unwrap();
        let history_path = history_path.to_str().unwrap().to_owned();
        let inspected = run(
            Request::Inspect {
                version: 1,
                path: history_path.clone(),
                source_kind: "history".into(),
            },
            &profile,
        )
        .unwrap();
        assert_eq!(inspected["history"]["rowCount"], 53);
        let token = inspected["document"]["token"].as_str().unwrap().to_owned();
        let content_digest = inspected["document"]["contentDigest"]
            .as_str()
            .unwrap()
            .to_owned();
        let saved = run(
            Request::Import {
                version: 1,
                path: history_path,
                source_kind: "history".into(),
                token,
                content_digest: content_digest.clone(),
                interpretation: "history".into(),
                parent_version_id: None,
                operation_id: Uuid::new_v4().to_string(),
            },
            &profile,
        )
        .unwrap();
        let file_version_id = saved["document"]["fileVersionId"]
            .as_str()
            .unwrap()
            .to_owned();
        let mapping = HistoryMapping {
            source_authority: Some("source".into()),
            posting_id: Some("posting".into()),
            advertised_url: None,
            destination: None,
            channel: None,
            date: None,
            outcome: "status".into(),
            reported_values: vec!["sent".into()],
            uncertain_values: vec!["waiting".into()],
            record_kind: None,
            application_values: vec![],
            contact_values: vec![],
            record_kind_overrides: vec![],
            record_kind_base_draft_id: None,
            record_kind_base_mapping_digest: None,
            record_kind_changes: vec![],
        };
        let preview = career_history::map_saved_history(
            &DocumentStore::new(&profile),
            &file_version_id,
            &content_digest,
            &mapping,
        )
        .unwrap();
        let operation_id = Uuid::new_v4().to_string();
        let input = HistoryDraftInput {
            operation_id: operation_id.clone(),
            file_version_id,
            content_digest,
            mapping_digest: preview.mapping_digest,
            mapping,
            accepted_row_ids: preview.rows.into_iter().map(|r| r.row_id).collect(),
        };
        let draft = run(Request::HistoryMap { version: 1, input }, &profile).unwrap();
        assert_eq!(draft["draft"]["accepted"], 53);
        assert_eq!(draft["draft"]["state"], "draft_only");
        let cold = run(
            Request::HistoryShow {
                version: 1,
                operation_id,
            },
            &profile,
        )
        .unwrap();
        assert_eq!(cold["draft"]["reported"], 27);
        assert_eq!(cold["draft"]["uncertain"], 26);
        assert_eq!(cold["draft"]["rows"].as_array().unwrap().len(), 53);
    }
}
