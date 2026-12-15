//! Focused controls for one admitted native render and its exact evidence.
use super::{
    controlled_page_evidence::{lookup, specimen},
    *,
};
use crate::{
    contract::{
        AdmissionCheck, AdmissionIntent, AdmissionReadback, AdmissionRequest, AdmissionResult,
        AttemptStatus, EndReason, Stage, VerifiedSavedVersion,
    },
    saved_cv_inspection::controlled_render::{Artifacts, Rendering},
    state::InspectionStore,
};
use std::sync::{Arc, atomic::AtomicBool};

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn refused_preflight_leaves_the_claimed_original_attempt_open() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = &directory.path().join("synthetic-profile");
        let profile = InspectionProfile::provision_new(root).unwrap();
        let receipt = specimen(root, false).await;
        let [immediate, _, _] = references(&receipt);
        let held = lookup(root, &immediate);
        let mut source = held.inspection_input();
        let original = source.original.clone();
        let (_, custody) = profile
            .prepare_saved_draft(SavedCvEntry::Receipt(&receipt))
            .unwrap();
        let store = InspectionStore::new(root, Some(Arc::new(custody)));
        let request = AdmissionRequest {
            operation_id: Uuid::new_v4().to_string(),
            binding: original.binding().clone(),
            intent: AdmissionIntent::Start {},
        };
        let artifacts = Artifacts { root };
        let config = artifacts.configuration().unwrap();
        let AdmissionResult::Admitted { attempt } =
            store.admit(&original, &request, &config, &artifacts)
        else {
            panic!("controlled attempt must be admitted");
        };
        store
            .claim_launch(&original, &request, &attempt.attempt_id)
            .unwrap();
        source.bytes = b"unsupported replay input";
        let interrupted = AtomicBool::new(false);
        let run = Rendering {
            store: &store,
            artifacts: &artifacts,
            request: &request,
            attempt: &attempt,
            interrupted: &interrupted,
        };
        assert_eq!(
            run.render(source, None, || panic!("refused replay reached release"))
                .unwrap_err()
                .reason,
            EndReason::CustodyUnconfirmed
        );
        let AdmissionReadback::Confirmed { attempt } = store.check(
            &original,
            &AdmissionCheck::OriginalOperation { request },
            &artifacts,
        ) else {
            panic!("claimed operation must remain readable");
        };
        assert_eq!(attempt.stage, Stage::Rendering);
        assert_eq!(attempt.status, AttemptStatus::Open {});
        assert!(!attempt.retry_eligible);
    });
}

async fn new_render_profile() -> (tempfile::TempDir, InspectionProfile, ExportReceipt) {
    let directory = tempfile::tempdir().unwrap();
    let profile =
        InspectionProfile::provision_new(&directory.path().join("synthetic-profile")).unwrap();
    let receipt = specimen(profile.root(), false).await;
    (directory, profile, receipt)
}

fn admit_render(
    profile: &InspectionProfile,
    receipt: &ExportReceipt,
    source: &VerifiedSavedVersion,
    artifacts: &Artifacts<'_>,
) -> (
    InspectionStore,
    AdmissionRequest,
    Box<crate::contract::AttemptReadback>,
) {
    let (_, custody) = profile
        .prepare_saved_draft(SavedCvEntry::Receipt(receipt))
        .unwrap();
    let store = InspectionStore::new(profile.root(), Some(Arc::new(custody)));
    let request = AdmissionRequest {
        operation_id: Uuid::new_v4().to_string(),
        binding: source.binding().clone(),
        intent: AdmissionIntent::Start {},
    };
    let AdmissionResult::Admitted { attempt } = store.admit(
        source,
        &request,
        &artifacts.configuration().unwrap(),
        artifacts,
    ) else {
        panic!("controlled attempt must be admitted");
    };
    (store, request, attempt)
}

fn checked_attempt(
    store: &InspectionStore,
    original: &VerifiedSavedVersion,
    request: &AdmissionRequest,
    artifacts: &Artifacts<'_>,
) -> Box<crate::contract::AttemptReadback> {
    let AdmissionReadback::Confirmed { attempt } = store.check(
        original,
        &AdmissionCheck::OriginalOperation {
            request: request.clone(),
        },
        artifacts,
    ) else {
        panic!("must recover the exact original attempt");
    };
    attempt
}

fn stop_owned_worker(pid: u32) -> WorkerStop {
    assert_eq!(
        unsafe { libc::kill(pid as i32, libc::SIGSTOP) },
        0,
        "could not hold an observed child"
    );
    let stop = WorkerStop(pid);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        let state = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        if state
            .lines()
            .any(|line| line.starts_with("State:") && line.contains("T (stopped)"))
        {
            return stop;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no stopped-state witness for observed child");
}

struct WorkerStop(u32);

impl Drop for WorkerStop {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.0 as i32, libc::SIGCONT);
        }
    }
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn saved_cv_live_writer_keeps_its_claim_across_both_failed_preflight_arrival_orders() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{
        sync::{atomic::Ordering, mpsc},
        time::Duration,
    };
    tauri::async_runtime::block_on(async {
        let limits = [Duration::from_secs(60); 2];
        for refusal_arrives_first in [false, true] {
            let (_directory, profile, receipt) = new_render_profile().await;
            let [immediate, _, _] = references(&receipt);
            let witness = lookup(profile.root(), &immediate);
            let original = witness.inspection_input().original;
            let artifacts = Artifacts {
                root: profile.root(),
            };
            let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
            let cancel = AtomicBool::new(false);
            let rendering = Rendering {
                store: &store,
                artifacts: &artifacts,
                request: &request,
                attempt: &attempt,
                interrupted: &cancel,
            };
            let hits = std::sync::atomic::AtomicUsize::new(0);
            let (preflight_entered, wait_preflight) = mpsc::sync_channel(1);
            let (release_preflight, wait_release) = mpsc::sync_channel(1);
            let (notify_refusal, wait_refusal) = mpsc::sync_channel(1);
            std::thread::scope(|scope| {
                let pending = if refusal_arrives_first {
                    let rendering = &rendering;
                    let witness = &witness;
                    Some(scope.spawn(move || {
                        let mut bad = witness.inspection_input();
                        bad.bytes = b"unsupported duplicate input";
                        let hold = |_: &Path, event: Observation<'_>| {
                            if matches!(event, Observation::BeforePreflightRefusal) {
                                preflight_entered.send(()).unwrap();
                                wait_release.recv_timeout(Duration::from_secs(30)).unwrap();
                            }
                        };
                        let result = rendering.render_observed(
                            bad,
                            None,
                            || panic!("duplicate reached release"),
                            limits,
                            Some(&hold),
                            Duration::from_secs(2),
                        );
                        notify_refusal.send(result.unwrap_err().reason).unwrap();
                    }))
                } else {
                    None
                };
                if pending.is_some() {
                    wait_preflight
                        .recv_timeout(Duration::from_secs(20))
                        .unwrap();
                }
                let observe = |_: &Path, event: Observation<'_>| {
                    if let Observation::WorkerRunning {
                        label: "writer",
                        pid,
                        ..
                    } = event
                    {
                        let _stopped = stop_owned_worker(pid);
                        hits.fetch_add(1, Ordering::AcqRel);
                        if refusal_arrives_first {
                            release_preflight.send(()).unwrap();
                            assert_eq!(
                                wait_refusal.recv_timeout(Duration::from_secs(5)).unwrap(),
                                EndReason::CustodyUnconfirmed
                            );
                        } else {
                            let mut bad = witness.inspection_input();
                            bad.bytes = b"unsupported duplicate input";
                            assert_eq!(
                                rendering
                                    .render(bad, None, || panic!("duplicate reached release"))
                                    .unwrap_err()
                                    .reason,
                                EndReason::CustodyUnconfirmed
                            );
                        }
                        let still = checked_attempt(&store, original, &request, &artifacts);
                        assert_eq!(still.stage, Stage::Rendering);
                        assert_eq!(still.status, AttemptStatus::Open {});
                        assert!(!still.retry_eligible);
                    }
                };
                let pages = rendering
                    .render_observed(
                        witness.inspection_input(),
                        None,
                        || {
                            witness
                                .recheck_inspection_source()
                                .ok()
                                .map(|saved| saved.version)
                        },
                        limits,
                        Some(&observe),
                        Duration::from_secs(2),
                    )
                    .unwrap();
                if let Some(pending) = pending {
                    pending.join().unwrap();
                }
                assert!(pages.text_matches);
            });
            assert_eq!(hits.load(Ordering::Acquire), 1);
            let settled = checked_attempt(&store, original, &request, &artifacts);
            assert_eq!(settled.stage, Stage::PagesReady);
            assert_eq!(settled.status, AttemptStatus::Finished {});
            assert!(settled.checks.is_empty() && settled.decision.is_none());
        }
    });
}

#[derive(Clone, Copy, Debug)]
enum WorkerFault {
    SubstitutePdf,
    CopyPdf,
    ReplaceDuringRaster,
    RasterExpires,
    RasterUnknownCleanup,
    RasterInterrupted,
    CaptureArrivesLate,
    SealArrivesLate,
    TextPublicationLate,
    PagePublicationLate,
    ActiveInterruption,
    UnknownWorkerCleanup,
}

fn expire(deadline: std::time::Instant) {
    std::thread::sleep(
        deadline.saturating_duration_since(std::time::Instant::now())
            + std::time::Duration::from_millis(5),
    );
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler, fonts and the compatible negative PDF"]
fn saved_cv_worker_binds_decoder_input_and_fences_active_and_late_results() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };
    tauri::async_runtime::block_on(async {
        let donor = Path::new("/build/inspection-correction-inputs/alternate-compatible-page.pdf");
        assert_eq!(
            crate::contract::sha256(&fs::read(donor).unwrap()),
            "501637f8e47bd9d495ab8ab8e553667b1b4ebaa7bcd570b23e755c49951c8dd2"
        );
        for fault in [
            WorkerFault::SubstitutePdf,
            WorkerFault::CopyPdf,
            WorkerFault::ReplaceDuringRaster,
            WorkerFault::RasterExpires,
            WorkerFault::RasterUnknownCleanup,
            WorkerFault::RasterInterrupted,
            WorkerFault::CaptureArrivesLate,
            WorkerFault::SealArrivesLate,
            WorkerFault::TextPublicationLate,
            WorkerFault::PagePublicationLate,
            WorkerFault::ActiveInterruption,
            WorkerFault::UnknownWorkerCleanup,
        ] {
            let (directory, profile, receipt) = new_render_profile().await;
            let [immediate, _, _] = references(&receipt);
            let witness = lookup(profile.root(), &immediate);
            let original = witness.inspection_input().original;
            let artifacts = Artifacts {
                root: profile.root(),
            };
            let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
            let cancel = AtomicBool::new(false);
            let deadline = std::cell::Cell::new(None);
            let hits = AtomicUsize::new(0);
            let releases = AtomicUsize::new(0);
            let rendering = Rendering {
                store: &store,
                artifacts: &artifacts,
                request: &request,
                attempt: &attempt,
                interrupted: &cancel,
            };
            let substitute = |path: &Path, same_bytes| {
                let original = path.join("render/saved.pdf");
                let held = path.join("held-output.pdf");
                fs::rename(&original, &held).unwrap();
                fs::copy(if same_bytes { &held } else { donor }, &original).unwrap();
                assert_eq!(
                    fs::read(&original).unwrap() == fs::read(&held).unwrap(),
                    same_bytes
                );
                hits.fetch_add(1, Ordering::AcqRel);
            };
            let observation = |path: &Path, point: Observation<'_>| match (fault, point) {
                (WorkerFault::SubstitutePdf, Observation::BeforeDecoder("raster")) => {
                    substitute(path, false)
                }
                (WorkerFault::CopyPdf, Observation::BeforeDecoder("raster")) => {
                    substitute(path, true)
                }
                (
                    WorkerFault::ReplaceDuringRaster,
                    Observation::WorkerRunning {
                        label: "raster",
                        pid,
                        ..
                    },
                ) => {
                    let _stopped = stop_owned_worker(pid);
                    substitute(path, false);
                }
                (
                    WorkerFault::RasterExpires | WorkerFault::RasterUnknownCleanup,
                    Observation::WorkerRunning {
                        label: "raster",
                        pid,
                        deadline: expires,
                    },
                ) => {
                    let _stopped = stop_owned_worker(pid);
                    hits.fetch_add(1, Ordering::AcqRel);
                    expire(expires);
                }
                (
                    WorkerFault::RasterInterrupted,
                    Observation::WorkerRunning {
                        label: "raster",
                        pid,
                        ..
                    },
                ) => {
                    let _stopped = stop_owned_worker(pid);
                    hits.fetch_add(1, Ordering::AcqRel);
                    cancel.store(true, Ordering::Release);
                }
                (
                    WorkerFault::CaptureArrivesLate,
                    Observation::CapturedDecoder {
                        label: "raster",
                        deadline: expires,
                    },
                ) => {
                    assert!(path.join("decode/page-1.png").is_file());
                    hits.fetch_add(1, Ordering::AcqRel);
                    expire(expires);
                }
                (WorkerFault::SealArrivesLate, Observation::BeforeRelease(expires)) => {
                    assert!(path.join("artifacts.json").is_file());
                    deadline.set(Some(expires));
                    hits.fetch_add(1, Ordering::AcqRel);
                }
                (
                    WorkerFault::TextPublicationLate,
                    Observation::BeforeStagePublication {
                        stage: Stage::TextCompared,
                        deadline,
                    },
                )
                | (
                    WorkerFault::PagePublicationLate,
                    Observation::BeforeStagePublication {
                        stage: Stage::PagesReady,
                        deadline,
                    },
                ) => {
                    hits.fetch_add(1, Ordering::AcqRel);
                    expire(deadline);
                }
                (
                    WorkerFault::ActiveInterruption | WorkerFault::UnknownWorkerCleanup,
                    Observation::WorkerRunning {
                        label: "writer",
                        pid,
                        ..
                    },
                ) => {
                    let _stopped = stop_owned_worker(pid);
                    hits.fetch_add(1, Ordering::AcqRel);
                    cancel.store(true, Ordering::Release);
                }
                _ => {}
            };
            let cleanup = if matches!(
                fault,
                WorkerFault::UnknownWorkerCleanup | WorkerFault::RasterUnknownCleanup
            ) {
                Duration::ZERO
            } else {
                Duration::from_secs(2)
            };
            let failed = rendering
                .render_observed(
                    witness.inspection_input(),
                    None,
                    || {
                        releases.fetch_add(1, Ordering::AcqRel);
                        if let Some(expires) = deadline.get() {
                            expire(expires);
                        }
                        witness
                            .recheck_inspection_source()
                            .ok()
                            .map(|saved| saved.version)
                    },
                    [Duration::from_secs(60), Duration::from_secs(22)],
                    Some(&observation),
                    cleanup,
                )
                .unwrap_err();
            assert_eq!(hits.load(Ordering::Acquire), 1, "{fault:?}");
            let expected = match fault {
                WorkerFault::SubstitutePdf
                | WorkerFault::CopyPdf
                | WorkerFault::ReplaceDuringRaster => {
                    assert_eq!(
                        releases.load(Ordering::Acquire),
                        0,
                        "substituted PDF reached release"
                    );
                    let work = profile
                        .root()
                        .join(format!("saved-cv-render-{}", attempt.attempt_id));
                    let path = work.join("render/saved.pdf");
                    fs::remove_file(&path).unwrap();
                    fs::rename(work.join("held-output.pdf"), path).unwrap();
                    EndReason::CustodyUnconfirmed
                }
                WorkerFault::RasterExpires
                | WorkerFault::RasterUnknownCleanup
                | WorkerFault::CaptureArrivesLate
                | WorkerFault::SealArrivesLate
                | WorkerFault::TextPublicationLate
                | WorkerFault::PagePublicationLate => EndReason::TimedOut,
                WorkerFault::ActiveInterruption
                | WorkerFault::UnknownWorkerCleanup
                | WorkerFault::RasterInterrupted => EndReason::Interrupted,
            };
            assert_eq!(failed.reason, expected, "{fault:?}");
            let confirmed = checked_attempt(&store, original, &request, &artifacts);
            if matches!(fault, WorkerFault::PagePublicationLate) {
                assert_eq!(confirmed.stage, Stage::TextCompared);
                assert!(confirmed.text_evidence_current);
            } else {
                assert_eq!(confirmed.stage, Stage::Rendering, "{fault:?}");
                assert!(confirmed.text_evidence.is_none());
            }
            assert!(confirmed.pages.is_none());
            assert!(confirmed.checks.is_empty() && confirmed.decision.is_none());
            if matches!(
                fault,
                WorkerFault::UnknownWorkerCleanup | WorkerFault::RasterUnknownCleanup
            ) {
                assert_eq!(failed.cleanup, crate::contract::Cleanup::Unknown);
                assert!(!confirmed.retry_eligible);
            }
            if matches!(
                fault,
                WorkerFault::RasterExpires | WorkerFault::RasterInterrupted
            ) {
                assert_eq!(failed.cleanup, crate::contract::Cleanup::Contained);
            }

            verify_cold_correction(directory.path(), &profile, &receipt, &confirmed);
            println!(
                "{fault:?} held with no stage advancement. Cleanup {:?}",
                failed.cleanup
            );
        }
    });
}

#[test]
#[ignore = "run with nested user namespaces disabled while the pinned tools stay readable"]
fn unavailable_worker_isolation_refuses_before_writer_execution() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };
    tauri::async_runtime::block_on(async {
        let (_directory, profile, receipt) = new_render_profile().await;
        let [immediate, _, _] = references(&receipt);
        let held = lookup(profile.root(), &immediate);
        let original = held.inspection_input().original;
        let artifacts = Artifacts {
            root: profile.root(),
        };
        let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
        let interrupted = AtomicBool::new(false);
        let rendering = Rendering {
            store: &store,
            artifacts: &artifacts,
            request: &request,
            attempt: &attempt,
            interrupted: &interrupted,
        };
        let workers = AtomicUsize::new(0);
        let probe = |_: &Path, event: Observation<'_>| {
            if matches!(event, Observation::WorkerRunning { .. }) {
                workers.fetch_add(1, Ordering::AcqRel);
            }
        };
        let failure = rendering
            .render_observed(
                held.inspection_input(),
                None,
                || panic!("isolation failure reached release"),
                [Duration::from_secs(60); 2],
                Some(&probe),
                Duration::from_secs(2),
            )
            .unwrap_err();
        assert_eq!(failure.reason, EndReason::RenderFailed);
        assert_eq!(workers.load(Ordering::Acquire), 0);
        let staging = profile
            .root()
            .join(format!("saved-cv-render-{}", attempt.attempt_id));
        assert!(!staging.join("render/saved.pdf").exists());
        let diagnostics = fs::read_to_string(staging.join("decode/writer.stderr")).unwrap();
        assert!(
            diagnostics.contains("namespace") && !diagnostics.contains("libswlo.so"),
            "{diagnostics}"
        );
        let confirmed = checked_attempt(&store, original, &request, &artifacts);
        assert!(confirmed.pages.is_none() && confirmed.text_evidence.is_none());
        println!(
            "The native launch was held at isolation setup: {}",
            diagnostics.trim()
        );
    });
}

const COLD_CORRECTION_ROOT: &str = "KAREERO_CONTROLLED_CV_CORRECTION_COLD";

#[test]
#[ignore = "spawned only by the controlled correction comparisons"]
fn saved_cv_correction_cold_history_probe() {
    let directory = std::env::var_os(COLD_CORRECTION_ROOT).expect("controlled cold fixture");
    let directory = Path::new(&directory);
    let receipt: ExportReceipt = load_fixture(directory, "correction-cold-receipt.json");
    let generation: Uuid = load_fixture(directory, "correction-cold-generation.json");
    let expected: crate::contract::AttemptReadback =
        load_fixture(directory, "correction-cold-attempt.json");
    let root = &directory.join("synthetic-profile");
    let profile = InspectionProfile::open_provisioned(root, generation).unwrap();
    let [_, _, history] = references(&receipt);
    let observation = lookup(root, &history);
    let original = observation.inspection_input().original;
    let anchor = HistoryAnchor {
        goal_id: Uuid::parse_str(&original.binding().opportunity.goal_id).unwrap(),
        review: receipt.revision.clone(),
    };
    let (_, custody) = profile
        .prepare_saved_draft(SavedCvEntry::History {
            anchor: &anchor,
            document: &receipt.document,
        })
        .unwrap();
    let store = InspectionStore::new(root, Some(Arc::new(custody)));
    let artifacts = Artifacts { root };
    let before = files(root);
    let actual = checked_attempt(&store, original, &expected.request, &artifacts);
    assert_eq!(*actual, expected);
    if !actual.evidence_current
        && let Some(pages) = actual.pages.as_ref()
    {
        assert!(artifacts.page(original.binding(), pages, 1).is_none());
    }
    assert_eq!(files(root), before);
    println!("Cold History recovered the exact original correction outcome.");
}

fn verify_cold_correction(
    directory: &Path,
    profile: &InspectionProfile,
    receipt: &ExportReceipt,
    expected: &crate::contract::AttemptReadback,
) {
    save_fixture(directory, "correction-cold-receipt.json", receipt);
    save_fixture(
        directory,
        "correction-cold-generation.json",
        &profile.generation(),
    );
    save_fixture(directory, "correction-cold-attempt.json", expected);
    let name = concat!(module_path!(), "::saved_cv_correction_cold_history_probe");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            name.split_once("::").unwrap().1,
            "--ignored",
            "--nocapture",
        ])
        .env(COLD_CORRECTION_ROOT, directory)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(
        String::from_utf8_lossy(&child.stdout)
            .contains("Cold History recovered the exact original correction outcome.")
    );
}

#[derive(Clone, Copy, Debug)]
enum ArtifactAlteration {
    MissingImage,
    ChangedImage,
    MissingText,
    ChangedText,
    ExtraPage,
    MissingSupport(&'static str),
    ChangedSupport(&'static str),
    ExtraSupport,
}

impl ArtifactAlteration {
    const ALL: [Self; 16] = [
        Self::MissingImage,
        Self::ChangedImage,
        Self::MissingText,
        Self::ChangedText,
        Self::ExtraPage,
        Self::MissingSupport("positions.stdout"),
        Self::ChangedSupport("positions.stdout"),
        Self::MissingSupport("run-fonts.stdout"),
        Self::ChangedSupport("embedded-fonts.stdout"),
        Self::ChangedSupport("raw-text.stdout"),
        Self::MissingSupport("frames.json"),
        Self::ChangedSupport("font-use.json"),
        Self::ChangedSupport("ordered-comparison"),
        Self::MissingSupport("writer.stderr"),
        Self::ChangedSupport("run-fonts.settled"),
        Self::ExtraSupport,
    ];

    fn alter(self, work: &Path) -> (std::path::PathBuf, Option<Vec<u8>>) {
        let path = work.join("decode").join(match self {
            Self::MissingImage | Self::ChangedImage => "page-1.png",
            Self::MissingText | Self::ChangedText => "text-1.txt",
            Self::ExtraPage => "page-2.png",
            Self::MissingSupport(leaf) | Self::ChangedSupport(leaf) => leaf,
            Self::ExtraSupport => "extra-support.json",
        });
        let backup = if matches!(self, Self::ExtraPage | Self::ExtraSupport) {
            assert!(!path.exists());
            None
        } else {
            Some(fs::read(&path).unwrap())
        };
        match self {
            Self::MissingImage | Self::MissingText | Self::MissingSupport(_) => {
                fs::remove_file(&path).unwrap()
            }
            Self::ChangedImage | Self::ChangedText => {
                fs::write(&path, b"wrong artifact bytes").unwrap()
            }
            Self::ChangedSupport(_) => {
                let mut plausible = backup.clone().unwrap();
                plausible.extend_from_slice(b"\n ");
                fs::write(&path, plausible).unwrap();
            }
            Self::ExtraPage => {
                fs::copy(work.join("decode/page-1.png"), &path).unwrap();
            }
            Self::ExtraSupport => fs::write(&path, b"{}").unwrap(),
        }
        (path, backup)
    }

    fn text_intact(self) -> bool {
        matches!(
            self,
            Self::MissingImage | Self::ChangedImage | Self::ExtraPage
        )
    }
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn saved_cv_decoded_inventory_must_match_at_sealing_publication_and_cold_readback() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };
    tauri::async_runtime::block_on(async {
        let limits = [Duration::from_secs(60); 2];
        for cut in ["seal", "release", "publication"] {
            for alteration in ArtifactAlteration::ALL {
                if cut == "release"
                    && !matches!(
                        alteration,
                        ArtifactAlteration::MissingImage
                            | ArtifactAlteration::ChangedImage
                            | ArtifactAlteration::MissingText
                            | ArtifactAlteration::ChangedText
                            | ArtifactAlteration::ExtraPage
                    )
                {
                    continue;
                }
                let (directory, profile, receipt) = new_render_profile().await;
                let [immediate, _, _] = references(&receipt);
                let witness = lookup(profile.root(), &immediate);
                let original = witness.inspection_input().original;
                let artifacts = Artifacts {
                    root: profile.root(),
                };
                let (store, request, attempt) =
                    admit_render(&profile, &receipt, original, &artifacts);
                let interrupted = AtomicBool::new(false);
                let rendering = Rendering {
                    store: &store,
                    artifacts: &artifacts,
                    request: &request,
                    attempt: &attempt,
                    interrupted: &interrupted,
                };
                let hits = AtomicUsize::new(0);
                let probe = |path: &Path, event: Observation<'_>| {
                    if matches!(
                        (cut, event),
                        ("seal", Observation::BeforeSeal)
                            | ("release", Observation::BeforeRelease(_))
                            | (
                                "publication",
                                Observation::BeforeStagePublication {
                                    stage: Stage::PagesReady,
                                    ..
                                }
                            )
                    ) {
                        drop(alteration.alter(path));
                        hits.fetch_add(1, Ordering::AcqRel);
                    }
                };
                let failed = rendering
                    .render_observed(
                        witness.inspection_input(),
                        None,
                        || {
                            witness
                                .recheck_inspection_source()
                                .ok()
                                .map(|saved| saved.version)
                        },
                        limits,
                        Some(&probe),
                        Duration::from_secs(2),
                    )
                    .unwrap_err();
                assert_eq!(hits.load(Ordering::Acquire), 1);
                assert_eq!(failed.reason, EndReason::EvidenceUnavailable);
                let held = checked_attempt(&store, original, &request, &artifacts);
                assert!(held.pages.is_none() && held.decision.is_none());
                let preserved_text = cut != "seal" && alteration.text_intact();
                assert_eq!(
                    held.stage,
                    if cut == "publication" || preserved_text {
                        Stage::TextCompared
                    } else {
                        Stage::Rendering
                    }
                );
                assert_eq!(held.text_evidence_current, preserved_text);
                verify_cold_correction(directory.path(), &profile, &receipt, &held);
            }
        }

        let (directory, profile, receipt) = new_render_profile().await;
        let [immediate, _, _] = references(&receipt);
        let witness = lookup(profile.root(), &immediate);
        let original = witness.inspection_input().original;
        let artifacts = Artifacts {
            root: profile.root(),
        };
        let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
        let interrupted = AtomicBool::new(false);
        let rendering = Rendering {
            store: &store,
            artifacts: &artifacts,
            request: &request,
            attempt: &attempt,
            interrupted: &interrupted,
        };
        let pages = rendering
            .render(witness.inspection_input(), None, || {
                witness
                    .recheck_inspection_source()
                    .ok()
                    .map(|saved| saved.version)
            })
            .unwrap();
        let work = profile
            .root()
            .join(format!("saved-cv-render-{}", attempt.attempt_id));
        for alteration in ArtifactAlteration::ALL {
            let (leaf, backup) = alteration.alter(&work);
            let held = checked_attempt(&store, original, &request, &artifacts);
            assert!(!held.evidence_current);
            assert_eq!(held.text_evidence_current, alteration.text_intact());
            assert!(artifacts.page(original.binding(), &pages, 1).is_none());
            verify_cold_correction(directory.path(), &profile, &receipt, &held);
            if let Some(backup) = backup {
                fs::write(leaf, backup).unwrap();
            } else {
                fs::remove_file(leaf).unwrap();
            }
            assert!(artifacts.page(original.binding(), &pages, 1).is_some());
        }
    });
}

fn attempt_byte_length(path: &Path) -> u64 {
    let metadata = path.symlink_metadata().unwrap();
    if metadata.is_file() {
        return metadata.len();
    }
    if metadata.is_dir() {
        return path
            .read_dir()
            .unwrap()
            .map(|entry| attempt_byte_length(&entry.unwrap().path()))
            .sum();
    }
    0
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn saved_cv_final_records_enforce_both_sides_of_the_real_output_limit() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{cell::RefCell, time::Duration};
    const LIMIT: u64 = 128 * 1024 * 1024;
    tauri::async_runtime::block_on(async {
        for target in [
            "decode/ordered-comparison",
            "decode/page-evidence.json",
            "artifacts.json",
        ] {
            for overflow in [false, true] {
                let (_directory, profile, receipt) = new_render_profile().await;
                let [immediate, _, _] = references(&receipt);
                let witness = lookup(profile.root(), &immediate);
                let original = witness.inspection_input().original;
                let artifacts = Artifacts {
                    root: profile.root(),
                };
                let (store, request, attempt) =
                    admit_render(&profile, &receipt, original, &artifacts);
                let interrupted = AtomicBool::new(false);
                let rendering = Rendering {
                    store: &store,
                    artifacts: &artifacts,
                    request: &request,
                    attempt: &attempt,
                    interrupted: &interrupted,
                };
                let padding = RefCell::new(None::<std::path::PathBuf>);
                let probe = |path: &Path, event: Observation<'_>| {
                    if let Observation::BeforeWrite { leaf, bytes } = event {
                        if leaf == target {
                            assert!(padding.borrow().is_none());
                            let extra = LIMIT + u64::from(overflow)
                                - attempt_byte_length(path)
                                - bytes as u64;
                            let fixture = path.join("budget-padding");
                            fs::File::create(&fixture).unwrap().set_len(extra).unwrap();
                            *padding.borrow_mut() = Some(fixture);
                            assert_eq!(
                                attempt_byte_length(path) + bytes as u64,
                                LIMIT + u64::from(overflow)
                            );
                        } else if let Some(fixture) = padding.borrow_mut().take() {
                            assert!(!overflow);
                            assert_eq!(attempt_byte_length(path), LIMIT);
                            fs::remove_file(fixture).unwrap();
                        }
                    }
                };
                let result = rendering.render_observed(
                    witness.inspection_input(),
                    None,
                    || {
                        witness
                            .recheck_inspection_source()
                            .ok()
                            .map(|saved| saved.version)
                    },
                    [Duration::from_secs(60); 2],
                    Some(&probe),
                    Duration::from_secs(2),
                );
                let work = profile
                    .root()
                    .join(format!("saved-cv-render-{}", attempt.attempt_id));
                let read = checked_attempt(&store, original, &request, &artifacts);
                if overflow {
                    assert_eq!(result.unwrap_err().reason, EndReason::EvidenceUnavailable);
                    assert_eq!(read.stage, Stage::Rendering);
                    assert!(!work.join(target).exists());
                    assert!(read.pages.is_none() && read.text_evidence.is_none());
                } else {
                    assert!(result.unwrap().text_matches);
                    assert_eq!(read.stage, Stage::PagesReady);
                    assert!(read.evidence_current && read.text_evidence_current);
                    if target == "artifacts.json" {
                        let fixture = padding.borrow_mut().take().unwrap();
                        assert_eq!(attempt_byte_length(&work), LIMIT);
                        let file = fs::OpenOptions::new().write(true).open(fixture).unwrap();
                        file.set_len(file.metadata().unwrap().len() + 1).unwrap();
                        let held = checked_attempt(&store, original, &request, &artifacts);
                        assert!(!held.evidence_current && !held.text_evidence_current);
                        assert_eq!(held.stage, Stage::PagesReady);
                    }
                }
                assert!(read.checks.is_empty() && read.decision.is_none());
            }
        }
    });
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn saved_cv_text_only_comes_from_complete_native_support() {
    use crate::saved_cv_inspection::controlled_render::Observation;
    use std::{cell::Cell, time::Duration};

    tauri::async_runtime::block_on(async {
        for cut in ["healthy", "seal", "publication", "cold"] {
            for alteration in [
                ArtifactAlteration::MissingSupport("positions.stdout"),
                ArtifactAlteration::ChangedSupport("ordered-comparison"),
            ] {
                if cut == "healthy" && matches!(alteration, ArtifactAlteration::ChangedSupport(_)) {
                    continue;
                }
                let (directory, profile, receipt) = new_render_profile().await;
                let [immediate, _, _] = references(&receipt);
                let witness = lookup(profile.root(), &immediate);
                let original = witness.inspection_input().original;
                let artifacts = Artifacts {
                    root: profile.root(),
                };
                let (store, request, attempt) =
                    admit_render(&profile, &receipt, original, &artifacts);
                let interrupted = AtomicBool::new(false);
                let run = Rendering {
                    store: &store,
                    artifacts: &artifacts,
                    request: &request,
                    attempt: &attempt,
                    interrupted: &interrupted,
                };
                let killed = Cell::new(false);
                let altered = Cell::new(false);
                let probe = |path: &Path, event: Observation<'_>| {
                    if let Observation::WorkerRunning {
                        label: "raster",
                        pid,
                        ..
                    } = event
                    {
                        let _stop = stop_owned_worker(pid);
                        assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
                        killed.set(true);
                    }
                    if matches!(
                        (cut, event),
                        ("seal", Observation::BeforeSeal)
                            | (
                                "publication",
                                Observation::BeforeStagePublication {
                                    stage: Stage::TextCompared,
                                    ..
                                }
                            )
                    ) {
                        drop(alteration.alter(path));
                        altered.set(true);
                    }
                };
                let failure = run
                    .render_observed(
                        witness.inspection_input(),
                        None,
                        || {
                            witness
                                .recheck_inspection_source()
                                .ok()
                                .map(|saved| saved.version)
                        },
                        [Duration::from_secs(60); 2],
                        Some(&probe),
                        Duration::from_secs(2),
                    )
                    .unwrap_err();
                assert!(killed.get(), "{cut} missed the real raster worker");
                let published_text = matches!(cut, "healthy" | "cold");
                assert_eq!(
                    failure.reason,
                    if published_text {
                        EndReason::RenderFailed
                    } else {
                        EndReason::EvidenceUnavailable
                    }
                );
                let work = profile
                    .root()
                    .join(format!("saved-cv-render-{}", attempt.attempt_id));
                if cut == "cold" {
                    assert!(
                        checked_attempt(&store, original, &request, &artifacts)
                            .text_evidence_current
                    );
                    drop(alteration.alter(&work));
                    altered.set(true);
                }
                let read = checked_attempt(&store, original, &request, &artifacts);
                assert_eq!(
                    read.stage,
                    if published_text {
                        Stage::TextCompared
                    } else {
                        Stage::Rendering
                    }
                );
                assert_eq!(read.text_evidence_current, cut == "healthy");
                assert_eq!(altered.get(), cut != "healthy");
                assert!(read.pages.is_none() && read.decision.is_none());
                verify_cold_correction(directory.path(), &profile, &receipt, &read);
                println!(
                    "Text-only raster failure, cut={cut}, support={alteration:?}, stage={:?}, current={}",
                    read.stage, read.text_evidence_current
                );
            }
        }
    });
}

const COLD_PROVENANCE_ROOT: &str = "KAREERO_CONTROLLED_CV_PROVENANCE_COLD";

#[test]
#[ignore = "spawned only by the controlled provenance comparison"]
fn saved_cv_provenance_cold_lookup_probe() {
    let path = std::env::var_os(COLD_PROVENANCE_ROOT).expect("controlled cold fixture");
    let directory = Path::new(&path);
    let receipt: ExportReceipt = load_fixture(directory, "provenance-cold-receipt.json");
    let root = directory.join("synthetic-profile");
    let [immediate, _, history] = references(&receipt);
    let before = files(&root);
    for entry in [&immediate, &history] {
        assert!(
            saved_binding::Lookup::parse("main", entry)
                .unwrap()
                .inspection_observation(&root)
                .is_err()
        );
    }
    assert_eq!(files(&root), before);
    println!("Cold original receipt and History both withheld lookup");
}

#[test]
#[ignore = "requires pinned offline Linux ARM64 Writer, Poppler and font mounts"]
fn saved_cv_native_provenance_changed_after_conversion_with_intact_bytes() {
    use crate::{contract::sha256, saved_cv_inspection::controlled_render::Observation};
    use std::{cell::Cell, os::unix::fs::MetadataExt, time::Duration};

    tauri::async_runtime::block_on(async {
        let (directory, profile, receipt) = new_render_profile().await;
        let root = profile.root();
        let [immediate, _, _] = references(&receipt);
        let witness = lookup(root, &immediate);
        let source = witness.inspection_input();
        let original = source.original;
        let original_digest = sha256(source.bytes);
        let artifacts = Artifacts { root };
        let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
        let interrupted = AtomicBool::new(false);
        let run = Rendering {
            store: &store,
            artifacts: &artifacts,
            request: &request,
            attempt: &attempt,
            interrupted: &interrupted,
        };
        let altered = Cell::new(false);
        let docs = root.join(crate::career_documents::FILE);
        let physical = |path: &Path| {
            let metadata = fs::metadata(path).unwrap();
            (
                metadata.dev(),
                metadata.ino(),
                sha256(&fs::read(path).unwrap()),
            )
        };
        let retained = physical(&docs);
        let probe = |path: &Path, event: Observation<'_>| {
            if matches!(event, Observation::BeforeRelease(_)) {
                let staged = path.join("saved.docx");
                let exact_stage = physical(&staged);
                assert_eq!(exact_stage.2, original_digest);
                assert!(path.join("artifacts.json").is_file());
                assert!(witness.recheck_inspection_source().is_ok());
                let claims = root.join(crate::campaign_materials::FILE);
                let prior_claims = physical(&claims);
                assert_eq!(
                    Connection::open(&claims)
                        .unwrap()
                        .execute("DELETE FROM cv_draft_file_claims", [])
                        .unwrap(),
                    1
                );
                let changed_claims = physical(&claims);
                assert_eq!(
                    (prior_claims.0, prior_claims.1),
                    (changed_claims.0, changed_claims.1)
                );
                assert_ne!(prior_claims.2, changed_claims.2);
                assert_eq!(physical(&docs), retained);
                assert_eq!(physical(&staged), exact_stage);
                println!(
                    "Changed native claim store digest {} to {}; retained document store {}; exact staged DOCX {}",
                    prior_claims.2, changed_claims.2, retained.2, exact_stage.2
                );
                altered.set(true);
            }
        };
        let failure = run
            .render_observed(
                source,
                None,
                || {
                    assert!(altered.get());
                    assert!(witness.recheck_inspection_source().is_err());
                    None
                },
                [Duration::from_secs(60); 2],
                Some(&probe),
                Duration::from_secs(2),
            )
            .unwrap_err();
        assert_eq!(failure.reason, EndReason::CustodyUnconfirmed);
        let read = checked_attempt(&store, original, &request, &artifacts);
        assert_eq!(read.stage, Stage::Rendering);
        assert_eq!(read.request, request);
        assert!(read.text_evidence.is_none() && read.pages.is_none());
        let child_name = concat!(module_path!(), "::saved_cv_provenance_cold_lookup_probe");
        save_fixture(directory.path(), "provenance-cold-receipt.json", &receipt);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                child_name.split_once("::").unwrap().1,
                "--ignored",
                "--nocapture",
            ])
            .env(COLD_PROVENANCE_ROOT, directory.path())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(
            String::from_utf8_lossy(&child.stdout)
                .contains("Cold original receipt and History both withheld lookup")
        );
    });
}

#[test]
#[ignore = "uses both real 60-second stage clocks with pinned offline native workers"]
fn saved_cv_owned_writer_and_decode_expire_under_real_stage_clocks() {
    use crate::{contract::Cleanup, saved_cv_inspection::controlled_render::Observation};
    use std::{
        cell::{Cell, RefCell},
        time::{Duration, Instant},
    };

    tauri::async_runtime::block_on(async {
        for target in ["writer", "raster"] {
            let (directory, profile, receipt) = new_render_profile().await;
            let [immediate, _, _] = references(&receipt);
            let held = lookup(profile.root(), &immediate);
            let original = held.inspection_input().original;
            let artifacts = Artifacts {
                root: profile.root(),
            };
            let (store, request, attempt) = admit_render(&profile, &receipt, original, &artifacts);
            let interrupted = AtomicBool::new(false);
            let run = Rendering {
                store: &store,
                artifacts: &artifacts,
                request: &request,
                attempt: &attempt,
                interrupted: &interrupted,
            };
            let observed = Cell::new(None);
            let clocks = Cell::new(None);
            let components = RefCell::new(Vec::new());
            let probe = |_: &Path, event: Observation<'_>| match event {
                Observation::WorkerRunning {
                    label,
                    pid,
                    deadline,
                } if label == target => {
                    let observation = Instant::now();
                    assert!(observation < deadline);
                    assert!(observed.replace(Some((observation, deadline))).is_none());
                    let _stop = stop_owned_worker(pid);
                    expire(deadline);
                }
                Observation::CapturedDecoder { label, .. } => {
                    components.borrow_mut().push(label.to_owned())
                }
                Observation::WorkerSettlement {
                    label,
                    launched,
                    detected,
                    settled,
                    cleanup,
                } if label == target => {
                    assert!(
                        clocks
                            .replace(Some((launched, detected, settled, cleanup)))
                            .is_none()
                    );
                }
                _ => {}
            };
            let failure = run
                .render_observed(
                    held.inspection_input(),
                    None,
                    || panic!("an expired worker reached original release"),
                    [Duration::from_secs(60); 2],
                    Some(&probe),
                    Duration::from_secs(2),
                )
                .unwrap_err();
            let (barrier, deadline) = observed.get().expect("real worker ran before expiry");
            let (launch, detected, settled, cleanup) =
                clocks.get().expect("clock and cleanup observed");
            let start = deadline - Duration::from_secs(60);
            assert!(
                start <= launch
                    && launch <= barrier
                    && barrier <= deadline
                    && deadline <= detected
                    && detected <= settled
            );
            assert_eq!(failure.reason, EndReason::TimedOut);
            assert_eq!(
                (cleanup, failure.cleanup),
                (Cleanup::Contained, Cleanup::Contained)
            );
            if target == "raster" {
                assert_eq!(
                    *components.borrow(),
                    [
                        "page-count",
                        "boxes",
                        "raw-text",
                        "positions",
                        "embedded-fonts",
                        "run-fonts"
                    ]
                );
            } else {
                assert!(components.borrow().is_empty());
            }
            let read = checked_attempt(&store, original, &request, &artifacts);
            assert_eq!(read.stage, Stage::Rendering);
            assert_eq!(read.attempt_id, attempt.attempt_id);
            assert!(
                read.text_evidence.is_none() && read.pages.is_none() && read.decision.is_none()
            );
            verify_cold_correction(directory.path(), &profile, &receipt, &read);
            println!(
                "{target} deadline={:?} launch={:?} real-worker barrier={:?} detected={:?} settled={:?} cleanup={cleanup:?} completed={:?}",
                deadline - start,
                launch - start,
                barrier - start,
                detected - start,
                settled - start,
                components.borrow()
            );
        }
    });
}
