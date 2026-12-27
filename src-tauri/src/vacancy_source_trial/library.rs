//! Keep only checked declarative definitions in the application-local library.
#[path = "library/store.rs"]
mod store;
#[cfg(test)]
#[path = "library/tests.rs"]
mod tests;

use super::{
    Admission, DEFINITION_BYTES, Definition, Mode, Outcome, PAGES_BYTES, ROLES, admit, definition,
    interpret, text_valid,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{
    Manager, Runtime, WebviewWindow,
    ipc::{InvokeBody, Request as IpcRequest},
};
use uuid::{Uuid, Variant, Version};

#[cfg(test)]
use {std::fs, store::FILE};

#[derive(Serialize)]
pub(crate) struct Entry {
    id: String,
    mode: Mode,
    definition: Definition,
    role: String,
}

struct CheckedDefinition {
    mode: Mode,
    definition: Definition,
    role: String,
}

enum Request {
    List,
    Save {
        trial: InvokeBody,
        expected: Definition,
        role: String,
    },
    Open(Entry),
    Remove(Entry),
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Reply {
    Listed { entries: Vec<Entry> },
    Saved { entry: Entry, created: bool },
    Opened { entry: Entry },
    Removed { id: String },
    Invalid,
    Stale,
    Full,
    Unavailable,
    Unconfirmed,
}

fn object<'a>(value: &'a Value, fields: &[&str]) -> Option<&'a Map<String, Value>> {
    value.as_object().filter(|item| {
        item.len() == fields.len() && fields.iter().all(|field| item.contains_key(*field))
    })
}

fn role_valid(role: &str) -> bool {
    role.is_empty() || text_valid(role, 80)
}

fn valid_id(id: &str) -> bool {
    id.len() == 36
        && Uuid::parse_str(id).is_ok_and(|parsed| {
            parsed.get_version() == Some(Version::Random)
                && parsed.get_variant() == Variant::RFC4122
                && parsed.hyphenated().to_string() == id
        })
}

fn read_mode(mode: &str) -> Option<Mode> {
    match mode {
        "supplied" => Some(Mode::Supplied),
        "create" => Some(Mode::Create),
        _ => None,
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Supplied => "supplied",
        Mode::Create => "create",
    }
}

fn definition_json(definition: &Definition) -> String {
    serde_json::to_string(definition).expect("a bounded declarative definition serializes")
}

fn read_definition(value: &Value) -> Option<Definition> {
    let value = object(
        value,
        &[
            "schema",
            "name",
            "publisher",
            "platform",
            "version",
            "capability",
            "fields",
        ],
    )?;
    for key in ["name", "publisher", "platform", "capability"] {
        if value[key].as_str()?.len() > 320 {
            return None;
        }
    }
    value["schema"].as_u64()?;
    value["version"].as_u64()?;
    let fields = object(
        &value["fields"],
        &["id", "title", "employer", "location", "status"],
    )?;
    if fields
        .values()
        .any(|name| name.as_str().is_none_or(|name| name.len() > 40))
    {
        return None;
    }
    definition(&serde_json::to_string(value).ok()?).ok()
}

fn provenance_valid(mode: Mode, definition: &Definition) -> bool {
    match mode {
        Mode::Supplied => true,
        Mode::Create => {
            definition.publisher == "Kareero"
                && definition.name == definition.platform
                && definition.version == 1
                && ROLES
                    .iter()
                    .zip(definition.fields.names())
                    .all(|((_, aliases), name)| aliases.contains(&name))
        }
    }
}

impl Entry {
    fn from_wire(value: &Value) -> Option<Self> {
        let value = object(value, &["id", "mode", "definition", "role"])?;
        let id = value["id"].as_str()?;
        let role = value["role"].as_str()?;
        let mode = read_mode(value["mode"].as_str()?)?;
        let definition = read_definition(&value["definition"])?;
        if !valid_id(id) || !role_valid(role) || !provenance_valid(mode, &definition) {
            return None;
        }
        Some(Self {
            id: id.into(),
            mode,
            definition,
            role: role.into(),
        })
    }

    fn same_rules(&self, mode: Mode, definition: &Definition, role: &str) -> bool {
        self.mode == mode && self.role == role && &self.definition == definition
    }
}

impl Request {
    fn parse(window: &str, body: &InvokeBody) -> Result<Self, Reply> {
        if window != "main" {
            return Err(Reply::Invalid);
        }
        let InvokeBody::Json(envelope) = body else {
            return Err(Reply::Invalid);
        };
        let request = &object(envelope, &["input"]).ok_or(Reply::Invalid)?["input"];
        match request.get("operation").and_then(Value::as_str) {
            Some("list") if object(request, &["operation"]).is_some() => Ok(Self::List),
            Some("open" | "remove") => {
                let input = object(request, &["operation", "entry"]).ok_or(Reply::Invalid)?;
                let entry = Entry::from_wire(&input["entry"]).ok_or(Reply::Invalid)?;
                Ok(if input["operation"] == "open" {
                    Self::Open(entry)
                } else {
                    Self::Remove(entry)
                })
            }
            Some("save") => Self::parse_save(request).ok_or(Reply::Invalid),
            _ => Err(Reply::Invalid),
        }
    }

    fn parse_save(request: &Value) -> Option<Self> {
        let input = object(request, &["operation", "trial", "expected", "role"])?;
        let role = input["role"].as_str()?;
        if !role_valid(role) {
            return None;
        }
        let expected = read_definition(&input["expected"])?;
        let trial = &input["trial"];
        let key = match trial.get("mode")?.as_str()? {
            "create" => "name",
            "supplied" => "definition",
            _ => return None,
        };
        let source = object(trial, &["mode", key, "pages"])?;
        if source[key].as_str()?.len() > DEFINITION_BYTES
            || source["pages"].as_str()?.len() > PAGES_BYTES
        {
            return None;
        }
        Some(Self::Save {
            trial: InvokeBody::Json(json!({"input":trial})),
            expected,
            role: role.to_owned(),
        })
    }

    fn writing(&self) -> bool {
        matches!(self, Self::Save { .. } | Self::Remove(_))
    }

    fn execute(self, profile: &Path) -> Reply {
        match self {
            Self::Save {
                trial,
                expected,
                role,
            } => {
                let Ok(Admission::Ready(input)) = admit("main", &trial) else {
                    return Reply::Invalid;
                };
                let Outcome::Preview { mode, result } = interpret(input) else {
                    return Reply::Invalid;
                };
                let Some(definition) = result.definition else {
                    return Reply::Invalid;
                };
                if !matches!(result.coverage, super::Coverage::Complete)
                    || result.diagnostic.is_some()
                    || result.openings.is_empty()
                    || definition != expected
                    || !provenance_valid(mode, &definition)
                {
                    return Reply::Invalid;
                }
                store::save(
                    profile,
                    CheckedDefinition {
                        mode,
                        definition,
                        role,
                    },
                )
            }
            Self::List => store::list(profile),
            Self::Open(entry) => store::open(profile, entry),
            Self::Remove(entry) => store::remove(profile, entry),
        }
    }
}

static LIBRARY_ACTIVE: AtomicBool = AtomicBool::new(false);

struct LibraryWork;

impl LibraryWork {
    fn try_start() -> Option<Self> {
        LIBRARY_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for LibraryWork {
    fn drop(&mut self) {
        LIBRARY_ACTIVE.store(false, Ordering::Release);
    }
}

#[tauri::command]
pub(crate) async fn visit_saved_vacancy_sources<R: Runtime>(
    window: WebviewWindow<R>,
    request: IpcRequest<'_>,
) -> Result<Reply, &'static str> {
    let request = match Request::parse(window.label(), request.body()) {
        Ok(request) => request,
        Err(refusal) => return Ok(refusal),
    };
    let Ok(root) = window.path().app_local_data_dir() else {
        return Ok(Reply::Unavailable);
    };
    let writing = request.writing();
    let fail = || {
        if writing {
            Reply::Unconfirmed
        } else {
            Reply::Unavailable
        }
    };
    let Some(slot) = LibraryWork::try_start() else {
        return Ok(Reply::Unavailable);
    };
    let profile = root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _slot = slot;
        request.execute(&profile)
    })
    .await;
    if window.label() != "main" || window.path().app_local_data_dir().ok().as_ref() != Some(&root) {
        return Ok(fail());
    }
    Ok(result.unwrap_or_else(|_| fail()))
}
