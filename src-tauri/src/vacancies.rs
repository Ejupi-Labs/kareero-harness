use panta_source::{
    Availability, JobDetail, JobLead, LocationClass, PostingEvidence, SourceLink, SwissLocation,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct VacancyError {
    pub code: &'static str,
}
impl VacancyError {
    pub fn new(code: &'static str) -> Self {
        Self { code }
    }
    pub fn store() -> Self {
        Self::new("store_unavailable")
    }
}
pub fn stamp(t: OffsetDateTime) -> Result<String, VacancyError> {
    t.to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)
        .map_err(|_| VacancyError::store())
}
pub fn source_time(value: Option<&str>) -> Option<String> {
    let time = OffsetDateTime::parse(value?, &Rfc3339).ok()?;
    stamp(time).ok()
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PrepareInput {
    Search {
        goal_id: String,
        terms: String,
        canton: Option<String>,
        location: Option<Geography>,
        internship_only: bool,
    },
    NextPage {
        goal_id: String,
        from_read_id: String,
    },
    Detail {
        goal_id: String,
        from_read_id: String,
        listing_id: String,
    },
    Retry {
        goal_id: String,
        from_read_id: String,
    },
}
impl PrepareInput {
    pub fn goal_id(&self) -> &str {
        match self {
            Self::Search { goal_id, .. }
            | Self::NextPage { goal_id, .. }
            | Self::Detail { goal_id, .. }
            | Self::Retry { goal_id, .. } => goal_id,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Geography {
    PhysicalCh,
    RemoteChEligible,
    MultiCountryCh,
}
impl From<Geography> for SwissLocation {
    fn from(g: Geography) -> Self {
        match g {
            Geography::PhysicalCh => Self::Physical,
            Geography::RemoteChEligible => Self::RemoteEligible,
            Geography::MultiCountryCh => Self::MultiCountry,
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewInput {
    pub goal_id: String,
    pub review_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeepInput {
    pub goal_id: String,
    pub read_id: String,
    pub listing_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeepPendingInput {
    pub goal_id: String,
    pub read_id: String,
    pub listing_id: String,
    pub operation_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetInput {
    pub goal_id: String,
    pub vacancy_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingSourceInput {
    pub goal_id: String,
    pub pending_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListInput {
    pub goal_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenInput {
    pub goal_id: String,
    pub observation: OpenObservation,
    pub source_key: String,
}
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OpenObservation {
    Read { read_id: String, listing_id: String },
    Saved { vacancy_id: String },
    Pending { pending_id: String },
}

#[derive(Debug, Serialize)]
pub struct ReviewField {
    pub name: String,
    pub value: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VacancyReview {
    pub goal_id: String,
    pub review_id: String,
    pub provider: &'static str,
    pub operation: &'static str,
    pub retry: bool,
    pub fields: Vec<ReviewField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub posting_id: Option<String>,
    pub source_id: Option<String>,
    pub source_name: Option<String>,
    pub source_kind: Option<String>,
    pub source_url: Option<String>,
    pub open_key: Option<String>,
    pub link_status: String,
    pub availability: String,
    pub freshness: Option<String>,
    pub observed_open_at: Option<String>,
    pub verified_open_at: Option<String>,
    pub last_seen_at: Option<String>,
    pub published_at: Option<String>,
    pub active: Option<bool>,
    pub source_enabled: Option<bool>,
}
fn original_link_key(authority: &[&str], link: &SourceLink) -> Option<String> {
    let SourceLink::Https(url) = link else {
        return None;
    };
    let mut digest = Sha256::new();
    for part in authority.iter().copied().chain([url.as_str()]) {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part.as_bytes());
    }
    Some(format!("{:x}", digest.finalize()))
}
fn posting_link_key(
    posting: Option<&str>,
    source: Option<&str>,
    link: &SourceLink,
) -> Option<String> {
    original_link_key(
        &[
            "posting",
            posting.unwrap_or_default(),
            source.unwrap_or_default(),
        ],
        link,
    )
}
fn source_link(link: &SourceLink) -> (Option<String>, &'static str) {
    match link {
        SourceLink::Https(url) => (Some(url.to_string()), "https"),
        SourceLink::Missing => (None, "missing"),
        SourceLink::Unusable => (None, "unusable"),
    }
}
fn geography(class: LocationClass) -> String {
    match class {
        LocationClass::Swiss(SwissLocation::Physical) => "physical_ch",
        LocationClass::Swiss(SwissLocation::RemoteEligible) => "remote_ch_eligible",
        LocationClass::Swiss(SwissLocation::MultiCountry) => "multi_country_ch",
        LocationClass::Ambiguous => "ambiguous",
        LocationClass::OutsideSwitzerland => "not_ch",
        LocationClass::Unknown => "unknown",
    }
    .to_owned()
}
impl From<&PostingEvidence> for Source {
    fn from(p: &PostingEvidence) -> Self {
        let (source_url, status) = source_link(&p.source_url);
        Self {
            posting_id: p.posting_id.clone(),
            source_id: p.source_id.clone(),
            source_name: p.source_name.clone(),
            source_kind: p.source_kind.clone(),
            source_url,
            open_key: posting_link_key(
                p.posting_id.as_deref(),
                p.source_id.as_deref(),
                &p.source_url,
            ),
            link_status: status.to_owned(),
            availability: match p.availability {
                Availability::Open => "open",
                Availability::Uncertain => "uncertain",
                Availability::Closed => "closed",
                Availability::Unknown => "unknown",
            }
            .to_owned(),
            freshness: p.freshness.clone(),
            observed_open_at: source_time(p.observed_open_at.as_deref()),
            verified_open_at: source_time(p.verified_open_at.as_deref()),
            last_seen_at: source_time(p.last_seen_at.as_deref()),
            published_at: source_time(p.published_at.as_deref()),
            active: p.active,
            source_enabled: p.source_enabled,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedLocation {
    pub canton: String,
    pub basis: String,
    pub source_id: String,
    pub source_job_id: String,
    pub source_url: Option<String>,
    pub location_text: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountryEvidence {
    pub country_code: Option<String>,
    pub eligibility_type: Option<String>,
    pub evidence: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lead {
    pub listing_id: String,
    pub title: String,
    pub employer: Option<String>,
    pub location_class: String,
    pub location_text: Option<String>,
    pub employment_type: Option<String>,
    pub job_url: Option<String>,
    pub job_open_key: Option<String>,
    pub active_in_index: Option<bool>,
    pub sources: Vec<Source>,
    pub matched_location: Option<MatchedLocation>,
    #[serde(default)]
    pub countries: Vec<CountryEvidence>,
}
impl From<&JobLead> for Lead {
    fn from(j: &JobLead) -> Self {
        Self {
            listing_id: j.id().to_owned(),
            title: j.title.clone(),
            employer: j.employer.clone(),
            location_class: geography(j.location),
            location_text: j.location_text.clone(),
            employment_type: j.advertised_employment_type.clone(),
            job_url: source_link(&j.job_url).0,
            job_open_key: original_link_key(&["listing", j.id()], &j.job_url),
            active_in_index: None,
            sources: vec![Source::from(&j.source)],
            countries: Vec::new(),
            matched_location: j.matched_location.as_ref().map(|m| MatchedLocation {
                canton: m.canton.clone(),
                basis: m.basis.clone(),
                source_id: m.source_id.clone(),
                source_job_id: m.source_job_id.clone(),
                source_url: source_link(&m.source_url).0,
                location_text: m.location_text.clone(),
            }),
        }
    }
}
impl Lead {
    pub(crate) fn pending_links_valid(&self) -> bool {
        fn bounded(s: &str, max: usize) -> bool {
            !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
        }
        fn optional(s: &Option<String>, max: usize) -> bool {
            s.as_ref().is_none_or(|v| bounded(v, max))
        }
        fn date(s: &Option<String>) -> bool {
            s.as_ref()
                .is_none_or(|v| v.len() <= 64 && OffsetDateTime::parse(v, &Rfc3339).is_ok())
        }
        if !bounded(&self.title, 500)
            || !bounded(&self.listing_id, 500)
            || !optional(&self.employer, 500)
            || !optional(&self.location_text, 500)
            || !optional(&self.employment_type, 200)
            || !matches!(
                self.location_class.as_str(),
                "physical_ch"
                    | "remote_ch_eligible"
                    | "multi_country_ch"
                    | "ambiguous"
                    | "not_ch"
                    | "unknown"
            )
            || self.active_in_index.is_some()
            || self.sources.len() != 1
            || !self.countries.is_empty()
        {
            return false;
        }
        let job = SourceLink::from_raw(self.job_url.as_deref());
        if self.job_url.is_some() && !matches!(&job, SourceLink::Https(_)) {
            return false;
        }
        if self.job_open_key != original_link_key(&["listing", &self.listing_id], &job) {
            return false;
        }
        for source in &self.sources {
            if !optional(&source.posting_id, 500)
                || !optional(&source.source_id, 500)
                || !optional(&source.source_name, 500)
                || !optional(&source.source_kind, 100)
                || !optional(&source.freshness, 100)
                || !matches!(
                    source.availability.as_str(),
                    "open" | "uncertain" | "closed" | "unknown"
                )
                || ![
                    &source.observed_open_at,
                    &source.verified_open_at,
                    &source.last_seen_at,
                    &source.published_at,
                ]
                .into_iter()
                .all(date)
            {
                return false;
            }
            let link = SourceLink::from_raw(source.source_url.as_deref());
            if source.source_url.is_some() && !matches!(&link, SourceLink::Https(_)) {
                return false;
            }
            let valid_status = match &link {
                SourceLink::Https(_) => source.link_status == "https",
                SourceLink::Missing => {
                    matches!(source.link_status.as_str(), "missing" | "unusable")
                }
                SourceLink::Unusable => false,
            };
            if !valid_status
                || source.open_key
                    != posting_link_key(
                        source.posting_id.as_deref(),
                        source.source_id.as_deref(),
                        &link,
                    )
            {
                return false;
            }
        }
        if let Some(location) = &self.matched_location {
            if location.canton.len() != 2
                || !location.canton.bytes().all(|c| c.is_ascii_uppercase())
                || !matches!(
                    location.basis.as_str(),
                    "observation" | "advertised_options" | "legacy_canonical"
                )
                || !bounded(&location.source_id, 500)
                || !bounded(&location.source_job_id, 500)
                || !optional(&location.location_text, 500)
            {
                return false;
            }
            if location
                .source_url
                .as_ref()
                .is_some_and(|url| !matches!(SourceLink::from_raw(Some(url)), SourceLink::Https(_)))
            {
                return false;
            }
        }
        true
    }
    /// Look up the exact displayed link. A URL change invalidates a prior selection.
    pub fn original_url(&self, key: &str) -> Option<String> {
        if key.len() != 64 {
            return None;
        }
        let job_link = SourceLink::from_raw(self.job_url.as_deref());
        if original_link_key(&["listing", &self.listing_id], &job_link).as_deref() == Some(key) {
            return source_link(&job_link).0;
        }
        self.sources.iter().find_map(|s| {
            let link = SourceLink::from_raw(s.source_url.as_deref());
            if posting_link_key(s.posting_id.as_deref(), s.source_id.as_deref(), &link).as_deref()
                == Some(key)
            {
                source_link(&link).0
            } else {
                None
            }
        })
    }
    pub fn with_detail(&self, d: &JobDetail) -> Result<Self, VacancyError> {
        if self.listing_id != d.id {
            return Err(VacancyError::new("invalid_response"));
        }
        let mut current = self.clone();
        if let Some(title) = &d.title {
            current.title = title.clone();
        }
        current.location_class = geography(d.location);
        current.active_in_index = d.active_in_index;
        current.sources = d.postings.iter().map(Source::from).collect();
        current.countries = d
            .countries
            .iter()
            .map(|country| CountryEvidence {
                country_code: country.country_code.clone(),
                eligibility_type: country.eligibility_type.clone(),
                evidence: country.evidence.clone(),
                updated_at: source_time(country.updated_at.as_deref()),
            })
            .collect();
        Ok(current)
    }
    pub fn inactive(&self) -> bool {
        // A posting can close while the indexed vacancy has another active source.
        self.active_in_index == Some(false)
    }
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedLead {
    pub lead: Lead,
    pub reasons: Vec<&'static str>,
}

impl From<&panta_source::UnresolvedLead> for UnresolvedLead {
    fn from(value: &panta_source::UnresolvedLead) -> Self {
        use panta_source::UnresolvedReason;
        Self {
            lead: Lead::from(&value.lead),
            reasons: value
                .reasons
                .iter()
                .map(|reason| match reason {
                    UnresolvedReason::SourceStatus => "source_status",
                    UnresolvedReason::Workplace => "workplace",
                    UnresolvedReason::Region => "region",
                    UnresolvedReason::Engagement => "engagement",
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadOutcome {
    pub goal_id: String,
    pub read_id: String,
    pub status: &'static str,
    pub received_at: String,
    pub leads: Vec<Lead>,
    pub unresolved_leads: Vec<UnresolvedLead>,
    pub has_more: bool,
    pub can_read_next: bool,
    pub can_read_detail: bool,
    pub can_retry: bool,
    pub error_code: Option<&'static str>,
    pub provider_request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_diagnostic: Option<panta_source::ErrorDiagnostic>,
    pub retry_after_ms: Option<i64>,
    pub loaded: Option<usize>,
    pub excluded: Option<usize>,
    pub unresolved: Option<usize>,
    pub duplicates: Option<usize>,
    pub snapshot_at: Option<String>,
    pub interpreted_terms: Vec<String>,
    pub query_changed: bool,
    pub local_update: Option<&'static str>,
}
impl ReadOutcome {
    pub fn new(
        goal_id: String,
        read_id: String,
        when: OffsetDateTime,
    ) -> Result<Self, VacancyError> {
        Ok(Self {
            goal_id,
            read_id,
            status: "failed",
            received_at: stamp(when)?,
            leads: Vec::new(),
            unresolved_leads: Vec::new(),
            has_more: false,
            can_read_next: false,
            can_read_detail: false,
            can_retry: false,
            error_code: None,
            provider_request_id: None,
            provider_diagnostic: None,
            retry_after_ms: None,
            loaded: None,
            excluded: None,
            unresolved: None,
            duplicates: None,
            snapshot_at: None,
            interpreted_terms: Vec::new(),
            query_changed: false,
            local_update: None,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedVacancy {
    pub goal_id: String,
    pub vacancy_id: String,
    pub provider: String,
    pub lead: Lead,
    pub observed_at: String,
    pub last_checked_at: String,
    pub state: ObservationState,
    pub last_check_error_code: Option<String>,
    pub previous_observation: Option<PreviousObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_source: Option<OfficialVacancySource>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OfficialVacancySource {
    pub authority: String,
    pub tenant: String,
    pub posting_id: String,
    pub verification_id: uuid::Uuid,
    pub response_sha256: String,
    pub content_sha256: String,
    pub text_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviousObservation {
    pub lead: Lead,
    pub observed_at: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ObservationState {
    Observed,
    Changed,
    Inactive,
    Unavailable,
}
#[derive(Debug, Serialize)]
pub struct VacancyList {
    pub vacancies: Vec<SavedVacancy>,
}
