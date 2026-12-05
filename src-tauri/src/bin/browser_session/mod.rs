use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use url::Url;
use uuid::Uuid;

#[cfg(windows)]
pub(super) const HOST: &str = "com.ejupilabs.kareero.browser_session";
const MAX_FRAME: usize = 16 * 1024;
const MAX_LISTINGS: usize = 8;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Frame {
    AutomaticReaderHello {
        version: u8,
    },
    Hello {
        version: u8,
        origin: String,
        url: String,
    },
    Attached {
        version: u8,
    },
    PortalAttached {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "grantRevision")]
        grant_revision: u32,
        #[serde(rename = "expiresAt")]
        expires_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<PortalPurpose>,
        #[serde(
            rename = "selectionDigest",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        selection_digest: Option<String>,
    },
    ReaderAttached {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        source: reader::Source,
        #[serde(
            rename = "offerRules",
            default,
            skip_serializing_if = "reader::is_false",
            deserialize_with = "reader::requested_flag"
        )]
        offer_rules: bool,
    },
    ReaderCommand {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        sequence: u8,
    },
    ReaderResult {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        sequence: u8,
        #[serde(rename = "sourceId")]
        source_id: Uuid,
        #[serde(rename = "sourceRevision")]
        source_revision: u32,
        url: String,
        mode: reader::Mode,
        outcome: reader::ReadOutcome,
        #[serde(rename = "observedAt")]
        observed_at: String,
        items: Vec<reader::Item>,
        links: Vec<reader::Link>,
        #[serde(
            rename = "ruleOptions",
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "reader::requested_options"
        )]
        rule_options: Option<Vec<reader::RuleOption>>,
    },
    RetainedReaderAttached {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        url: String,
        #[serde(rename = "selectionDigest")]
        selection_digest: String,
    },
    RetainedReaderCommand {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        sequence: u8,
    },
    RetainedReaderResult {
        version: u8,
        #[serde(rename = "sessionId")]
        session_id: Uuid,
        #[serde(rename = "goalId")]
        goal_id: Uuid,
        sequence: u8,
        url: String,
        #[serde(rename = "selectionDigest")]
        selection_digest: String,
        outcome: retained_reader::Outcome,
        title: Option<String>,
        excerpt: Option<String>,
    },
    Command {
        version: u8,
        sequence: u8,
        action: Action,
    },
    Result {
        version: u8,
        sequence: u8,
        outcome: Outcome,
        url: Option<String>,
        listings: Vec<Listing>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PortalPurpose {
    HostedApplication,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Navigate { url: String },
    Observe { limit: usize },
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Ok,
    Partial,
    Unsupported,
    Unknown,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Listing {
    url: String,
    title: String,
    observed_at: String,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn public_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    (raw.len() <= 1024
        && url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.as_str() == raw)
        .then_some(url)
}

fn on_origin(raw: &str, origin: &str) -> bool {
    public_url(raw).is_some_and(|url| url.origin().ascii_serialization() == origin)
}

fn read_packet<T: serde::de::DeserializeOwned>(mut source: impl Read) -> io::Result<T> {
    let mut prefix = [0; 4];
    source.read_exact(&mut prefix)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if !(1..=MAX_FRAME).contains(&length) {
        return Err(invalid());
    }
    let mut body = vec![0; length];
    source.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(|_| invalid())
}

fn read_frame(source: impl Read) -> io::Result<Frame> {
    read_packet(source)
}

fn write_packet(mut output: impl Write, frame: &impl Serialize) -> io::Result<()> {
    let body = serde_json::to_vec(frame)?;
    if body.len() > MAX_FRAME {
        return Err(invalid());
    }
    output.write_all(&(body.len() as u32).to_le_bytes())?;
    output.write_all(&body)?;
    output.flush()
}

fn write_frame(output: impl Write, frame: &Frame) -> io::Result<()> {
    write_packet(output, frame)
}

fn checked_result(
    frame: Frame,
    expected_sequence: u8,
    expected_url: &str,
    origin: &str,
    navigation: bool,
) -> io::Result<(Outcome, Vec<Listing>)> {
    let Frame::Result {
        version: 1,
        sequence,
        outcome,
        url,
        listings,
    } = frame
    else {
        return Err(invalid());
    };
    if sequence != expected_sequence || listings.len() > MAX_LISTINGS {
        return Err(invalid());
    }
    if outcome == Outcome::Unknown && navigation && url.is_none() && listings.is_empty() {
        return Ok((outcome, listings));
    }
    if outcome == Outcome::Unsupported
        && url.as_deref().is_some_and(|url| on_origin(url, origin))
        && listings.is_empty()
    {
        return Ok((outcome, listings));
    }
    if url.as_deref() != Some(expected_url)
        || (navigation && (outcome != Outcome::Ok || !listings.is_empty()))
        || (!navigation
            && (!matches!(outcome, Outcome::Ok | Outcome::Partial) || listings.is_empty()))
    {
        return Err(invalid());
    }
    let mut urls = std::collections::BTreeSet::new();
    for listing in &listings {
        if !on_origin(&listing.url, origin)
            || !urls.insert(&listing.url)
            || listing.title.is_empty()
            || listing.title.trim() != listing.title
            || listing.title.encode_utf16().count() > 200
            || listing.title.chars().any(char::is_control)
            || !listing.observed_at.ends_with('Z')
            || time::OffsetDateTime::parse(
                &listing.observed_at,
                &time::format_description::well_known::Rfc3339,
            )
            .is_err()
        {
            return Err(invalid());
        }
    }
    Ok((outcome, listings))
}

#[cfg(windows)]
mod application_delivery;
#[cfg(windows)]
mod automatic_reader;
#[cfg(windows)]
mod portal;
mod reader;
mod retained_reader;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::handle;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_vectors_round_trip_with_native_frames() {
        let samples: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../tests/browser-session/vectors.json"
        ))
        .unwrap();
        for sample in samples {
            let frame: Frame = serde_json::from_value(sample.clone()).unwrap();
            let mut wire = Vec::new();
            write_frame(&mut wire, &frame).unwrap();
            assert_eq!(
                u32::from_le_bytes(wire[..4].try_into().unwrap()) as usize,
                wire.len() - 4
            );
            let restored = read_frame(&wire[..]).unwrap();
            assert_eq!(serde_json::to_value(restored).unwrap(), sample);
        }
        let legacy = serde_json::json!({
            "version": 1, "type": "hello", "origin": "https://jobs.example",
            "url": "https://jobs.example/list",
            "challenge": "12345678-9abc-4def-8123-456789abcdef"
        });
        assert!(serde_json::from_value::<Frame>(legacy).is_err());
    }

    #[test]
    fn native_results_refuse_changed_identity_and_cross_origin_data() {
        let intended = "https://jobs.example/detail";
        let result = |url: &str| Frame::Result {
            version: 1,
            sequence: 2,
            outcome: Outcome::Ok,
            url: Some(intended.into()),
            listings: vec![Listing {
                url: url.into(),
                title: "Synthetic role".into(),
                observed_at: "2026-01-10T00:00:00.000Z".into(),
            }],
        };
        assert!(
            checked_result(result(intended), 2, intended, "https://jobs.example", false).is_ok()
        );
        assert!(
            checked_result(result(intended), 1, intended, "https://jobs.example", false).is_err()
        );
        assert!(
            checked_result(
                result("https://other.example/detail"),
                2,
                intended,
                "https://jobs.example",
                false
            )
            .is_err()
        );
        assert!(
            checked_result(
                result("https://jobs.example/detail?code=secret"),
                2,
                intended,
                "https://jobs.example",
                false
            )
            .is_err()
        );
    }
}
