use crate::evidence::JobLead;
use url::Url;

const JOBS_URL: &str = "https://withpanta.com/api/v1/jobs";
pub(crate) const PAGE_SIZE: usize = 5;
pub(crate) const MAX_OFFSET: u16 = 5000;

pub(crate) fn jobs_url() -> Url {
    Url::parse(JOBS_URL).expect("fixed Panta jobs URL")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SwissLocation {
    Physical,
    RemoteEligible,
    MultiCountry,
}

impl SwissLocation {
    pub(crate) fn parameter(self) -> &'static str {
        match self {
            Self::Physical => "physical_ch",
            Self::RemoteEligible => "remote_ch_eligible",
            Self::MultiCountry => "multi_country_ch",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BriefError {
    RoleTerms,
    Canton,
}

/// Only these independently reviewed discovery fields can cross the provider boundary.
/// The caller must collect generic role terms separately from goal titles, notes, names and CVs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewedBrief {
    pub(crate) terms: String,
    pub(crate) canton: Option<String>,
    pub(crate) location: Option<SwissLocation>,
    pub(crate) internship_only: bool,
}

impl ReviewedBrief {
    pub fn new(
        terms: &str,
        canton: Option<&str>,
        location: Option<SwissLocation>,
        internship_only: bool,
    ) -> Result<Self, BriefError> {
        let terms = terms.trim_matches(' ');
        if terms.is_empty()
            || terms.len() > 200
            || terms.split_whitespace().count() > 12
            || !terms.chars().any(char::is_alphabetic)
            || !terms.chars().all(|c| {
                c.is_alphanumeric()
                    || matches!(c, ' ' | '-' | '\'' | '’' | '+' | '#' | '.' | '/' | '&')
            })
            || terms.contains("//")
            || terms.split_whitespace().any(|term| {
                term.starts_with('/')
                    || term.starts_with("./")
                    || term.starts_with("../")
                    || term.to_ascii_lowercase().starts_with("www.")
            })
            || terms.chars().filter(char::is_ascii_digit).count() >= 7
        {
            return Err(BriefError::RoleTerms);
        }
        if let Some(code) = canton {
            const CANTONS: &[&str] = &[
                "AG", "AI", "AR", "BE", "BL", "BS", "FR", "GE", "GL", "GR", "JU", "LU", "NE", "NW",
                "OW", "SG", "SH", "SO", "SZ", "TG", "TI", "UR", "VD", "VS", "ZG", "ZH",
            ];
            if !CANTONS.contains(&code) {
                return Err(BriefError::Canton);
            }
        }
        Ok(Self {
            terms: terms.to_owned(),
            canton: canton.map(str::to_owned),
            location,
            internship_only,
        })
    }

    /// The fixed URL is safe to show for review. Constructing it performs no I/O.
    pub fn first_page_url(&self) -> Url {
        self.page_url(0)
    }

    pub(crate) fn page_url(&self, offset: u16) -> Url {
        let mut url = jobs_url();
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("q", &self.terms)
            .append_pair("limit", &PAGE_SIZE.to_string());
        if let Some(code) = &self.canton {
            pairs.append_pair("canton", code);
        }
        if let Some(location) = self.location {
            pairs.append_pair("location_class", location.parameter());
        }
        if self.internship_only {
            pairs.append_pair("contract_type", "internship");
        }
        if offset != 0 {
            pairs.append_pair("offset", &offset.to_string());
        }
        drop(pairs);
        url
    }
}

impl JobLead {
    /// A detail can only be prepared from an ID in a decoded result.
    pub fn detail_url(&self) -> Url {
        let mut url = jobs_url();
        url.path_segments_mut()
            .expect("fixed URL supports paths")
            .push(self.id());
        url
    }
}
