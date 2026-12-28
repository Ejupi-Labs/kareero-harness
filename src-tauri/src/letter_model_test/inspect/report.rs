use super::{MODEL, Result, Status};
use crate::model_transport::saved_model_readiness::linux::profile;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ALIAS: &str = "kareero-letter-qwen3";
const FORMAT: &str = "Q4_K - Medium";
const TEMPLATE: &str = "57f1fd00f0013a2be96aa79b857391f27e23df5b5f847072b524c897e24d0361";

pub(super) fn properties(report: &Value) -> Result<()> {
    profile::properties(report, ALIAS).map_err(|_| Status::Incompatible)?;
    let template = report["chat_template"]
        .as_str()
        .ok_or(Status::Incompatible)?;
    if format!("{:x}", Sha256::digest(template.as_bytes())) != TEMPLATE || !settings(report) {
        return Err(Status::Incompatible);
    }
    Ok(())
}

fn settings(report: &Value) -> bool {
    let params = &report["default_generation_settings"]["params"];
    report["model_path"] == MODEL
        && report["model_ftype"] == FORMAT
        && report["ui"] == false
        && report["endpoint_metrics"] == true
        && report["endpoint_slots"] == true
        && params["temperature"].as_f64() == Some(0.0)
        && params["reasoning_format"] == "none"
        && params["reasoning_in_content"] == false
        && params["speculative.types"] == "none"
        && params["backend_sampling"] == false
        && params["lora"] == json!([])
        // b12648 reports the unset per-request limits even with the verified
        // --n-predict 512 launch default. Neither establishes an output cap.
        && params["n_predict"] == -1
        && params["max_tokens"] == -1
}

pub(super) fn inventory(report: &Value) -> Result<()> {
    profile::inventory(report, ALIAS).map_err(|_| Status::Incompatible)?;
    let model = &report["data"][0];
    let [entry] = report["models"]
        .as_array()
        .ok_or(Status::Incompatible)?
        .as_slice()
    else {
        return Err(Status::Incompatible);
    };
    if model["aliases"] != json!([ALIAS])
        || model["architecture"]
            != json!({"input_modalities":["text"],"output_modalities":["text"]})
        || model["meta"]
            != json!({
                "ftype": FORMAT, "n_ctx": 8192, "n_ctx_train": 40960,
                "n_embd": 2560, "n_params": 4022468096_u64, "n_vocab": 151936,
                "size": 2491323904_u64, "vocab_type": 2
            })
        || entry["model"] != ALIAS
        || entry["name"] != ALIAS
        || entry["type"] != "model"
        || entry["details"]["format"] != "gguf"
        || entry["capabilities"] != json!(["completion"])
    {
        return Err(Status::Incompatible);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matching_saved_profile_does_not_establish_the_template_or_settings() {
        let report = json!({
            "model_path":MODEL, "model_alias":ALIAS, "model_ftype":FORMAT,
            "chat_template":"substitute", "build_info":"b12648-44d50873b",
            "total_slots":1, "is_sleeping":false, "endpoint_props":false,
            "cors_proxy_enabled":false, "ui":false, "endpoint_metrics":true,
            "endpoint_slots":true, "modalities":{"audio":false,"video":false,"vision":false},
            "default_generation_settings":{"n_ctx":8192,"params":{
                "temperature":0.0, "reasoning_format":"none", "reasoning_in_content":false,
                "speculative.types":"none", "backend_sampling":false, "lora":[],
                "max_tokens":-1, "n_predict":-1
            }}
        });
        assert!(profile::properties(&report, ALIAS).is_ok());
        assert!(settings(&report));
        assert!(properties(&report).is_err());
        for pointer in [
            "/model_path",
            "/ui",
            "/model_ftype",
            "/default_generation_settings/params/temperature",
            "/default_generation_settings/params/reasoning_in_content",
            "/default_generation_settings/params/lora",
            "/default_generation_settings/params/n_predict",
        ] {
            let mut changed = report.clone();
            *changed.pointer_mut(pointer).unwrap() = Value::Null;
            assert!(!settings(&changed));
        }
    }

    #[test]
    fn both_inventory_views_must_match_the_single_model() {
        let inventory_report = json!({
            "object":"list",
            "data":[{"object":"model","id":ALIAS,"aliases":[ALIAS],"owned_by":"llamacpp",
                "architecture":{"input_modalities":["text"],"output_modalities":["text"]},
                "meta":{"ftype":FORMAT,"n_ctx":8192,"n_ctx_train":40960,"n_embd":2560,
                    "n_params":4022468096_u64,"n_vocab":151936,"size":2491323904_u64,"vocab_type":2}}],
            "models":[{"model":ALIAS,"name":ALIAS,"type":"model","details":{"format":"gguf"},
                "capabilities":["completion"]}]
        });
        assert!(inventory(&inventory_report).is_ok());
        for pointer in [
            "/data/0/meta/n_ctx",
            "/data/0/aliases",
            "/models/0/name",
            "/models/0/model",
        ] {
            let mut changed = inventory_report.clone();
            *changed.pointer_mut(pointer).unwrap() = Value::Null;
            assert!(inventory(&changed).is_err());
        }
        let mut extra = inventory_report.clone();
        extra["models"]
            .as_array_mut()
            .unwrap()
            .push(inventory_report["models"][0].clone());
        assert!(inventory(&extra).is_err());
    }
}
