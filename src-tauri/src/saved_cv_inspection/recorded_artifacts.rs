//! Passive parsing of the exact closed artifact manifest and bounded files.
use super::contract::{
    AdmissionRequest, Cleanup, EndReason, PageEvidence, PageSet, SavedBinding, sha256,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(any(
    test,
    all(target_arch = "aarch64", feature = "cv-inspection-workspace")
))]
use std::time::Duration;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

#[path = "controlled_render/retained.rs"]
pub(super) mod retained;

pub(super) struct Limits;

impl Limits {
    #[cfg(any(
        test,
        all(target_arch = "aarch64", feature = "cv-inspection-workspace")
    ))]
    pub(super) const STAGE: Duration = Duration::from_secs(60);
    pub(super) const PDF: u64 = 32 * 1024 * 1024;
    pub(super) const TEXT: usize = 512 * 1024;
    pub(super) const DIAGNOSTIC: u64 = 8 * 1024 * 1024;
    pub(super) const OUTPUT: u64 = 128 * 1024 * 1024;
    #[cfg(any(
        test,
        all(target_arch = "aarch64", feature = "cv-inspection-workspace")
    ))]
    pub(super) const PAGE_PIXELS: u64 = 4_000_000;
    #[cfg(any(
        test,
        all(target_arch = "aarch64", feature = "cv-inspection-workspace")
    ))]
    pub(super) const TOTAL_PIXELS: u64 = 128_000_000;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Failure {
    pub reason: EndReason,
    pub cleanup: Cleanup,
}

impl Failure {
    pub(super) fn exited(reason: EndReason) -> Self {
        Self {
            reason,
            cleanup: Cleanup::Exited,
        }
    }

    pub(super) fn evidence() -> Self {
        Self::exited(EndReason::EvidenceUnavailable)
    }

    pub(crate) fn custody() -> Self {
        Self::exited(EndReason::CustodyUnconfirmed)
    }
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::evidence()
    }
}

pub(super) fn budget_remaining(root: &Path) -> io::Result<u64> {
    fn size(path: &Path, left: &mut u64, depth: usize) -> io::Result<()> {
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        if metadata.is_file() {
            *left = left
                .checked_sub(metadata.len())
                .ok_or_else(|| io::Error::other("attempt output limit"))?;
        } else if metadata.is_dir() {
            if depth == 0 {
                return Err(io::Error::other("attempt output depth"));
            }
            for entry in path.read_dir()? {
                size(&entry?.path(), left, depth - 1)?;
            }
        }
        Ok(())
    }

    // Include Writer caches and logs. A small depth cap bounds unexpected trees.
    let mut left = Limits::OUTPUT;
    size(root, &mut left, 16)?;
    Ok(left)
}

pub(super) fn digest_file(path: &Path, limit: u64) -> io::Result<String> {
    let mut file = open_bounded(path, limit)?;
    let mut hash = Sha256::new();
    if io::copy(&mut (&mut file).take(limit + 1), &mut hash)? > limit {
        return Err(io::Error::other("artifact exceeds bound"));
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn open_bounded(path: &Path, limit: u64) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > limit {
        return Err(io::Error::other(
            "expected bounded unlinked-from-peers regular artifact",
        ));
    }
    Ok(file)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_bounded(path, limit)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("artifact exceeds bound"));
    }
    Ok(bytes)
}
pub(super) fn is_raster(leaf: &str) -> bool {
    leaf.starts_with("page-") && leaf.ends_with(".png")
}

pub(super) fn raster_member(leaf: &str) -> bool {
    is_raster(leaf) || matches!(leaf, "raster.stdout" | "raster.stderr" | "raster.settled")
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) request: AdmissionRequest,
    pub(super) attempt: String,
    pub(super) configuration: String,
    pub(super) pdf: String,
    pub(super) pdf_identity: (u64, u64),
    pub(super) text: String,
    pub(super) text_leaves: Vec<String>,
    pub(super) comparison: String,
    pub(super) pages: Vec<PageEvidence>,
    pub(super) files: BTreeMap<String, String>,
}

impl Manifest {
    fn observed_files(
        root: &Path,
        include_images: bool,
    ) -> Result<BTreeMap<String, String>, Failure> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(root.join("decode"))? {
            let entry = entry?;
            let leaf = entry
                .file_name()
                .into_string()
                .map_err(|_| Failure::evidence())?;
            if !safe_leaf(&leaf) {
                return Err(Failure::evidence());
            }
            if include_images || !raster_member(&leaf) {
                files.insert(leaf, digest_file(&entry.path(), Limits::PDF)?);
            }
        }
        Ok(files)
    }

    fn validate_members(
        &self,
        root: &Path,
        observed: &BTreeMap<String, String>,
        include_images: bool,
    ) -> Result<(), Failure> {
        let count = self.text_leaves.len();
        if !(1..=PageSet::MAX_PAGES).contains(&count)
            || (include_images && self.pages.len() != count)
            || observed
                .keys()
                .filter(|name| name.starts_with("text-") && name.ends_with(".txt"))
                .count()
                != count
            || (include_images && observed.keys().filter(|name| is_raster(name)).count() != count)
        {
            return Err(Failure::evidence());
        }
        let mut ordered = Vec::new();
        let mut text_size = 0;
        for (index, digest) in self.text_leaves.iter().enumerate() {
            let ordinal = index + 1;
            let name = format!("text-{ordinal}.txt");
            let bytes = read_bounded(&root.join("decode").join(&name), Limits::TEXT as u64)?;
            text_size += bytes.len();
            if text_size > Limits::TEXT
                || observed.get(&name) != Some(digest)
                || &sha256(&bytes) != digest
            {
                return Err(Failure::evidence());
            }
            ordered.push(String::from_utf8(bytes).map_err(|_| Failure::evidence())?);
            if include_images {
                let page = &self.pages[index];
                let label = format!("{ordinal:0width$}", width = count.to_string().len());
                let image = format!("page-{label}.png");
                if page.key.ordinal as usize != ordinal
                    || &page.key.text_digest != digest
                    || observed.get(&image) != Some(&page.key.image_digest)
                {
                    return Err(Failure::evidence());
                }
            }
        }
        if sha256(&serde_json::to_vec(&ordered).map_err(|_| Failure::evidence())?) != self.text {
            return Err(Failure::evidence());
        }
        let metadata = serde_json::to_vec(&self.pages).map_err(|_| Failure::evidence())?;
        if observed.get("page-evidence.json") != Some(&sha256(&metadata)) {
            return Err(Failure::evidence());
        }
        Ok(())
    }

    pub(super) fn compare_inventory(
        &self,
        root: &Path,
        include_images: bool,
    ) -> Result<(), Failure> {
        let labels = [
            "writer",
            "page-count",
            "boxes",
            "raw-text",
            "positions",
            "embedded-fonts",
            "run-fonts",
        ];
        let required = labels
            .into_iter()
            .chain(include_images.then_some("raster"))
            .flat_map(|label| {
                ["stdout", "stderr", "settled"].map(|suffix| format!("{label}.{suffix}"))
            });
        if required
            .chain(
                [
                    "frames.json",
                    "font-use.json",
                    "ordered-comparison",
                    "page-evidence.json",
                ]
                .map(str::to_owned),
            )
            .any(|leaf| !self.files.contains_key(&leaf))
        {
            return Err(Failure::evidence());
        }
        let observed = Self::observed_files(root, include_images)?;
        let expected = self
            .files
            .iter()
            .filter(|(leaf, _)| include_images || !raster_member(leaf));
        if !expected.eq(observed.iter()) || budget_remaining(root).is_err() {
            return Err(Failure::evidence());
        }
        self.validate_members(root, &observed, include_images)?;
        if budget_remaining(root).is_err() {
            return Err(Failure::evidence());
        }
        Ok(())
    }

    pub(super) fn read_at(
        root: &Path,
        attempt: &str,
        expected_digest: Option<&str>,
        binding: &SavedBinding,
        include_images: bool,
    ) -> Option<Self> {
        let bytes = read_bounded(&root.join("artifacts.json"), Limits::DIAGNOSTIC).ok()?;
        if sha256(&bytes) != expected_digest? {
            return None;
        }
        let record: Self = serde_json::from_slice(&bytes).ok()?;
        let pdf = root.join("render/saved.pdf");
        if record.attempt != attempt
            || &record.request.binding != binding
            || file_identity(&pdf).ok()? != record.pdf_identity
            || digest_file(&pdf, Limits::PDF).ok()? != record.pdf
            || root.join("render").read_dir().ok()?.count() != 1
        {
            return None;
        }
        record.compare_inventory(root, include_images).ok()?;
        Some(record)
    }
}

pub(super) fn file_identity(path: &Path) -> io::Result<(u64, u64)> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::other("artifact physical identity unavailable"));
    }
    Ok((metadata.dev(), metadata.ino()))
}

pub(super) fn safe_leaf(leaf: &str) -> bool {
    !leaf.is_empty()
        && !leaf.starts_with('.')
        && leaf.len() <= 80
        && leaf
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
}
