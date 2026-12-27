use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use url::{Host, Url};

use crate::request::{ReviewedBrief, SwissLocation};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceLink {
    Missing,
    Unusable,
    /// Inert HTTPS reference. The caller must ask before opening the source.
    Https(Url),
}

impl SourceLink {
    /// Validate a source reference obtained from the provider or from a saved observation.
    pub fn from_raw(value: Option<&str>) -> Self {
        let Some(raw) = value.filter(|v| !v.is_empty()) else {
            return Self::Missing;
        };
        if raw.len() > 4096 || raw.trim() != raw || raw.chars().any(|c| c.is_control() || c == '\\')
        {
            return Self::Unusable;
        }
        let Ok(url) = Url::parse(raw) else {
            return Self::Unusable;
        };
        let Some(Host::Domain(host)) = url.host() else {
            return Self::Unusable;
        };
        let host = host.trim_end_matches('.');
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || !host.contains('.')
            || host.ends_with(".localhost")
            || host.ends_with(".local")
            || host.ends_with(".internal")
            || host.ends_with(".home.arpa")
        {
            return Self::Unusable;
        }
        Self::Https(url)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocationClass {
    Swiss(SwissLocation),
    Ambiguous,
    OutsideSwitzerland,
    Unknown,
}
impl LocationClass {
    fn from_raw(value: Option<&str>) -> Self {
        match value {
            Some("physical_ch") => Self::Swiss(SwissLocation::Physical),
            Some("remote_ch_eligible") => Self::Swiss(SwissLocation::RemoteEligible),
            Some("multi_country_ch") => Self::Swiss(SwissLocation::MultiCountry),
            Some("ambiguous") => Self::Ambiguous,
            Some("not_ch") => Self::OutsideSwitzerland,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    Open,
    Uncertain,
    Closed,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingEvidence {
    pub posting_id: Option<String>,
    pub source_id: Option<String>,
    pub source_name: Option<String>,
    pub source_kind: Option<String>,
    pub source_url: SourceLink,
    pub apply_url: SourceLink,
    pub source_enabled: Option<bool>,
    pub active: Option<bool>,
    pub availability: Availability,
    pub source_tier: Option<String>,
    pub source_status: Option<String>,
    pub refreshability: Option<String>,
    pub freshness: Option<String>,
    pub source_last_synced_at: Option<String>,
    pub published_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub observed_open_at: Option<String>,
    pub verified_open_at: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CantonEvidence {
    pub canton: String,
    pub location_text: Option<String>,
    pub basis: String,
    pub source_id: String,
    pub source_job_id: String,
    pub source_url: SourceLink,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobLead {
    id: String,
    pub title: String,
    pub job_url: SourceLink,
    pub employer: Option<String>,
    pub location: LocationClass,
    pub location_text: Option<String>,
    pub matched_location: Option<CantonEvidence>,
    pub advertised_employment_type: Option<String>,
    pub source: PostingEvidence,
}

pub(crate) enum BriefMatch {
    Matches,
    Excluded,
    Unknown(Vec<UnresolvedReason>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnresolvedReason {
    SourceStatus,
    Workplace,
    Region,
    Engagement,
}

impl JobLead {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn matches(&self, brief: &ReviewedBrief) -> BriefMatch {
        let mut unknown = Vec::new();
        match self.source.source_enabled {
            Some(false) => return BriefMatch::Excluded,
            None => unknown.push(UnresolvedReason::SourceStatus),
            Some(true) => {}
        }
        match self.location {
            LocationClass::Swiss(location) => {
                if brief
                    .location
                    .is_some_and(|requested| requested != location)
                {
                    return BriefMatch::Excluded;
                }
            }
            LocationClass::OutsideSwitzerland => return BriefMatch::Excluded,
            LocationClass::Ambiguous | LocationClass::Unknown => {
                unknown.push(UnresolvedReason::Workplace)
            }
        }
        if let Some(code) = &brief.canton {
            match &self.matched_location {
                Some(evidence) if evidence.canton != *code => return BriefMatch::Excluded,
                Some(evidence) if matches!(&evidence.source_url, SourceLink::Https(_)) => {}
                Some(_) | None => unknown.push(UnresolvedReason::Region),
            }
        }
        if brief.internship_only
            && !self
                .advertised_employment_type
                .as_deref()
                .is_some_and(|value| value.eq_ignore_ascii_case("internship"))
        {
            unknown.push(UnresolvedReason::Engagement);
        }
        if !unknown.is_empty() {
            BriefMatch::Unknown(unknown)
        } else {
            BriefMatch::Matches
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Posting {
    id: Option<String>,
    source_id: Option<String>,
    source_name: Option<String>,
    source_kind: Option<String>,
    source_url: Option<String>,
    apply_url: Option<String>,
    source_enabled: Option<bool>,
    active: Option<bool>,
    availability: Option<String>,
    source_tier: Option<String>,
    source_status: Option<String>,
    refreshability: Option<String>,
    source_freshness: Option<String>,
    source_last_synced_at: Option<String>,
    published_at: Option<String>,
    last_seen_at: Option<String>,
    observed_open_at: Option<String>,
    verified_open_at: Option<String>,
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn valid_timestamp(value: &str) -> bool {
    value.len() <= 64 && OffsetDateTime::parse(value, &Rfc3339).is_ok()
}

fn valid_job_id(value: &str) -> bool {
    valid_text(value, 500) && !matches!(value, "." | "..")
}

pub(crate) fn text(value: Option<String>, max: usize) -> Option<String> {
    value.filter(|s| valid_text(s, max))
}

pub(crate) fn timestamp(value: Option<String>) -> Option<String> {
    value.filter(|s| valid_timestamp(s))
}

impl Posting {
    fn project(self) -> PostingEvidence {
        PostingEvidence {
            posting_id: text(self.id, 500),
            source_id: text(self.source_id, 500),
            source_name: text(self.source_name, 500),
            source_kind: text(self.source_kind, 100),
            source_url: SourceLink::from_raw(self.source_url.as_deref()),
            apply_url: SourceLink::from_raw(self.apply_url.as_deref()),
            source_enabled: self.source_enabled,
            active: self.active,
            availability: match self.availability.as_deref() {
                Some("open") => Availability::Open,
                Some("uncertain") => Availability::Uncertain,
                Some("closed") => Availability::Closed,
                _ => Availability::Unknown,
            },
            freshness: text(self.source_freshness, 100),
            source_tier: text(self.source_tier, 100),
            source_status: text(self.source_status, 100),
            refreshability: text(self.refreshability, 100),
            source_last_synced_at: timestamp(self.source_last_synced_at),
            published_at: timestamp(self.published_at),
            last_seen_at: timestamp(self.last_seen_at),
            observed_open_at: timestamp(self.observed_open_at),
            verified_open_at: timestamp(self.verified_open_at),
        }
    }
}

#[derive(Deserialize)]
struct MatchedLocation {
    canton: String,
    basis: String,
    source_id: String,
    source_job_id: String,
    source_url: Option<String>,
    location_text: Option<String>,
}
impl MatchedLocation {
    fn project(self) -> Option<CantonEvidence> {
        if self.canton.len() != 2
            || !self.canton.bytes().all(|b| b.is_ascii_uppercase())
            || !matches!(
                self.basis.as_str(),
                "observation" | "advertised_options" | "legacy_canonical"
            )
        {
            return None;
        }
        Some(CantonEvidence {
            canton: self.canton,
            basis: self.basis,
            source_id: text(Some(self.source_id), 500)?,
            source_job_id: text(Some(self.source_job_id), 500)?,
            location_text: text(self.location_text, 500),
            source_url: SourceLink::from_raw(self.source_url.as_deref()),
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct SearchJob {
    id: Option<String>,
    title: Option<String>,
    job_url: Option<String>,
    company: Option<String>,
    location_class: Option<String>,
    location_text: Option<String>,
    matched_location: Option<MatchedLocation>,
    employment_type: Option<String>,
    matched_posting_id: Option<String>,
    #[serde(flatten)]
    posting: Posting,
}
impl SearchJob {
    pub(crate) fn project(self) -> Option<JobLead> {
        let id = self.id.filter(|value| valid_job_id(value))?;
        let mut source = self.posting.project();
        source.posting_id = text(self.matched_posting_id, 500);
        Some(JobLead {
            id,
            title: text(self.title, 500)?,
            job_url: SourceLink::from_raw(self.job_url.as_deref()),
            employer: text(self.company, 500),
            location: LocationClass::from_raw(self.location_class.as_deref()),
            location_text: text(self.location_text, 500),
            matched_location: self.matched_location.and_then(MatchedLocation::project),
            advertised_employment_type: text(self.employment_type, 200),
            source,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountryEvidence {
    pub country_code: Option<String>,
    pub eligibility_type: Option<String>,
    pub evidence: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Deserialize)]
struct Country {
    country_code: Option<String>,
    eligibility_type: Option<String>,
    evidence: Option<String>,
    updated_at: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JobDetail {
    pub id: String,
    pub title: Option<String>,
    pub location: LocationClass,
    pub active_in_index: Option<bool>,
    pub postings: Vec<PostingEvidence>,
    pub countries: Vec<CountryEvidence>,
}

#[derive(Deserialize)]
struct DetailJob {
    id: String,
    title: Option<String>,
    location_class: Option<String>,
    active: Option<bool>,
}
#[derive(Deserialize)]
pub(crate) struct DetailBody {
    job: DetailJob,
    postings: Vec<Posting>,
    countries: Vec<Country>,
}
impl DetailBody {
    pub(crate) fn project(self, expected: &JobLead) -> Option<JobDetail> {
        if self.job.id != expected.id {
            return None;
        }
        Some(JobDetail {
            id: self.job.id,
            title: text(self.job.title, 500),
            location: LocationClass::from_raw(self.job.location_class.as_deref()),
            active_in_index: self.job.active,
            postings: self.postings.into_iter().map(Posting::project).collect(),
            countries: self
                .countries
                .into_iter()
                .map(|c| CountryEvidence {
                    country_code: text(c.country_code, 8),
                    eligibility_type: text(c.eligibility_type, 100),
                    evidence: text(c.evidence, 1000),
                    updated_at: timestamp(c.updated_at),
                })
                .collect(),
        })
    }
}

#[cfg(any(test, target_os = "linux"))]
#[path = "retained_evidence.rs"]
pub(crate) mod retained_evidence;
