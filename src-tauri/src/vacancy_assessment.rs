use crate::{
    manual_listings::ManualListing,
    vacancies::{OfficialVacancySource, Source, VacancyError},
};
use serde::{Deserialize, Serialize};

pub(crate) mod matching;
pub(crate) mod official_observation;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selection {
    pub goal_id: String,
    pub vacancy_id: String,
    pub posting_index: Option<usize>,
    pub revision: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssessmentDraft {
    pub selection: Selection,
    pub criteria: Criteria,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveAssessment {
    pub operation_id: String,
    pub draft: AssessmentDraft,
    pub interpreted_at: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceSource {
    pub goal_id: String,
    pub goal_title: String,
    pub vacancy_id: String,
    pub listing_id: String,
    pub listing_title: String,
    pub provider: String,
    pub posting_index: Option<usize>,
    pub source: Option<Source>,
    pub observed_at: String,
    pub last_checked_at: Option<String>,
    pub reference_state: String,
    pub advertised_type: Option<String>,
    // Omit this field for pre-existing Panta snapshot revisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_observation: Option<listing_inbox::SavedListing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_source: Option<OfficialVacancySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_observation: Option<ManualListing>,
}

pub(crate) fn is_manual_source(source: &EvidenceSource) -> bool {
    source.vacancy_id.starts_with("manual:")
        || source.provider == "Manual"
        || source.reference_state == "entered"
        || source.manual_observation.is_some()
}

pub(crate) fn validate_manual_source(source: &EvidenceSource) -> Result<(), VacancyError> {
    if !is_manual_source(source) {
        return Ok(());
    }
    let listing = source
        .manual_observation
        .as_ref()
        .ok_or_else(VacancyError::store)?;
    listing.valid().map_err(|_| VacancyError::store())?;
    if listing.goal_id.as_deref() != Some(source.goal_id.as_str())
        || source.vacancy_id != format!("manual:{}", listing.listing_id)
        || source.listing_id != listing.listing_id
        || source.listing_title != listing.title
        || source.goal_title.trim().is_empty()
        || source.provider != "Manual"
        || source.reference_state != "entered"
        || source.observed_at != listing.entered_at
        || source.posting_index.is_some()
        || source.source.is_some()
        || source.last_checked_at.is_some()
        || source.advertised_type.is_some()
        || source.browser_observation.is_some()
        || source.official_source.is_some()
    {
        return Err(VacancyError::store());
    }
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Criteria {
    pub placement: Option<Placement>,
    pub pay: Option<Pay>,
    pub office: Option<Office>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Placement {
    pub wanted: String,
    pub evidence: PlacementEvidence,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlacementEvidence {
    Unknown,
    Advertised,
    Quote { quote: String, value: String },
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pay {
    pub minimum: String,
    pub units: PayUnits,
    pub evidence: Option<PayEvidence>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PayUnits {
    pub currency: String,
    pub period: String,
    pub basis: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PayEvidence {
    pub quote: String,
    pub low: String,
    pub high: String,
    pub units: PayUnits,
    pub exact_base: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Office {
    pub maximum: u8,
    pub evidence: Option<OfficeEvidence>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OfficeEvidence {
    pub quote: String,
    pub low: Option<u8>,
    pub high: Option<u8>,
    pub mandatory_weekly: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub criterion: String,
    pub expected: String,
    pub observed: Option<String>,
    pub origin: String,
    pub quote: Option<String>,
    pub outcome: String,
    pub reason: String,
    pub follow_up: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub source: EvidenceSource,
    pub findings: Vec<Finding>,
    pub interpreted_at: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Assessment {
    pub request: SaveAssessment,
    pub preview: Preview,
    pub saved_at: String,
}

fn invalid() -> VacancyError {
    VacancyError::new("invalid_criteria")
}
fn plain_quote(value: &str, source: &EvidenceSource) -> Result<(), VacancyError> {
    if (source.source.is_none()
        && source.browser_observation.is_none()
        && source.manual_observation.is_none())
        || value.trim().is_empty()
        || value.chars().count() > 400
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
    {
        return Err(invalid());
    }
    if let Some(listing) = &source.manual_observation
        && !listing
            .excerpt
            .as_deref()
            .is_some_and(|excerpt| excerpt.contains(value))
    {
        return Err(invalid());
    }
    Ok(())
}
fn placement(value: &str) -> Option<&'static str> {
    match value.to_ascii_lowercase().as_str() {
        "internship" => Some("internship"),
        "apprenticeship" => Some("apprenticeship"),
        "permanent" => Some("permanent"),
        "fixed-term" | "fixed_term" => Some("fixed-term"),
        _ => None,
    }
}
// Integer arithmetic preserves all supported decimal digits. Never round a comparison threshold.
fn decimal(s: &str) -> Result<u128, VacancyError> {
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || whole.len() > 18
        || fraction.len() > 8
        || s.ends_with('.')
        || !whole.bytes().all(|c| c.is_ascii_digit())
        || !fraction.bytes().all(|c| c.is_ascii_digit())
    {
        return Err(invalid());
    }
    let fraction_value: u128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| invalid())?
    };
    Ok(whole.parse::<u128>().map_err(|_| invalid())? * 100_000_000
        + fraction_value * 10u128.pow(8 - fraction.len() as u32))
}
fn valid_units(units: &PayUnits, allow_unknown: bool) -> bool {
    let currency_ok =
        units.currency.len() == 3 && units.currency.bytes().all(|c| c.is_ascii_uppercase());
    (currency_ok || allow_unknown && units.currency == "unknown")
        && (matches!(units.basis.as_str(), "gross" | "net")
            || allow_unknown && units.basis == "unknown")
        && (matches!(units.period.as_str(), "hour" | "week" | "month" | "year")
            || allow_unknown && units.period == "unknown")
}
fn money(amount: &str, units: &PayUnits) -> String {
    format!(
        "{} {} {} base pay per {}",
        amount, units.currency, units.basis, units.period
    )
}
impl Finding {
    fn unknown(criterion: &str, expected: String, question: &str) -> Self {
        Self {
            criterion: criterion.into(),
            expected,
            observed: None,
            quote: None,
            origin: "No confirmed evidence".into(),
            outcome: "unknown".into(),
            reason: "There is no comparable confirmed evidence.".into(),
            follow_up: Some(question.into()),
        }
    }
    fn decide(&mut self, matched: bool, reason: &str) {
        self.outcome = if matched { "match" } else { "gap" }.into();
        self.reason = reason.into();
        self.follow_up = None;
    }
    fn transcribed(&mut self, quote: &str, source: &EvidenceSource) {
        self.origin = "Your confirmed transcription of the selected advert".into();
        self.quote = Some(quote.into());
        if let Some(item) = &source.browser_observation {
            let captured = item
                .payload
                .excerpt
                .as_deref()
                .is_some_and(|text| text.contains(quote));
            self.origin = if captured {
                "Your confirmed interpretation. The quoted text appears in the captured browser excerpt."
            } else {
                "Your confirmed transcription of the original advert. The captured excerpt does not contain this quotation."
            }.into();
        } else if source.manual_observation.is_some() {
            self.origin = "Your confirmed interpretation. The quoted text appears in the manually entered excerpt.".into();
        }
    }
}
pub fn compare(source: &EvidenceSource, criteria: &Criteria) -> Result<Vec<Finding>, VacancyError> {
    validate_manual_source(source)?;
    let mut findings = Vec::new();
    if let Some(p) = &criteria.placement {
        let wanted = placement(&p.wanted).ok_or_else(invalid)?;
        let mut f = Finding::unknown(
            "Placement type",
            wanted.into(),
            "What type of placement is offered?",
        );
        let actual = match &p.evidence {
            PlacementEvidence::Unknown => None,
            PlacementEvidence::Advertised => {
                if source.browser_observation.is_some() || source.manual_observation.is_some() {
                    return Err(invalid());
                }
                f.origin = "Panta advertised employment field for the listing".into();
                f.observed = source.advertised_type.clone();
                source.advertised_type.as_deref().and_then(placement)
            }
            PlacementEvidence::Quote { quote, value } => {
                plain_quote(quote, source)?;
                f.transcribed(quote, source);
                f.observed = Some(value.clone());
                Some(placement(value).ok_or_else(invalid)?)
            }
        };
        if let Some(actual) = actual
            && (actual == wanted
                || matches!(actual, "permanent" | "fixed-term")
                    == matches!(wanted, "permanent" | "fixed-term"))
        {
            f.decide(
                actual == wanted,
                if actual == wanted {
                    if source.manual_observation.is_some() {
                        "Your interpretation matches the requested placement type."
                    } else {
                        "The advertised placement is the requested type."
                    }
                } else {
                    "The stated placement type differs from the requested type."
                },
            );
        }
        findings.push(f);
    }
    if let Some(p) = &criteria.pay {
        let minimum = decimal(&p.minimum)?;
        if !valid_units(&p.units, false) {
            return Err(invalid());
        }
        let mut f = Finding::unknown(
            "Minimum base pay",
            format!("At least {}", money(&p.minimum, &p.units)),
            "What is the base pay, currency, pay period and gross or net basis?",
        );
        if let Some(e) = &p.evidence {
            plain_quote(&e.quote, source)?;
            f.transcribed(&e.quote, source);
            if !valid_units(&e.units, true) {
                return Err(invalid());
            }
            if e.low.is_empty() && e.high.is_empty() {
                f.reason = "The quote does not give a comparable base-pay amount.".into();
            } else {
                let low = decimal(&e.low)?;
                let high = decimal(&e.high)?;
                if high < low {
                    return Err(invalid());
                }
                f.observed = Some(money(
                    &if low == high {
                        e.low.clone()
                    } else {
                        format!("{}–{}", e.low, e.high)
                    },
                    &e.units,
                ));
                if !e.exact_base {
                    f.reason = "The quote does not establish exact base pay.".into();
                } else if e.units != p.units {
                    f.reason =
                        "The currency, pay period or gross/net basis differs or is unknown.".into();
                } else if low >= minimum {
                    f.decide(true, "Even the lower amount meets the minimum.");
                } else if high < minimum {
                    f.decide(false, "Even the upper amount is below the minimum.");
                } else {
                    f.reason = "The range crosses your minimum.".into();
                }
            }
        }
        findings.push(f);
    }
    if let Some(p) = &criteria.office {
        if p.maximum > 7 {
            return Err(invalid());
        }
        let mut f = Finding::unknown(
            "Required days on site",
            format!("At most {} mandatory days on site per week", p.maximum),
            "How many days per week does this role require on site?",
        );
        if let Some(e) = &p.evidence {
            plain_quote(&e.quote, source)?;
            f.transcribed(&e.quote, source);
            if e.low.is_some_and(|n| n > 7)
                || e.high.is_some_and(|n| n > 7)
                || matches!((e.low,e.high),(Some(l),Some(h)) if l>h)
            {
                return Err(invalid());
            }
            if !e.mandatory_weekly {
                f.reason = "The quote does not establish a mandatory weekly schedule.".into();
            } else if let (Some(low), Some(high)) = (e.low, e.high) {
                f.observed = Some(format!("{}–{} mandatory days on site per week", low, high));
                if high <= p.maximum {
                    f.decide(
                        true,
                        "The highest required attendance is within your maximum.",
                    );
                } else if low > p.maximum {
                    f.decide(
                        false,
                        "The lowest required attendance exceeds your maximum.",
                    );
                } else {
                    f.reason = "The attendance range crosses your maximum.".into();
                }
            }
        }
        findings.push(f);
    }
    if findings.is_empty() {
        return Err(invalid());
    }
    Ok(findings)
}
