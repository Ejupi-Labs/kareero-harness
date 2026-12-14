//! Each open History child authenticates only boundaries returned by its report reader.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt, sync::Mutex};

pub(super) struct OriginalReportPair {
    identity: [u8; 32],
    // Keep every original object alive between pages, including after unlink.
    // A replacement cannot regain an old boundary by reusing an inode number.
    _originals: [File; 4],
}

impl OriginalReportPair {
    pub(super) fn hold(
        pair: &PreparedPair<'_>,
        custody: &dyn ReportWritingNamespace,
    ) -> Result<Self, PrivateStoreUnavailable> {
        // A path-only reference keeps the inode alive without extending the
        // provider's open file description, data access or advisory lock.
        let hold = |fd: BorrowedFd<'_>| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH)
                .open(Path::new("/proc/self/fd").join(fd.as_raw_fd().to_string()))
                .map_err(|_| PrivateStoreUnavailable)
        };
        Ok(Self {
            identity: physical_scope(pair, custody)?,
            _originals: [
                hold(pair.main.root)?,
                hold(pair.main.directory)?,
                hold(pair.main.leaf)?,
                hold(pair.journal)?,
            ],
        })
    }
}

struct PageSeries {
    entry: HistoryEntryScope,
    pair: OriginalReportPair,
    signer: Hmac<Sha256>,
}

impl PageSeries {
    fn matches(&self, entry: &HistoryEntryScope, pair: &OriginalReportPair) -> bool {
        &self.entry == entry && self.pair.identity == pair.identity
    }
}

#[derive(Default)]
pub(crate) struct HistoryContinuations(Mutex<Option<PageSeries>>);

impl HistoryContinuations {
    pub(super) fn resolve(
        &self,
        token: &str,
        entry: &HistoryEntryScope,
        pair: Option<&OriginalReportPair>,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        // Exactly sixteen boundary bytes and a SHA-256 authentication tag.
        if token.len() != 64 {
            return Err(PrivateStoreUnavailable);
        }
        let mut bytes = [0u8; 48];
        URL_SAFE_NO_PAD
            .decode_slice(token, &mut bytes)
            .map_err(|_| PrivateStoreUnavailable)?;
        let series = self.0.lock().map_err(|_| PrivateStoreUnavailable)?;
        let pair = pair.ok_or(PrivateStoreUnavailable)?;
        let current = series
            .as_ref()
            .filter(|s| s.matches(entry, pair))
            .ok_or(PrivateStoreUnavailable)?;
        let (row, tag) = bytes.split_at(16);
        let mut verifier = current.signer.clone();
        verifier.update(row);
        verifier
            .verify_slice(tag)
            .map_err(|_| PrivateStoreUnavailable)?;
        Uuid::from_slice(row).map_err(|_| PrivateStoreUnavailable)
    }

    pub(super) fn issue(
        &self,
        row: Uuid,
        entry: HistoryEntryScope,
        pair: OriginalReportPair,
    ) -> Result<String, PrivateStoreUnavailable> {
        let mut series = self.0.lock().map_err(|_| PrivateStoreUnavailable)?;
        if !series.as_ref().is_some_and(|s| s.matches(&entry, &pair)) {
            let mut key = zeroize::Zeroizing::new([0u8; 32]);
            getrandom::fill(key.as_mut()).map_err(|_| PrivateStoreUnavailable)?;
            let signer = Hmac::new_from_slice(key.as_ref()).map_err(|_| PrivateStoreUnavailable)?;
            *series = Some(PageSeries {
                entry,
                pair,
                signer,
            });
        }
        let mut mac = series
            .as_ref()
            .ok_or(PrivateStoreUnavailable)?
            .signer
            .clone();
        mac.update(row.as_bytes());
        let mut bytes = [0u8; 48];
        bytes[..16].copy_from_slice(row.as_bytes());
        bytes[16..].copy_from_slice(&mac.finalize().into_bytes());
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }
}
