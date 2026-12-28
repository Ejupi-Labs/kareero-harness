//! Private Linux ARM64 converter. Ordinary file confirmation has no launch authority.
mod installed;
pub(crate) use installed::InstalledOutput;
#[cfg(not(test))]
pub(crate) use installed::render_installed;
#[cfg(test)]
pub(crate) use installed::render_installed_observed;
mod decode;
mod pdf;
mod process;
use super::recorded_artifacts::retained;
#[cfg(test)]
mod retained_tests;
pub(crate) use super::recorded_artifacts::Failure;
use super::recorded_artifacts::{Limits, Manifest, budget_remaining, file_identity, raster_member};
pub(crate) use retained::Evidence as RetainedEvidence;

#[cfg(test)]
use crate::state::{ArtifactAccess, InspectionStore};
use crate::{
    contract::*,
    ordered_content::{
        Coverage, RetainedReview, RoleEvidence, compare_docx, compare_pages, coverage,
        page_manifest_digest, verified_page_coverage,
    },
};
#[cfg(test)]
use std::fs;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::{DirBuilder, File, OpenOptions},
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

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Observation<'a> {
    InstalledHandoff {
        text: &'a TextEvidence,
        pages: &'a PageSet,
        attempt: &'a File,
        retained: &'a RetainedEvidence,
    },
    InstalledPublished,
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

#[cfg(test)]
pub(crate) type Observer<'a> = &'a dyn Fn(&Path, Observation<'_>);

type CapturedFileIdentities = BTreeMap<String, Option<(u64, u64)>>;

pub(super) struct Work<'a> {
    pub(super) path: PathBuf,
    directory: Option<File>,
    #[cfg(test)]
    observer: Option<Observer<'a>>,
    cleanup_wait: Duration,
    captured: RefCell<BTreeMap<String, String>>,
    runtime: process::Runtime<'a>,
    owner: &'a dyn Fn() -> bool,
    pub(super) captured_physical: Option<RefCell<CapturedFileIdentities>>,
}

impl<'a> Work<'a> {
    fn path(root: &Path, attempt: &str) -> Option<PathBuf> {
        valid_id(attempt).then(|| root.join(format!("saved-cv-render-{attempt}")))
    }

    #[cfg(test)]
    fn locate(root: &Path, attempt: &str) -> Option<Self> {
        Some(Self::at(
            Self::path(root, attempt)?,
            process::Runtime::Controlled,
            &|| true,
        ))
    }

    fn at(path: PathBuf, runtime: process::Runtime<'a>, owner: &'a dyn Fn() -> bool) -> Self {
        Self {
            path,
            directory: None,
            #[cfg(test)]
            observer: None,
            cleanup_wait: Duration::from_secs(2),
            captured: RefCell::default(),
            runtime,
            owner,
            captured_physical: None,
        }
    }

    #[cfg(test)]
    fn create(root: &Path, attempt: &str) -> Result<Self, Failure> {
        Self::create_for(root, attempt, process::Runtime::Controlled, &|| true)
    }

    fn create_for(
        root: &Path,
        attempt: &str,
        runtime: process::Runtime<'a>,
        owner: &'a dyn Fn() -> bool,
    ) -> Result<Self, Failure> {
        let mut work = Self::at(
            Self::path(root, attempt).ok_or_else(Failure::custody)?,
            runtime,
            owner,
        );
        DirBuilder::new().mode(0o700).create(&work.path)?;
        work.directory = Some(RetainedEvidence::open_directory(&work.path)?);
        for leaf in ["home", "profile", "render", "decode", "fonts"] {
            DirBuilder::new().mode(0o700).create(work.path.join(leaf))?;
        }
        Ok(work)
    }

    fn directory(&self) -> Result<&File, Failure> {
        let held = self.directory.as_ref().ok_or_else(Failure::custody)?;
        if !installed::still_named(held, &self.path) {
            return Err(Failure::custody());
        }
        Ok(held)
    }

    #[cfg(test)]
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
        #[cfg(test)]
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
        budget_remaining(&self.path)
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

impl Manifest {
    fn seal(self, work: &Work) -> Result<String, Failure> {
        self.compare_inventory(&work.path, !self.pages.is_empty())?;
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
        let path = Work::path(root, attempt)?;
        let metadata = path.symlink_metadata().ok()?;
        if !metadata.is_dir() || metadata.mode() & 0o077 != 0 || budget_remaining(&path).is_err() {
            return None;
        }
        Self::read_at(&path, attempt, digest, binding, include_images)
    }
}

pub(crate) struct Artifacts<'a> {
    pub root: &'a Path,
}

impl Artifacts<'_> {
    fn verified_text(&self, binding: &SavedBinding, text: &TextEvidence) -> bool {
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
}

#[cfg(test)]
impl Artifacts<'_> {
    pub(crate) fn configuration(&self) -> Result<String, Failure> {
        process::configuration().map_err(|_| Failure::evidence())
    }
}

#[cfg(test)]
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

#[cfg(test)]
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
        self.verified_text(binding, text)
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
        #[cfg(test)]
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
        #[cfg(test)]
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

#[cfg(test)]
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

#[cfg(test)]
pub(crate) struct Rendering<'a> {
    pub store: &'a InspectionStore,
    pub artifacts: &'a Artifacts<'a>,
    pub request: &'a AdmissionRequest,
    pub attempt: &'a AttemptReadback,
    pub interrupted: &'a AtomicBool,
}

#[cfg(test)]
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
                runtime: process::Runtime::Controlled,
                owner: &|| true,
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
    runtime: process::Runtime<'a>,
    owner: &'a dyn Fn() -> bool,
    configuration: String,
    stage_limits: [Duration; 2],
    #[cfg(test)]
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
            runtime,
            owner,
            configuration,
            stage_limits,
            #[cfg(test)]
            observer,
            cleanup_wait,
            retain,
        } = settings;
        let attempt = self.attempt;
        authorize()?;
        let mut work = Work::create_for(self.artifacts.root, attempt, runtime, owner)?;
        #[cfg(test)]
        {
            work.observer = observer;
        }
        work.cleanup_wait = cleanup_wait;
        if retain {
            work.captured_physical = Some(RefCell::default());
        }
        work.write("saved.docx", source.bytes)?;
        work.write("fonts.conf", process::FONT_CONFIG.as_bytes())?;
        let font_config = file_identity(&work.path.join("fonts.conf"))?;
        let staged_path = work.path.join("saved.docx");
        let staged_identity = file_identity(&staged_path)?;
        let original_input = if runtime.installed().is_some() {
            let file = process::open_bounded(&staged_path, Limits::TEXT as u64)?;
            let info = file.metadata()?;
            if (info.dev(), info.ino()) != staged_identity {
                return Err(Failure::custody());
            }
            Some(file)
        } else {
            None
        };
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
        let font_directory = original_input
            .as_ref()
            .map(|_| fonts.hold_directory())
            .transpose()?;
        let verify_launch = || {
            authorize()?;
            if staged().map_err(|_| Failure::custody())? != ordered.input_digest()
                || fonts.observed()?.into_iter().any(|opened| opened)
            {
                return Err(Failure::custody());
            }
            fonts.current()?;
            Ok(())
        };
        process::run(
            &work,
            process::Tool::Writer,
            &[],
            "writer",
            start + stage_limits[0],
            self.interrupted,
            process::RunInput::Writer(original_input.as_ref().zip(font_directory.as_ref()).map(
                |(source, directory)| process::InstalledInput {
                    source,
                    directory,
                    fonts: &fonts,
                    current: &verify_launch,
                },
            )),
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
        #[cfg(test)]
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
                .filter(|(leaf, _)| !decoded.pages.is_empty() || !raster_member(leaf))
                .map(|(leaf, digest)| (leaf.clone(), digest.clone()))
                .collect(),
        }
        .seal(&work)?;
        let sealed = if retain && !decoded.pages.is_empty() {
            Some(retained::Sealed::capture(&work)?)
        } else {
            None
        };
        #[cfg(test)]
        work.observe(Observation::BeforeRelease(deadline));
        check_active(deadline, self.interrupted)?;
        let fresh = release()
            .filter(|fresh| fresh.binding() == source.original.binding())
            .ok_or_else(Failure::custody)?;
        work.directory()?;
        let staged_digest = staged().map_err(|_| Failure::custody())?;
        if staged_digest != fresh.binding().content_digest
            || runtime.configuration()? != configuration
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
        let effective_fonts = decoded
            .font_members
            .into_iter()
            .enumerate()
            .filter(|(_, observed)| *observed)
            .map(|(index, _)| {
                let (name, version, digest) = runtime.font(index);
                EffectiveFont {
                    face: identity(name, version, digest),
                    face_index: 0,
                    role: if index == 0 {
                        FontRole::Regular
                    } else {
                        FontRole::Bold
                    },
                }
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
        if !self.artifacts.verified_text(fresh.binding(), &text) {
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
        let (renderer, decoder, decoder_library) = runtime.render_tools();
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
                renderer,
                decoder,
                decoder_library,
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

#[cfg(test)]
use crate::saved_cv_inspection::native_custody::LaunchConfiguration;
use crate::saved_cv_inspection::native_custody::PagePublication;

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
#[cfg(test)]
type RecordedPublication<'a> = dyn FnOnce(
        &TextEvidence,
        &PageSet,
        &RetainedEvidence,
        &dyn Fn() -> Result<(), Failure>,
    ) -> Result<(), Failure>
    + 'a;

#[cfg(test)]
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

#[cfg(test)]
impl RecordedRendering<'_> {
    pub(crate) fn render(
        &self,
        permit: LaunchPermit,
        expected: &AdmissionContinuation,
        source: Input<'_>,
        passages: &InspectionPassageEvidence,
        publish: Box<RecordedPublication<'_>>,
    ) -> Result<PageSet, Failure> {
        if permit.installed().is_some() {
            return Err(Failure::custody());
        }
        let runtime = process::Runtime::Controlled;
        let configuration = runtime.configuration()?;
        let live = || (self.current)() && !self.interrupted.load(Ordering::Acquire);
        let ready = Conversion {
            artifacts: self.artifacts,
            root: self.root,
            lookup: self.lookup,
            interrupted: self.interrupted,
            current: self.current,
            observer: self.observer,
            attempt_directory: self.attempt_directory,
        }
        .run(&permit, expected, source, passages, runtime, Some(publish))?;
        let current = || live() && check_active(ready.deadline, self.interrupted).is_ok();
        let same_configuration = || {
            current()
                && runtime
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

struct Conversion<'a> {
    artifacts: &'a Artifacts<'a>,
    root: &'a Path,
    lookup: &'a Lookup,
    interrupted: &'a AtomicBool,
    current: &'a dyn Fn() -> bool,
    #[cfg(test)]
    observer: Option<Observer<'a>>,
    attempt_directory: &'a File,
}

impl Conversion<'_> {
    fn run(
        &self,
        permit: &LaunchPermit,
        expected: &AdmissionContinuation,
        source: Input<'_>,
        passages: &InspectionPassageEvidence,
        runtime: process::Runtime<'_>,
        #[cfg(test)] publish: Option<Box<RecordedPublication<'_>>>,
    ) -> Result<VerifiedHandoff, Failure> {
        let reservation = permit.reservation();
        let configuration = runtime.configuration()?;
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
            if !live() || !permit.current() || runtime.configuration()? != configuration || !live()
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
        worker.execute(
            &source,
            ordered,
            Some(&passages.roles),
            WorkerSettings {
                runtime,
                owner: &live,
                configuration: configuration.clone(),
                stage_limits: [Limits::STAGE; 2],
                #[cfg(test)]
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
            |Completed { fresh, text, pages }, artifacts| {
                let rendered = pages?;
                if !rendered
                    .proof
                    .as_ref()
                    .is_some_and(|proof| proof.confirms(fresh.binding(), &rendered.pages))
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
                #[cfg(not(test))]
                check()?;
                #[cfg(test)]
                if let Some(publish) = publish {
                    publish_once(&check, |current| {
                        publish(&text, &rendered.pages, &retained, current)
                    })?;
                } else {
                    check()?;
                    if let Some(observer) = self.observer {
                        observer(
                            &artifacts.work.path,
                            Observation::InstalledHandoff {
                                text: &text,
                                pages: &rendered.pages,
                                attempt: self.attempt_directory,
                                retained: &retained,
                            },
                        );
                        check()?;
                    }
                }
                Ok(VerifiedHandoff {
                    text,
                    pages: rendered.pages,
                    retained,
                    deadline: artifacts.deadline,
                })
            },
        )
    }
}

#[cfg(test)]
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
