//! Native request shapes for the retained search boundary.
use super::*;
use panta_source::{ReviewedBrief, SwissLocation};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryRequest {
    entry: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRequest {
    entry: String,
    brief: BriefRequest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BriefRequest {
    terms: String,
    canton: Option<String>,
    location: Option<SwissLocation>,
    internship_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentRequest {
    entry: String,
    consent: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenRequest {
    entry: String,
    collection: String,
    original_read: String,
}

#[derive(Serialize)]
struct Field {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct ReviewReply {
    collection: Uuid,
    consent: Uuid,
    brief: ReviewedBrief,
    fields: Vec<Field>,
}

impl ReviewReply {
    fn new(collection: Uuid, consent: Uuid, brief: ReviewedBrief) -> Self {
        Self {
            collection,
            consent,
            brief,
            fields: Vec::new(),
        }
    }
}

fn request_id(raw: &str) -> Result<Uuid, Unavailable> {
    Uuid::parse_str(raw).map_err(|_| Unavailable)
}

#[cfg(test)]
mod tests;
