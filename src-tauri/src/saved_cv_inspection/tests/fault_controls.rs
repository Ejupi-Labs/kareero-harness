//! Typed synthetic custody, artifact and execution seams for the isolated Cargo target.
use crate::{
    contract::*,
    ordered_content::{
        VerifiedPageCoverage, page_manifest_digest, tests::compared_pages, verified_page_coverage,
    },
    state::{ArtifactAccess, InspectionStore},
};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

pub(crate) use crate::ordered_content::tests::original_bytes;
pub const CONFIGURATION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

pub fn binding() -> SavedBinding {
    let review = ReviewKey {
        operation_id: "saved-review".into(),
        review_digest: "b".repeat(64),
    };
    SavedBinding {
        opportunity: Opportunity {
            goal_id: "goal".into(),
            context: OpportunityContext::Campaign {
                campaign_id: "context".into(),
            },
            assessment_id: "assessment".into(),
            vacancy_id: "vacancy".into(),
            posting_index: Some(0),
            selection_revision: "c".repeat(64),
            observation: OfficialObservation {
                authority: "synthetic".into(),
                tenant: "example".into(),
                posting_id: "listing".into(),
                verification_id: "verified".into(),
                response_sha256: "d".repeat(64),
                content_sha256: "e".repeat(64),
                text_sha256: "f".repeat(64),
            },
        },
        review: review.clone(),
        generated_origin: review.clone(),
        file_version_id: "sixth-version".into(),
        filename: "Sample CV.docx".into(),
        format: FileFormat::Docx,
        interpretation: FileInterpretation::Document,
        byte_length: original_bytes().len() as u64,
        content_digest: sha256(original_bytes()),
        lineage: SavedLineage::Draft {
            claim_id: "claim".into(),
            draft_id: "draft".into(),
            root: review.clone(),
            revision_id: "sixth-edit".into(),
            parent_revision_id: Some("fifth-edit".into()),
            exported_review: review,
        },
    }
}

pub fn verified(binding: &SavedBinding) -> VerifiedSavedVersion {
    VerifiedSavedVersion::from_custody(binding.clone(), original_bytes(), original_bytes()).unwrap()
}

pub fn saved_check(binding: &SavedBinding) -> AdmissionCheck {
    AdmissionCheck::SavedBinding {
        binding: binding.clone(),
    }
}

pub fn original_check(request: &AdmissionRequest) -> AdmissionCheck {
    AdmissionCheck::OriginalOperation {
        request: request.clone(),
    }
}

pub fn start(binding: &SavedBinding, operation_id: &str) -> AdmissionRequest {
    AdmissionRequest {
        operation_id: operation_id.into(),
        binding: binding.clone(),
        intent: AdmissionIntent::Start {},
    }
}

pub fn retry(binding: &SavedBinding, operation_id: &str, predecessor: &str) -> AdmissionRequest {
    AdmissionRequest {
        operation_id: operation_id.into(),
        binding: binding.clone(),
        intent: AdmissionIntent::Retry {
            expected_predecessor: predecessor.into(),
        },
    }
}

pub fn page_set(attempt_id: &str) -> PageSet {
    verified_page_set(&verified(&binding()), attempt_id).0
}

pub fn verified_page_set(
    saved: &VerifiedSavedVersion,
    attempt_id: &str,
) -> (PageSet, VerifiedPageCoverage) {
    page_set_from_comparison(attempt_id, compared_pages(saved, attempt_id))
}

#[cfg(target_os = "linux")]
pub(crate) fn position_page_set(
    saved: &VerifiedSavedVersion,
    attempt_id: &str,
) -> (PageSet, VerifiedPageCoverage) {
    page_set_from_comparison(
        attempt_id,
        crate::ordered_content::tests::position_pages(saved, attempt_id),
    )
}

fn page_set_from_comparison(
    attempt_id: &str,
    (document, decoded, comparison, roles): (
        crate::ordered_content::OrderedDocument,
        crate::ordered_content::DecodedOutput,
        crate::ordered_content::DecodedComparison,
        crate::ordered_content::RoleEvidence,
    ),
) -> (PageSet, VerifiedPageCoverage) {
    fn component(name: &str) -> ComponentIdentity {
        ComponentIdentity {
            name: name.into(),
            version: "1.0".into(),
            artifact_digest: sha256(name.as_bytes()),
        }
    }
    let mut set = PageSet {
        key: EvidenceKey {
            attempt_id: attempt_id.into(),
            output_digest: decoded.output_digest,
            page_set_digest: String::new(),
            comparison_digest: comparison.digest().into(),
            coverage_digest: String::new(),
        },
        render: RenderIdentity {
            artifact_manifest_digest: None,
            configuration_digest: CONFIGURATION.into(),
            output_format: OutputFormat::Pdf,
            renderer: component("Synthetic Writer"),
            decoder: component("Synthetic decoder"),
            decoder_library: component("Synthetic decode library"),
            effective_fonts: vec![
                EffectiveFont {
                    face: component("Synthetic regular"),
                    face_index: 0,
                    role: FontRole::Regular,
                },
                EffectiveFont {
                    face: component("Synthetic bold"),
                    face_index: 1,
                    role: FontRole::Bold,
                },
            ],
        },
        pages: decoded
            .pages
            .into_iter()
            .map(|page| PageEvidence {
                key: page.key,
                width: 900,
                height: 1200,
            })
            .collect(),
        text_matches: true,
        coverage_complete: false,
    };
    set.key.page_set_digest = page_manifest_digest(&set);
    let proof = verified_page_coverage(&document, &comparison, &roles, &mut set).unwrap();
    (set, proof)
}

#[cfg(target_os = "linux")]
pub(crate) struct FilePageEvidence {
    pub path: std::path::PathBuf,
    bytes: Vec<u8>,
}

#[cfg(target_os = "linux")]
impl FilePageEvidence {
    pub fn new(directory: &Path, pages: &PageSet) -> Self {
        let path = directory.join("page-evidence.json");
        let bytes = serde_json::to_vec(pages).unwrap();
        fs::write(&path, &bytes).unwrap();
        Self { path, bytes }
    }
}

#[cfg(target_os = "linux")]
impl ArtifactAccess for FilePageEvidence {
    fn confirms(&self, _: &SavedBinding, pages: &PageSet) -> bool {
        serde_json::to_vec(pages).unwrap() == self.bytes
            && fs::read(&self.path).is_ok_and(|bytes| bytes == self.bytes)
    }

    fn confirms_text(&self, _: &SavedBinding, _: &TextEvidence) -> bool {
        true
    }

    fn configuration_available(&self, configuration: &str) -> bool {
        configuration == CONFIGURATION
    }
}

pub struct Artifacts {
    pub pages: bool,
    pub configuration: Option<&'static str>,
}

impl Artifacts {
    pub const AVAILABLE: Self = Self {
        pages: true,
        configuration: Some(CONFIGURATION),
    };
    pub const MISSING_PAGES: Self = Self {
        pages: false,
        ..Self::AVAILABLE
    };
}

impl ArtifactAccess for Artifacts {
    fn confirms(&self, _: &SavedBinding, _: &PageSet) -> bool {
        self.pages
    }

    fn confirms_text(&self, _: &SavedBinding, _: &TextEvidence) -> bool {
        true
    }

    fn configuration_available(&self, configuration: &str) -> bool {
        self.configuration == Some(configuration)
    }
}

pub fn text_evidence(binding: &SavedBinding, pages: &PageSet) -> TextEvidence {
    TextEvidence {
        artifact_manifest_digest: None,
        attempt_id: pages.key.attempt_id.clone(),
        input_digest: binding.content_digest.clone(),
        output_digest: pages.key.output_digest.clone(),
        ordered_text_digest: "5".repeat(64),
        comparison_digest: pages.key.comparison_digest.clone(),
        matches: pages.text_matches,
    }
}

pub fn admitted(result: AdmissionResult) -> AttemptReadback {
    match result {
        AdmissionResult::Admitted { attempt } => *attempt,
        other => panic!("expected a new admission, received {other:?}"),
    }
}

pub fn confirmed(result: AdmissionReadback) -> AttemptReadback {
    match result {
        AdmissionReadback::Confirmed { attempt } => *attempt,
        other => panic!("expected confirmed readback, received {other:?}"),
    }
}

pub fn reserved_position(
    store: &InspectionStore,
    saved: &VerifiedSavedVersion,
    position: &ResumePosition,
    operation_id: &str,
    expected_revision: u32,
) -> PositionOrder {
    reserved_visit(
        store,
        saved,
        position,
        operation_id,
        expected_revision,
        None,
    )
}

pub fn reserved_visit(
    store: &InspectionStore,
    saved: &VerifiedSavedVersion,
    position: &ResumePosition,
    operation_id: &str,
    expected_revision: u32,
    predecessor: Option<&PositionOrder>,
) -> PositionOrder {
    let visit = PositionVisit {
        id: uuid::Uuid::new_v4().to_string(),
        predecessor_id: predecessor.map(|order| order.visit_id.clone().unwrap()),
    };
    let visit_id = visit.id.clone();
    match store.reserve_position(
        saved,
        position.clone(),
        operation_id,
        expected_revision,
        visit,
    ) {
        PositionReservation::Reserved {
            position: page,
            order,
            ..
        } => {
            assert_eq!(page.as_ref(), position);
            assert_eq!(order.operation_id, operation_id);
            assert_eq!(order.visit_id.as_deref(), Some(visit_id.as_str()));
            order
        }
        other => panic!("expected a native position order, received {other:?}"),
    }
}

/// A fresh synthetic profile whose custody owner knows its origin and keeps admissions across
/// store reopen and withdrawal of local inspection leaves.
pub struct Profile {
    directory: tempfile::TempDir,
    provenance: Arc<SyntheticAdmissionProvenance>,
}

impl Profile {
    pub fn new() -> Self {
        Self {
            directory: tempfile::tempdir().unwrap(),
            provenance: Arc::default(),
        }
    }

    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    pub fn store(&self) -> InspectionStore {
        InspectionStore::new(self.path(), Some(self.provenance.clone()))
    }

    pub fn pause_before_reservation(&self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered, observed) = mpsc::channel();
        let (resume, release) = mpsc::channel();
        *self.provenance.reservation_pause.lock().unwrap() =
            Some(ReservationPause { entered, release });
        (observed, resume)
    }

    pub fn contradict_reservation_custody(&self, contradict: bool) {
        self.provenance
            .contradict_custody
            .store(contradict, Ordering::SeqCst);
    }

    pub fn lose_reservation_reply(&self) {
        self.provenance.lose_reply.store(true, Ordering::SeqCst);
    }

    pub fn refuse_reservation(&self) {
        self.provenance.refuse.store(true, Ordering::SeqCst);
    }

    pub fn withhold_reservation_reads(&self, withhold: bool) {
        self.provenance
            .hide_reservation
            .store(withhold, Ordering::SeqCst);
    }

    pub fn lose_publication_fence_reply(&self) {
        self.provenance
            .lose_fence_reply
            .store(true, Ordering::SeqCst);
    }

    pub fn lose_snapshot_claim_reply(&self) {
        self.provenance
            .lose_snapshot_claim_reply
            .store(true, Ordering::SeqCst);
    }

    pub fn established_count(&self) -> usize {
        self.provenance
            .reservations
            .lock()
            .unwrap()
            .iter()
            .filter(|entry| matches!(entry.reservation.request.intent, AdmissionIntent::Start {}))
            .count()
    }

    pub fn reserved_attempt(&self, binding: &SavedBinding) -> Id {
        let reservations = self.provenance.reservations.lock().unwrap();
        latest_reservation(&reservations, binding)
            .unwrap()
            .reservation
            .attempt_id
            .clone()
    }

    pub fn reserved_continuation(&self, binding: &SavedBinding) -> AdmissionContinuation {
        self.reserved_entry(binding)
            .reservation
            .continuation()
            .unwrap()
    }

    pub fn reserved_entry(&self, binding: &SavedBinding) -> ReservedAdmission {
        let reservations = self.provenance.reservations.lock().unwrap();
        latest_reservation(&reservations, binding).unwrap().clone()
    }

    pub fn reservation_counts(&self) -> (usize, usize) {
        let reservations = self.provenance.reservations.lock().unwrap();
        let fenced = reservations
            .iter()
            .filter(|entry| entry.phase != ReservationPhase::Unpublished)
            .count();
        (reservations.len(), fenced)
    }

    pub fn forget_latest_reservation(&self) {
        self.provenance.reservations.lock().unwrap().pop().unwrap();
    }

    pub fn substitute_reserved_attempt(&self, id: &str) {
        let mut reservations = self.provenance.reservations.lock().unwrap();
        let latest = reservations.last_mut().unwrap();
        assert_eq!(latest.phase, ReservationPhase::Unpublished);
        latest.reservation.attempt_id = id.into();
    }

    pub fn withhold_published_reservation_reads(&self, withhold: bool) {
        self.provenance
            .hide_published_reservation
            .store(withhold, Ordering::SeqCst);
    }
}

pub(crate) fn reopen_with_published_admission(
    root: &Path,
    reservation: AdmissionReservation,
) -> InspectionStore {
    let provenance = SyntheticAdmissionProvenance {
        reservations: Mutex::new(vec![ReservedAdmission {
            reservation,
            phase: ReservationPhase::SnapshotPublicationClaimed,
        }]),
        ..Default::default()
    };
    InspectionStore::new(root, Some(Arc::new(provenance)))
}

fn latest_reservation<'a>(
    reservations: &'a [ReservedAdmission],
    binding: &SavedBinding,
) -> Option<&'a ReservedAdmission> {
    reservations
        .iter()
        .rev()
        .find(|entry| entry.reservation.request.binding.file_version_id == binding.file_version_id)
}

struct ReservationPause {
    entered: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

// Independently retained by the fixture across fresh InspectionStore handles. Production must
// supply this initialized custody from native profile persistence before any first use.
#[derive(Default)]
struct SyntheticAdmissionProvenance {
    reservations: Mutex<Vec<ReservedAdmission>>,
    reservation_pause: Mutex<Option<ReservationPause>>,
    contradict_custody: AtomicBool,
    refuse: AtomicBool,
    lose_reply: AtomicBool,
    hide_reservation: AtomicBool,
    hide_published_reservation: AtomicBool,
    lose_fence_reply: AtomicBool,
    lose_snapshot_claim_reply: AtomicBool,
}

impl AdmissionProvenance for SyntheticAdmissionProvenance {
    fn history(&self, binding: &SavedBinding) -> AdmissionHistory {
        let reservations = self.reservations.lock().unwrap();
        match latest_reservation(&reservations, binding) {
            Some(original) if &original.reservation.request.binding == binding => {
                AdmissionHistory::Established
            }
            Some(_) => AdmissionHistory::Unavailable,
            None if reservations.is_empty() => AdmissionHistory::VerifiedUnusedStore,
            None => AdmissionHistory::VerifiedUnusedBinding,
        }
    }

    fn custody(&self, binding: &SavedBinding, operation: Option<&str>) -> Option<AdmissionCustody> {
        if self.hide_reservation.load(Ordering::SeqCst) {
            return None;
        }
        let reservations = self.reservations.lock().unwrap();
        let requested = operation.and_then(|id| {
            reservations
                .iter()
                .find(|entry| entry.reservation.request.operation_id == id)
        });
        if self.hide_published_reservation.load(Ordering::SeqCst)
            && requested
                .is_some_and(|entry| entry.phase == ReservationPhase::SnapshotPublicationClaimed)
        {
            return None;
        }
        let mut latest = latest_reservation(&reservations, binding).cloned();
        if self.contradict_custody.load(Ordering::SeqCst)
            && let Some(entry) = &mut latest
        {
            entry.reservation.store_witness = uuid::Uuid::new_v4();
        }
        Some(AdmissionCustody {
            store: reservations.first().map(|entry| AdmissionStoreCustody {
                lock: entry.reservation.lock,
                snapshot_witness: entry.reservation.store_witness,
            }),
            operation: requested.cloned(),
            latest_for_binding: latest,
        })
    }

    fn reserve(&self, reservation: &AdmissionReservation) -> ReservationResult {
        use ReservationResult::*;
        let pause = self.reservation_pause.lock().unwrap().take();
        if let Some(pause) = pause {
            pause.entered.send(()).unwrap();
            pause.release.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        if self.refuse.swap(false, Ordering::SeqCst) {
            return Refused;
        }
        let mut reservations = self.reservations.lock().unwrap();
        let request = &reservation.request;
        if (reservation.first_snapshot && !reservations.is_empty())
            || reservations.iter().any(|entry| {
                entry.reservation.request.operation_id == request.operation_id
                    || entry.reservation.lock != reservation.lock
                    || entry.reservation.store_witness != reservation.store_witness
            })
        {
            return Refused;
        }
        let latest = latest_reservation(&reservations, &request.binding);
        let eligible = match request.intent.predecessor() {
            None => latest.is_none(),
            Some(predecessor) => latest.is_some_and(|entry| {
                entry.phase == ReservationPhase::SnapshotPublicationClaimed
                    && entry.reservation.request.binding == request.binding
                    && &entry.reservation.attempt_id == predecessor
            }),
        };
        if !eligible {
            return Refused;
        }
        reservations.push(ReservedAdmission {
            reservation: reservation.clone(),
            phase: ReservationPhase::Unpublished,
        });
        if self.lose_reply.swap(false, Ordering::SeqCst) {
            Uncertain
        } else {
            Confirmed
        }
    }

    fn fence_publication(&self, reservation: &AdmissionReservation) -> bool {
        let mut reservations = self.reservations.lock().unwrap();
        let Some(entry) = reservations
            .iter_mut()
            .find(|entry| &entry.reservation == reservation)
        else {
            return false;
        };
        if entry.phase != ReservationPhase::Unpublished {
            return false;
        }
        entry.phase = ReservationPhase::PublicationFenced;
        !self.lose_fence_reply.swap(false, Ordering::SeqCst)
    }

    fn claim_snapshot_publication(&self, reservation: &AdmissionReservation) -> bool {
        let mut reservations = self.reservations.lock().unwrap();
        let Some(entry) = reservations.iter_mut().find(|entry| {
            &entry.reservation == reservation && entry.phase == ReservationPhase::PublicationFenced
        }) else {
            return false;
        };
        entry.phase = ReservationPhase::SnapshotPublicationClaimed;
        !self.lose_snapshot_claim_reply.swap(false, Ordering::SeqCst)
    }
}

#[derive(Default)]
pub struct Execution {
    launches: AtomicUsize,
    conversions: AtomicUsize,
}

impl Execution {
    pub fn launch(
        &self,
        store: &InspectionStore,
        saved: &VerifiedSavedVersion,
        attempt: &AttemptReadback,
    ) -> Result<(), UnresolvedReason> {
        store.claim_launch(saved, &attempt.request, &attempt.attempt_id)?;
        self.launches.fetch_add(1, Ordering::SeqCst);
        self.conversions.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    pub fn counts(&self) -> (usize, usize) {
        (
            self.launches.load(Ordering::SeqCst),
            self.conversions.load(Ordering::SeqCst),
        )
    }
}

pub fn snapshot(profile: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(profile)
        .unwrap()
        .map(|file| {
            let file = file.unwrap();
            (
                file.file_name().into_string().unwrap(),
                fs::read(file.path()).unwrap(),
            )
        })
        .collect()
}

pub fn reviewed(
    binding: &SavedBinding,
    set: &PageSet,
    operation: &str,
    revision: u32,
) -> DecisionRequest {
    DecisionRequest {
        operation_id: operation.into(),
        binding: binding.clone(),
        evidence: set.key.clone(),
        settlement_revision: revision,
        disposition: Disposition::Reviewed {},
    }
}

pub fn reviewer() -> Reviewer {
    Reviewer {
        name: "Synthetic reviewer".into(),
        time: "2026-01-03T08:15:00Z".into(),
    }
}

pub fn concern(set: &PageSet) -> Finding {
    Finding {
        id: "clipped-line".into(),
        check_name: "Clipping".into(),
        state: CheckState::Problem,
        reason: "The last line is visibly clipped.".into(),
        location: FindingLocation::Page {
            page: set.pages[1].key.clone(),
        },
        recovery: "Return to the editor and save a corrected version.".into(),
        expected_passages: vec!["Final notes include every item in the evening inventory.".into()],
    }
}

#[test]
fn post_conversion_refuses_substituted_staging_custody_and_artifacts_while_preserving_confirmed_text()
 {
    let profile = Profile::new();
    let store = profile.store();
    let binding = binding();
    let saved = verified(&binding);
    let initial = admitted(store.admit(
        &saved,
        &start(&binding, "start"),
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    ));
    let execution = Execution::default();
    execution.launch(&store, &saved, &initial).unwrap();
    let (set, coverage) = verified_page_set(&saved, &initial.attempt_id);
    let evidence = text_evidence(&binding, &set);
    assert_eq!(
        store.publish_text(&saved, &"0".repeat(64), evidence.clone()),
        Err(UnresolvedReason::EvidenceUnconfirmed)
    );
    assert!(
        VerifiedSavedVersion::from_custody(binding.clone(), b"replaced file", original_bytes())
            .is_none()
    );
    let mut conflicting = binding.clone();
    conflicting.lineage = SavedLineage::Legacy {
        proof: LegacyProof::GenericSaveUnderV2,
    };
    assert_eq!(
        store.publish_text(
            &verified(&conflicting),
            &binding.content_digest,
            evidence.clone()
        ),
        Err(UnresolvedReason::BindingUnconfirmed)
    );
    store
        .publish_text(&saved, &binding.content_digest, evidence.clone())
        .unwrap();
    assert_eq!(
        store.publish_pages(
            &saved,
            &binding.content_digest,
            set,
            Some(&coverage),
            vec![],
            &Artifacts::MISSING_PAGES
        ),
        Err(UnresolvedReason::EvidenceUnconfirmed)
    );
    let after = confirmed(store.check(&saved, &saved_check(&binding), &Artifacts::MISSING_PAGES));
    assert_eq!(after.stage, Stage::TextCompared);
    assert_eq!(after.text_evidence, Some(evidence));
    assert!(after.pages.is_none());
    assert_eq!(execution.counts(), (1, 1));
}

#[test]
fn ordered_role_coverage_only_projects_to_its_saved_binding_attempt_output_and_exact_pages() {
    let binding = binding();
    let saved = verified(&binding);
    let (document, _, comparison, roles) = compared_pages(&saved, "compared-attempt");
    let (set, proof) = verified_page_set(&saved, "compared-attempt");
    assert!(proof.confirms(&binding, &set));
    assert_eq!(
        comparison.occurrences()[3].pages,
        [set.pages[0].key.clone(), set.pages[1].key.clone()]
    );
    assert_eq!(
        comparison.occurrences()[4].pages,
        [set.pages[1].key.clone()]
    );
    assert!(
        comparison
            .boundaries()
            .iter()
            .any(|boundary| boundary.occurrence == 3 && boundary.across_pages)
    );

    let other_attempt = verified_page_set(&saved, "foreign-attempt").0;
    let mut other_output = set.clone();
    other_output.key.output_digest = sha256(b"foreign render output");
    other_output.key.page_set_digest = page_manifest_digest(&other_output);
    let mut other_page_set = set.clone();
    other_page_set.pages[0].key.image_digest = sha256(b"foreign page image");
    other_page_set.key.page_set_digest = page_manifest_digest(&other_page_set);
    let mut other_manifest_key = set.clone();
    other_manifest_key.key.page_set_digest = sha256(b"foreign page-set commitment");
    let mut other_comparison = set.clone();
    other_comparison.key.comparison_digest = sha256(b"foreign comparison");
    for (reason, mut substituted) in [
        ("attempt", other_attempt),
        ("output", other_output),
        ("page set", other_page_set),
        ("page-set digest", other_manifest_key),
        ("comparison", other_comparison),
    ] {
        assert!(
            substituted.valid(),
            "the foreign {reason} is structurally valid"
        );
        assert!(
            !proof.confirms(&binding, &substituted),
            "proof must reject a foreign {reason}"
        );
        let before = substituted.clone();
        assert!(
            verified_page_coverage(&document, &comparison, &roles, &mut substituted).is_none(),
            "ordered comparison must reject a foreign {reason}"
        );
        assert_eq!(substituted, before);
    }
    let mut foreign_binding = binding.clone();
    foreign_binding.file_version_id = "same-bytes-new-version".into();
    let (foreign_document, _, _, _) =
        compared_pages(&verified(&foreign_binding), "compared-attempt");
    assert!(!proof.confirms(&foreign_binding, &set));
    assert!(
        verified_page_coverage(&foreign_document, &comparison, &roles, &mut set.clone()).is_none()
    );
}

#[test]
fn state_requires_complete_coverage_proof_before_publishing_pages() {
    let profile = Profile::new();
    let store = profile.store();
    let binding = binding();
    let saved = verified(&binding);
    let initial = admitted(store.admit(
        &saved,
        &start(&binding, "start"),
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    ));
    let execution = Execution::default();
    execution.launch(&store, &saved, &initial).unwrap();
    let (pages, proof) = verified_page_set(&saved, &initial.attempt_id);
    let (_, foreign_proof) = verified_page_set(&saved, "foreign-attempt");
    let evidence = text_evidence(&binding, &pages);
    store
        .publish_text(&saved, &binding.content_digest, evidence.clone())
        .unwrap();
    let baseline = snapshot(profile.path());
    for coverage in [None, Some(&foreign_proof)] {
        assert_eq!(
            store.publish_pages(
                &saved,
                &binding.content_digest,
                pages.clone(),
                coverage,
                vec![],
                &Artifacts::AVAILABLE
            ),
            Err(UnresolvedReason::EvidenceUnconfirmed)
        );
        assert_eq!(snapshot(profile.path()), baseline);
    }
    store
        .publish_pages(
            &saved,
            &binding.content_digest,
            pages.clone(),
            Some(&proof),
            vec![],
            &Artifacts::AVAILABLE,
        )
        .unwrap();
    let recovered = confirmed(profile.store().check(
        &saved,
        &saved_check(&binding),
        &Artifacts::AVAILABLE,
    ));
    assert_eq!(recovered.pages, Some(pages));
    assert_eq!(recovered.text_evidence, Some(evidence));
    assert_eq!(execution.counts(), (1, 1));
}

#[test]
fn cold_page_evidence_fault_marks_prior_progress_historical_and_keeps_exact_decision_readable() {
    let profile = Profile::new();
    let store = profile.store();
    let binding = binding();
    let saved = verified(&binding);
    let attempt = admitted(store.admit(
        &saved,
        &start(&binding, "start"),
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    ));
    Execution::default()
        .launch(&store, &saved, &attempt)
        .unwrap();
    let (pages, coverage) = verified_page_set(&saved, &attempt.attempt_id);
    store
        .publish_text(
            &saved,
            &binding.content_digest,
            text_evidence(&binding, &pages),
        )
        .unwrap();
    store
        .publish_pages(
            &saved,
            &binding.content_digest,
            pages.clone(),
            Some(&coverage),
            vec![],
            &Artifacts::AVAILABLE,
        )
        .unwrap();
    let position = ResumePosition {
        evidence: pages.key.clone(),
        page: pages.pages[1].key.clone(),
    };
    let order = reserved_position(&store, &saved, &position, &attempt.request.operation_id, 0);
    assert_eq!(order.revision, 1);
    assert_eq!(
        store.view_page(
            &saved,
            position.clone(),
            order.clone(),
            &Artifacts::AVAILABLE
        ),
        PositionWrite::Saved {
            position: Box::new(position.clone()),
            order
        },
    );
    let mut request = reviewed(&binding, &pages, "incomplete", 0);
    request.disposition = Disposition::Incomplete {
        finding: concern(&pages),
    };
    assert!(matches!(
        store.begin_decision(&saved, &request, &Artifacts::AVAILABLE),
        DecisionReadback::Pending { .. }
    ));
    let committed = store.settle_decision(&saved, &request, &reviewer(), &Artifacts::AVAILABLE);
    assert!(matches!(&committed, DecisionReadback::Committed { .. }));
    let baseline = snapshot(profile.path());
    let cold = profile.store();
    let recovered =
        confirmed(cold.check(&saved, &saved_check(&binding), &Artifacts::MISSING_PAGES));
    assert!(!recovered.evidence_current);
    assert_eq!(recovered.position, Some(position));
    assert!(recovered.checks.is_empty());
    assert_eq!(recovered.findings, vec![concern(&pages)]);
    assert_eq!(cold.check_decision(&saved, &request), committed);
    assert_eq!(snapshot(profile.path()), baseline);
}

pub(crate) struct ObservedArtifacts<'a> {
    binding: &'a SavedBinding,
    pages: &'a PageSet,
    text: &'a TextEvidence,
    pages_available: bool,
    page_reads: AtomicUsize,
    text_reads: AtomicUsize,
    configuration_reads: AtomicUsize,
}

impl ArtifactAccess for ObservedArtifacts<'_> {
    fn confirms(&self, binding: &SavedBinding, pages: &PageSet) -> bool {
        assert_eq!(binding, self.binding);
        assert_eq!(pages, self.pages);
        self.page_reads.fetch_add(1, Ordering::SeqCst);
        self.pages_available
    }

    fn confirms_text(&self, binding: &SavedBinding, text: &TextEvidence) -> bool {
        assert_eq!(binding, self.binding);
        assert_eq!(text, self.text);
        self.text_reads.fetch_add(1, Ordering::SeqCst);
        true
    }

    fn configuration_available(&self, configuration: &str) -> bool {
        assert_eq!(configuration, CONFIGURATION);
        self.configuration_reads.fetch_add(1, Ordering::SeqCst);
        true
    }
}

impl<'a> ObservedArtifacts<'a> {
    pub(crate) fn new(
        binding: &'a SavedBinding,
        pages: &'a PageSet,
        text: &'a TextEvidence,
    ) -> Self {
        Self {
            binding,
            pages,
            text,
            pages_available: true,
            page_reads: AtomicUsize::new(0),
            text_reads: AtomicUsize::new(0),
            configuration_reads: AtomicUsize::new(0),
        }
    }

    pub(crate) fn read_counts(&self) -> (usize, usize, usize) {
        (
            self.page_reads.load(Ordering::SeqCst),
            self.text_reads.load(Ordering::SeqCst),
            self.configuration_reads.load(Ordering::SeqCst),
        )
    }
}

#[test]
fn cold_saved_binding_and_exact_check_reverify_artifacts_without_recrediting_the_viewed_page() {
    let profile = Profile::new();
    let store = profile.store();
    let binding = binding();
    let saved = verified(&binding);
    let original = start(&binding, "start-page-inspection");
    let attempt = admitted(store.admit(&saved, &original, CONFIGURATION, &Artifacts::AVAILABLE));
    let execution = Execution::default();
    execution.launch(&store, &saved, &attempt).unwrap();
    let (pages, coverage) = verified_page_set(&saved, &attempt.attempt_id);
    let text = text_evidence(&binding, &pages);
    store
        .publish_text(&saved, &binding.content_digest, text.clone())
        .unwrap();
    store
        .publish_pages(
            &saved,
            &binding.content_digest,
            pages.clone(),
            Some(&coverage),
            vec![],
            &Artifacts::AVAILABLE,
        )
        .unwrap();
    let earlier_check = PageCheck {
        page: pages.pages[0].key.clone(),
        kind: CheckKind::BlankPage,
        state: CheckState::Completed,
    };
    let revision = store
        .record_check(
            &saved,
            &pages.key,
            earlier_check.clone(),
            &Artifacts::AVAILABLE,
        )
        .unwrap();
    let position = ResumePosition {
        evidence: pages.key.clone(),
        page: pages.pages[1].key.clone(),
    };
    let order = reserved_position(&store, &saved, &position, &attempt.request.operation_id, 0);
    assert_eq!(order.revision, 1);
    assert_eq!(
        store.view_page(
            &saved,
            position.clone(),
            order.clone(),
            &Artifacts::AVAILABLE
        ),
        PositionWrite::Saved {
            position: Box::new(position.clone()),
            order
        },
    );
    let persisted = snapshot(profile.path());
    let reservation = profile.reserved_entry(&binding);
    assert_eq!(profile.reservation_counts(), (1, 1));
    assert_eq!(execution.counts(), (1, 1));
    let mut artifacts = ObservedArtifacts::new(&binding, &pages, &text);
    for (index, query) in [
        saved_check(&binding),
        original_check(&original),
        saved_check(&binding),
    ]
    .into_iter()
    .enumerate()
    {
        artifacts.pages_available = index != 0;
        let cold = profile.store();
        let read = confirmed(cold.check(&saved, &query, &artifacts));
        assert_eq!(read.request, original);
        assert_eq!(read.attempt_id, attempt.attempt_id);
        assert_eq!(read.pages.as_ref(), Some(&pages));
        assert_eq!(read.position.as_ref(), Some(&position));
        assert_eq!(read.position_revision, 1);
        assert_eq!(read.text_evidence.as_ref(), Some(&text));
        assert!(read.text_evidence_current);
        assert_eq!(read.evidence_current, artifacts.pages_available);
        assert_eq!(read.checks.as_slice(), std::slice::from_ref(&earlier_check));
        assert_eq!(read.settlement_revision, revision);
        assert!(read.decision.is_none());
        assert_eq!(artifacts.read_counts(), (index + 1, index + 1, index + 1));
        assert_eq!(snapshot(profile.path()), persisted);
        assert_eq!(profile.reserved_entry(&binding), reservation);
        assert_eq!(profile.reservation_counts(), (1, 1));
        assert_eq!(execution.counts(), (1, 1));
    }
}

#[test]
fn equal_bytes_and_filename_in_a_replacement_do_not_inherit_attempt_evidence() {
    let profile = Profile::new();
    let store = profile.store();
    let original = binding();
    let old = verified(&original);
    let old_attempt = admitted(store.admit(
        &old,
        &start(&original, "start-old"),
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    ));
    let mut replacement = original.clone();
    replacement.file_version_id = "same-name-replacement".into();
    let new = verified(&replacement);
    assert_eq!(
        store.check(&new, &saved_check(&replacement), &Artifacts::AVAILABLE),
        AdmissionReadback::Uninspected
    );
    assert_eq!(
        store.check(
            &new,
            &original_check(&old_attempt.request),
            &Artifacts::AVAILABLE
        ),
        AdmissionReadback::Unconfirmed {
            reason: UnresolvedReason::BindingUnconfirmed
        }
    );
    let rebound = start(&replacement, &old_attempt.request.operation_id);
    assert_eq!(
        store.admit(&new, &rebound, CONFIGURATION, &Artifacts::AVAILABLE),
        AdmissionResult::Refused {
            reason: UnresolvedReason::ChangedIntent
        }
    );
    let new_attempt = admitted(store.admit(
        &new,
        &start(&replacement, "start-new"),
        CONFIGURATION,
        &Artifacts::AVAILABLE,
    ));
    let cold = profile.store();
    assert_ne!(old_attempt.attempt_id, new_attempt.attempt_id);
    assert_eq!(
        confirmed(cold.check(&old, &saved_check(&original), &Artifacts::AVAILABLE)),
        old_attempt
    );
    assert_eq!(
        confirmed(cold.check(&new, &saved_check(&replacement), &Artifacts::AVAILABLE)),
        new_attempt
    );
}
