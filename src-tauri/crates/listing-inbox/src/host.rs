use crate::{
    Inbox, Request,
    protocol::{Envelope, SupportResponse},
};
use std::io::{self, Read, Write};

pub const HOST_NAME: &str = "com.ejupilabs.kareero.listing";
pub const PAIRING_FILENAME: &str = "listing-companion.origin";
pub(crate) const FIREFOX_PRINCIPAL: &str = "firefox-addon:listing-inbox@kareero.org";

pub fn valid_origin(origin: &str) -> bool {
    origin
        .strip_prefix("chrome-extension://")
        .and_then(|v| v.strip_suffix('/'))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c)))
}

pub(crate) fn valid_principal(principal: &str) -> bool {
    principal == FIREFOX_PRINCIPAL || valid_origin(principal)
}

// Both browsers frame sendNativeMessage JSON with a native-endian length.
pub fn serve_one(
    origin: &str,
    paired_origin: &str,
    inbox: &Inbox,
    mut input: impl Read,
    mut output: impl Write,
) -> io::Result<()> {
    if !valid_principal(origin) || paired_origin != origin {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix)?;
    let len = u32::from_ne_bytes(prefix) as usize;
    if !(1..=32768).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes)?;
    let envelope = Envelope::decode(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let response = match envelope {
        Envelope::ListingSupport { exchange_id, .. } => {
            serde_json::to_vec(&SupportResponse::new(exchange_id))?
        }
        envelope => {
            let request =
                Request::from_envelope(envelope).map_err(|_| io::ErrorKind::InvalidData)?;
            serde_json::to_vec(&inbox.exchange(origin, &request))?
        }
    };
    output.write_all(&(response.len() as u32).to_ne_bytes())?;
    output.write_all(&response)?;
    output.flush()
}

#[cfg(target_os = "linux")]
pub fn run() -> io::Result<()> {
    use rustix::process::getuid;
    use std::{fs, os::unix::fs::MetadataExt};
    let args: Vec<_> = std::env::args_os().skip(1).take(3).collect();
    // Tauri 2 resolves app_local_data_dir with exactly dirs::data_local_dir + identifier.
    let directory = dirs::data_local_dir()
        .ok_or(io::ErrorKind::NotFound)?
        .join("com.ejupilabs.kareero");
    let user = getuid().as_raw();
    let dir_meta = fs::symlink_metadata(&directory)?;
    if !dir_meta.is_dir() || dir_meta.uid() != user || dir_meta.mode() & 0o022 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let (origin, paired) = match args.as_slice() {
        [origin] => {
            let origin = origin
                .to_str()
                .filter(|value| valid_origin(value))
                .ok_or(io::ErrorKind::PermissionDenied)?;
            (origin, chromium_pairing(&directory, user)?)
        }
        [manifest, id] if id == "listing-inbox@kareero.org" => {
            let paired = crate::mozilla_registration::verify(manifest, &directory, user)?;
            (FIREFOX_PRINCIPAL, paired)
        }
        _ => return Err(io::ErrorKind::PermissionDenied.into()),
    };
    serve_one(
        origin,
        &paired,
        &Inbox::new(directory),
        io::stdin().lock(),
        io::stdout().lock(),
    )
}

#[cfg(target_os = "linux")]
fn chromium_pairing(directory: &std::path::Path, user: u32) -> io::Result<String> {
    use rustix::fs::OFlags;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, OpenOptionsExt},
    };
    let pairing = fs::OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(directory.join(PAIRING_FILENAME))?;
    let meta = pairing.metadata()?;
    if !meta.is_file() || meta.uid() != user || meta.mode() & 0o077 != 0 || meta.len() > 100 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut configured = String::new();
    pairing.take(101).read_to_string(&mut configured)?;
    if configured.ends_with('\n') {
        configured.pop();
    }
    Ok(configured)
}

#[cfg(not(target_os = "linux"))]
pub fn run() -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
