//! Strict wire projections of the already decoded native source evidence.
use super::{
    Availability, CantonEvidence, JobLead, LocationClass, PostingEvidence, SourceLink,
    SwissLocation,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::Url;

#[derive(Serialize, Deserialize)]
#[serde(remote = "JobLead", deny_unknown_fields)]
pub(crate) struct Lead {
    id: String,
    title: String,
    #[serde(with = "Link")]
    job_url: SourceLink,
    employer: Option<String>,
    #[serde(with = "Location")]
    location: LocationClass,
    location_text: Option<String>,
    #[serde(with = "optional_canton")]
    matched_location: Option<CantonEvidence>,
    advertised_employment_type: Option<String>,
    #[serde(with = "Posting")]
    source: PostingEvidence,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "LocationClass")]
enum Location {
    Swiss(SwissLocation),
    Ambiguous,
    OutsideSwitzerland,
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Availability")]
enum Status {
    Open,
    Uncertain,
    Closed,
    Unknown,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "SourceLink")]
enum Link {
    Missing,
    Unusable,
    Https(#[serde(with = "inert_url")] Url),
}

mod inert_url {
    use super::*;
    pub(super) fn serialize<S: Serializer>(url: &Url, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(url.as_str())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Url, D::Error> {
        let wire = String::deserialize(deserializer)?;
        match SourceLink::from_raw(Some(&wire)) {
            SourceLink::Https(url) if url.as_str() == wire => Ok(url),
            _ => Err(serde::de::Error::custom("invalid retained source link")),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CantonEvidence", deny_unknown_fields)]
struct Canton {
    canton: String,
    location_text: Option<String>,
    basis: String,
    source_id: String,
    source_job_id: String,
    #[serde(with = "Link")]
    source_url: SourceLink,
}

mod optional_canton {
    use super::*;

    #[derive(Serialize)]
    struct Borrowed<'a>(#[serde(with = "Canton")] &'a CantonEvidence);

    #[derive(Deserialize)]
    struct Owned(#[serde(with = "Canton")] CantonEvidence);

    pub(super) fn serialize<S: Serializer>(
        row: &Option<CantonEvidence>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        row.as_ref().map(Borrowed).serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<CantonEvidence>, D::Error> {
        Ok(Option::<Owned>::deserialize(deserializer)?.map(|row| row.0))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "PostingEvidence", deny_unknown_fields)]
struct Posting {
    posting_id: Option<String>,
    source_id: Option<String>,
    source_name: Option<String>,
    source_kind: Option<String>,
    #[serde(with = "Link")]
    source_url: SourceLink,
    #[serde(with = "Link")]
    apply_url: SourceLink,
    source_enabled: Option<bool>,
    active: Option<bool>,
    #[serde(with = "Status")]
    availability: Availability,
    source_tier: Option<String>,
    source_status: Option<String>,
    refreshability: Option<String>,
    freshness: Option<String>,
    source_last_synced_at: Option<String>,
    published_at: Option<String>,
    last_seen_at: Option<String>,
    observed_open_at: Option<String>,
    verified_open_at: Option<String>,
}

fn valid_link(link: &SourceLink) -> bool {
    match link {
        SourceLink::Https(url) => SourceLink::from_raw(Some(url.as_str())) == *link,
        SourceLink::Missing | SourceLink::Unusable => true,
    }
}

fn bounded(value: &str, max: usize) -> bool {
    super::valid_text(value, max)
}

pub(crate) fn valid(lead: &JobLead) -> bool {
    let source = &lead.source;
    let valid_optional =
        |field: &Option<String>, size| field.as_deref().is_none_or(|value| bounded(value, size));
    let valid_canton = |entry: &CantonEvidence| {
        entry.canton.len() == 2
            && entry.canton.bytes().all(|byte| byte.is_ascii_uppercase())
            && matches!(
                entry.basis.as_str(),
                "observation" | "advertised_options" | "legacy_canonical"
            )
            && bounded(&entry.source_id, 500)
            && bounded(&entry.source_job_id, 500)
            && valid_optional(&entry.location_text, 500)
            && valid_link(&entry.source_url)
    };

    super::valid_job_id(lead.id())
        && bounded(&lead.title, 500)
        && valid_link(&lead.job_url)
        && valid_optional(&lead.employer, 500)
        && valid_optional(&lead.location_text, 500)
        && lead.matched_location.as_ref().is_none_or(valid_canton)
        && valid_optional(&lead.advertised_employment_type, 200)
        && [&source.posting_id, &source.source_id, &source.source_name]
            .into_iter()
            .all(|value| valid_optional(value, 500))
        && [
            &source.source_kind,
            &source.source_tier,
            &source.source_status,
            &source.refreshability,
            &source.freshness,
        ]
        .into_iter()
        .all(|value| valid_optional(value, 100))
        && valid_link(&source.source_url)
        && valid_link(&source.apply_url)
        && [
            &source.source_last_synced_at,
            &source.published_at,
            &source.last_seen_at,
            &source.observed_open_at,
            &source.verified_open_at,
        ]
        .into_iter()
        .all(|value| value.as_deref().is_none_or(super::valid_timestamp))
}
