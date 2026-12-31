//! Public, single-posting APIs. The application URL is source evidence only.
use crate::official_get::{self, ReadError};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::{Host, Url};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub authority: String,
    pub tenant: String,
    pub posting_id: String,
    pub source_url: String,
    pub api_url: String,
}

#[derive(Debug)]
pub struct Posting {
    pub target: Target,
    pub title: String,
    pub organization: Option<String>,
    pub location: Option<String>,
    /// Ordered provider sections. Treat this as untrusted HTML for text projection.
    pub content: String,
    pub response_sha256: String,
    pub apply_url: Option<String>,
}

#[derive(Debug)]
pub enum Outcome {
    Verified(Box<Posting>),
    Unavailable,
    InvalidResponse,
    Refused,
}

fn https_url(raw: &str) -> Option<Url> {
    if raw.len() > 2048
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let authority = raw.split_once("://")?.1.split(['/', '?', '#']).next()?;
    (url.scheme() == "https"
        && matches!(url.host(), Some(Host::Domain(_)))
        && !authority.contains('@')
        && url.port().is_none())
    .then_some(url)
}

pub fn target(source_url: &str) -> Option<Target> {
    let url = https_url(source_url)?;
    let before_query = source_url.split_once("://")?.1.split(['?', '#']).next()?;
    let (_, raw_path) = before_query.split_once('/')?;
    let segments: Vec<_> = raw_path.split('/').collect();
    let [tenant, slug] = segments.as_slice() else {
        return None;
    };
    if url.fragment().is_some()
        || tenant.is_empty()
        || tenant.len() > 128
        || !tenant
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return None;
    }
    let host = url.host_str()?;
    let (authority, posting_id, api_url) = match host {
        "jobs.lever.co" | "jobs.eu.lever.co" => {
            let id = Uuid::parse_str(slug).ok()?.hyphenated().to_string();
            if !id.eq_ignore_ascii_case(slug) {
                return None;
            }
            let (authority, api_host) = if host == "jobs.lever.co" {
                ("lever", "api.lever.co")
            } else {
                ("lever_eu", "api.eu.lever.co")
            };
            let api = format!("https://{api_host}/v0/postings/{tenant}/{id}");
            (authority, id, api)
        }
        "jobs.smartrecruiters.com" => {
            let lower = slug.to_ascii_lowercase();
            if lower.contains("%2f") || lower.contains("%5c") {
                return None;
            }
            let id = slug.split('-').next()?;
            if id.is_empty()
                || id.len() > 20
                || id.starts_with('0')
                || !id.bytes().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            let api =
                format!("https://api.smartrecruiters.com/v1/companies/{tenant}/postings/{id}");
            ("smartrecruiters", id.to_owned(), api)
        }
        _ => return None,
    };
    Some(Target {
        authority: authority.into(),
        tenant: (*tenant).into(),
        posting_id,
        source_url: source_url.into(),
        api_url,
    })
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
}

fn escape_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn same_posting(candidate: &str, expected: &Target) -> bool {
    target(candidate).is_some_and(|other| {
        other.authority == expected.authority
            && other.tenant == expected.tenant
            && other.posting_id == expected.posting_id
    })
}

#[derive(Default, Deserialize)]
struct LeverCategories {
    location: Option<String>,
    #[serde(default, rename = "allLocations")]
    all_locations: Vec<String>,
}

#[derive(Deserialize)]
struct LeverList {
    text: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lever {
    id: String,
    text: String,
    hosted_url: String,
    apply_url: Option<String>,
    #[serde(default)]
    categories: LeverCategories,
    description: Option<String>,
    description_plain: Option<String>,
    #[serde(default)]
    lists: Vec<LeverList>,
    additional: Option<String>,
    salary_description: Option<String>,
    country: Option<String>,
    workplace_type: Option<String>,
}

#[derive(Deserialize)]
struct Company {
    identifier: String,
    name: Option<String>,
}

#[derive(Deserialize)]
struct Location {
    city: Option<String>,
    region: Option<String>,
    country: Option<String>,
    remote: Option<bool>,
}

#[derive(Deserialize)]
struct Section {
    title: Option<String>,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sections {
    company_description: Option<Section>,
    job_description: Section,
    qualifications: Option<Section>,
    additional_information: Option<Section>,
}

#[derive(Deserialize)]
struct JobAd {
    sections: Sections,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SmartPosting {
    id: String,
    uuid: Option<Uuid>,
    name: String,
    company: Company,
    location: Option<Location>,
    posting_url: Option<String>,
    #[serde(rename = "ref")]
    api_reference: Option<String>,
    apply_url: Option<String>,
    job_ad: JobAd,
    active: Option<bool>,
}

fn add_section(content: &mut String, heading: Option<&str>, body: &str) {
    if let Some(title) = heading.filter(|s| !s.trim().is_empty()) {
        content.push_str("<h2>");
        content.push_str(&escape_text(title));
        content.push_str("</h2>");
    }
    content.push_str("<div>");
    content.push_str(body);
    content.push_str("</div>");
}

struct Fields {
    title: String,
    organization: Option<String>,
    location: Option<String>,
    content: String,
    apply_url: Option<String>,
}

fn joined_location(fields: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let value = fields
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    (!value.is_empty()).then_some(value)
}

fn lever_fields(bytes: &[u8], expected: &Target) -> Option<Fields> {
    let p: Lever = serde_json::from_slice(bytes).ok()?;
    if !expected.posting_id.eq_ignore_ascii_case(&p.id) || !same_posting(&p.hosted_url, expected) {
        return None;
    }
    let description = p.description.filter(|s| !s.trim().is_empty()).or_else(|| {
        p.description_plain
            .filter(|s| !s.trim().is_empty())
            .map(|s| escape_text(&s))
    })?;
    let mut content = String::new();
    add_section(&mut content, None, &description);
    for list in p.lists {
        if !valid_text(&list.content, 192 * 1024) {
            return None;
        }
        add_section(
            &mut content,
            Some(&list.text),
            &format!("<ul>{}</ul>", list.content),
        );
    }
    for body in [p.salary_description, p.additional]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
    {
        add_section(&mut content, None, &body);
    }
    if p.categories.all_locations.len() > 1 {
        add_section(
            &mut content,
            Some("Locations"),
            &escape_text(&p.categories.all_locations.join(", ")),
        );
    }
    if let Some(workplace) = p.workplace_type.filter(|s| valid_text(s, 128)) {
        add_section(
            &mut content,
            Some("Workplace type"),
            &escape_text(&workplace),
        );
    }
    let apply_url = p.apply_url.filter(|raw| {
        let Some(mut page) = https_url(raw) else {
            return false;
        };
        let Some(path) = page.path().strip_suffix("/apply") else {
            return false;
        };
        let path = path.to_owned();
        page.set_path(&path);
        same_posting(page.as_str(), expected)
    });
    Some(Fields {
        title: p.text,
        organization: None,
        location: joined_location([p.categories.location, p.country]),
        content,
        apply_url,
    })
}

fn same_smart_reference(reference: &str, expected: &Target, uuid: Option<Uuid>) -> bool {
    // Both documented paths identify a posting by its numeric ID or its UUID.
    let Some(path) = reference
        .strip_prefix("https://api.smartrecruiters.com/v1/companies/")
        .or_else(|| reference.strip_prefix("https://api.smartrecruiters.com/api-v1/companies/"))
    else {
        return false;
    };
    let Some((company, id)) = path.split_once("/postings/") else {
        return false;
    };
    company == expected.tenant
        && (id == expected.posting_id
            || uuid.is_some_and(|u| id.eq_ignore_ascii_case(&u.to_string())))
}

fn smart_fields(bytes: &[u8], expected: &Target) -> Option<Fields> {
    let p: SmartPosting = serde_json::from_slice(bytes).ok()?;
    if p.active == Some(false)
        || p.id != expected.posting_id
        || p.company.identifier != expected.tenant
        || (p.posting_url.is_none() && p.api_reference.is_none())
        || p.posting_url
            .as_deref()
            .is_some_and(|url| !same_posting(url, expected))
        || p.api_reference
            .as_deref()
            .is_some_and(|url| !same_smart_reference(url, expected, p.uuid))
    {
        return None;
    }
    let sections = p.job_ad.sections;
    if !valid_text(&sections.job_description.text, 192 * 1024) {
        return None;
    }
    let mut content = String::new();
    for section in [
        sections.company_description,
        Some(sections.job_description),
        sections.qualifications,
        sections.additional_information,
    ]
    .into_iter()
    .flatten()
    {
        if !section.text.trim().is_empty() {
            add_section(&mut content, section.title.as_deref(), &section.text);
        }
    }
    let location = p.location.and_then(|l| {
        if l.remote == Some(true) {
            add_section(&mut content, Some("Remote"), "true");
        }
        joined_location([l.city, l.region, l.country])
    });
    let apply_url = p.apply_url.filter(|raw| {
        https_url(raw).is_some() && (target(raw).is_none() || same_posting(raw, expected))
    });
    Some(Fields {
        title: p.name,
        organization: p.company.name,
        location,
        content,
        apply_url,
    })
}

fn parse(bytes: &[u8], target: Target) -> Outcome {
    let fields = if target.authority == "smartrecruiters" {
        smart_fields(bytes, &target)
    } else {
        lever_fields(bytes, &target)
    };
    let Some(f) = fields else {
        return Outcome::InvalidResponse;
    };
    if !valid_text(&f.title, 1024) || !valid_text(&f.content, 192 * 1024) {
        return Outcome::InvalidResponse;
    }
    Outcome::Verified(Box::new(Posting {
        target,
        title: f.title,
        organization: f.organization.filter(|s| valid_text(s, 1024)),
        location: f.location.filter(|s| valid_text(s, 1024)),
        content: f.content,
        response_sha256: format!("{:x}", Sha256::digest(bytes)),
        apply_url: f.apply_url,
    }))
}

/// SmartRecruiters can answer for a posting which it has switched off.
fn switched_off(bytes: &[u8], expected: &Target) -> bool {
    #[derive(Deserialize)]
    struct Activity {
        id: String,
        company: Company,
        active: Option<bool>,
    }
    expected.authority == "smartrecruiters"
        && serde_json::from_slice::<Activity>(bytes).is_ok_and(|p| {
            p.active == Some(false)
                && p.id == expected.posting_id
                && p.company.identifier == expected.tenant
        })
}

fn parse_again(bytes: &[u8], target: Target) -> Option<Outcome> {
    (!switched_off(bytes, &target)).then(|| parse(bytes, target))
}

pub async fn read(reviewed: Target) -> Outcome {
    read_again(reviewed).await.unwrap_or(Outcome::Unavailable)
}

/// `None` means that the source answers that the posting is gone or switched off.
pub async fn read_again(reviewed: Target) -> Option<Outcome> {
    if target(&reviewed.source_url).as_ref() != Some(&reviewed) {
        return Some(Outcome::Refused);
    }
    let Ok(url) = Url::parse(&reviewed.api_url) else {
        return Some(Outcome::Refused);
    };
    let Some(host) = url.host_str() else {
        return Some(Outcome::Refused);
    };
    Some(match official_get::get(host, &reviewed.api_url).await {
        Ok(bytes) => return parse_again(&bytes, reviewed),
        Err(ReadError::Gone) => return None,
        Err(ReadError::Unavailable) => Outcome::Unavailable,
        Err(ReadError::InvalidResponse) => Outcome::InvalidResponse,
        Err(ReadError::Refused) => Outcome::Refused,
    })
}

#[cfg(test)]
mod tests;
