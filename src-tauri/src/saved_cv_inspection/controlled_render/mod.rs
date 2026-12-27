//! Test-enrolled Linux ARM64 render path. Ordinary file confirmation has no access to it.
mod decode;
mod pdf;
mod process;
mod retained;
#[cfg(test)]
mod retained_tests;
pub(crate) use retained::Evidence as RetainedEvidence;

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
    cell::RefCell,
    collections::BTreeMap,
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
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

#[derive(Clone, Copy, Debug)]
pub(crate) enum Observation<'a> {
    BeforePreflightRefusal,
    BeforeDecoder(&'a str),
    CapturedDecoder {
        label: &'a str,
        deadline: Instant,
    },
    WorkerSettlement {
        label: &'a str,
        launched: Instant,
        detected: Instant,
        settled: Instant,
        cleanup: Cleanup,
    },
    WorkerRunning {
        label: &'a str,
        pid: u32,
        deadline: Instant,
    },
    BeforeSeal,
    BeforeRelease(Instant),
    BeforeStagePublication {
        stage: Stage,
        deadline: Instant,
    },
    BeforeWrite {
        leaf: &'a str,
        bytes: usize,
    },
}

pub(crate) type Observer<'a> = &'a dyn Fn(&Path, Observation<'_>);

struct Work<'a> {
    path: PathBuf,
    observer: Option<Observer<'a>>,
    cleanup_wait: Duration,
    captured: RefCell<BTreeMap<String, String>>,
    captured_physical: Option<RefCell<BTreeMap<String, Option<(u64, u64)>>>>,
}

impl<'a> Work<'a> {
    fn locate(root: &Path, attempt: &str) -> Option<Self> {
        valid_id(attempt).then(|| Self::at(root.join(format!("saved-cv-render-{attempt}"))))
    }

    fn at(path: PathBuf) -> Self {
        Self {
            path,
            observer: None,
            cleanup_wait: Duration::from_secs(2),
            captured: RefCell::default(),
            captured_physical: None,
        }
    }

    fn create(root: &Path, attempt: &str) -> Result<Self, Failure> {
        let work = Self::locate(root, attempt).ok_or_else(Failure::custody)?;
        DirBuilder::new().mode(0o700).create(&work.path)?;
        for leaf in ["home", "profile", "render", "decode", "fonts"] {
            DirBuilder::new().mode(0o700).create(work.path.join(leaf))?;
        }
        Ok(work)
    }

    fn observe(&self, observation: Observation<'_>) {
        if let Some(observer) = self.observer {
            observer(&self.path, observation);
        }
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
        self.observe(Observation::BeforeWrite {
            leaf,
            bytes: data.len(),
        });
        if self.budget_remaining()? < data.len() as u64 {
            return Err(io::Error::other("attempt output limit"));
        }
        let mut file = self.file(leaf)?;
        file.write_all(data)?;
        file.sync_all()?;
        self.budget_remaining()?;
        self.capture(leaf, &sha256(data));
        Ok(())
    }

    fn capture(&self, path: &str, digest: &str) {
        if let Some(leaf) = path.strip_prefix("decode/") {
            self.captured
                .borrow_mut()
                .insert(leaf.into(), digest.into());
            if let Some(physical) = &self.captured_physical {
                physical
                    .borrow_mut()
                    .insert(path.into(), file_identity(&self.path.join(path)).ok());
            }
        }
    }

    fn read(&self, leaf: &str, bound: u64) -> io::Result<Vec<u8>> {
        process::read_bounded(&self.path.join(leaf), bound)
    }

    fn budget_remaining(&self) -> io::Result<u64> {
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
        size(&self.path, &mut left, 16)?;
        Ok(left)
    }

    fn output_within_bound(&self) -> bool {
        self.budget_remaining().is_ok()
    }
}

pub(super) fn check_active(deadline: Instant, interrupted: &AtomicBool) -> Result<(), Failure> {
    if Instant::now() >= deadline {
        return Err(Failure::exited(EndReason::TimedOut));
    }
    if interrupted.load(Ordering::Acquire) {
        return Err(Failure::exited(EndReason::Interrupted));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    request: AdmissionRequest,
    attempt: String,
    configuration: String,
    pdf: String,
    pdf_identity: (u64, u64),
    text: String,
    text_leaves: Vec<String>,
    comparison: String,
    pages: Vec<PageEvidence>,
    files: BTreeMap<String, String>,
}

impl Manifest {
    fn observed_files(
        work: &Work,
        include_images: bool,
    ) -> Result<BTreeMap<String, String>, Failure> {
        let mut files = BTreeMap::new();
        for entry in fs::read_dir(work.path.join("decode"))? {
            let entry = entry?;
            let leaf = entry
                .file_name()
                .into_string()
                .map_err(|_| Failure::evidence())?;
            if !safe_leaf(&leaf) {
                return Err(Failure::evidence());
            }
            if include_images || !decode::raster_member(&leaf) {
                files.insert(leaf, process::digest(&entry.path(), Limits::PDF)?);
            }
        }
        Ok(files)
    }

    fn validate_members(
        &self,
        work: &Work,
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
            || (include_images
                && observed
                    .keys()
                    .filter(|name| decode::is_raster(name))
                    .count()
                    != count)
        {
            return Err(Failure::evidence());
        }
        let mut ordered = Vec::new();
        let mut text_size = 0;
        for (index, digest) in self.text_leaves.iter().enumerate() {
            let ordinal = index + 1;
            let name = format!("text-{ordinal}.txt");
            let bytes = work.read(&format!("decode/{name}"), Limits::TEXT as u64)?;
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

    fn compare_inventory(&self, work: &Work, include_images: bool) -> Result<(), Failure> {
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
        let observed = Self::observed_files(work, include_images)?;
        let expected = self
            .files
            .iter()
            .filter(|(leaf, _)| include_images || !decode::raster_member(leaf));
        if !expected.eq(observed.iter()) || !work.output_within_bound() {
            return Err(Failure::evidence());
        }
        self.validate_members(work, &observed, include_images)?;
        if !work.output_within_bound() {
            return Err(Failure::evidence());
        }
        Ok(())
    }

    fn seal(self, work: &Work) -> Result<String, Failure> {
        self.compare_inventory(work, !self.pages.is_empty())?;
        for leaf in self.files.keys() {
            process::open_bounded(&work.path.join("decode").join(leaf), Limits::PDF)?.sync_all()?;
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
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 || !work.output_within_bound() {
            return None;
        }
        Self::read_work(&work, attempt, digest, binding, include_images)
    }

    fn read_work(
        work: &Work,
        attempt: &str,
        digest: Option<&str>,
        binding: &SavedBinding,
        include_images: bool,
    ) -> Option<Self> {
        let bytes = work.read("artifacts.json", Limits::DIAGNOSTIC).ok()?;
        if sha256(&bytes) != digest? {
            return None;
        }
        let record: Self = serde_json::from_slice(&bytes).ok()?;
        let pdf = work.path.join("render/saved.pdf");
        if record.attempt != attempt
            || &record.request.binding != binding
            || file_identity(&pdf).ok()? != record.pdf_identity
            || process::digest(&pdf, Limits::PDF).ok()? != record.pdf
            || work.path.join("render").read_dir().ok()?.count() != 1
        {
            return None;
        }
        record.compare_inventory(work, include_images).ok()?;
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

struct Publication<'a> {
    backing: &'a Artifacts<'a>,
    work: &'a Work<'a>,
    pdf: &'a pdf::Pdf,
    binding: &'a SavedBinding,
    attempt: &'a str,
    manifest: &'a str,
    deadline: Instant,
    interrupted: &'a AtomicBool,
    sealed: Option<retained::Sealed>,
}

impl Publication<'_> {
    fn check_retained(
        &self,
        evidence: &RetainedEvidence,
        parent: &File,
        pages: &PageSet,
    ) -> Result<(), Failure> {
        self.work.observe(Observation::BeforeStagePublication {
            stage: Stage::PagesReady,
            deadline: self.deadline,
        });
        check_active(self.deadline, self.interrupted)?;
        self.pdf.check()?;
        evidence.validate(parent, self.binding, pages)?;
        check_active(self.deadline, self.interrupted)
    }

    fn check(&self, include_images: bool) -> Result<(), UnresolvedReason> {
        self.work.observe(Observation::BeforeStagePublication {
            stage: if include_images {
                Stage::PagesReady
            } else {
                Stage::TextCompared
            },
            deadline: self.deadline,
        });
        check_active(self.deadline, self.interrupted)
            .map_err(|_| UnresolvedReason::AttemptFenced)?;
        self.pdf
            .check()
            .map_err(|_| UnresolvedReason::EvidenceUnconfirmed)?;
        if Manifest::read(
            self.backing.root,
            self.attempt,
            Some(self.manifest),
            self.binding,
            include_images,
        )
        .is_none()
        {
            return Err(UnresolvedReason::EvidenceUnconfirmed);
        }
        check_active(self.deadline, self.interrupted).map_err(|_| UnresolvedReason::AttemptFenced)
    }

    fn failure(&self) -> Failure {
        check_active(self.deadline, self.interrupted)
            .err()
            .unwrap_or_else(Failure::evidence)
    }
}

impl ArtifactAccess for Publication<'_> {
    fn confirms(&self, binding: &SavedBinding, pages: &PageSet) -> bool {
        self.backing.confirms(binding, pages)
    }
    fn confirms_text(&self, binding: &SavedBinding, text: &TextEvidence) -> bool {
        self.backing.confirms_text(binding, text)
    }
    fn configuration_available(&self, configuration: &str) -> bool {
        self.backing.configuration_available(configuration)
    }
    fn before_publication(&self) -> Result<(), UnresolvedReason> {
        self.check(true)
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
        self.render_observed(
            source,
            roles,
            release,
            stage_limits,
            None,
            Duration::from_secs(2),
        )
    }

    pub(crate) fn render_observed(
        &self,
        source: Input<'_>,
        roles: Option<&RoleEvidence>,
        release: impl FnOnce() -> Option<VerifiedSavedVersion>,
        stage_limits: [Duration; 2],
        observer: Option<Observer<'_>>,
        cleanup_wait: Duration,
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
                let id = &self.attempt.attempt_id;
                if let Some(observer) = observer
                    && let Some(work) = Work::locate(self.artifacts.root, id)
                {
                    observer(&work.path, Observation::BeforePreflightRefusal);
                }
                let _ = self.store.refuse_unclaimed_launch(
                    source.original,
                    self.request,
                    id,
                    failure.reason,
                );
                return Err(failure);
            }
        };
        self.store
            .claim_launch(source.original, self.request, &self.attempt.attempt_id)
            .map_err(|_| Failure::custody())?;
        let worker = Worker {
            artifacts: self.artifacts,
            request: self.request,
            attempt: &self.attempt.attempt_id,
            interrupted: self.interrupted,
        };
        let result = worker.execute(
            &source,
            ordered,
            roles,
            WorkerSettings {
                configuration,
                stage_limits,
                observer,
                cleanup_wait,
                retain: false,
            },
            (|| Ok(()), release),
            |Completed { fresh, text, pages }, publication| {
                let staged_digest = text.input_digest.clone();
                let pages = match pages {
                    Ok(pages) => pages,
                    Err(failure) => {
                        if text.matches {
                            self.store
                                .publish_text_checked(fresh, &staged_digest, text, || {
                                    publication.check(false)
                                })
                                .map_err(|_| publication.failure())?;
                        }
                        return Err(failure);
                    }
                };
                self.store
                    .publish_text_checked(fresh, &staged_digest, text, || publication.check(false))
                    .map_err(|_| publication.failure())?;
                self.store
                    .publish_pages(
                        fresh,
                        &staged_digest,
                        pages.pages.clone(),
                        pages.proof.as_ref(),
                        pages.findings,
                        publication,
                    )
                    .map_err(|_| publication.failure())?;
                Ok(pages.pages)
            },
        );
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

struct Worker<'a> {
    artifacts: &'a Artifacts<'a>,
    request: &'a AdmissionRequest,
    attempt: &'a String,
    interrupted: &'a AtomicBool,
}

struct WorkerSettings<'a> {
    configuration: String,
    stage_limits: [Duration; 2],
    observer: Option<Observer<'a>>,
    cleanup_wait: Duration,
    retain: bool,
}

struct RenderedPages {
    pages: PageSet,
    proof: Option<crate::ordered_content::VerifiedPageCoverage>,
    findings: Vec<Finding>,
}

struct Completed<'a> {
    fresh: &'a VerifiedSavedVersion,
    text: TextEvidence,
    pages: Result<RenderedPages, Failure>,
}

impl Worker<'_> {
    fn execute<T>(
        &self,
        source: &Input<'_>,
        ordered: crate::ordered_content::OrderedDocument,
        roles: Option<&RoleEvidence>,
        settings: WorkerSettings<'_>,
        (authorize, release): (
            impl Fn() -> Result<(), Failure>,
            impl FnOnce() -> Option<VerifiedSavedVersion>,
        ),
        deliver: impl FnOnce(Completed<'_>, &Publication<'_>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let WorkerSettings {
            configuration,
            stage_limits,
            observer,
            cleanup_wait,
            retain,
        } = settings;
        let attempt = self.attempt;
        authorize()?;
        let mut work = Work::create(self.artifacts.root, attempt)?;
        work.observer = observer;
        work.cleanup_wait = cleanup_wait;
        if retain {
            work.captured_physical = Some(RefCell::default());
        }
        work.write("saved.docx", source.bytes)?;
        work.write("fonts.conf", process::FONT_CONFIG.as_bytes())?;
        let font_config = file_identity(&work.path.join("fonts.conf"))?;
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
        let fonts = process::StagedFonts::stage(&work, font_config)?;
        let start = Instant::now();
        authorize()?;
        let fonts = fonts.arm()?;
        if fonts.observed()?.into_iter().any(|opened| opened) {
            return Err(Failure::evidence());
        }
        if staged().map_err(|_| Failure::custody())? != ordered.input_digest() {
            return Err(Failure::custody());
        }
        fonts.current()?;
        process::run(
            &work,
            process::Tool::Writer,
            &[],
            "writer",
            start + stage_limits[0],
            self.interrupted,
            None,
        )?;
        let opened = fonts.observed()?;
        fonts.current()?;
        let out = work.path.join("render");
        if out.read_dir()?.count() != 1 {
            return Err(Failure::evidence());
        }
        let pdf = pdf::Pdf::acquire(out.join("saved.pdf"))?;
        let output = pdf.digest().to_owned();
        let deadline = Instant::now() + stage_limits[1];
        let decoded = decode::decode(
            &work,
            attempt,
            &pdf,
            &ordered,
            opened,
            deadline,
            self.interrupted,
        )?;
        check_active(deadline, self.interrupted)?;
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
        let page_record = serde_json::to_vec(&decoded.pages).map_err(|_| Failure::evidence())?;
        work.write("decode/page-evidence.json", &page_record)?;
        work.observe(Observation::BeforeSeal);
        check_active(deadline, self.interrupted)?;
        let manifest = Manifest {
            request: self.request.clone(),
            attempt: attempt.clone(),
            configuration: configuration.clone(),
            pdf: output.clone(),
            pdf_identity: pdf.identity(),
            text: text_digest.clone(),
            text_leaves: decoded
                .output
                .pages
                .iter()
                .map(|page| page.key.text_digest.clone())
                .collect(),
            comparison: comparison_digest.clone(),
            pages: decoded.pages.clone(),
            files: work
                .captured
                .borrow()
                .iter()
                .filter(|(leaf, _)| !decoded.pages.is_empty() || !decode::raster_member(leaf))
                .map(|(leaf, digest)| (leaf.clone(), digest.clone()))
                .collect(),
        }
        .seal(&work)?;
        let sealed = if retain && !decoded.pages.is_empty() {
            Some(retained::Sealed::capture(&work)?)
        } else {
            None
        };
        work.observe(Observation::BeforeRelease(deadline));
        check_active(deadline, self.interrupted)?;
        let fresh = release()
            .filter(|fresh| fresh.binding() == source.original.binding())
            .ok_or_else(Failure::custody)?;
        let staged_digest = staged().map_err(|_| Failure::custody())?;
        if staged_digest != fresh.binding().content_digest
            || self.artifacts.configuration()? != configuration
        {
            return Err(Failure::custody());
        }
        pdf.check()?;
        check_active(deadline, self.interrupted)?;
        let publication = Publication {
            backing: self.artifacts,
            work: &work,
            pdf: &pdf,
            binding: fresh.binding(),
            attempt,
            manifest: &manifest,
            deadline,
            interrupted: self.interrupted,
            sealed,
        };
        let effective_fonts = process::FONTS
            .into_iter()
            .zip(decoded.font_members)
            .enumerate()
            .filter(|(_, (_, observed))| *observed)
            .map(|(index, ((_, name, digest), _))| EffectiveFont {
                face: identity(name, "Liberation Serif 2.1.5", digest),
                face_index: 0,
                role: if index == 0 {
                    FontRole::Regular
                } else {
                    FontRole::Bold
                },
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
            return deliver(
                Completed {
                    fresh: &fresh,
                    text,
                    pages: Err(failure),
                },
                &publication,
            );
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
                artifact_manifest_digest: Some(manifest.clone()),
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
        deliver(
            Completed {
                fresh: &fresh,
                text,
                pages: Ok(RenderedPages {
                    pages,
                    proof,
                    findings,
                }),
            },
            &publication,
        )
    }
}

use crate::{
    applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::inspection::passages::LaunchPermit,
    campaign_materials::draft_order::saved_binding::{Lookup, required_passages::InspectionPassageEvidence},
};

use crate::saved_cv_inspection::native_custody::{LaunchConfiguration, PagePublication};

// Created only after the ordered comparison, coverage proof, sealed move and
// final ownership checks. It is consumed after the worker releases its handles.
struct VerifiedHandoff {
    text: TextEvidence,
    pages: PageSet,
    retained: RetainedEvidence,
    deadline: Instant,
}

/// The admitted original's private publication owner. A call receives no
/// persistent authority and must check the supplied fence at its write.
type RecordedPublication<'a> = dyn FnOnce(
        &TextEvidence,
        &PageSet,
        &RetainedEvidence,
        &dyn Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure>
    + 'a;

pub(crate) struct RecordedRendering<'a> {
    pub(crate) artifacts: &'a Artifacts<'a>,
    pub(crate) root: &'a Path,
    pub(crate) lookup: &'a Lookup,
    pub(crate) interrupted: &'a AtomicBool,
    pub(crate) current: &'a dyn Fn() -> bool,
    pub(crate) observer: Option<Observer<'a>>,
    pub(crate) staging_directory: &'a File,
    pub(crate) attempt_directory: &'a File,
}

impl RecordedRendering<'_> {
    pub(crate) fn render(
        &self,
        permit: LaunchPermit,
        expected: &AdmissionContinuation,
        source: Input<'_>,
        passages: &InspectionPassageEvidence,
        publish: Box<RecordedPublication<'_>>,
    ) -> Result<PageSet, Failure> {
        let reservation = permit.reservation();
        let configuration = self.artifacts.configuration()?;
        validate_recorded_input(
            reservation,
            expected,
            source.original.binding(),
            passages,
            &configuration,
        )?;
        let ordered = compare_docx(source.original, source.bytes, source.review)
            .map_err(|_| Failure::custody())?;
        let live = || (self.current)() && !self.interrupted.load(Ordering::Acquire);
        let authorize = || {
            if self.interrupted.load(Ordering::Acquire) {
                return Err(Failure::exited(EndReason::Interrupted));
            }
            if !live()
                || !permit.current()
                || self.artifacts.configuration()? != configuration
                || !live()
            {
                return Err(Failure::custody());
            }
            Ok(())
        };
        authorize()?;
        permit
            .reopen(self.root, self.lookup, &live)
            .map_err(|_| Failure::custody())?;
        let worker = Worker {
            artifacts: self.artifacts,
            request: &reservation.request,
            attempt: &reservation.attempt_id,
            interrupted: self.interrupted,
        };
        let reopened = RefCell::new(None);
        let ready = worker.execute(
            &source,
            ordered,
            Some(&passages.roles),
            WorkerSettings {
                configuration: configuration.clone(),
                stage_limits: [Limits::STAGE; 2],
                observer: self.observer,
                cleanup_wait: Duration::from_secs(2),
                retain: true,
            },
            (authorize, || {
                let current = permit.reopen(self.root, self.lookup, &live).ok()?;
                if current.binding != *source.original.binding() {
                    return None;
                }
                *reopened.borrow_mut() = Some(current.seal);
                Some(source.original.clone())
            }),
            |Completed { text, pages, .. }, artifacts| {
                let rendered = pages?;
                if !rendered
                    .proof
                    .as_ref()
                    .is_some_and(|proof| proof.confirms(source.original.binding(), &rendered.pages))
                    || !text.matches
                    || !rendered.pages.text_matches
                    || !rendered.pages.coverage_complete
                    || !rendered.findings.is_empty()
                {
                    return Err(Failure::evidence());
                }
                let check_owner = || {
                    authorize()?;
                    if !reopened
                        .borrow()
                        .as_ref()
                        .is_some_and(|seal| seal.current())
                    {
                        return Err(Failure::custody());
                    }
                    Ok(())
                };
                check_owner()?;
                artifacts.check(true).map_err(|_| artifacts.failure())?;
                let retained = artifacts
                    .sealed
                    .as_ref()
                    .ok_or_else(Failure::custody)?
                    .retain(
                        artifacts.work,
                        self.attempt_directory,
                        coverage_commitment(source.original.binding(), &rendered.pages),
                    )?;
                retained.validate_result(
                    self.attempt_directory,
                    reservation,
                    &text,
                    &rendered.pages,
                )?;
                check_active(artifacts.deadline, self.interrupted)?;
                artifacts
                    .pdf
                    .rebind(retained.pdf_path(self.attempt_directory)?)?;
                let check = || {
                    check_owner()?;
                    artifacts.check_retained(&retained, self.attempt_directory, &rendered.pages)?;
                    if !live()
                        || !permit.current()
                        || !reopened
                            .borrow()
                            .as_ref()
                            .is_some_and(|seal| seal.current())
                    {
                        return Err(Failure::custody());
                    }
                    check_active(artifacts.deadline, self.interrupted)?;
                    if !live() {
                        return Err(Failure::custody());
                    }
                    Ok(())
                };
                publish_once(&check, |current| {
                    publish(&text, &rendered.pages, &retained, current)
                })?;
                Ok(VerifiedHandoff {
                    text,
                    pages: rendered.pages,
                    retained,
                    deadline: artifacts.deadline,
                })
            },
        )?;
        let current = || live() && check_active(ready.deadline, self.interrupted).is_ok();
        let same_configuration = || {
            current()
                && self
                    .artifacts
                    .configuration()
                    .is_ok_and(|value| value == configuration)
                && current()
        };
        check_active(ready.deadline, self.interrupted)?;
        if !current() || !permit.current() || !same_configuration() {
            return Err(Failure::custody());
        }
        let launch =
            LaunchConfiguration::for_controlled_configuration(&configuration, &same_configuration);
        let publication = PagePublication {
            staging: self.staging_directory,
            attempt: self.attempt_directory,
            text: &ready.text,
            pages: &ready.pages,
            retained: &ready.retained,
        };
        permit
            .commit_pages(
                self.root,
                self.lookup,
                &launch,
                publication,
                &current,
                &|_| {},
            )
            .map_err(|_| Failure::custody())?;
        check_active(ready.deadline, self.interrupted)?;
        if !current() {
            return Err(Failure::custody());
        }
        Ok(ready.pages)
    }
}

fn publish_once(
    check: &dyn Fn() -> Result<(), Failure>,
    publish: impl FnOnce(&dyn Fn() -> Result<(), Failure>) -> Result<(), Failure>,
) -> Result<(), Failure> {
    check()?;
    publish(check)?;
    check()
}

fn validate_recorded_input(
    reservation: &AdmissionReservation,
    expected: &AdmissionContinuation,
    binding: &SavedBinding,
    passages: &InspectionPassageEvidence,
    configuration: &str,
) -> Result<(), Failure> {
    if !reservation.first_snapshot
        || &reservation.continuation().map_err(|_| Failure::custody())? != expected
        || &reservation.request.binding != binding
        || reservation.requested_configuration != configuration
        || reservation.passage_commitment
            != Some(passages.commitment().map_err(|_| Failure::custody())?)
    {
        return Err(Failure::custody());
    }
    Ok(())
}

#[cfg(test)]
mod recorded_controls {
    use super::*;
    use crate::{fault_controls::binding, saved_cv_inspection::native_custody::PassageClaim};
    use std::cell::Cell;

    #[test]
    fn exact_recorded_continuation_rejects_crossed_attempt_binding_passages_and_configuration() {
        let binding = binding();
        let configuration = sha256(b"controlled identity fixture");
        let mut passages = InspectionPassageEvidence {
            claim: PassageClaim {
                file_version_id: binding.file_version_id.clone(),
                binding_digest: sha256(b"saved binding"),
                comparison_digest: sha256(b"ordered comparison"),
                owner_digest: sha256(b"owner"),
            },
            page_binding_digest: sha256(b"page binding"),
            generation: Uuid::new_v4(),
            operation: Uuid::new_v4(),
            revision: 1,
            confirmed_at_ms: 1000,
            roles: RoleEvidence {
                review: binding.review.clone(),
                authority:
                    crate::saved_cv_inspection::role_evidence::RoleAuthority::IdentifiedSource,
                roles: Vec::new(),
            },
        };
        let reservation = AdmissionReservation {
            request: AdmissionRequest {
                operation_id: "original-request".into(),
                binding: binding.clone(),
                intent: AdmissionIntent::Start {},
            },
            attempt_id: "original-attempt".into(),
            requested_configuration: configuration.clone(),
            store_witness: Uuid::new_v4(),
            first_snapshot: true,
            passage_commitment: Some(passages.commitment().unwrap()),
            lock: AdmissionLockWitness {
                file: ((1, 2), (1, 3)),
                nonce: Uuid::new_v4(),
            },
        };
        let exact = reservation.continuation().unwrap();
        assert!(
            validate_recorded_input(&reservation, &exact, &binding, &passages, &configuration)
                .is_ok()
        );
        let mut crossed = exact.clone();
        crossed.attempt_id = "another-attempt".into();
        assert!(
            validate_recorded_input(&reservation, &crossed, &binding, &passages, &configuration)
                .is_err()
        );
        let mut another = binding.clone();
        another.content_digest = sha256(b"other saved bytes");
        assert!(
            validate_recorded_input(&reservation, &exact, &another, &passages, &configuration)
                .is_err()
        );
        assert!(
            validate_recorded_input(
                &reservation,
                &exact,
                &binding,
                &passages,
                &sha256(b"other tools")
            )
            .is_err()
        );
        passages.revision += 1;
        assert!(
            validate_recorded_input(&reservation, &exact, &binding, &passages, &configuration)
                .is_err()
        );
    }

    #[test]
    fn publication_dispatches_once_and_refuses_loss_during_the_callback() {
        for (case, expected, successful) in [
            ("valid", 1, true),
            ("release", 0, false),
            ("interrupted", 1, false),
            ("owner", 1, false),
        ] {
            let count = Cell::new(0);
            let held = Cell::new(case != "release");
            let check = || {
                if held.get() {
                    Ok(())
                } else {
                    Err(Failure::custody())
                }
            };
            let result = publish_once(&check, |fence| {
                count.set(count.get() + 1);
                fence()?;
                if case == "interrupted" {
                    held.set(false);
                    fence()?;
                }
                if case == "owner" {
                    return Err(Failure::evidence());
                }
                Ok(())
            });
            assert_eq!(count.get(), expected, "{case}");
            assert_eq!(result.is_ok(), successful, "{case}");
        }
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

#[test]
fn final_artifacts_share_the_inclusive_aggregate_bound() {
    for leaf in [
        "decode/ordered-comparison",
        "decode/page-evidence.json",
        "artifacts.json",
    ] {
        let directory = tempfile::tempdir().unwrap();
        let work = Work::create(directory.path(), &Uuid::new_v4().to_string()).unwrap();
        let padding = work.file("decode/other-output").unwrap();
        padding.set_len(Limits::OUTPUT - 1).unwrap();
        assert!(
            work.write(leaf, b"12").is_err(),
            "{leaf} exceeded the budget"
        );
        assert!(!work.path.join(leaf).exists());
        work.write(leaf, b"1").unwrap();
        assert!(work.output_within_bound());
    }
}
