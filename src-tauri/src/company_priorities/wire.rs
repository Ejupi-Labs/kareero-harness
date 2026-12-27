use std::net::Ipv6Addr;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use time::macros::format_description;
use url::{Host, Url};
use uuid::Uuid;

use super::{Invalid, Result};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Date(time::Date);

impl Date {
    pub(crate) fn parse(text: &str) -> Result<Self> {
        let format = format_description!("[year]-[month]-[day]");
        if text.len() != 10 || !text.is_ascii() {
            return Err(Invalid);
        }
        let date = time::Date::parse(text, format).map_err(|_| Invalid)?;
        if date.year() < 1 || date.format(format).map_err(|_| Invalid)? != text {
            return Err(Invalid);
        }
        Ok(Self(date))
    }

    pub(super) fn text(self) -> String {
        self.0.to_string()
    }

    pub(super) fn at(seconds: i64) -> Result<Self> {
        let date = time::OffsetDateTime::from_unix_timestamp(seconds)
            .map_err(|_| Invalid)?
            .date();
        if !(1..=9999).contains(&date.year()) {
            return Err(Invalid);
        }
        Ok(Self(date))
    }
}

impl Serialize for Date {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for Date {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        Self::parse(&String::deserialize(deserializer)?)
            .map_err(|_| D::Error::custom("invalid date"))
    }
}

pub(super) fn line(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= limit &&
        !value.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

pub(super) fn quotation(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 2000
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

pub(super) fn public_url(raw: &str) -> bool {
    reference_url(raw, false)
}

pub(super) fn official_url(raw: &str) -> bool {
    raw.len() <= 4096 && reference_url(raw, true)
}

fn reference_url(raw: &str, allow_parameters: bool) -> bool {
    if !line(raw, if allow_parameters { 4096 } else { 2048 })
        || raw.bytes().any(|c| c.is_ascii_whitespace() || c == b'\\')
        || !raw.starts_with("https://")
        || raw[8..]
            .split('/')
            .next()
            .is_none_or(|authority| authority.contains('@'))
    {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if (!allow_parameters && (url.query().is_some() || url.fragment().is_some()))
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    match url.host() {
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.');
            domain.contains('.')
                && ![
                    "localhost",
                    "local",
                    "internal",
                    "home",
                    "lan",
                    "onion",
                    "arpa",
                    "invalid",
                ]
                .iter()
                .any(|suffix| {
                    domain == *suffix
                        || domain
                            .strip_suffix(*suffix)
                            .is_some_and(|prefix| prefix.ends_with('.'))
                })
        }
        Some(Host::Ipv4(address)) => {
            let [a, b, c, _] = address.octets();
            !matches!(a, 0 | 10 | 127 | 224..=255)
                && !(a == 100 && (64..=127).contains(&b)
                    || a == 169 && b == 254
                    || a == 172 && (16..=31).contains(&b)
                    || a == 192 && (b == 168 || b == 0)
                    || a == 198 && (b == 18 || b == 19 || b == 51 && c == 100)
                    || a == 203 && b == 0 && c == 113)
        }
        Some(Host::Ipv6(address)) => global_v6(address),
        None => false,
    }
}

fn global_v6(address: Ipv6Addr) -> bool {
    let [a, b, ..] = address.segments();
    // Global unicast only. Exclude translation, documentation and tunneling prefixes.
    (0x2000..=0x3fff).contains(&a)
        && a != 0x2002
        && a != 0x3fff
        && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Direction {
    Supports,
    Opposes,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CriterionInput {
    pub id: Option<Uuid>,
    pub text: String,
    pub team: Option<String>,
    pub importance: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum SourceInput {
    Official,
    Personal {
        description: String,
        source_type: String,
        url: String,
        quote: String,
        accessed: Date,
        published: Option<Date>,
        team: Option<String>,
    },
}

impl SourceInput {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Official => true,
            Self::Personal {
                description,
                source_type,
                url,
                quote,
                accessed,
                published,
                team,
            } => {
                line(description, 160)
                    && line(source_type, 80)
                    && public_url(url)
                    && quotation(quote)
                    && published.is_none_or(|date| date <= *accessed)
                    && team.as_ref().is_none_or(|name| line(name, 80))
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Change {
    Criteria {
        criteria: Vec<CriterionInput>,
    },
    Add {
        criterion: Uuid,
        direction: Direction,
        source: SourceInput,
    },
    Correct {
        judgment: Uuid,
        direction: Direction,
        source: SourceInput,
    },
    Withdraw {
        judgment: Uuid,
    },
}

impl Change {
    pub(crate) fn decode(raw: &str) -> Result<Self> {
        if raw.len() > super::MAX_EVENT_BYTES {
            return Err(Invalid);
        }
        let shape: serde_json::Value = serde_json::from_str(raw).map_err(|_| Invalid)?;
        if !shape.is_object()
            || shape.get("criteria").is_some_and(|rows| {
                rows.as_array().is_none_or(|items| {
                    items.len() > 12 || items.iter().any(|item| !item.is_object())
                })
            })
            || shape.get("source").is_some_and(|source| {
                source.as_object().is_none_or(|fields| {
                    fields.get("kind").and_then(serde_json::Value::as_str) == Some("official")
                        && fields.len() != 1
                })
            })
        {
            return Err(Invalid);
        }
        let result: Self = serde_json::from_str(raw).map_err(|_| Invalid)?;
        match &result {
            Self::Add {
                criterion, source, ..
            } if criterion.is_nil() || !source.valid() => Err(Invalid),
            Self::Correct {
                judgment, source, ..
            } if judgment.is_nil() || !source.valid() => Err(Invalid),
            Self::Withdraw { judgment } if judgment.is_nil() => Err(Invalid),
            _ => Ok(result),
        }
    }
}
