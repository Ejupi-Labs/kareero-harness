//! Test-enrolled Linux ARM64 render path. Ordinary file confirmation has no access to it.
mod decode;
mod process;

use crate::{
    contract::*,
    ordered_content::{
        Coverage, RetainedReview, RoleEvidence, compare_docx, compare_pages, coverage,
        page_manifest_digest, verified_page_coverage,
    },
    state::{ArtifactAccess, InspectionStore},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) struct Input<'a> {
    pub original: &'a VerifiedSavedVersion,
    pub bytes: &'a [u8],
    pub review: &'a RetainedReview,
}

struct Limits;

impl Limits {
    const STAGE: Duration = Duration::from_secs(60);
    const PDF: u64 = 32 * 1024 * 1024;
    const TEXT: usize = 512 * 1024;
    const DIAGNOSTIC: u64 = 8 * 1024 * 1024;
    const OUTPUT: u64 = 128 * 1024 * 1024;
    const PAGE_PIXELS: u64 = 4_000_000;
    const TOTAL_PIXELS: u64 = 128_000_000;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Failure {
    pub reason: EndReason,
    pub cleanup: Cleanup,
}

impl Failure {
    fn exited(reason: EndReason) -> Self {
        Self {
            reason,
            cleanup: Cleanup::Exited,
        }
    }

    fn evidence() -> Self {
        Self::exited(EndReason::EvidenceUnavailable)
    }

    fn custody() -> Self {
        Self::exited(EndReason::CustodyUnconfirmed)
    }
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::evidence()
    }
}

struct Work {
    path: PathBuf,
}

impl Work {
    fn locate(root: &Path, attempt: &str) -> Option<Self> {
        valid_id(attempt).then(|| Self {
            path: root.join(format!("saved-cv-render-{attempt}")),
        })
    }

    fn create(root: &Path, attempt: &str) -> Result<Self, Failure> {
        let work = Self::locate(root, attempt).ok_or_else(Failure::custody)?;
        DirBuilder::new().mode(0o700).create(&work.path)?;
        for leaf in ["home", "profile", "render", "decode", "fonts"] {
            DirBuilder::new().mode(0o700).create(work.path.join(leaf))?;
        }
        Ok(work)
    }

    fn file(&self, leaf: &str) -> io::Result<File> {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.path.join(leaf))
    }

    fn write(&self, leaf: &str, data: &[u8]) -> io::Result<()> {
        let mut file = self.file(leaf)?;
        file.write_all(data)?;
        file.sync_all()
    }

    fn read(&self, leaf: &str, bound: u64) -> io::Result<Vec<u8>> {
        process::read_bounded(&self.path.join(leaf), bound)
    }

    fn output_within_bound(&self) -> bool {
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
        size(&self.path, &mut left, 16).is_ok()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    request: AdmissionRequest,
    attempt: String,
    configuration: String,
    pdf: String,
    text: String,
    comparison: String,
    pages: Vec<PageEvidence>,
    files: BTreeMap<String, String>,
}

impl Manifest {
    fn seal(mut self, work: &Work) -> Result<String, Failure> {
        for child in fs::read_dir(work.path.join("decode"))? {
            let child = child?;
            let leaf = child
                .file_name()
                .into_string()
                .map_err(|_| Failure::evidence())?;
            if !safe_leaf(&leaf) {
                return Err(Failure::evidence());
            }
            if self.pages.is_empty() && decode::is_raster(&leaf) {
                continue;
            }
            self.files
                .insert(leaf, process::digest(&child.path(), Limits::PDF)?);
            process::open_bounded(&child.path(), Limits::PDF)?.sync_all()?;
        }
        for directory in ["render", "decode"] {
            File::open(work.path.join(directory))?.sync_all()?;
        }
        process::open_bounded(&work.path.join("render/saved.pdf"), Limits::PDF)?.sync_all()?;
        let encoded = serde_json::to_vec(&self).map_err(|_| Failure::evidence())?;
        work.write("artifacts.json", &encoded)?;
        File::open(&work.path)?.sync_all()?;
        Ok(sha256(&encoded))
    }

    fn read(
        root: &Path,
        attempt: &str,
        digest: Option<&str>,
        binding: &SavedBinding,
        include_images: bool,
    ) -> Option<Self> {
        let work = Work::locate(root, attempt)?;
        let metadata = work.path.symlink_metadata().ok()?;
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
            return None;
        }
        let bytes = work.read("artifacts.json", Limits::DIAGNOSTIC).ok()?;
        if sha256(&bytes) != digest? {
            return None;
        }
        let record: Self = serde_json::from_slice(&bytes).ok()?;
        if record.attempt != attempt
            || &record.request.binding != binding
            || process::digest(&work.path.join("render/saved.pdf"), Limits::PDF).ok()? != record.pdf
            || record
                .files
                .iter()
                .filter(|(leaf, _)| include_images || !decode::is_raster(leaf))
                .any(|(leaf, digest)| {
                    !safe_leaf(leaf)
                        || process::digest(&work.path.join("decode").join(leaf), Limits::PDF)
                            .ok()
                            .as_ref()
                            != Some(digest)
                })
        {
            return None;
        }
        Some(record)
    }
}

fn file_identity(path: &Path) -> io::Result<(u64, u64)> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::other("artifact physical identity unavailable"));
    }
    Ok((metadata.dev(), metadata.ino()))
}

fn safe_leaf(leaf: &str) -> bool {
    !leaf.is_empty()
        && !leaf.starts_with('.')
        && leaf.len() <= 80
        && leaf
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
}

pub(crate) struct Artifacts<'a> {
    pub root: &'a Path,
}

impl Artifacts<'_> {
    pub(crate) fn configuration(&self) -> Result<String, Failure> {
        process::configuration().map_err(|_| Failure::evidence())
    }
}

impl Artifacts<'_> {
    pub(crate) fn page(
        &self,
        binding: &SavedBinding,
        pages: &PageSet,
        ordinal: u32,
    ) -> Option<(Vec<u8>, String)> {
        if !self.confirms(binding, pages) {
            return None;
        }
        let page = pages
            .pages
            .get(usize::try_from(ordinal.checked_sub(1)?).ok()?)?;
        let work = Work::locate(self.root, &pages.key.attempt_id)?;
        let label = format!(
            "{ordinal:0width$}",
            width = pages.pages.len().to_string().len()
        );
        let image = work
            .read(&format!("decode/page-{label}.png"), Limits::PDF)
            .ok()?;
        let text = work
            .read(&format!("decode/text-{ordinal}.txt"), Limits::TEXT as u64)
            .ok()?;
        if sha256(&image) != page.key.image_digest || sha256(&text) != page.key.text_digest {
            return None;
        }
        Some((image, String::from_utf8(text).ok()?))
    }
}

impl ArtifactAccess for Artifacts<'_> {
    fn confirms(&self, binding: &SavedBinding, pages: &PageSet) -> bool {
        Manifest::read(
            self.root,
            &pages.key.attempt_id,
            pages.render.artifact_manifest_digest.as_deref(),
            binding,
            true,
        )
        .is_some_and(|record| {
            record.pages == pages.pages
                && record.configuration == pages.render.configuration_digest
                && record.pdf == pages.key.output_digest
                && record.comparison == pages.key.comparison_digest
        })
    }

    fn confirms_text(&self, binding: &SavedBinding, text: &TextEvidence) -> bool {
        Manifest::read(
            self.root,
            &text.attempt_id,
            text.artifact_manifest_digest.as_deref(),
            binding,
            false,
        )
        .is_some_and(|record| {
            record.pdf == text.output_digest
                && record.text == text.ordered_text_digest
                && record.comparison == text.comparison_digest
        })
    }

    fn configuration_available(&self, configuration: &str) -> bool {
        self.configuration()
            .is_ok_and(|current| current == configuration)
    }
}

pub(crate) struct Rendering<'a> {
    pub store: &'a InspectionStore,
    pub artifacts: &'a Artifacts<'a>,
    pub request: &'a AdmissionRequest,
    pub attempt: &'a AttemptReadback,
    pub interrupted: &'a AtomicBool,
}

impl Rendering<'_> {
    pub(crate) fn render(
        &self,
        source: Input<'_>,
        roles: Option<&RoleEvidence>,
        release: impl FnOnce() -> Option<VerifiedSavedVersion>,
    ) -> Result<PageSet, Failure> {
        self.render_with_stage_limits(source, roles, release, [Limits::STAGE; 2])
    }

    pub(crate) fn render_with_stage_limits(
        &self,
        source: Input<'_>,
        roles: Option<&RoleEvidence>,
        release: impl FnOnce() -> Option<VerifiedSavedVersion>,
        stage_limits: [Duration; 2],
    ) -> Result<PageSet, Failure> {
        let configuration = self.artifacts.configuration()?;
        if self.attempt.request != *self.request
            || self.attempt.requested_configuration != configuration
        {
            return Err(Failure::custody());
        }
        let ordered = match compare_docx(source.original, source.bytes, source.review) {
            Ok(ordered) => ordered,
            Err(_) => {
                let failure = Failure::custody();
                self.end(source.original, failure);
                return Err(failure);
            }
        };
        let attempt = &self.attempt.attempt_id;
        self.store
            .claim_launch(source.original, self.request, attempt)
            .map_err(|_| Failure::custody())?;
        let result = (|| {
            let work = Work::create(self.artifacts.root, attempt)?;
            work.write("saved.docx", source.bytes)?;
            work.write("fonts.conf", process::FONT_CONFIG.as_bytes())?;
            let staged_path = work.path.join("saved.docx");
            let staged_identity = file_identity(&staged_path)?;
            let staged = || {
                if file_identity(&staged_path)? != staged_identity {
                    return Err(io::Error::other("staged file identity changed"));
                }
                process::digest(&staged_path, Limits::TEXT as u64)
            };
            if staged()? != ordered.input_digest() {
                return Err(Failure::custody());
            }
            let fonts = process::FontOpens::stage_and_watch(&work)?;
            let start = Instant::now();
            process::run(
                &work,
                process::Tool::Writer,
                &[],
                "writer",
                start + stage_limits[0],
                self.interrupted,
            )?;
            let opened = fonts.observed()?;
            let out = work.path.join("render");
            if out.read_dir()?.count() != 1 {
                return Err(Failure::evidence());
            }
            let pdf = out.join("saved.pdf");
            let output_identity = file_identity(&pdf)?;
            let output = process::digest(&pdf, Limits::PDF)?;
            let bytes = work.read("render/saved.pdf", Limits::PDF)?;
            if !bytes.starts_with(b"%PDF-")
                || !bytes.trim_ascii_end().ends_with(b"%%EOF")
                || sha256(&bytes) != output
            {
                return Err(Failure::evidence());
            }
            let decoded = decode::decode(
                &work,
                attempt,
                output.clone(),
                &ordered,
                opened,
                Instant::now() + stage_limits[1],
                self.interrupted,
            )?;
            let comparison = compare_pages(&ordered, attempt, &output, &decoded.output);
            let comparison_digest = comparison
                .as_ref()
                .map(|good| good.digest().to_owned())
                .unwrap_or_else(|failure| sha256(format!("{:?}:{}", failure, output).as_bytes()));
            let text_digest = sha256(
                &serde_json::to_vec(
                    &decoded
                        .output
                        .pages
                        .iter()
                        .map(|page| &page.raw_text)
                        .collect::<Vec<_>>(),
                )
                .map_err(|_| Failure::evidence())?,
            );
            let account = match &comparison {
                Ok(result) => serde_json::to_vec(&(result.occurrences(), result.boundaries()))
                    .map_err(|_| Failure::evidence())?,
                Err(failure) => format!("{failure:?}").into_bytes(),
            };
            work.write("decode/ordered-comparison", &account)?;
            let manifest = Manifest {
                request: self.request.clone(),
                attempt: attempt.clone(),
                configuration: configuration.clone(),
                pdf: output.clone(),
                text: text_digest.clone(),
                comparison: comparison_digest.clone(),
                pages: decoded.pages.clone(),
                files: BTreeMap::new(),
            }
            .seal(&work)?;
            let fresh = release()
                .filter(|fresh| fresh.binding() == source.original.binding())
                .ok_or_else(Failure::custody)?;
            let staged_digest = staged().map_err(|_| Failure::custody())?;
            if staged_digest != fresh.binding().content_digest
                || self.artifacts.configuration()? != configuration
            {
                return Err(Failure::custody());
            }
            if file_identity(&pdf)? != output_identity
                || process::digest(&pdf, Limits::PDF)? != output
            {
                return Err(Failure::evidence());
            }
            if self.interrupted.load(std::sync::atomic::Ordering::Acquire) {
                return Err(Failure::exited(EndReason::Interrupted));
            }
            let effective_fonts = process::FONTS
                .into_iter()
                .zip(decoded.font_members)
                .enumerate()
                .filter_map(|(index, ((_, name, digest), observed))| {
                    observed.then(|| EffectiveFont {
                        face: identity(name, "Liberation Serif 2.1.5", digest),
                        face_index: 0,
                        role: if index == 0 {
                            FontRole::Regular
                        } else {
                            FontRole::Bold
                        },
                    })
                })
                .collect();
            let text = TextEvidence {
                attempt_id: attempt.clone(),
                input_digest: staged_digest.clone(),
                output_digest: output.clone(),
                ordered_text_digest: text_digest,
                artifact_manifest_digest: Some(manifest.clone()),
                comparison_digest: comparison_digest.clone(),
                matches: comparison.is_ok(),
            };
            if !self.artifacts.confirms_text(fresh.binding(), &text) {
                return Err(Failure::evidence());
            }
            if let Some(failure) = decoded.raster_failure {
                if text.matches {
                    self.store
                        .publish_text(&fresh, &staged_digest, text)
                        .map_err(|_| Failure::evidence())?;
                }
                return Err(failure);
            }
            let mut pages = PageSet {
                key: EvidenceKey {
                    attempt_id: attempt.clone(),
                    output_digest: output,
                    page_set_digest: String::new(),
                    comparison_digest,
                    coverage_digest: sha256(b"unverified controlled coverage"),
                },
                render: RenderIdentity {
                    configuration_digest: configuration,
                    artifact_manifest_digest: Some(manifest),
                    renderer: identity(
                        "LibreOffice Writer",
                        process::WRITER_VERSION,
                        process::renderer_digest(),
                    ),
                    decoder: identity(
                        "Poppler utilities",
                        process::POPPLER_VERSION,
                        &process::decoder_digest(),
                    ),
                    decoder_library: identity(
                        "libpoppler",
                        process::POPPLER_VERSION,
                        process::decoder_library_digest(),
                    ),
                    effective_fonts,
                    output_format: OutputFormat::Pdf,
                },
                pages: decoded.pages,
                text_matches: comparison.is_ok(),
                coverage_complete: false,
            };
            pages.key.page_set_digest = page_manifest_digest(&pages);
            let mut findings = Vec::new();
            if let Err(failure) = &comparison {
                let where_ = failure
                    .page
                    .clone()
                    .map_or(FindingLocation::Unverified {}, |page| {
                        FindingLocation::Page { page }
                    });
                findings.push(finding(
                    "Ordered text",
                    &format!("{:?}", failure.issue),
                    where_,
                    ordered.expected_passages(failure),
                ));
            }
            let proof = comparison.as_ref().ok().and_then(|comparison| {
                let roles = roles?;
                verified_page_coverage(&ordered, comparison, roles, &mut pages)
            });
            if proof.is_none() {
                let omitted = comparison.as_ref().is_ok_and(|comparison| {
                    matches!(coverage(&ordered, comparison, roles), Coverage::Omitted(_))
                });
                findings.push(finding("Required coverage",
                    if omitted { "An approved passage is missing and needs a corrected saved CV." }
                    else { "The approved name, contact or essential sections could not be established for this saved CV." },
                    FindingLocation::Unverified {}, Vec::new()));
            }
            self.store
                .publish_text(&fresh, &staged_digest, text)
                .map_err(|_| Failure::evidence())?;
            self.store
                .publish_pages(
                    &fresh,
                    &staged_digest,
                    pages.clone(),
                    proof.as_ref(),
                    findings,
                    self.artifacts,
                )
                .map_err(|_| Failure::evidence())?;
            Ok(pages)
        })();
        if let Err(failure) = result {
            self.end(source.original, failure);
        }
        result
    }

    fn end(&self, source: &VerifiedSavedVersion, failure: Failure) {
        let _ = self.store.end_attempt(
            source,
            &self.attempt.attempt_id,
            failure.reason,
            failure.cleanup,
        );
    }
}

fn identity(name: &str, version: &str, digest: &str) -> ComponentIdentity {
    ComponentIdentity {
        name: name.into(),
        version: version.into(),
        artifact_digest: digest.into(),
    }
}

fn finding(name: &str, reason: &str, location: FindingLocation, expected: Vec<&str>) -> Finding {
    Finding {
        id: Uuid::new_v4().to_string(),
        check_name: name.into(),
        state: CheckState::Unverified,
        reason: reason.into(),
        location,
        recovery: "Return to the editor or check the original saved CV.".into(),
        expected_passages: expected.into_iter().map(str::to_owned).collect(),
    }
}
