use super::{Evidence, Result, Status};
use serde_json::{Map, Value};

const BUILD: &str = "b12648-44d50873b";
const INCOMPLETE: Status = Status::EvidenceMissing {
    reason: Evidence::ProfileIncomplete,
};
type Object = Map<String, Value>;

fn field<T>(object: &Object, name: &str, parse: impl FnOnce(&Value) -> Option<T>) -> Result<T> {
    parse(object.get(name).ok_or(INCOMPLETE)?).ok_or(Status::Unavailable)
}

fn nonempty(value: &Value, limit: usize) -> Option<&str> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty() && text.len() <= limit)
}

pub(super) fn properties(response: &Value, model: &str) -> Result<()> {
    let report = response.as_object().ok_or(Status::Unavailable)?;
    if let Some(role) = report.get("role") {
        return Err(if role.as_str().is_some_and(|role| !role.is_empty()) {
            Status::Incompatible
        } else {
            Status::Unavailable
        });
    }
    if let Some(autoload) = report.get("models_autoload") {
        return Err(if autoload.is_boolean() {
            Status::Incompatible
        } else {
            Status::Unavailable
        });
    }
    // A report without recognizable stock properties is unusable, rather than
    // evidence about the presence of the saved model.
    let build = report
        .get("build_info")
        .and_then(|value| nonempty(value, 128))
        .ok_or(Status::Unavailable)?;
    if build != BUILD {
        return Err(Status::Incompatible);
    }
    if field(report, "is_sleeping", Value::as_bool)? {
        return Err(Status::NeedsModel);
    }
    let alias = field(report, "model_alias", |value| {
        nonempty(value, 256)
            .map(str::to_owned)
            .filter(|name| !name.chars().any(char::is_control))
    })?;
    if alias != model {
        return Err(Status::NeedsModel);
    }
    let path = field(report, "model_path", |value| {
        nonempty(value, 4096).map(str::to_owned)
    })?;
    if !path.to_ascii_lowercase().ends_with(".gguf")
        || path.contains("://")
        || path.starts_with("//")
        || path.starts_with(r"\\")
        || path.chars().any(char::is_control)
    {
        return Err(Status::Incompatible);
    }
    let template = report
        .get("chat_template")
        .ok_or(INCOMPLETE)?
        .as_str()
        .ok_or(Status::Unavailable)?;
    if template.trim().is_empty() {
        return Err(INCOMPLETE);
    }
    if template.len() > 24 * 1024
        || template.contains('\0')
        || field(report, "total_slots", Value::as_u64)? != 1
        || field(report, "endpoint_props", Value::as_bool)?
        || field(report, "cors_proxy_enabled", Value::as_bool)?
    {
        return Err(Status::Incompatible);
    }
    let modalities = report
        .get("modalities")
        .ok_or(INCOMPLETE)?
        .as_object()
        .ok_or(Status::Unavailable)?;
    for kind in ["audio", "video", "vision"] {
        if field(modalities, kind, Value::as_bool)? {
            return Err(Status::Incompatible);
        }
    }
    if modalities.len() != 3 {
        return Err(Status::Incompatible);
    }
    let defaults = report
        .get("default_generation_settings")
        .ok_or(INCOMPLETE)?
        .as_object()
        .ok_or(Status::Unavailable)?;
    if field(defaults, "n_ctx", Value::as_u64)? != 8192 {
        return Err(Status::Incompatible);
    }
    if !defaults.get("params").ok_or(INCOMPLETE)?.is_object() {
        return Err(Status::Unavailable);
    }
    Ok(())
}

pub(super) fn inventory(response: &Value, model: &str) -> Result<()> {
    let report = response.as_object().ok_or(Status::Unavailable)?;
    if report.get("object").and_then(Value::as_str) != Some("list") {
        return Err(Status::Unavailable);
    }
    let data = report
        .get("data")
        .and_then(Value::as_array)
        .ok_or(Status::Unavailable)?;
    let [item] = data.as_slice() else {
        return Err(Status::Incompatible);
    };
    let item = item.as_object().ok_or(Status::Unavailable)?;
    for (key, expected) in [("id", model), ("object", "model"), ("owned_by", "llamacpp")] {
        let actual = item
            .get(key)
            .and_then(Value::as_str)
            .ok_or(Status::Unavailable)?;
        if actual != expected {
            return Err(Status::Incompatible);
        }
    }
    let metadata = item
        .get("meta")
        .ok_or(INCOMPLETE)?
        .as_object()
        .ok_or(Status::Unavailable)?;
    if field(metadata, "n_params", Value::as_u64)? == 0 {
        return Err(Status::Incompatible);
    }
    Ok(())
}
