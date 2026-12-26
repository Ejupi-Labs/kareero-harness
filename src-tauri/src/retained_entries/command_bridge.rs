use super::Unavailable;
use serde::de::DeserializeOwned;
use tauri::ipc::InvokeBody;

pub(super) fn input<T: DeserializeOwned>(_: &InvokeBody) -> Result<T, Unavailable> {
    Err(Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[test]
    fn retained_ipc_requires_one_input_object_with_the_exact_fields() {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            entry: String,
        }

        let entry = "10000000-0000-4000-8000-000000000001";
        let good = InvokeBody::Json(json!({"input": {"entry": entry}}));
        assert_eq!(input::<Fields>(&good).unwrap().entry, entry);
        for bad in [
            InvokeBody::Raw(vec![1]),
            InvokeBody::Json(json!([{"input":{"entry":entry}}])),
            InvokeBody::Json(json!({"entry":entry})),
            InvokeBody::Json(json!({"input":{"entry":entry},"entry":entry})),
            InvokeBody::Json(json!({"input":{"entry":entry},"profile":"outside"})),
            InvokeBody::Json(json!({"input":[entry]})),
            InvokeBody::Json(json!({"input":{"entry":entry,"profile":"inside"}})),
            InvokeBody::Json(json!({"input":{"entry":1}})),
            InvokeBody::Json(json!({"input":null})),
            InvokeBody::Json(json!({"input":{}})),
        ] {
            assert!(input::<Fields>(&bad).is_err());
        }
    }
}
