//! Projection for an explicitly reviewed JSON-LD source. Never sends input.

use super::*;
use crate::vacancy_assessment::official_observation::OfficialObservation;
use provider_connections::job_posting::{ChannelCandidate, PostingObservation, ReadRequest};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Summary {
    title: String,
    organization: Option<String>,
    organization_binding: String,
    response_sha256: String,
    content_sha256: String,
    observed_at: i64,
    identity_scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fetched_url: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PrivateChannels {
    script_sha256: String,
    posting_pointer: String,
    candidates: Vec<ChannelCandidate>,
}

impl PrivateChannels {
    pub(super) fn detail(&self, source_url: &str) -> Value {
        use provider_connections::job_posting::ChannelKind;
        let candidates: Vec<Value> = self
            .candidates
            .iter()
            .map(|candidate| {
                let interpretation = match &candidate.kind {
                    ChannelKind::ApplyAction => "target_unverified",
                    ChannelKind::DirectApply => "listing_assertion_only",
                    ChannelKind::InformationalContact => "contact_hint_only",
                };
                json!({"kind":candidate.kind, "value":candidate.value,
                "sourceUrl":source_url, "scriptSha256":self.script_sha256,
                "jsonPointer":candidate.locator, "grade":"source_reported",
                "interpretation":interpretation, "authorizesSend":false})
            })
            .collect();
        json!({"sourceUrl":source_url,"scriptSha256":self.script_sha256,
            "postingPointer":self.posting_pointer,"candidates":candidates})
    }
}

pub(super) fn request(source_url: &str, allowed_hosts: &[String]) -> Result<ReadRequest> {
    let url = reqwest::Url::parse(source_url).map_err(|_| Error::InvalidRequest)?;
    let host = url.host_str().ok_or(Error::InvalidRequest)?;
    if url.scheme() != "https"
        || host.parse::<std::net::IpAddr>().is_ok()
        || !host.contains('.')
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || allowed_hosts.len() != 1
        || allowed_hosts[0] != host
    {
        return Err(Error::InvalidRequest);
    }
    Ok(ReadRequest {
        source_url: source_url.into(),
        approved_host: host.into(),
    })
}

pub(super) fn project(
    id: Uuid,
    url: &str,
    source: PostingObservation,
    at: i64,
) -> Option<(Summary, OfficialObservation, PrivateChannels)> {
    let mut expected = reqwest::Url::parse(url).ok()?;
    expected.set_fragment(None);
    if source.source_url != url
        || source.fetched_url != expected.as_str()
        || source.page_sha256.len() != 64
        || !source
            .page_sha256
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return None;
    }
    let observation = OfficialObservation::from_job_posting(id, at, &source)?;
    if !observation.validate() || observation.has_adoptable_identity() {
        return None;
    }
    let summary = Summary {
        title: source.title,
        organization: source.asserted_employer,
        organization_binding: "unverified".into(),
        response_sha256: source.page_sha256,
        content_sha256: observation.content_sha256.clone(),
        observed_at: at,
        identity_scope: "source_url_only".into(),
        fetched_url: Some(source.fetched_url),
    };
    let channels = PrivateChannels {
        script_sha256: format!("{:x}", Sha256::digest(source.json_ld.as_bytes())),
        posting_pointer: source.posting_pointer,
        candidates: source.channel_candidates,
    };
    Some((summary, observation, channels))
}
