use crate::store_file::StoreFile;
use reqwest::{Certificate, Client, Method};
use serde::Deserialize;
use serde_json::Value;
use std::{fs::File, io::Read, path::Path, time::Duration};
use uuid::Uuid;

const PAIRING: &str = "controlled-portal.json";
pub const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pairing {
    version: u8,
    destination_id: String,
    port: u16,
    token: String,
    certificate: String,
    require_checkpoint: bool,
}

/// A certificate for the synthetic pairings of tests.
#[cfg(test)]
pub(crate) const PORTAL_CERTIFICATE: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIBbDCCAROgAwIBAgIUXJlXMJTIkvo1X8vwRqUgGFz/PIswCgYIKoZIzj0EAwIw\n\
FDESMBAGA1UEAwwJMTI3LjAuMC4xMB4XDTI2MTIzMTA4NDg1MFoXDTM2MTIyODA4\n\
NDg1MFowFDESMBAGA1UEAwwJMTI3LjAuMC4xMFkwEwYHKoZIzj0CAQYIKoZIzj0D\n\
AQcDQgAEHnInFfcIrJr5Mq7LAQz1HUE+YRi7JawuxKu1YNvuOy2y6ShaiCeSoGyZ\n\
a7Ea3kKF8zcYnaIShO29LE+3SjslQaNDMEEwHQYDVR0OBBYEFFwu2crqdC4TOkFt\n\
o3KKGz7pWlrVMA8GA1UdEwEB/wQFMAMBAf8wDwYDVR0RBAgwBocEfwAAATAKBggq\n\
hkjOPQQDAgNHADBEAiB/+ew/V/4AIMYb1YuoDQ5QkMa5GQvlEDojU5QMyAjXIAIg\n\
TY/bXCfoEtcVhu5lJWZ01LCEcsHzZMVMbhOhgksyGe4=\n\
-----END CERTIFICATE-----\n\
";

/// Whether the test portal is paired with this data folder.
pub(crate) enum PortalPairing {
    Missing,
    Damaged,
    Paired,
}

/// Read only: nobody is contacted.
pub(crate) fn pairing(dir: &Path) -> PortalPairing {
    match std::fs::symlink_metadata(dir.join(PAIRING)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PortalPairing::Missing,
        _ if ControlledPortal::open(dir).is_ok() => PortalPairing::Paired,
        _ => PortalPairing::Damaged,
    }
}

/// Attempts at the test portal are listed only while it is paired, or while its
/// saved pairing cannot be read.
pub(crate) fn lists_attempts(dir: &Path) -> bool {
    !matches!(pairing(dir), PortalPairing::Missing)
}

pub(crate) struct ControlledPortal {
    client: Client,
    pairing: Pairing,
}

pub(crate) fn canonical_id(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == value)
}

pub(crate) fn digest_text(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl ControlledPortal {
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let binding = StoreFile::bind(dir, PAIRING, true).map_err(|_| "portal_not_paired")?;
        let mut bytes = Vec::new();
        File::open(dir.join(PAIRING))
            .and_then(|f| f.take(16385).read_to_end(&mut bytes))
            .map_err(|_| "portal_unavailable")?;
        binding.recheck().map_err(|_| "portal_unavailable")?;
        if bytes.len() > 16384 {
            return Err("portal_unavailable");
        }
        let pairing: Pairing = serde_json::from_slice(&bytes).map_err(|_| "portal_unavailable")?;
        if pairing.version != 1
            || pairing.port < 1024
            || !canonical_id(&pairing.destination_id)
            || !digest_text(&pairing.token)
        {
            return Err("portal_unavailable");
        }
        let cert = Certificate::from_pem(pairing.certificate.as_bytes())
            .map_err(|_| "portal_unavailable")?;
        let client = Client::builder()
            .no_proxy()
            .https_only(true)
            .tls_certs_only([cert])
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "portal_unavailable")?;
        Ok(Self { client, pairing })
    }

    pub(crate) fn destination_id(&self) -> &str {
        &self.pairing.destination_id
    }
    pub(crate) fn requires_checkpoint(&self) -> bool {
        self.pairing.require_checkpoint
    }
    pub(crate) fn destination(&self) -> String {
        format!("https://127.0.0.1:{}/applications", self.pairing.port)
    }

    async fn request(&self, method: Method, path: &str, body: Option<&Value>) -> Result<Value> {
        let url = format!("https://127.0.0.1:{}{}", self.pairing.port, path);
        let mut req = self
            .client
            .request(method, url)
            .bearer_auth(&self.pairing.token);
        if let Some(value) = body {
            let bytes = serde_json::to_vec(value).map_err(|_| "invalid_request")?;
            if bytes.len() > MAX_REQUEST_BYTES {
                return Err("documents_too_large");
            }
            req = req.header("Content-Type", "application/json").body(bytes);
        }
        let mut response = req.send().await.map_err(|_| "portal_unavailable")?;
        if !response.status().is_success() {
            return Err("portal_unconfirmed");
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "portal_unconfirmed")? {
            if chunk.len() > 8192 - bytes.len() {
                return Err("portal_unconfirmed");
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| "portal_unconfirmed")
    }

    pub(crate) async fn checkpoint_request(
        &self,
        method: Method,
        attempt_id: &str,
        operation: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        if !canonical_id(attempt_id)
            || !matches!(
                (method.as_str(), operation, body.is_some()),
                ("PUT", "enrollment", true) | ("POST", "verify", true) | ("GET", "status", false)
            )
        {
            return Err("invalid_request");
        }
        self.request(
            method,
            &format!("/attempts/{attempt_id}/portal/{operation}"),
            body,
        )
        .await
    }

    pub(crate) async fn fence(&self, attempt_id: &str, body: &Value) -> Result<Value> {
        if !canonical_id(attempt_id) {
            return Err("invalid_request");
        }
        self.request(
            Method::POST,
            &format!("/applications/{attempt_id}/fence"),
            Some(body),
        )
        .await
    }

    pub(crate) async fn submit(&self, body: &Value) -> Result<Value> {
        self.request(Method::POST, "/applications", Some(body))
            .await
    }

    pub(crate) async fn status(&self, attempt_id: &str) -> Result<Value> {
        if !canonical_id(attempt_id) {
            return Err("invalid_request");
        }
        self.request(Method::GET, &format!("/applications/{attempt_id}"), None)
            .await
    }
}
