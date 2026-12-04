use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use url::Url;
use uuid::Uuid;

#[cfg(windows)]
pub(super) const HOST: &str = "com.ejupilabs.kareero.browser_session";
const MAX_FRAME: usize = 16 * 1024;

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
    #[cfg(test)]
    Attached {
        version: u8,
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

mod automatic_reader;
mod retained_reader;
mod windows;
pub(super) use windows::handle;
