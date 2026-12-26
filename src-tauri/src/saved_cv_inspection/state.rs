//! Versioned, app-local inspection records and serialized explicit mutations.
use super::contract::*;
#[cfg(test)]
use super::ordered_content::VerifiedPageCoverage;
#[cfg(test)]
use crate::store_file::StoreFile;
use crate::store_file::directory_exists;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io::ErrorKind, path::PathBuf, sync::Arc};
#[cfg(test)]
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;

const VERSION: u32 = 2;
const RECORD_FILE: &str = INSPECTION_SNAPSHOT_FILE;
const LOCK_FILE: &str = INSPECTION_LOCK_FILE;
const ADMISSION_WITNESS_FILE: &str = INSPECTION_SNAPSHOT_WITNESS_FILE;
const RECORD_LIMIT: u64 = 16 * 1024 * 1024;

type Failure = UnresolvedReason;
type Result<T> = std::result::Result<T, Failure>;

#[cfg(test)]
#[derive(Debug, Eq, PartialEq)]
enum ChangeFailure {
    Refused(Failure),
    Unconfirmed(Failure),
}

#[cfg(test)]
impl From<Failure> for ChangeFailure {
    fn from(reason: Failure) -> Self {
        Self::Refused(reason)
    }
}

#[cfg(test)]
impl ChangeFailure {
    fn reason(self) -> Failure {
        match self {
            Self::Refused(reason) | Self::Unconfirmed(reason) => reason,
        }
    }
}

/// The local artifact reader revalidates the full manifest, including every image and text artifact.
pub trait ArtifactAccess {
    fn confirms(&self, binding: &SavedBinding, pages: &PageSet) -> bool;
    fn confirms_text(&self, binding: &SavedBinding, text: &TextEvidence) -> bool;
    /// Read-only native verification of current availability for the exact frozen release.
    fn configuration_available(&self, configuration: &str) -> bool;
    /// The controlled worker checks its terminal fence at the snapshot's publication boundary.
    #[cfg(test)]
    fn before_publication(&self) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
pub struct InspectionStore {
    root: PathBuf,
    provenance: Option<Arc<dyn AdmissionProvenance>>,
    #[cfg(test)]
    fail_published_snapshot_sync: bool,
    #[cfg(test)]
    fail_before_snapshot_publication: bool,
    #[cfg(test)]
    fail_after_witness_sync: bool,
    #[cfg(test)]
    on_missing_admission_lock: Option<Arc<dyn Fn() + Send + Sync>>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    version: u32,
    admission_witness: Uuid,
    records: Vec<Record>,
}

enum SnapshotReadback {
    Absent,
    WitnessOnly(Uuid),
    Published(Snapshot),
}

impl SnapshotReadback {
    fn into_snapshot(self) -> Result<Option<Snapshot>> {
        match self {
            Self::Absent => Ok(None),
            Self::Published(snapshot) => Ok(Some(snapshot)),
            Self::WitnessOnly(_) => Err(Failure::InspectionStateUnreadable),
        }
    }
}

#[cfg(test)]
struct InspectionLock {
    held: InspectionFileLock,
    owner: StoreFile,
    nonce: Option<Uuid>,
}

#[cfg(test)]
impl InspectionLock {
    fn witness(&self) -> Result<Option<AdmissionLockWitness>> {
        let file = self
            .owner
            .witness()
            .map_err(|_| Failure::InspectionStateUnreadable)?;
        Ok(self.nonce.map(|nonce| AdmissionLockWitness { file, nonce }))
    }

    fn initialize(&mut self) -> Result<AdmissionLockWitness> {
        if self.nonce.is_none() {
            let nonce = Uuid::new_v4();
            self.held
                .initialize(nonce.as_bytes())
                .map_err(|_| Failure::InspectionStateUnreadable)?;
            self.nonce = Some(nonce);
        }
        self.witness()?.ok_or(Failure::InspectionStateUnreadable)
    }
}

// The setup-only product route accepts only an independently pristine child.
// A physical inspection lock is an unexpected effect, so it remains held.
#[cfg(not(test))]
enum InspectionLock {}

#[cfg(not(test))]
impl InspectionLock {
    fn witness(&self) -> Result<Option<AdmissionLockWitness>> {
        match *self {}
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    binding: SavedBinding,
    attempts: Vec<Attempt>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attempt {
    operation_id: Id,
    intent: AdmissionIntent,
    id: Id,
    requested_configuration: Hash,
    stage: Stage,
    status: AttemptStatus,
    #[serde(deserialize_with = "required_option")]
    text_evidence: Option<TextEvidence>,
    #[serde(deserialize_with = "required_option")]
    pages: Option<PageSet>,
    #[serde(deserialize_with = "required_option")]
    coverage_commitment: Option<Hash>,
    #[serde(deserialize_with = "required_option")]
    position: Option<ResumePosition>,
    #[serde(default)]
    position_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    position_visit: Option<PositionProvenance>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_positions: Vec<PendingPosition>,
    checks: Vec<PageCheck>,
    findings: Vec<Finding>,
    settlement_revision: u32,
    decisions: Vec<DecisionRecord>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingPosition {
    revision: u32,
    ordinal: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    visit: Option<PositionProvenance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<PositionOwner>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    artifact_refused: bool,
}

#[cfg(test)]
impl PendingPosition {
    fn retired(&self) -> bool {
        self.artifact_refused || self.owner.as_ref().is_some_and(PositionOwner::exited)
    }

    fn order(&self, operation_id: &str) -> PositionOrder {
        PositionOrder {
            operation_id: operation_id.into(),
            revision: self.revision,
            visit_id: self.visit.as_ref().map(|visit| visit.id.clone()),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PositionOwner {
    boot: Uuid,
    namespace_device: u64,
    namespace_inode: u64,
    pid: i32,
    start_ticks: u64,
}

#[cfg(test)]
impl PositionOwner {
    #[cfg(target_os = "linux")]
    fn current() -> Option<Self> {
        use std::os::unix::fs::MetadataExt;

        let pid = i32::try_from(std::process::id()).ok()?;
        // The procfs mount must use the same PID numbering as the caller.
        if fs::read_link("/proc/self")
            .ok()?
            .to_str()?
            .parse::<i32>()
            .ok()?
            != pid
        {
            return None;
        }
        let namespace = fs::metadata("/proc/self/ns/pid").ok()?;
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        Some(Self {
            boot: Uuid::parse_str(boot.trim()).ok()?,
            namespace_device: namespace.dev(),
            namespace_inode: namespace.ino(),
            pid,
            start_ticks: Self::start_ticks("/proc/self/stat")?,
        })
    }

    #[cfg(target_os = "linux")]
    fn start_ticks(stat: &str) -> Option<u64> {
        // The parenthesized process name can itself contain spaces and parentheses.
        let entry = fs::read_to_string(stat).ok()?;
        entry
            .rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(19)?
            .parse()
            .ok()
    }

    #[cfg(not(target_os = "linux"))]
    fn current() -> Option<Self> {
        None
    }

    #[cfg(target_os = "linux")]
    fn exited(&self) -> bool {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

        let Some(current) = Self::current() else {
            return false;
        };
        if self.pid <= 0
            || self.boot != current.boot
            || self.namespace_device != current.namespace_device
            || self.namespace_inode != current.namespace_inode
        {
            return false;
        }
        if self.pid == current.pid {
            return self.start_ticks != current.start_ticks;
        }
        // The kernel resolves the PID in the caller's verified namespace.
        // SAFETY: pidfd_open takes the positive process ID and zero flags.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, self.pid, 0_u32) };
        if fd < 0 {
            return std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        }
        // SAFETY: a successful pidfd_open returned a new file descriptor owned by this call.
        let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        let mut poll = libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: poll points to a single initialized descriptor for the duration of the call.
        if unsafe { libc::poll(&mut poll, 1, 0) == 1 && poll.revents & libc::POLLIN != 0 } {
            return true;
        }
        Self::start_ticks(&format!("/proc/{}/stat", self.pid))
            .is_some_and(|start_ticks| start_ticks != self.start_ticks)
    }

    #[cfg(not(target_os = "linux"))]
    fn exited(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PositionProvenance {
    id: Id,
    basis_revision: u32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DecisionRecord {
    request: DecisionRequest,
    settlement: Settlement,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Settlement {
    Pending,
    Refused { reason: Failure },
    Committed { decision: Box<Decision> },
}

impl DecisionRecord {
    fn readback(&self) -> DecisionReadback {
        match &self.settlement {
            Settlement::Pending => DecisionReadback::Pending {
                request: self.request.clone(),
            },
            Settlement::Refused { reason } => DecisionReadback::Refused {
                request: self.request.clone(),
                reason: *reason,
            },
            Settlement::Committed { decision } => DecisionReadback::Committed {
                decision: decision.clone(),
            },
        }
    }
}

impl Attempt {
    fn admitted(request: &AdmissionRequest, id: Id, configuration: &str) -> Self {
        Self {
            operation_id: request.operation_id.clone(),
            intent: request.intent.clone(),
            id,
            requested_configuration: configuration.into(),
            stage: Stage::Admitted,
            status: AttemptStatus::Open {},
            text_evidence: None,
            pages: None,
            coverage_commitment: None,
            position: None,
            position_revision: 0,
            position_visit: None,
            pending_positions: Vec::new(),
            checks: Vec::new(),
            findings: Vec::new(),
            settlement_revision: 0,
            decisions: Vec::new(),
        }
    }

    fn request(&self, binding: &SavedBinding) -> AdmissionRequest {
        AdmissionRequest {
            operation_id: self.operation_id.clone(),
            binding: binding.clone(),
            intent: self.intent.clone(),
        }
    }

    fn eligible(&self) -> bool {
        matches!(
            self.status,
            AttemptStatus::Ended {
                cleanup: Cleanup::Exited | Cleanup::Contained,
                ..
            }
        )
    }

    fn decision(&self) -> Option<&Decision> {
        self.decisions
            .iter()
            .rev()
            .find_map(|record| match &record.settlement {
                Settlement::Committed { decision } => Some(decision.as_ref()),
                _ => None,
            })
    }

    #[cfg(test)]
    fn reviewed(&self) -> bool {
        self.decision()
            .is_some_and(|decision| decision.request.disposition == Disposition::Reviewed {})
    }

    fn pending_decision(&self) -> Option<&DecisionRequest> {
        self.decisions
            .iter()
            .find(|record| matches!(&record.settlement, Settlement::Pending))
            .map(|record| &record.request)
    }

    fn readback(
        &self,
        binding: &SavedBinding,
        current: bool,
        artifacts: &impl ArtifactAccess,
    ) -> Box<AttemptReadback> {
        let text_evidence_current = self
            .text_evidence
            .as_ref()
            .is_some_and(|text| artifacts.confirms_text(binding, text));
        let configuration_current =
            artifacts.configuration_available(&self.requested_configuration);
        Box::new(AttemptReadback {
            request: self.request(binding),
            attempt_id: self.id.clone(),
            requested_configuration: self.requested_configuration.clone(),
            configuration_current,
            reservation_digest: None,
            stage: self.stage,
            status: self.status,
            retry_eligible: current && self.eligible(),
            text_evidence: self.text_evidence.clone(),
            text_evidence_current,
            pages: self.pages.clone(),
            position: self.position.clone(),
            position_revision: self.position_revision,
            position_visit_id: self.position_visit.as_ref().map(|visit| visit.id.clone()),
            checks: self.checks.clone(),
            findings: self.findings.clone(),
            settlement_revision: self.settlement_revision,
            evidence_current: text_evidence_current
                && self
                    .pages
                    .as_ref()
                    .is_some_and(|set| artifacts.confirms(binding, set)),
            decision: self.decision().cloned().map(Box::new),
            pending_decision: self.pending_decision().cloned(),
            decision_recovery: self.decisions.last().and_then(|record| {
                (!matches!(record.settlement, Settlement::Pending)).then(|| record.readback())
            }),
        })
    }

    fn valid(&self, binding: &SavedBinding) -> bool {
        if !self.request(binding).valid()
            || !valid_id(&self.id)
            || !valid_hash(&self.requested_configuration)
        {
            return false;
        }
        let expected = match self.stage {
            Stage::Admitted | Stage::Rendering => (false, false),
            Stage::TextCompared => (true, false),
            Stage::PagesReady => (true, true),
        };
        if (self.text_evidence.is_some(), self.pages.is_some()) != expected
            || (self.status == AttemptStatus::Finished {}) != (self.stage == Stage::PagesReady)
            || self
                .text_evidence
                .as_ref()
                .is_some_and(|evidence| !evidence.valid_for(&self.id, &binding.content_digest))
        {
            return false;
        }
        let Some(pages) = &self.pages else {
            return self.coverage_commitment.is_none()
                && self.position.is_none()
                && self.position_revision == 0
                && self.position_visit.is_none()
                && self.pending_positions.is_empty()
                && self.checks.is_empty()
                && self.findings.is_empty()
                && self.decisions.is_empty()
                && self.settlement_revision == 0;
        };
        let Some(text) = &self.text_evidence else {
            return false;
        };
        if !pages.valid()
            || self.coverage_commitment
                != pages
                    .coverage_complete
                    .then(|| coverage_commitment(binding, pages))
            || pages.key.attempt_id != self.id
            || pages.key.output_digest != text.output_digest
            || pages.key.comparison_digest != text.comparison_digest
            || pages.text_matches != text.matches
            || pages.render.configuration_digest != self.requested_configuration
            || (self.position_revision > 0 && self.position.is_none())
            || self.position_visit.as_ref().is_some_and(|visit| {
                visit.basis_revision >= self.position_revision || !valid_id(&visit.id)
            })
            || self.position.as_ref().is_some_and(|position| {
                position.evidence != pages.key || !pages.contains(&position.page)
            })
            || !valid_progress(pages, &self.checks, &self.findings)
        {
            return false;
        }
        let mut issued = self.position_revision;
        let mut ordinals = HashSet::new();
        let mut visits: HashSet<_> = self.position_visit.iter().map(|visit| &visit.id).collect();
        for pending in &self.pending_positions {
            if pending.revision <= issued
                || pending.ordinal == 0
                || pending.ordinal as usize > pages.pages.len()
                || !ordinals.insert(pending.ordinal)
                || pending.visit.as_ref().is_some_and(|visit| {
                    visit.basis_revision >= pending.revision
                        || !valid_id(&visit.id)
                        || !visits.insert(&visit.id)
                })
            {
                return false;
            }
            issued = pending.revision;
        }
        let mut pending = false;
        let mut reviewed = false;
        let mut previous_commit = None;
        for record in &self.decisions {
            let request = &record.request;
            if reviewed
                || pending
                || !valid_id(&request.operation_id)
                || &request.binding != binding
                || request.evidence != pages.key
                || request.settlement_revision > self.settlement_revision
                || !valid_disposition(&request.disposition, pages)
            {
                return false;
            }
            match &record.settlement {
                Settlement::Pending => pending = true,
                Settlement::Refused { .. } => (),
                Settlement::Committed { decision } => {
                    if &decision.request != request
                        || !decision.reviewer.valid()
                        || decision.page_count as usize != pages.pages.len()
                        || !valid_progress(pages, &decision.checks, &decision.findings)
                        || previous_commit
                            .is_some_and(|revision| revision >= request.settlement_revision)
                    {
                        return false;
                    }
                    previous_commit = Some(request.settlement_revision);
                    match &request.disposition {
                        Disposition::Reviewed {} => {
                            if !ready(pages, &decision.checks, &decision.findings)
                                || decision.checks != self.checks
                                || decision.findings != self.findings
                                || request.settlement_revision != self.settlement_revision
                            {
                                return false;
                            }
                            reviewed = true;
                        }
                        Disposition::Incomplete { finding } => {
                            if !decision.findings.contains(finding)
                                || request.settlement_revision >= self.settlement_revision
                            {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        true
    }
}

fn valid_progress(pages: &PageSet, checks: &[PageCheck], findings: &[Finding]) -> bool {
    let mut checked = HashSet::new();
    let mut identified = HashSet::new();
    checks.iter().all(|check| {
        pages.contains(&check.page)
            && CheckKind::required(check.page.ordinal, pages.pages.len())
                .any(|kind| kind == check.kind)
            && checked.insert((&check.page, check.kind))
    }) && findings
        .iter()
        .all(|finding| finding.valid_for(pages) && identified.insert(&finding.id))
}

fn valid_disposition(disposition: &Disposition, pages: &PageSet) -> bool {
    match disposition {
        Disposition::Reviewed {} => true,
        Disposition::Incomplete { finding } => {
            finding.state != CheckState::Completed && finding.valid_for(pages)
        }
    }
}

fn ready(pages: &PageSet, checks: &[PageCheck], findings: &[Finding]) -> bool {
    pages.text_matches
        && pages.coverage_complete
        && pages.has_all_checks(checks)
        && findings
            .iter()
            .all(|finding| finding.state == CheckState::Completed)
}

impl Record {
    fn validate(&self, binding: &SavedBinding) -> Result<()> {
        if !self.binding.valid() || self.attempts.is_empty() {
            return Err(Failure::InspectionStateUnreadable);
        }
        if &self.binding != binding {
            return Err(Failure::BindingUnconfirmed);
        }
        let mut operation_ids = HashSet::new();
        let mut attempt_ids = HashSet::new();
        for (index, attempt) in self.attempts.iter().enumerate() {
            let predecessor = index.checked_sub(1).map(|i| &self.attempts[i]);
            if attempt.intent.predecessor() != predecessor.map(|earlier| &earlier.id)
                || predecessor.is_some_and(|earlier| !earlier.eligible())
                || !attempt_ids.insert(&attempt.id)
                || !operation_ids.insert(&attempt.operation_id)
                || attempt
                    .decisions
                    .iter()
                    .any(|decision| !operation_ids.insert(&decision.request.operation_id))
            {
                return Err(Failure::AdmissionAmbiguous);
            }
            if !attempt.valid(binding) {
                return Err(Failure::InspectionStateUnreadable);
            }
        }
        Ok(())
    }

    fn retry_winner(&self, predecessor: &str) -> Option<&Attempt> {
        self.attempts.iter().find(|attempt| {
            attempt
                .intent
                .predecessor()
                .is_some_and(|id| id == predecessor)
        })
    }

    #[cfg(test)]
    fn attempt_mut(&mut self, id: &str) -> Result<&mut Attempt> {
        self.attempts
            .iter_mut()
            .find(|attempt| attempt.id == id)
            .ok_or(Failure::OperationUnobserved)
    }

    #[cfg(test)]
    fn position_attempt(
        &mut self,
        position: &ResumePosition,
        operation_id: &str,
    ) -> Result<&mut Attempt> {
        let attempt = self
            .attempts
            .last_mut()
            .filter(|attempt| attempt.id == position.evidence.attempt_id)
            .ok_or(Failure::OperationUnobserved)?;
        if attempt.operation_id != operation_id {
            return Err(Failure::ChangedIntent);
        }
        if !attempt
            .pages
            .as_ref()
            .is_some_and(|pages| pages.key == position.evidence && pages.contains(&position.page))
        {
            return Err(Failure::EvidenceUnconfirmed);
        }
        Ok(attempt)
    }

    fn owns_operation(&self, id: &str) -> bool {
        self.attempts.iter().any(|attempt| {
            attempt.operation_id == id
                || attempt
                    .decisions
                    .iter()
                    .any(|record| record.request.operation_id == id)
        })
    }

    fn contains_reservation(&self, reservation: &AdmissionReservation) -> bool {
        self.attempts.iter().any(|attempt| {
            attempt.operation_id == reservation.request.operation_id
                && attempt.id == reservation.attempt_id
                && attempt.intent == reservation.request.intent
                && attempt.requested_configuration == reservation.requested_configuration
                && self.binding == reservation.request.binding
        })
    }
}

impl Snapshot {
    fn record(&self, binding: &SavedBinding) -> Result<Option<&Record>> {
        let record = self
            .records
            .iter()
            .find(|record| record.binding.file_version_id == binding.file_version_id);
        if record.is_some_and(|record| &record.binding != binding) {
            return Err(Failure::BindingUnconfirmed);
        }
        Ok(record)
    }

    fn operation_owner(&self, operation: &str) -> Option<&Record> {
        self.records
            .iter()
            .find(|record| record.owns_operation(operation))
    }

    fn validate(&self) -> Result<()> {
        if self.version != VERSION
            || self.admission_witness.get_version_num() != 4
            || self.records.is_empty()
        {
            return Err(Failure::InspectionStateUnreadable);
        }
        let mut operations = HashSet::new();
        let mut attempts = HashSet::new();
        let mut versions = HashSet::new();
        for record in &self.records {
            if !versions.insert(&record.binding.file_version_id) {
                return Err(Failure::AdmissionAmbiguous);
            }
            record.validate(&record.binding)?;
            for attempt in &record.attempts {
                if !attempts.insert(&attempt.id)
                    || !operations.insert(&attempt.operation_id)
                    || attempt
                        .decisions
                        .iter()
                        .any(|entry| !operations.insert(&entry.request.operation_id))
                {
                    return Err(Failure::AdmissionAmbiguous);
                }
            }
        }
        Ok(())
    }
}

impl InspectionStore {
    pub fn new(root: impl Into<PathBuf>, provenance: Option<Arc<dyn AdmissionProvenance>>) -> Self {
        Self {
            root: root.into(),
            provenance,
            #[cfg(test)]
            fail_published_snapshot_sync: false,
            #[cfg(test)]
            fail_before_snapshot_publication: false,
            #[cfg(test)]
            fail_after_witness_sync: false,
            #[cfg(test)]
            on_missing_admission_lock: None,
        }
    }

    fn require_unused(&self, binding: &SavedBinding, _snapshot_present: bool) -> Result<()> {
        match self
            .provenance
            .as_ref()
            .map(|source| source.history(binding))
        {
            Some(AdmissionHistory::VerifiedUnusedStore) => Ok(()),
            #[cfg(test)]
            Some(AdmissionHistory::VerifiedUnusedBinding) if _snapshot_present => Ok(()),
            _ => Err(Failure::InspectionStateUnreadable),
        }
    }

    fn custody(&self, binding: &SavedBinding, operation: Option<&str>) -> Result<AdmissionCustody> {
        let custody = self
            .provenance
            .as_ref()
            .and_then(|provider| provider.custody(binding, operation))
            .ok_or(Failure::InspectionStateUnreadable)?;
        for entry in [&custody.operation, &custody.latest_for_binding]
            .into_iter()
            .flatten()
        {
            let reservation = &entry.reservation;
            if !reservation.request.valid()
                || !valid_id(&reservation.attempt_id)
                || reservation
                    .request
                    .intent
                    .predecessor()
                    .is_some_and(|predecessor| {
                        reservation.first_snapshot || predecessor == &reservation.attempt_id
                    })
                || !valid_hash(&reservation.requested_configuration)
                || reservation.store_witness.get_version_num() != 4
                || custody.store
                    != Some(AdmissionStoreCustody {
                        lock: reservation.lock,
                        snapshot_witness: reservation.store_witness,
                    })
            {
                return Err(Failure::AdmissionAmbiguous);
            }
        }
        if custody
            .operation
            .as_ref()
            .is_some_and(|entry| Some(entry.reservation.request.operation_id.as_str()) != operation)
            || custody.latest_for_binding.as_ref().is_some_and(|entry| {
                entry.reservation.request.binding.file_version_id != binding.file_version_id
                    || (Some(entry.reservation.request.operation_id.as_str()) == operation
                        && custody.operation.as_ref() != Some(entry))
            })
        {
            return Err(Failure::AdmissionAmbiguous);
        }
        Ok(custody)
    }

    fn unobserved<'a>(
        snapshot: Option<&Snapshot>,
        entry: Option<&'a ReservedAdmission>,
    ) -> Result<Option<&'a ReservedAdmission>> {
        let Some(entry) = entry else { return Ok(None) };
        let reservation = &entry.reservation;
        let owner = snapshot
            .and_then(|snapshot| snapshot.operation_owner(&reservation.request.operation_id));
        match owner {
            None => Ok(Some(entry)),
            Some(record)
                if entry.phase == ReservationPhase::SnapshotPublicationClaimed
                    && record.contains_reservation(reservation)
                    && snapshot.is_some_and(|local| {
                        local.admission_witness == reservation.store_witness
                    }) =>
            {
                Ok(None)
            }
            Some(_) => Err(Failure::AdmissionAmbiguous),
        }
    }

    fn binding_pending<'a>(
        custody: &'a AdmissionCustody,
        snapshot: Option<&Snapshot>,
        record: Option<&Record>,
    ) -> Result<Option<&'a ReservedAdmission>> {
        let latest = custody.latest_for_binding.as_ref();
        let pending = Self::unobserved(snapshot, latest)?;
        let local = record.and_then(|record| record.attempts.last());
        if pending.is_none()
            && latest.map(|entry| &entry.reservation.request.operation_id)
                != local.map(|attempt| &attempt.operation_id)
        {
            return Err(Failure::AdmissionAmbiguous);
        }
        Ok(pending)
    }

    fn can_continue(
        &self,
        entry: &ReservedAdmission,
        snapshot: Option<&Snapshot>,
        lock: Option<AdmissionLockWitness>,
    ) -> bool {
        let reservation = &entry.reservation;
        if entry.phase != ReservationPhase::Unpublished
            || lock != Some(reservation.lock)
            || reservation.passage_commitment.is_some()
        {
            return false;
        }
        let request = &reservation.request;
        match snapshot {
            None => reservation.first_snapshot && request.intent.predecessor().is_none(),
            Some(snapshot)
                if !reservation.first_snapshot
                    && reservation.store_witness == snapshot.admission_witness =>
            {
                if snapshot.records.iter().any(|record| {
                    record
                        .attempts
                        .iter()
                        .any(|attempt| attempt.id == reservation.attempt_id)
                }) {
                    return false;
                }
                match (
                    snapshot.record(&request.binding),
                    request.intent.predecessor(),
                ) {
                    (Ok(None), None) => true,
                    (Ok(Some(record)), Some(predecessor)) => {
                        let Some(latest) = record
                            .attempts
                            .last()
                            .filter(|latest| &latest.id == predecessor && latest.eligible())
                        else {
                            return false;
                        };
                        let Ok(custody) =
                            self.custody(&request.binding, Some(&latest.operation_id))
                        else {
                            return false;
                        };
                        custody.latest_for_binding.as_ref() == Some(entry)
                            && custody.operation.as_ref().is_some_and(|previous| {
                                Self::unobserved(Some(snapshot), Some(previous))
                                    .is_ok_and(|pending| pending.is_none())
                            })
                    }
                    _ => false,
                }
            }
            Some(_) => false,
        }
    }

    fn reservation_readback(
        &self,
        entry: &ReservedAdmission,
        custody: &AdmissionCustody,
        snapshot: Option<&Snapshot>,
        lock: Option<AdmissionLockWitness>,
        artifacts: &impl ArtifactAccess,
    ) -> Result<AdmissionReadback> {
        let reservation = &entry.reservation;
        let continuation = Self::reservation_proof(entry)?;
        let publication_fenced = entry.phase != ReservationPhase::Unpublished;
        if publication_fenced {
            if custody.latest_for_binding.as_ref() != Some(entry) {
                return Err(Failure::AdmissionAmbiguous);
            }
            if !Self::store_matches(custody, snapshot, lock)
                || (snapshot.is_none() && !reservation.first_snapshot)
            {
                return Err(Failure::InspectionStateUnreadable);
            }
        }
        let reason = if custody.latest_for_binding.as_ref() != Some(entry)
            || !self.can_continue(entry, snapshot, lock)
        {
            Some(Failure::InspectionStateUnreadable)
        } else if !artifacts.configuration_available(&reservation.requested_configuration) {
            Some(Failure::ConfigurationUnavailable)
        } else {
            None
        };
        if let Some(reason) = reason {
            return Ok(AdmissionReadback::ReservationHeld {
                reservation: continuation,
                publication_fenced,
                reason,
            });
        }
        Ok(if reservation.request.intent.predecessor().is_some() {
            AdmissionReadback::RetryReserved { continuation }
        } else {
            AdmissionReadback::StartReserved { continuation }
        })
    }

    fn reservation_proof(entry: &ReservedAdmission) -> Result<Box<AdmissionContinuation>> {
        entry
            .reservation
            .continuation()
            .map(Box::new)
            .map_err(|_| Failure::AdmissionAmbiguous)
    }

    fn store_matches(
        custody: &AdmissionCustody,
        snapshot: Option<&Snapshot>,
        lock: Option<AdmissionLockWitness>,
    ) -> bool {
        match custody.store {
            Some(store) => {
                Some(store.lock) == lock
                    && snapshot
                        .is_none_or(|snapshot| snapshot.admission_witness == store.snapshot_witness)
            }
            None => snapshot.is_none(),
        }
    }

    #[cfg(test)]
    fn bind_lock(
        &self,
        create_for: Option<&SavedBinding>,
        passive: bool,
    ) -> Result<Option<InspectionLock>> {
        let unavailable = Failure::InspectionStateUnreadable;
        if !directory_exists(&self.root).map_err(|_| unavailable)? {
            return Err(unavailable);
        }
        let path = self.root.join(LOCK_FILE);
        let file = match open_owned(&path, true, false) {
            Err(error)
                if error.kind() == ErrorKind::NotFound
                    && create_for.is_some_and(|binding| {
                        #[cfg(test)]
                        if let Some(observe) = &self.on_missing_admission_lock {
                            observe();
                        }
                        matches!(self.load_snapshot(), Ok(None))
                            && self.require_unused(binding, false).is_ok()
                    }) =>
            {
                match open_owned(&path, true, true) {
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                        open_owned(&path, true, false)
                    }
                    result => result,
                }
            }
            Err(error) if passive && error.kind() == ErrorKind::NotFound && self.lock_absent() => {
                return Ok(None);
            }
            result => result,
        }
        .map_err(|_| unavailable)?;
        let owner = StoreFile::bind(&self.root, LOCK_FILE, true).map_err(|_| unavailable)?;
        if !owner.matches_handle(&file).map_err(|_| unavailable)? {
            return Err(unavailable);
        }
        let held = InspectionFileLock::acquire(file, passive).map_err(|_| unavailable)?;
        let mut lock = InspectionLock {
            held,
            owner,
            nonce: None,
        };
        let bytes = lock.held.nonce_bytes().map_err(|_| unavailable)?;
        lock.owner.recheck().map_err(|_| unavailable)?;
        if !bytes.is_empty() {
            lock.nonce = Some(
                Uuid::from_slice(&bytes)
                    .ok()
                    .filter(|nonce| nonce.get_version_num() == 4)
                    .ok_or(unavailable)?,
            );
        }
        Ok(Some(lock))
    }

    #[cfg(not(test))]
    fn bind_lock(
        &self,
        create_for: Option<&SavedBinding>,
        passive: bool,
    ) -> Result<Option<InspectionLock>> {
        if create_for.is_none() && passive && self.lock_absent() {
            Ok(None)
        } else {
            Err(Failure::InspectionStateUnreadable)
        }
    }

    fn lock_absent(&self) -> bool {
        matches!(directory_exists(&self.root), Ok(true))
            && fs::symlink_metadata(self.root.join(LOCK_FILE))
                .is_err_and(|error| error.kind() == ErrorKind::NotFound)
    }

    #[cfg(test)]
    fn load_snapshot(&self) -> Result<Option<Snapshot>> {
        self.read_snapshot()?.into_snapshot()
    }

    fn read_snapshot(&self) -> Result<SnapshotReadback> {
        let unavailable = Failure::InspectionStateUnreadable;
        if !directory_exists(&self.root).map_err(|_| unavailable)? {
            return Err(unavailable);
        }
        let snapshot = self.read_leaf(RECORD_FILE, RECORD_LIMIT)?;
        let witness = self.read_leaf(ADMISSION_WITNESS_FILE, 16)?;
        match (snapshot, witness) {
            (None, None) => Ok(SnapshotReadback::Absent),
            (None, Some(witness)) => Ok(SnapshotReadback::WitnessOnly(
                Uuid::from_slice(&witness).map_err(|_| unavailable)?,
            )),
            (Some(bytes), Some(witness)) => {
                let admission = Uuid::from_slice(&witness).map_err(|_| unavailable)?;
                let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|_| unavailable)?;
                if snapshot.admission_witness != admission {
                    return Err(unavailable);
                }
                snapshot.validate()?;
                Ok(SnapshotReadback::Published(snapshot))
            }
            _ => Err(unavailable),
        }
    }

    // Both leaves are read through the owned-file guard. The admission witness is immutable.
    // Reading it last prevents a partially published first admission from proving absence.
    #[cfg(test)]
    fn read_leaf(&self, leaf: &str, limit: u64) -> Result<Option<Vec<u8>>> {
        let unavailable = Failure::InspectionStateUnreadable;
        let path = self.root.join(leaf);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(unavailable),
            Ok(_) => (),
        }
        let owner = StoreFile::bind(&self.root, leaf, true).map_err(|_| unavailable)?;
        let file = open_owned(&path, false, false).map_err(|_| unavailable)?;
        if !owner.matches_handle(&file).map_err(|_| unavailable)? {
            return Err(unavailable);
        }
        let mut bytes = Vec::new();
        file.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| unavailable)?;
        owner.recheck().map_err(|_| unavailable)?;
        if bytes.len() as u64 > limit {
            return Err(unavailable);
        }
        Ok(Some(bytes))
    }

    #[cfg(not(test))]
    fn read_leaf(&self, leaf: &str, _limit: u64) -> Result<Option<Vec<u8>>> {
        // This increment has no artifact or prior-attempt authority. Existing state
        // is preserved and held instead of opening a snapshot on a weaker proof.
        match fs::symlink_metadata(self.root.join(leaf)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            _ => Err(Failure::InspectionStateUnreadable),
        }
    }

    #[cfg(test)]
    fn save(
        &self,
        snapshot: &Snapshot,
        lock: &StoreFile,
        first_admission: bool,
        reservation: Option<&AdmissionReservation>,
        before_publication: impl FnOnce() -> Result<()>,
    ) -> std::result::Result<(), ChangeFailure> {
        let unavailable = Failure::InspectionStateUnreadable;
        snapshot.validate()?;
        let bytes = serde_json::to_vec(snapshot).map_err(|_| unavailable)?;
        if bytes.len() as u64 > RECORD_LIMIT {
            return Err(unavailable.into());
        }
        let mut temporary = tempfile::Builder::new()
            .prefix(".saved-cv-inspection-")
            .tempfile_in(&self.root)
            .map_err(|_| unavailable)?;
        temporary.write_all(&bytes).map_err(|_| unavailable)?;
        temporary.as_file().sync_all().map_err(|_| unavailable)?;
        lock.recheck().map_err(|_| unavailable)?;
        #[cfg(test)]
        if self.fail_before_snapshot_publication {
            return Err(unavailable.into());
        }
        if let Some(reservation) = reservation {
            // Fence before writing either leaf. A lost fence acknowledgement withholds
            // publication here and cannot later be used to reconstruct missing state.
            if !self
                .provenance
                .as_ref()
                .is_some_and(|source| source.fence_publication(reservation))
            {
                return Err(ChangeFailure::Unconfirmed(unavailable));
            }
        }
        let admission_path = self.root.join(ADMISSION_WITNESS_FILE);
        let record_path = self.root.join(RECORD_FILE);
        if first_admission {
            // Write the witness before publishing the first snapshot or returning launch authority.
            // An interrupted write leaves a fail-closed witness or snapshot, even after cold return.
            let mut witness = open_owned(&admission_path, true, true).map_err(|_| unavailable)?;
            witness
                .write_all(snapshot.admission_witness.as_bytes())
                .map_err(|_| unavailable)?;
            witness.sync_all().map_err(|_| unavailable)?;
            self.sync_directory()?;
        }
        lock.recheck().map_err(|_| unavailable)?;
        let witness =
            StoreFile::bind(&self.root, ADMISSION_WITNESS_FILE, true).map_err(|_| unavailable)?;
        if self.read_leaf(ADMISSION_WITNESS_FILE, 16)?.as_deref()
            != Some(snapshot.admission_witness.as_bytes())
        {
            return Err(unavailable.into());
        }
        witness.recheck().map_err(|_| unavailable)?;
        #[cfg(test)]
        if self.fail_after_witness_sync && reservation.is_some() {
            return Err(ChangeFailure::Unconfirmed(unavailable));
        }
        if let Some(reservation) = reservation {
            // Separate authority to install the snapshot from authority to write the witness.
            // A missing snapshot after this claim could be the loss of a published snapshot.
            if !self
                .provenance
                .as_ref()
                .is_some_and(|source| source.claim_snapshot_publication(reservation))
            {
                return Err(ChangeFailure::Unconfirmed(unavailable));
            }
            lock.recheck().map_err(|_| unavailable)?;
            witness.recheck().map_err(|_| unavailable)?;
        }
        before_publication()?;
        if first_admission {
            temporary
                .persist_noclobber(record_path)
                .map_err(|_| unavailable)?;
        } else {
            temporary.persist(record_path).map_err(|_| unavailable)?;
        }
        self.sync_published_snapshot()
            .map_err(ChangeFailure::Unconfirmed)
    }

    #[cfg(test)]
    fn sync_published_snapshot(&self) -> Result<()> {
        #[cfg(test)]
        if self.fail_published_snapshot_sync {
            return Err(Failure::InspectionStateUnreadable);
        }
        self.sync_directory()
    }

    #[cfg(test)]
    fn sync_directory(&self) -> Result<()> {
        #[cfg(unix)]
        File::open(&self.root)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| Failure::InspectionStateUnreadable)?;
        Ok(())
    }

    #[cfg(test)]
    fn change<T>(
        &self,
        verified: &VerifiedSavedVersion,
        operation: Option<&str>,
        action: impl FnOnce(&mut Record) -> Result<(T, bool)>,
    ) -> Result<T> {
        self.change_with_publication(verified, operation, None, None, |record, _, _| {
            action(record)
        })
        .map_err(ChangeFailure::reason)
    }

    #[cfg(test)]
    fn change_checked<T>(
        &self,
        verified: &VerifiedSavedVersion,
        action: impl FnOnce(&mut Record) -> Result<(T, bool)>,
        before_publication: impl FnOnce() -> Result<()>,
    ) -> Result<T> {
        self.change_at_publication(
            verified,
            None,
            None,
            None,
            |record, _, _| action(record),
            before_publication,
        )
        .map_err(ChangeFailure::reason)
    }

    #[cfg(test)]
    fn change_with_publication<T>(
        &self,
        verified: &VerifiedSavedVersion,
        operation: Option<&str>,
        request: Option<&AdmissionRequest>,
        continuation: Option<&AdmissionContinuation>,
        action: impl FnOnce(&mut Record, Option<&AdmissionReservation>, bool) -> Result<(T, bool)>,
    ) -> std::result::Result<T, ChangeFailure> {
        self.change_at_publication(
            verified,
            operation,
            request,
            continuation,
            action,
            || Ok(()),
        )
    }

    // The local lock orders the snapshot and the independent profile reservation. Keep it
    // through publication, and never hold a source-store read when entering this guard.
    #[cfg(test)]
    fn change_at_publication<T>(
        &self,
        verified: &VerifiedSavedVersion,
        operation: Option<&str>,
        request: Option<&AdmissionRequest>,
        continuation: Option<&AdmissionContinuation>,
        action: impl FnOnce(&mut Record, Option<&AdmissionReservation>, bool) -> Result<(T, bool)>,
        before_publication: impl FnOnce() -> Result<()>,
    ) -> std::result::Result<T, ChangeFailure> {
        let unavailable = Failure::InspectionStateUnreadable;
        let binding = verified.binding();
        let create_for = request.filter(|_| continuation.is_none()).map(|_| binding);
        let mut lock = self.bind_lock(create_for, false)?.ok_or(unavailable)?;
        let loaded = self.load_snapshot()?;
        let first_admission = loaded.is_none();
        let custody = self.custody(binding, operation)?;
        let upstream = Self::unobserved(loaded.as_ref(), custody.operation.as_ref())?;
        let local = operation.and_then(|id| {
            loaded
                .as_ref()
                .and_then(|snapshot| snapshot.operation_owner(id))
        });
        if local.is_some_and(|record| &record.binding != binding)
            || custody
                .operation
                .as_ref()
                .is_some_and(|owner| Some(&owner.reservation.request) != request)
        {
            return Err(Failure::ChangedIntent.into());
        }
        if local.is_some_and(|record| {
            record
                .attempts
                .iter()
                .any(|attempt| Some(attempt.operation_id.as_str()) == operation)
        }) && custody.operation.is_none()
        {
            return Err(Failure::AdmissionAmbiguous.into());
        }
        let record = loaded
            .as_ref()
            .map(|snapshot| snapshot.record(binding))
            .transpose()?
            .flatten();
        let bound_lock = lock.witness()?;
        let pending = Self::binding_pending(&custody, loaded.as_ref(), record)?;
        if let Some(continuation) = continuation {
            let entry = custody
                .operation
                .as_ref()
                .ok_or(Failure::OperationUnobserved)?;
            if Self::reservation_proof(entry)?.as_ref() != continuation {
                return Err(Failure::ChangedIntent.into());
            }
        }
        let mut reservation = if let Some(entry) = upstream {
            if continuation.is_none() {
                return Err(ChangeFailure::Unconfirmed(unavailable));
            }
            if pending != Some(entry) || !self.can_continue(entry, loaded.as_ref(), bound_lock) {
                return Err(ChangeFailure::Unconfirmed(unavailable));
            }
            Some(entry.reservation.clone())
        } else {
            if !Self::store_matches(&custody, loaded.as_ref(), bound_lock)
                || (pending.is_some() && (request.is_none() || local.is_none()))
            {
                return Err(unavailable.into());
            }
            None
        };
        let index = loaded.as_ref().and_then(|snapshot| {
            snapshot
                .records
                .iter()
                .position(|record| record.binding.file_version_id == binding.file_version_id)
        });
        if index.is_none() && reservation.is_none() {
            self.require_unused(binding, !first_admission)?;
        }
        let mut snapshot = loaded.unwrap_or_else(|| Snapshot {
            version: VERSION,
            admission_witness: reservation
                .as_ref()
                .map_or_else(Uuid::new_v4, |entry| entry.store_witness),
            records: Vec::new(),
        });
        let mut record = index
            .map(|index| snapshot.records.remove(index))
            .unwrap_or_else(|| Record {
                binding: binding.clone(),
                attempts: Vec::new(),
            });
        if &record.binding != binding {
            return Err(Failure::BindingUnconfirmed.into());
        }
        let (value, changed) = action(&mut record, reservation.as_ref(), pending.is_some())
            .map_err(|reason| {
                if reservation.is_some() && reason != Failure::ConfigurationUnavailable {
                    ChangeFailure::Unconfirmed(reason)
                } else {
                    reason.into()
                }
            })?;
        if changed {
            if continuation.is_some() && reservation.is_none() {
                return Err(Failure::AdmissionAmbiguous.into());
            }
            if let Some(request) = request.filter(|_| reservation.is_none()) {
                let attempt = record.attempts.last().ok_or(unavailable)?;
                let proposed = AdmissionReservation {
                    request: request.clone(),
                    attempt_id: attempt.id.clone(),
                    requested_configuration: attempt.requested_configuration.clone(),
                    store_witness: snapshot.admission_witness,
                    first_snapshot: first_admission,
                    passage_commitment: None,
                    lock: lock.initialize()?,
                };
                self.sync_directory()?;
                let source = self.provenance.as_ref().ok_or(unavailable)?;
                match source.reserve(&proposed) {
                    ReservationResult::Refused => return Err(unavailable.into()),
                    ReservationResult::Confirmed => reservation = Some(proposed),
                    ReservationResult::Uncertain => {
                        return Err(ChangeFailure::Unconfirmed(unavailable));
                    }
                }
            }
            let index = index.unwrap_or(snapshot.records.len());
            snapshot.records.insert(index, record);
            self.save(
                &snapshot,
                &lock.owner,
                first_admission,
                reservation.as_ref(),
                before_publication,
            )
            .map_err(|failure| {
                if reservation.is_some() {
                    ChangeFailure::Unconfirmed(failure.reason())
                } else {
                    failure
                }
            })?;
        }
        Ok(value)
    }

    /// Encode the exact first bound snapshot for native publication and passive readback.
    /// The generic snapshot decoder has no authority to read this inspection record.
    #[cfg(any(test, target_os = "linux"))]
    pub(crate) fn confirmed_first_snapshot(reservation: &AdmissionReservation) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct BoundSnapshot<'a> {
            version: u32,
            admission_witness: Uuid,
            records: [BoundRecord<'a>; 1],
        }

        #[derive(Serialize)]
        struct BoundRecord<'a> {
            binding: &'a SavedBinding,
            attempts: [BoundAttempt; 1],
        }

        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct BoundAttempt {
            #[serde(flatten)]
            attempt: Attempt,
            reservation_digest: Hash,
        }

        let request = &reservation.request;
        let unavailable = Failure::InspectionStateUnreadable;
        if !request.valid()
            || !matches!(&request.binding.lineage, SavedLineage::Draft { .. })
            || !matches!(request.intent, AdmissionIntent::Start {})
            || !reservation.first_snapshot
            || reservation.passage_commitment.is_none()
            || !valid_id(&reservation.attempt_id)
            || !valid_hash(&reservation.requested_configuration)
            || [reservation.store_witness, reservation.lock.nonce]
                .iter()
                .any(|id| id.get_version_num() != 4 || id.get_variant() != uuid::Variant::RFC4122)
        {
            return Err(unavailable);
        }
        let proof = reservation.continuation().map_err(|_| unavailable)?;
        let bytes = serde_json::to_vec(&BoundSnapshot {
            version: VERSION,
            admission_witness: reservation.store_witness,
            records: [BoundRecord {
                binding: &request.binding,
                attempts: [BoundAttempt {
                    attempt: Attempt::admitted(
                        request,
                        reservation.attempt_id.clone(),
                        &reservation.requested_configuration,
                    ),
                    reservation_digest: proof.reservation_digest,
                }],
            }],
        })
        .map_err(|_| unavailable)?;
        if bytes.len() as u64 > RECORD_LIMIT {
            return Err(unavailable);
        }
        Ok(bytes)
    }

    /// The ordinary native reader already holds the original, existing lock
    /// and has read the sole first ledger row. Prove the narrower passive state
    /// without issuing a continuation or consulting installed configuration.
    #[cfg(target_os = "linux")]
    pub(crate) fn check_unpublished_first(
        &self,
        verified: &VerifiedSavedVersion,
        entry: &ReservedAdmission,
        lock: AdmissionLockWitness,
    ) -> Result<()> {
        let reservation = &entry.reservation;
        if &reservation.request.binding != verified.binding()
            || !matches!(&verified.binding().lineage, SavedLineage::Draft { .. })
        {
            return Err(Failure::BindingUnconfirmed);
        }
        if !matches!(self.read_snapshot()?, SnapshotReadback::Absent)
            || entry.phase != ReservationPhase::Unpublished
            || reservation.lock != lock
            || !reservation.first_snapshot
            || reservation.request.intent.predecessor().is_some()
            || !reservation.request.valid()
            || !valid_id(&reservation.attempt_id)
            || !valid_hash(&reservation.requested_configuration)
        {
            return Err(Failure::InspectionStateUnreadable);
        }
        Ok(())
    }

    pub fn check(
        &self,
        verified: &VerifiedSavedVersion,
        query: &AdmissionCheck,
        artifacts: &impl ArtifactAccess,
    ) -> AdmissionReadback {
        let read = || -> Result<AdmissionReadback> {
            let binding = verified.binding();
            if query.binding() != binding {
                return Err(Failure::BindingUnconfirmed);
            }
            let proof = match query {
                AdmissionCheck::OriginalReservation { reservation } => Some(reservation),
                _ => None,
            };
            let request = match query {
                AdmissionCheck::OriginalOperation { request }
                | AdmissionCheck::AdmissionWinner { request } => Some(request),
                AdmissionCheck::OriginalReservation { reservation } => Some(&reservation.request),
                AdmissionCheck::SavedBinding { .. } => None,
            };
            if request.is_some_and(|request| !request.valid()) {
                return Err(Failure::ChangedIntent);
            }
            let lock = self.bind_lock(None, true);
            let custody = self.custody(
                binding,
                request.map(|request| request.operation_id.as_str()),
            )?;
            if let Some(proof) = proof {
                let entry = custody
                    .operation
                    .as_ref()
                    .ok_or(Failure::OperationUnobserved)?;
                if Self::reservation_proof(entry)?.as_ref() != proof {
                    return Err(Failure::ChangedIntent);
                }
            }
            let loaded = self.read_snapshot();
            let first_witness = match &loaded {
                Ok(SnapshotReadback::WitnessOnly(witness)) => Some(*witness),
                _ => None,
            };
            let loaded = loaded.and_then(SnapshotReadback::into_snapshot);
            let bound_lock = match &lock {
                Ok(Some(lock)) => lock.witness(),
                Ok(None) => Ok(None),
                Err(reason) => Err(*reason),
            };
            let reservation = match query {
                AdmissionCheck::SavedBinding { .. } => custody.latest_for_binding.as_ref(),
                _ => custody.operation.as_ref(),
            };
            if let Some(entry) = reservation {
                let original = &entry.reservation.request;
                if &original.binding != binding {
                    return Err(match query {
                        AdmissionCheck::SavedBinding { .. } => Failure::BindingUnconfirmed,
                        _ => Failure::ChangedIntent,
                    });
                }
                if request.is_some()
                    && (Some(original) != request
                        || matches!(query, AdmissionCheck::AdmissionWinner { .. }))
                {
                    return Err(Failure::ChangedIntent);
                }
                let snapshot = match &loaded {
                    Ok(snapshot) => snapshot.as_ref(),
                    Err(_)
                        if entry.phase == ReservationPhase::PublicationFenced
                            && entry.reservation.first_snapshot
                            && first_witness == Some(entry.reservation.store_witness) =>
                    {
                        return self.reservation_readback(
                            entry,
                            &custody,
                            None,
                            bound_lock?,
                            artifacts,
                        );
                    }
                    Err(reason) if entry.phase == ReservationPhase::Unpublished => {
                        return Ok(AdmissionReadback::ReservationHeld {
                            reservation: Self::reservation_proof(entry)?,
                            publication_fenced: false,
                            reason: *reason,
                        });
                    }
                    Err(reason) => return Err(*reason),
                };
                let unpublished_locally = match Self::unobserved(snapshot, Some(entry)) {
                    Ok(entry) => entry.is_some(),
                    Err(reason) if entry.phase == ReservationPhase::Unpublished => {
                        return Ok(AdmissionReadback::ReservationHeld {
                            reservation: Self::reservation_proof(entry)?,
                            publication_fenced: false,
                            reason,
                        });
                    }
                    Err(reason) => return Err(reason),
                };
                if unpublished_locally {
                    return self.reservation_readback(
                        entry,
                        &custody,
                        snapshot,
                        bound_lock.unwrap_or(None),
                        artifacts,
                    );
                }
            }
            let bound_lock = bound_lock?;
            let snapshot = loaded?;
            let record = snapshot
                .as_ref()
                .map(|snapshot| snapshot.record(binding))
                .transpose()?
                .flatten();
            if !Self::store_matches(&custody, snapshot.as_ref(), bound_lock) {
                return Err(Failure::InspectionStateUnreadable);
            }
            let pending = Self::binding_pending(&custody, snapshot.as_ref(), record)?;
            if pending.is_some()
                && !matches!(
                    query,
                    AdmissionCheck::OriginalOperation { .. }
                        | AdmissionCheck::OriginalReservation { .. }
                )
            {
                return Err(Failure::InspectionStateUnreadable);
            }
            if record.is_none() {
                self.require_unused(binding, snapshot.is_some())?;
                // Prove the guard still belongs to the read, or that no guard appeared
                // while checking pristine provider history and snapshot absence.
                if let Ok(Some(lock)) = &lock {
                    lock.witness()?;
                } else if !self.lock_absent() {
                    return Err(Failure::InspectionStateUnreadable);
                }
            }
            let owns_operation = |id: &str| {
                snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.operation_owner(id))
                    .is_some()
            };
            let attempts = record.map_or(&[][..], |record| record.attempts.as_slice());
            let current = attempts.last();
            let selected = match query {
                AdmissionCheck::SavedBinding { .. } => current,
                AdmissionCheck::OriginalOperation { .. }
                | AdmissionCheck::OriginalReservation { .. } => {
                    let request = request.ok_or(Failure::OperationUnobserved)?;
                    let Some(attempt) = attempts
                        .iter()
                        .find(|attempt| attempt.operation_id == request.operation_id)
                    else {
                        if owns_operation(&request.operation_id) {
                            return Err(Failure::ChangedIntent);
                        }
                        if pending.is_some() {
                            return Err(Failure::InspectionStateUnreadable);
                        }
                        if request.intent.predecessor().is_some_and(|predecessor| {
                            !attempts.iter().any(|attempt| &attempt.id == predecessor)
                        }) {
                            return Err(Failure::PredecessorUnconfirmed);
                        }
                        return if current.is_some() {
                            Ok(AdmissionReadback::OperationAbsent {
                                request: Box::new(request.clone()),
                            })
                        } else {
                            Err(Failure::OperationUnobserved)
                        };
                    };
                    if attempt.intent != request.intent {
                        return Err(Failure::ChangedIntent);
                    }
                    if custody.operation.is_none() {
                        return Err(Failure::AdmissionAmbiguous);
                    }
                    Some(attempt)
                }
                AdmissionCheck::AdmissionWinner { request } => {
                    if owns_operation(&request.operation_id) {
                        return Err(Failure::ChangedIntent);
                    }
                    match request.intent.predecessor() {
                        None => attempts.first(),
                        Some(predecessor) => {
                            if let Some(winner) =
                                record.and_then(|record| record.retry_winner(predecessor))
                            {
                                Some(winner)
                            } else if let Some(predecessor) =
                                current.filter(|attempt| &attempt.id == predecessor)
                            {
                                if predecessor.eligible() {
                                    return Ok(AdmissionReadback::RetryPredecessorEligible {
                                        request: Box::new(request.clone()),
                                        attempt: predecessor.readback(binding, true, artifacts),
                                    });
                                }
                                Some(predecessor)
                            } else {
                                return Err(Failure::PredecessorUnconfirmed);
                            }
                        }
                    }
                }
            };
            Ok(match selected {
                Some(attempt) => {
                    let mut attempt = attempt.readback(
                        binding,
                        pending.is_none()
                            && current.is_some_and(|current| current.id == attempt.id),
                        artifacts,
                    );
                    attempt.reservation_digest =
                        proof.map(|proof| proof.reservation_digest.clone());
                    AdmissionReadback::Confirmed { attempt }
                }
                None => AdmissionReadback::Uninspected,
            })
        };
        read().unwrap_or_else(|reason| AdmissionReadback::Unconfirmed { reason })
    }

    #[cfg(test)]
    pub fn admit(
        &self,
        verified: &VerifiedSavedVersion,
        request: &AdmissionRequest,
        requested_configuration: &str,
        artifacts: &impl ArtifactAccess,
    ) -> AdmissionResult {
        self.admit_request(verified, request, requested_configuration, None, artifacts)
    }

    /// Revalidate the exact reservation returned by Check for a separate Continue action.
    #[cfg(test)]
    pub fn continue_admission(
        &self,
        verified: &VerifiedSavedVersion,
        continuation: &AdmissionContinuation,
        artifacts: &impl ArtifactAccess,
    ) -> AdmissionResult {
        self.admit_request(
            verified,
            &continuation.request,
            &continuation.requested_configuration,
            Some(continuation),
            artifacts,
        )
    }

    #[cfg(test)]
    fn admit_request(
        &self,
        verified: &VerifiedSavedVersion,
        request: &AdmissionRequest,
        requested_configuration: &str,
        continuation: Option<&AdmissionContinuation>,
        artifacts: &impl ArtifactAccess,
    ) -> AdmissionResult {
        let binding = verified.binding();
        if &request.binding != binding {
            return AdmissionResult::Refused {
                reason: Failure::BindingUnconfirmed,
            };
        }
        if !request.valid() {
            return AdmissionResult::Refused {
                reason: Failure::ChangedIntent,
            };
        }
        let admit = |record: &mut Record,
                     reservation: Option<&AdmissionReservation>,
                     pending: bool| {
            let current = record.attempts.last();
            let read = |attempt: &Attempt| {
                let mut readback = attempt.readback(
                    binding,
                    !pending && current.is_some_and(|latest| latest.id == attempt.id),
                    artifacts,
                );
                readback.reservation_digest =
                    continuation.map(|proof| proof.reservation_digest.clone());
                readback
            };
            if let Some(attempt) = record
                .attempts
                .iter()
                .find(|attempt| attempt.operation_id == request.operation_id)
            {
                if attempt.intent != request.intent {
                    return Err(Failure::ChangedIntent);
                }
                return Ok((
                    AdmissionResult::Replay {
                        attempt: read(attempt),
                    },
                    false,
                ));
            }
            if record.owns_operation(&request.operation_id) {
                return Err(Failure::ChangedIntent);
            }
            if reservation.is_some() && !artifacts.configuration_available(requested_configuration)
            {
                return Err(Failure::ConfigurationUnavailable);
            }
            match (&request.intent, current) {
                (AdmissionIntent::Start {}, None) => (),
                (AdmissionIntent::Start {}, Some(attempt)) => {
                    return Ok((
                        AdmissionResult::Existing {
                            attempt: read(attempt),
                        },
                        false,
                    ));
                }
                (AdmissionIntent::Retry { .. }, None) => {
                    return Err(Failure::PredecessorUnconfirmed);
                }
                (
                    AdmissionIntent::Retry {
                        expected_predecessor,
                    },
                    Some(latest),
                ) => {
                    if expected_predecessor != &latest.id {
                        if let Some(winner) = record.retry_winner(expected_predecessor) {
                            let attempt = read(winner);
                            return Ok((
                                if latest.eligible() {
                                    AdmissionResult::Superseded { attempt }
                                } else {
                                    AdmissionResult::Existing { attempt }
                                },
                                false,
                            ));
                        }
                        return Err(Failure::PredecessorUnconfirmed);
                    }
                    if !latest.eligible() {
                        return Ok((
                            AdmissionResult::Existing {
                                attempt: read(latest),
                            },
                            false,
                        ));
                    }
                }
            }
            if !valid_hash(requested_configuration)
                || reservation.is_some_and(|reserved| {
                    reserved.requested_configuration != requested_configuration
                })
            {
                return Err(Failure::EvidenceUnconfirmed);
            }
            let attempt = Attempt::admitted(
                request,
                reservation.map_or_else(
                    || Uuid::new_v4().to_string(),
                    |reserved| reserved.attempt_id.clone(),
                ),
                requested_configuration,
            );
            let mut receipt = attempt.readback(binding, true, artifacts);
            receipt.reservation_digest = continuation.map(|proof| proof.reservation_digest.clone());
            record.attempts.push(attempt);
            Ok((AdmissionResult::Admitted { attempt: receipt }, true))
        };
        self.change_with_publication(
            verified,
            Some(&request.operation_id),
            Some(request),
            continuation,
            admit,
        )
        .unwrap_or_else(|failure| match failure {
            ChangeFailure::Refused(reason) => AdmissionResult::Refused { reason },
            ChangeFailure::Unconfirmed(reason) => AdmissionResult::Unconfirmed {
                request: Box::new(request.clone()),
                reason,
            },
        })
    }

    /// The caller must receive this durable permit before invoking conversion. A lost
    /// acknowledgement is uncertain launch status and leaves the attempt fenced from replay launch.
    #[cfg(test)]
    pub fn claim_launch(
        &self,
        verified: &VerifiedSavedVersion,
        request: &AdmissionRequest,
        attempt_id: &str,
    ) -> Result<()> {
        if &request.binding != verified.binding() {
            return Err(Failure::BindingUnconfirmed);
        }
        self.change(verified, None, |record| {
            let latest = record
                .attempts
                .last_mut()
                .ok_or(Failure::OperationUnobserved)?;
            if latest.id != attempt_id
                || latest.operation_id != request.operation_id
                || latest.intent != request.intent
            {
                return Err(Failure::ChangedIntent);
            }
            if latest.stage != Stage::Admitted || !matches!(latest.status, AttemptStatus::Open {}) {
                return Err(Failure::AttemptFenced);
            }
            latest.stage = Stage::Rendering;
            Ok(((), true))
        })
    }

    #[cfg(all(test, target_os = "linux", target_arch = "aarch64"))]
    #[cfg(test)]
    pub(crate) fn refuse_unclaimed_launch(
        &self,
        verified: &VerifiedSavedVersion,
        request: &AdmissionRequest,
        id: &str,
        reason: EndReason,
    ) -> Result<()> {
        if &request.binding != verified.binding() {
            return Err(Failure::BindingUnconfirmed);
        }
        self.change(verified, None, |record| {
            let attempt = record.attempt_mut(id)?;
            if attempt.operation_id != request.operation_id || attempt.intent != request.intent {
                return Err(Failure::ChangedIntent);
            }
            if attempt.stage != Stage::Admitted || !matches!(attempt.status, AttemptStatus::Open {})
            {
                return Err(Failure::AttemptFenced);
            }
            attempt.status = AttemptStatus::Ended {
                reason,
                cleanup: Cleanup::Exited,
            };
            Ok(((), true))
        })
    }

    #[cfg(test)]
    pub fn end_attempt(
        &self,
        verified: &VerifiedSavedVersion,
        id: &str,
        reason: EndReason,
        cleanup: Cleanup,
    ) -> Result<()> {
        self.change(verified, None, |record| {
            let attempt = record.attempt_mut(id)?;
            if !matches!(attempt.status, AttemptStatus::Open {}) {
                return Err(Failure::AttemptFenced);
            }
            attempt.status = AttemptStatus::Ended { reason, cleanup };
            Ok(((), true))
        })
    }

    #[cfg(test)]
    pub fn confirm_cleanup(
        &self,
        verified: &VerifiedSavedVersion,
        id: &str,
        cleanup: Cleanup,
    ) -> Result<()> {
        self.change(verified, None, |record| {
            let attempt = record.attempt_mut(id)?;
            let AttemptStatus::Ended {
                reason,
                cleanup: Cleanup::Unknown,
            } = attempt.status
            else {
                return Err(Failure::AttemptFenced);
            };
            if cleanup == Cleanup::Unknown {
                return Err(Failure::CleanupUnconfirmed);
            }
            attempt.status = AttemptStatus::Ended { reason, cleanup };
            Ok(((), true))
        })
    }

    #[cfg(test)]
    pub fn publish_text(
        &self,
        fresh_original: &VerifiedSavedVersion,
        staged_digest: &str,
        text: TextEvidence,
    ) -> Result<()> {
        self.publish_text_checked(fresh_original, staged_digest, text, || Ok(()))
    }

    #[cfg(test)]
    pub(crate) fn publish_text_checked(
        &self,
        fresh_original: &VerifiedSavedVersion,
        staged_digest: &str,
        text: TextEvidence,
        before_publication: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.change_checked(
            fresh_original,
            |record| {
                let attempt = record.attempt_mut(&text.attempt_id)?;
                if !matches!(attempt.status, AttemptStatus::Open {})
                    || attempt.stage != Stage::Rendering
                {
                    return Err(Failure::AttemptFenced);
                }
                if staged_digest != fresh_original.binding().content_digest
                    || !text.valid_for(&attempt.id, staged_digest)
                {
                    return Err(Failure::EvidenceUnconfirmed);
                }
                attempt.text_evidence = Some(text);
                attempt.stage = Stage::TextCompared;
                Ok(((), true))
            },
            before_publication,
        )
    }

    #[cfg(test)]
    pub fn publish_pages(
        &self,
        fresh_original: &VerifiedSavedVersion,
        staged_digest: &str,
        pages: PageSet,
        coverage: Option<&VerifiedPageCoverage>,
        findings: Vec<Finding>,
        artifacts: &impl ArtifactAccess,
    ) -> Result<()> {
        let binding = fresh_original.binding();
        self.change_checked(
            fresh_original,
            |record| {
                let attempt = record.attempt_mut(&pages.key.attempt_id)?;
                if !matches!(attempt.status, AttemptStatus::Open {})
                    || attempt.stage != Stage::TextCompared
                {
                    return Err(Failure::AttemptFenced);
                }
                let text = attempt
                    .text_evidence
                    .as_ref()
                    .ok_or(Failure::EvidenceUnconfirmed)?;
                let coverage_confirmed = match coverage {
                    Some(proof) => pages.coverage_complete && proof.confirms(binding, &pages),
                    None => !pages.coverage_complete,
                };
                if staged_digest != binding.content_digest
                    || text.output_digest != pages.key.output_digest
                    || text.comparison_digest != pages.key.comparison_digest
                    || text.matches != pages.text_matches
                    || text.artifact_manifest_digest != pages.render.artifact_manifest_digest
                    || pages.render.configuration_digest != attempt.requested_configuration
                    || !pages.valid()
                    || !coverage_confirmed
                    || !valid_progress(&pages, &[], &findings)
                    || !artifacts.confirms(binding, &pages)
                    || !artifacts.confirms_text(binding, text)
                {
                    return Err(Failure::EvidenceUnconfirmed);
                }
                attempt.coverage_commitment = pages
                    .coverage_complete
                    .then(|| coverage_commitment(binding, &pages));
                attempt.pages = Some(pages);
                attempt.findings = findings;
                attempt.stage = Stage::PagesReady;
                attempt.status = AttemptStatus::Finished {};
                Ok(((), true))
            },
            || artifacts.before_publication(),
        )
    }

    /// Order an explicit visit without changing the last confirmed reading position.
    /// An earlier local visit or positive retirement evidence can release a pending order.
    #[cfg(test)]
    pub fn reserve_position(
        &self,
        verified: &VerifiedSavedVersion,
        position: ResumePosition,
        operation_id: &str,
        expected_revision: u32,
        visit: PositionVisit,
    ) -> PositionReservation {
        let reserved = self.change_with_publication(verified, None, None, None, |record, _, _| {
            let attempt = record.position_attempt(&position, operation_id)?;
            let last = attempt.pending_positions.last();
            let last_issued = last.map_or(attempt.position_revision, |pending| pending.revision);
            let retired: HashSet<_> = attempt
                .pending_positions
                .iter()
                .filter(|pending| pending.retired())
                .map(|pending| pending.revision)
                .collect();
            let pending = attempt
                .pending_positions
                .iter()
                .rev()
                .find(|pending| !retired.contains(&pending.revision));
            let predecessor = visit.predecessor_id.as_ref();
            let same_basis = expected_revision == attempt.position_revision;
            let matches_predecessor = |provenance: Option<&PositionProvenance>| {
                provenance.is_some_and(|provenance| {
                    predecessor == Some(&provenance.id)
                        && provenance.basis_revision <= expected_revision
                })
            };
            let earlier_local_visit = match pending {
                Some(pending) => same_basis && matches_predecessor(pending.visit.as_ref()),
                None => {
                    expected_revision < attempt.position_revision
                        && matches_predecessor(attempt.position_visit.as_ref())
                }
            };
            if !valid_id(&visit.id)
                || predecessor.is_some_and(|id| !valid_id(id) || id == &visit.id)
                || attempt
                    .position_visit
                    .as_ref()
                    .is_some_and(|current| current.id == visit.id)
                || attempt.pending_positions.iter().any(|pending| {
                    pending
                        .visit
                        .as_ref()
                        .is_some_and(|current| current.id == visit.id)
                })
            {
                return Err(Failure::ChangedIntent);
            }
            if !(same_basis && pending.is_none() || earlier_local_visit) {
                return Err(Failure::RevisionChanged);
            }
            let revision = next_revision(last_issued)?;
            let ordinal = position.page.ordinal;
            let retired_predecessor = last
                .filter(|pending| retired.contains(&pending.revision))
                .map(|pending| pending.order(operation_id));
            // A newer visit to the same exact page supersedes its pending order.
            // Other pending pages can still publish in order. At most one order per page is retained.
            attempt.pending_positions.retain(|pending| {
                pending.ordinal != ordinal && !retired.contains(&pending.revision)
            });
            let pending = PendingPosition {
                revision,
                ordinal,
                visit: Some(PositionProvenance {
                    id: visit.id,
                    basis_revision: expected_revision,
                }),
                owner: PositionOwner::current(),
                artifact_refused: false,
            };
            let order = pending.order(operation_id);
            attempt.pending_positions.push(pending);
            Ok((
                PositionReservation::Reserved {
                    position: Box::new(position),
                    order,
                    retired_predecessor,
                },
                true,
            ))
        });
        match reserved {
            Ok(reply) => reply,
            Err(ChangeFailure::Refused(reason)) => PositionReservation::Refused { reason },
            Err(ChangeFailure::Unconfirmed(reason)) => PositionReservation::Unconfirmed { reason },
        }
    }

    #[cfg(test)]
    pub fn view_page(
        &self,
        verified: &VerifiedSavedVersion,
        position: ResumePosition,
        order: PositionOrder,
        artifacts: &impl ArtifactAccess,
    ) -> PositionWrite {
        let written = self.change_with_publication(verified, None, None, None, |record, _, _| {
            let attempt = record.position_attempt(&position, &order.operation_id)?;
            // An older delivery cannot replace a later committed view, even
            // when the later write's acknowledgement was lost.
            if order.revision == 0
                || order.revision < attempt.position_revision
                || (order.revision == attempt.position_revision
                    && (attempt.position.as_ref() != Some(&position)
                        || attempt.position_visit.as_ref().map(|visit| &visit.id)
                            != order.visit_id.as_ref()))
            {
                return Err(Failure::RevisionChanged);
            }
            let changed = order.revision != attempt.position_revision;
            let pending = if changed {
                Some(
                    attempt
                        .pending_positions
                        .iter()
                        .position(|pending| {
                            pending.revision == order.revision
                                && pending.ordinal == position.page.ordinal
                                && pending.visit.as_ref().map(|visit| &visit.id)
                                    == order.visit_id.as_ref()
                        })
                        .ok_or(Failure::RevisionChanged)?,
                )
            } else {
                None
            };
            if pending.is_some_and(|index| attempt.pending_positions[index].retired()) {
                return Err(Failure::RevisionChanged);
            }
            if let Err(reason) =
                current_pages(attempt, verified.binding(), &position.evidence, artifacts)
            {
                if let Some(index) = pending {
                    attempt.pending_positions[index].artifact_refused = true;
                    return Ok((PositionWrite::Refused { reason }, true));
                }
                return Err(reason);
            }
            if let Some(index) = pending {
                let visit = attempt.pending_positions[index].visit.clone();
                attempt.position = Some(position.clone());
                attempt.position_revision = order.revision;
                attempt.position_visit = visit;
                attempt
                    .pending_positions
                    .retain(|pending| pending.revision > order.revision);
            } else if let Err(reason) = self.sync_published_snapshot() {
                return Ok((PositionWrite::Unconfirmed { reason }, false));
            }
            Ok((
                PositionWrite::Saved {
                    position: Box::new(position),
                    order,
                },
                changed,
            ))
        });
        match written {
            Ok(reply) => reply,
            Err(ChangeFailure::Refused(reason)) => PositionWrite::Refused { reason },
            Err(ChangeFailure::Unconfirmed(reason)) => PositionWrite::Unconfirmed { reason },
        }
    }

    #[cfg(test)]
    pub fn record_check(
        &self,
        verified: &VerifiedSavedVersion,
        key: &EvidenceKey,
        check: PageCheck,
        artifacts: &impl ArtifactAccess,
    ) -> Result<u32> {
        self.update_progress(verified, key, artifacts, |attempt| {
            if let Some(previous) = attempt
                .checks
                .iter_mut()
                .find(|item| item.page == check.page && item.kind == check.kind)
            {
                *previous = check;
            } else {
                attempt.checks.push(check);
            }
        })
    }

    #[cfg(test)]
    pub fn record_finding(
        &self,
        verified: &VerifiedSavedVersion,
        key: &EvidenceKey,
        finding: Finding,
        artifacts: &impl ArtifactAccess,
    ) -> Result<u32> {
        self.update_progress(verified, key, artifacts, |attempt| {
            update_finding(&mut attempt.findings, finding)
        })
    }

    #[cfg(test)]
    fn update_progress(
        &self,
        verified: &VerifiedSavedVersion,
        key: &EvidenceKey,
        artifacts: &impl ArtifactAccess,
        update: impl FnOnce(&mut Attempt),
    ) -> Result<u32> {
        self.change(verified, None, |record| {
            let attempt = record.attempt_mut(&key.attempt_id)?;
            current_pages(attempt, verified.binding(), key, artifacts)?;
            if attempt.reviewed() {
                return Err(Failure::AttemptFenced);
            }
            update(attempt);
            attempt.settlement_revision = next_revision(attempt.settlement_revision)?;
            Ok((attempt.settlement_revision, true))
        })
    }

    #[cfg(test)]
    pub fn begin_decision(
        &self,
        verified: &VerifiedSavedVersion,
        request: &DecisionRequest,
        artifacts: &impl ArtifactAccess,
    ) -> DecisionReadback {
        let write = || {
            validate_decision_scope(verified, request)?;
            self.change(verified, Some(&request.operation_id), |record| {
                if let Some(existing) = exact_decision(record, request)? {
                    return Ok((existing.readback(), false));
                }
                if record.owns_operation(&request.operation_id) {
                    return Err(Failure::ChangedIntent);
                }
                let attempt = record.attempt_mut(&request.evidence.attempt_id)?;
                if attempt.pending_decision().is_some() {
                    return Err(Failure::DecisionPending);
                }
                let refuse = |reason| {
                    Ok((
                        DecisionReadback::Refused {
                            request: request.clone(),
                            reason,
                        },
                        false,
                    ))
                };
                if attempt.reviewed() {
                    return refuse(Failure::AttemptFenced);
                }
                let Some(pages) = attempt
                    .pages
                    .as_ref()
                    .filter(|pages| pages.key == request.evidence)
                else {
                    return refuse(Failure::EvidenceUnconfirmed);
                };
                if !valid_disposition(&request.disposition, pages) {
                    return refuse(Failure::EvidenceUnconfirmed);
                }
                if request.settlement_revision > attempt.settlement_revision {
                    return refuse(Failure::RevisionChanged);
                }
                let settlement = if request.settlement_revision < attempt.settlement_revision {
                    Settlement::Refused {
                        reason: Failure::RevisionChanged,
                    }
                } else if current_pages(attempt, verified.binding(), &request.evidence, artifacts)
                    .is_err()
                {
                    Settlement::Refused {
                        reason: Failure::EvidenceUnconfirmed,
                    }
                } else {
                    Settlement::Pending
                };
                let record = DecisionRecord {
                    request: request.clone(),
                    settlement,
                };
                let readback = record.readback();
                attempt.decisions.push(record);
                Ok((readback, true))
            })
        };
        write().unwrap_or_else(|reason| DecisionReadback::Unconfirmed { reason })
    }

    #[cfg(test)]
    pub fn settle_decision(
        &self,
        verified: &VerifiedSavedVersion,
        request: &DecisionRequest,
        reviewer: &Reviewer,
        artifacts: &impl ArtifactAccess,
    ) -> DecisionReadback {
        let write = || {
            validate_decision_scope(verified, request)?;
            self.change(verified, Some(&request.operation_id), |record| {
                let existing =
                    exact_decision(record, request)?.ok_or(Failure::OperationUnobserved)?;
                if !matches!(&existing.settlement, Settlement::Pending) {
                    return Ok((existing.readback(), false));
                }
                let attempt = record.attempt_mut(&request.evidence.attempt_id)?;
                let settle = || -> Result<(u32, Vec<Finding>, Box<Decision>)> {
                    let pages =
                        current_pages(attempt, verified.binding(), &request.evidence, artifacts)?;
                    if !reviewer.valid() {
                        return Err(Failure::EvidenceUnconfirmed);
                    }
                    if request.settlement_revision != attempt.settlement_revision {
                        return Err(Failure::RevisionChanged);
                    }
                    let mut revision = attempt.settlement_revision;
                    let mut findings = attempt.findings.clone();
                    match &request.disposition {
                        Disposition::Reviewed {} if !ready(pages, &attempt.checks, &findings) => {
                            return Err(Failure::ReviewIncomplete);
                        }
                        Disposition::Reviewed {} => (),
                        Disposition::Incomplete { finding } => {
                            revision = next_revision(revision)?;
                            update_finding(&mut findings, finding.clone());
                        }
                    }
                    Ok((
                        revision,
                        findings.clone(),
                        Box::new(Decision {
                            request: request.clone(),
                            page_count: pages.pages.len() as u32,
                            reviewer: reviewer.clone(),
                            checks: attempt.checks.clone(),
                            findings,
                        }),
                    ))
                };
                let settlement = match settle() {
                    Ok((revision, findings, decision)) => {
                        attempt.settlement_revision = revision;
                        attempt.findings = findings;
                        Settlement::Committed { decision }
                    }
                    Err(reason) => Settlement::Refused { reason },
                };
                let existing = attempt
                    .decisions
                    .last_mut()
                    .ok_or(Failure::OperationUnobserved)?;
                existing.settlement = settlement;
                Ok((existing.readback(), true))
            })
        };
        write().unwrap_or_else(|reason| DecisionReadback::Unconfirmed { reason })
    }

    #[cfg(test)]
    pub fn check_decision(
        &self,
        verified: &VerifiedSavedVersion,
        request: &DecisionRequest,
    ) -> DecisionReadback {
        let read = || {
            validate_decision_scope(verified, request)?;
            let snapshot = self.load_snapshot()?.ok_or(Failure::OperationUnobserved)?;
            let record = snapshot
                .record(verified.binding())?
                .ok_or(Failure::OperationUnobserved)?;
            exact_decision(record, request)?
                .map(DecisionRecord::readback)
                .ok_or(Failure::OperationUnobserved)
        };
        read().unwrap_or_else(|reason| DecisionReadback::Unconfirmed { reason })
    }
}

#[cfg(test)]
fn open_owned(path: &Path, write: bool, create: bool) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(write).create_new(create);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

#[cfg(test)]
fn current_pages<'a>(
    attempt: &'a Attempt,
    binding: &SavedBinding,
    key: &EvidenceKey,
    artifacts: &impl ArtifactAccess,
) -> Result<&'a PageSet> {
    attempt
        .pages
        .as_ref()
        .filter(|pages| {
            &pages.key == key
                && artifacts.confirms(binding, pages)
                && attempt
                    .text_evidence
                    .as_ref()
                    .is_some_and(|text| artifacts.confirms_text(binding, text))
        })
        .ok_or(Failure::EvidenceUnconfirmed)
}

#[cfg(test)]
fn next_revision(revision: u32) -> Result<u32> {
    revision
        .checked_add(1)
        .ok_or(Failure::InspectionStateUnreadable)
}

#[cfg(test)]
fn update_finding(findings: &mut Vec<Finding>, finding: Finding) {
    if let Some(existing) = findings.iter_mut().find(|item| item.id == finding.id) {
        *existing = finding;
    } else {
        findings.push(finding);
    }
}

#[cfg(test)]
fn validate_decision_scope(
    verified: &VerifiedSavedVersion,
    request: &DecisionRequest,
) -> Result<()> {
    if verified.binding() != &request.binding {
        return Err(Failure::BindingUnconfirmed);
    }
    if !valid_id(&request.operation_id) || !request.evidence.valid() {
        return Err(Failure::ChangedIntent);
    }
    Ok(())
}

#[cfg(test)]
fn exact_decision<'a>(
    record: &'a Record,
    request: &DecisionRequest,
) -> Result<Option<&'a DecisionRecord>> {
    let found = record
        .attempts
        .iter()
        .flat_map(|attempt| &attempt.decisions)
        .find(|existing| existing.request.operation_id == request.operation_id);
    if found.is_some_and(|existing| &existing.request != request) {
        return Err(Failure::ChangedIntent);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault_controls::*;
    use std::{
        io::{BufRead, BufReader},
        process::{self, Child, Command, Stdio},
        sync::{Barrier, Condvar, Mutex, mpsc},
        thread,
        time::{Duration, Instant},
    };

    const ARTIFACTS: Artifacts = Artifacts::AVAILABLE;

    #[cfg(target_os = "linux")]
    #[test]
    fn ordinary_first_start_needs_exact_binding_lock_and_positive_snapshot_absence() {
        let temp = tempfile::tempdir().unwrap();
        let store = InspectionStore::new(temp.path(), None);
        let binding = binding();
        let saved = verified(&binding);
        let lock = AdmissionLockWitness {
            file: ((1, 2), (1, 3)),
            nonce: Uuid::new_v4(),
        };
        let original = ReservedAdmission {
            reservation: AdmissionReservation {
                request: start(&binding, "ordinary-original"),
                attempt_id: "ordinary-attempt".into(),
                requested_configuration: CONFIGURATION.into(),
                store_witness: Uuid::new_v4(),
                first_snapshot: true,
                passage_commitment: None,
                lock,
            },
            phase: ReservationPhase::Unpublished,
        };
        let check = |entry: &ReservedAdmission| store.check_unpublished_first(&saved, entry, lock);
        assert!(check(&original).is_ok());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);

        let mut changed = original.clone();
        changed.phase = ReservationPhase::PublicationFenced;
        assert!(check(&changed).is_err());
        changed.phase = ReservationPhase::SnapshotPublicationClaimed;
        assert!(check(&changed).is_err());
        changed = original.clone();
        changed.reservation.request.binding.file_version_id = "another-saved-version".into();
        assert_eq!(check(&changed), Err(Failure::BindingUnconfirmed));
        changed = original.clone();
        changed.reservation.request.intent = AdmissionIntent::Retry {
            expected_predecessor: "earlier-attempt".into(),
        };
        assert!(check(&changed).is_err());
        changed = original.clone();
        changed.reservation.first_snapshot = false;
        assert!(check(&changed).is_err());
        changed = original.clone();
        changed.reservation.lock.nonce = Uuid::new_v4();
        assert!(check(&changed).is_err());

        let witness = temp.path().join(ADMISSION_WITNESS_FILE);
        fs::write(&witness, original.reservation.store_witness.as_bytes()).unwrap();
        assert!(check(&original).is_err());
        fs::remove_file(witness).unwrap();
        let snapshot = temp.path().join(RECORD_FILE);
        fs::write(&snapshot, b"unreadable snapshot").unwrap();
        assert!(check(&original).is_err());
        fs::remove_file(snapshot).unwrap();
        assert!(check(&original).is_ok());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    fn first_confirmed_reservation() -> AdmissionReservation {
        AdmissionReservation {
            request: start(&binding(), "bound-original"),
            attempt_id: "bound-attempt".into(),
            requested_configuration: CONFIGURATION.into(),
            store_witness: Uuid::from_u128(0x00000000_0000_4000_8000_000000000001),
            first_snapshot: true,
            lock: AdmissionLockWitness {
                file: ((1, 2), (1, 3)),
                nonce: Uuid::from_u128(0x00000000_0000_4000_8000_000000000002),
            },
            passage_commitment: PassageCommitment::new(
                Uuid::from_u128(0x00000000_0000_4000_8000_000000000003),
                2,
                "d".repeat(64),
            ),
        }
    }

    fn legacy_first_snapshot_bytes(reservation: &AdmissionReservation) -> String {
        format!(
            concat!(
                r#"{{"version":2,"admissionWitness":"{}","records":[{{"binding":{},"attempts":["#,
                r#"{{"operationId":"{}","intent":{{"action":"start"}},"id":"{}","requestedConfiguration":"{}","#,
                r#""stage":"admitted","status":{{"kind":"open"}},"textEvidence":null,"pages":null,"#,
                r#""coverageCommitment":null,"position":null,"positionRevision":0,"checks":[],"findings":[],"#,
                r#""settlementRevision":0,"decisions":[]}}]}}]}}"#,
            ),
            reservation.store_witness,
            serde_json::to_string(&reservation.request.binding).unwrap(),
            reservation.request.operation_id,
            reservation.attempt_id,
            reservation.requested_configuration,
        )
    }

    #[test]
    fn confirmed_first_snapshot_encodes_the_one_open_attempt_and_complete_reservation_digest() {
        let reservation = first_confirmed_reservation();
        let encoded = InspectionStore::confirmed_first_snapshot(&reservation).unwrap();
        let digest = sha256(&serde_json::to_vec(&reservation).unwrap());
        let expected = legacy_first_snapshot_bytes(&reservation).replace(
            r#""decisions":[]"#,
            &format!(r#""decisions":[],"reservationDigest":"{digest}""#),
        );
        assert_eq!(encoded, expected.as_bytes());
        assert_eq!(
            reservation.continuation().unwrap().reservation_digest,
            digest
        );

        let mut changed_commitment = reservation.clone();
        changed_commitment.passage_commitment =
            PassageCommitment::new(Uuid::new_v4(), 3, "d".repeat(64));
        let mut changed_lock = reservation.clone();
        changed_lock.lock.nonce = Uuid::new_v4();
        let mut changed_store = reservation.clone();
        changed_store.store_witness = Uuid::new_v4();
        for changed in [changed_commitment, changed_lock, changed_store] {
            let new_digest = sha256(&serde_json::to_vec(&changed).unwrap());
            assert_ne!(new_digest, digest);
            let fresh = InspectionStore::confirmed_first_snapshot(&changed).unwrap();
            assert_ne!(fresh, encoded);
            assert!(String::from_utf8(fresh).unwrap().contains(&new_digest));
        }
    }

    #[test]
    fn confirmed_first_snapshot_refuses_unbound_retry_nonfirst_and_invalid_requests() {
        let original = first_confirmed_reservation();
        let mut cases = Vec::new();
        let mut changed = original.clone();
        changed.passage_commitment = None;
        cases.push(changed);
        let mut changed = original.clone();
        changed.first_snapshot = false;
        cases.push(changed);
        let mut changed = original.clone();
        changed.request.intent = AdmissionIntent::Retry {
            expected_predecessor: "other-attempt".into(),
        };
        cases.push(changed);
        let mut changed = original.clone();
        changed.request.binding.lineage = SavedLineage::Legacy {
            proof: LegacyProof::SavedUnderV1,
        };
        assert!(changed.request.valid());
        cases.push(changed);
        let mut changed = original.clone();
        changed.request.operation_id.clear();
        cases.push(changed);
        let mut changed = original.clone();
        changed.attempt_id.clear();
        cases.push(changed);
        let mut changed = original.clone();
        changed.requested_configuration = "malformed".into();
        cases.push(changed);
        let mut changed = original.clone();
        changed.store_witness = Uuid::nil();
        cases.push(changed);
        let mut changed = original;
        changed.lock.nonce = Uuid::nil();
        cases.push(changed);

        for rejected in cases {
            assert!(InspectionStore::confirmed_first_snapshot(&rejected).is_err());
        }
    }

    #[test]
    fn generic_readback_keeps_legacy_bytes_and_refuses_a_bound_first_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let store = InspectionStore::new(dir.path(), None);
        let reservation = first_confirmed_reservation();
        let witness = dir.path().join(ADMISSION_WITNESS_FILE);
        let file = dir.path().join(RECORD_FILE);
        let encoded = InspectionStore::confirmed_first_snapshot(&reservation).unwrap();
        let bound = String::from_utf8(encoded.clone()).unwrap();
        let digest = reservation.continuation().unwrap().reservation_digest;
        let old = legacy_first_snapshot_bytes(&reservation);
        let write_owned = |path: &Path, bytes: &[u8]| {
            open_owned(path, true, true)
                .unwrap()
                .write_all(bytes)
                .unwrap();
        };
        write_owned(&witness, reservation.store_witness.as_bytes());

        write_owned(&file, old.as_bytes());
        let read = store.load_snapshot().unwrap().unwrap();
        assert_eq!(serde_json::to_vec(&read).unwrap(), old.as_bytes());

        let prefix = format!(
            r#""version":2,"admissionWitness":"{}""#,
            reservation.store_witness
        );
        let reordered = format!(
            r#""admissionWitness":"{}","version":2"#,
            reservation.store_witness
        );
        let attempt = bound
            .split_once(r#""attempts":["#)
            .unwrap()
            .1
            .strip_suffix("]}]}")
            .unwrap();
        for changed in [
            bound.clone(),
            bound.replace(r#""stage":"admitted""#, r#""stage":"rendering""#),
            bound.replace(
                &reservation.store_witness.to_string(),
                &Uuid::new_v4().to_string(),
            ),
            bound.replace(&digest, &"0".repeat(64)),
            bound.replace(
                &format!(r#""reservationDigest":"{digest}""#),
                r#""reservationDigest":null"#,
            ),
            bound.replacen(&prefix, &reordered, 1),
            bound.replacen(attempt, &format!("{attempt},{attempt}"), 1),
        ] {
            fs::write(&file, changed.as_bytes()).unwrap();
            assert!(matches!(
                store.load_snapshot(),
                Err(Failure::InspectionStateUnreadable)
            ));
            assert_eq!(fs::read(&file).unwrap(), changed.as_bytes());
            assert_eq!(changed.as_bytes() == encoded, changed == bound);
        }

        fs::write(&file, old.as_bytes()).unwrap();
        fs::write(witness, Uuid::new_v4().as_bytes()).unwrap();
        assert!(matches!(
            store.load_snapshot(),
            Err(Failure::InspectionStateUnreadable)
        ));
    }

    fn counts(
        store: &InspectionStore,
        binding: &SavedBinding,
        execution: &Execution,
    ) -> (usize, usize, usize, usize) {
        let snapshot = store.load_snapshot().unwrap();
        let record = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.record(binding).unwrap());
        let attempts = record.map_or(0, |record| record.attempts.len());
        let operations = record.map_or(0, |record| {
            record
                .attempts
                .iter()
                .map(|attempt| &attempt.operation_id)
                .collect::<HashSet<_>>()
                .len()
        });
        let (launches, conversions) = execution.counts();
        (operations, attempts, launches, conversions)
    }

    fn eligible(
        store: &InspectionStore,
        saved: &VerifiedSavedVersion,
        execution: &Execution,
    ) -> AttemptReadback {
        let initial = admitted(store.admit(
            saved,
            &start(saved.binding(), "initial-start"),
            CONFIGURATION,
            &ARTIFACTS,
        ));
        execution.launch(store, saved, &initial).unwrap();
        store
            .end_attempt(
                saved,
                &initial.attempt_id,
                EndReason::RenderFailed,
                Cleanup::Exited,
            )
            .unwrap();
        initial
    }

    fn interrupted_reservation(
        retrying: bool,
    ) -> (
        Profile,
        VerifiedSavedVersion,
        Execution,
        AdmissionRequest,
        Id,
    ) {
        let profile = Profile::new();
        let saved = verified(&binding());
        let execution = Execution::default();
        let store = profile.store();
        let request = if retrying {
            let predecessor = eligible(&store, &saved, &execution);
            retry(
                saved.binding(),
                "interrupted-retry",
                &predecessor.attempt_id,
            )
        } else {
            start(saved.binding(), "interrupted-start")
        };
        profile.lose_reservation_reply();
        assert!(matches!(
            store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { request: original, .. } if *original == request
        ));
        let attempt = profile.reserved_attempt(saved.binding());
        (profile, saved, execution, request, attempt)
    }

    fn assert_duplicate_initial_is_passive(retrying: bool) {
        let (profile, saved, execution, request, reserved_attempt) =
            interrupted_reservation(retrying);
        let cold = profile.store();
        let files = snapshot(profile.path());
        let counts_before = counts(&cold, saved.binding(), &execution);
        let reservations_before = profile.reservation_counts();
        for _ in 0..2 {
            let duplicate = cold.admit(&saved, &request, CONFIGURATION, &ARTIFACTS);
            assert!(
                matches!(&duplicate, AdmissionResult::Unconfirmed { request: original, .. } if **original == request),
                "duplicate initial delivery must hold the original reservation, received {duplicate:?}"
            );
            assert_eq!(snapshot(profile.path()), files);
            assert_eq!(counts(&cold, saved.binding(), &execution), counts_before);
            assert_eq!(profile.reservation_counts(), reservations_before);
            assert!(
                cold.claim_launch(&saved, &request, &reserved_attempt)
                    .is_err()
            );
        }
    }

    #[test]
    fn duplicate_initial_start_before_check_cannot_publish_or_launch() {
        assert_duplicate_initial_is_passive(false);
    }

    #[test]
    fn duplicate_initial_retry_before_check_cannot_publish_or_launch() {
        assert_duplicate_initial_is_passive(true);
    }

    fn assert_cold_check_recovers_reservation(retrying: bool) {
        let (profile, saved, execution, request, reserved_attempt) =
            interrupted_reservation(retrying);
        let cold = profile.store();
        let files = snapshot(profile.path());
        let (operations, attempts, launches, conversions) =
            counts(&cold, saved.binding(), &execution);
        let (reserved, published) = profile.reservation_counts();
        let continuation = match cold.check(&saved, &saved_check(saved.binding()), &ARTIFACTS) {
            AdmissionReadback::StartReserved { continuation } if !retrying => continuation,
            AdmissionReadback::RetryReserved { continuation } if retrying => continuation,
            other => panic!("cold Check did not recover the exact reservation: {other:?}"),
        };
        assert_eq!(continuation.request, request);
        assert_eq!(continuation.attempt_id, reserved_attempt);
        assert_eq!(continuation.requested_configuration, CONFIGURATION);
        assert!(matches!(
            cold.admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { request: original, .. } if *original == request
        ));
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(
            counts(&cold, saved.binding(), &execution),
            (operations, attempts, launches, conversions)
        );
        assert_eq!(profile.reservation_counts(), (reserved, published));
        let winner = admitted(cold.continue_admission(&saved, &continuation, &ARTIFACTS));
        assert_eq!(winner.request, request);
        assert_eq!(winner.attempt_id, reserved_attempt);
        assert_eq!(
            counts(&cold, saved.binding(), &execution),
            (operations + 1, attempts + 1, launches, conversions)
        );
        assert_eq!(profile.reservation_counts(), (reserved, published + 1));
        let published_files = snapshot(profile.path());
        assert_eq!(
            profile
                .store()
                .continue_admission(&saved, &continuation, &ARTIFACTS),
            AdmissionResult::Replay {
                attempt: Box::new(winner.clone())
            }
        );
        assert_eq!(profile.reservation_counts(), (reserved, published + 1));
        assert_eq!(snapshot(profile.path()), published_files);
        execution.launch(&cold, &saved, &winner).unwrap();
        assert!(execution.launch(&profile.store(), &saved, &winner).is_err());
        assert_eq!(execution.counts(), (launches + 1, conversions + 1));
    }

    #[test]
    fn cold_saved_binding_check_recovers_original_start_without_an_operation_id() {
        assert_cold_check_recovers_reservation(false);
    }

    #[test]
    fn cold_saved_binding_check_recovers_original_retry_and_its_predecessor_without_an_operation_id()
     {
        assert_cold_check_recovers_reservation(true);
    }

    fn assert_published_continuation_replays_after_configuration_loss(retrying: bool) {
        let (profile, saved, execution, request, _) = interrupted_reservation(retrying);
        let cold = profile.store();
        let proof = checked_continuation(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        let winner = admitted(cold.continue_admission(&saved, &proof, &ARTIFACTS));
        let exact = AdmissionCheck::OriginalReservation {
            reservation: *proof.clone(),
        };
        let unavailable = Artifacts {
            configuration: None,
            ..ARTIFACTS
        };
        for with_pages in [false, true] {
            if with_pages {
                execution.launch(&cold, &saved, &winner).unwrap();
                publish_attempt_pages(&cold, &saved, &winner.attempt_id);
            }
            let effects = counts(&cold, saved.binding(), &execution);
            let reservations = profile.reservation_counts();
            let before = snapshot(profile.path());
            let mut expected = confirmed(cold.check(&saved, &exact, &ARTIFACTS));
            assert_eq!(expected.request, request);
            assert_eq!(expected.attempt_id, proof.attempt_id);
            assert_eq!(
                expected.requested_configuration,
                proof.requested_configuration
            );
            assert_eq!(
                expected.reservation_digest.as_ref(),
                Some(&proof.reservation_digest)
            );
            assert!(expected.configuration_current);
            assert_eq!(expected.evidence_current, with_pages);
            expected.configuration_current = false;
            for pages in [true, false] {
                let artifacts = Artifacts {
                    pages,
                    ..unavailable
                };
                let expected = AttemptReadback {
                    evidence_current: pages && with_pages,
                    ..expected.clone()
                };
                assert_eq!(
                    profile
                        .store()
                        .continue_admission(&saved, &proof, &artifacts),
                    AdmissionResult::Replay {
                        attempt: Box::new(expected.clone())
                    }
                );
                assert_eq!(confirmed(cold.check(&saved, &exact, &artifacts)), expected);
                assert_eq!(snapshot(profile.path()), before);
                assert_eq!(counts(&cold, saved.binding(), &execution), effects);
                assert_eq!(profile.reservation_counts(), reservations);
            }
        }
    }

    #[test]
    fn published_start_continue_replays_after_frozen_configuration_loss() {
        assert_published_continuation_replays_after_configuration_loss(false);
    }

    #[test]
    fn published_retry_continue_replays_after_frozen_configuration_loss() {
        assert_published_continuation_replays_after_configuration_loss(true);
    }

    fn assert_unavailable_configuration_holds(retrying: bool) {
        let (profile, saved, execution, request, reserved_attempt) =
            interrupted_reservation(retrying);
        let cold = profile.store();
        let files = snapshot(profile.path());
        let effects = counts(&cold, saved.binding(), &execution);
        let reservations = profile.reservation_counts();
        let proof = checked_continuation(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        const OTHER_CONFIGURATION: &str =
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        for configuration in [None, Some(OTHER_CONFIGURATION)] {
            let unavailable = Artifacts {
                configuration,
                ..ARTIFACTS
            };
            assert_eq!(
                cold.continue_admission(&saved, &proof, &unavailable),
                AdmissionResult::Refused {
                    reason: Failure::ConfigurationUnavailable
                }
            );
            for query in [original_check(&request), saved_check(saved.binding())] {
                assert_eq!(
                    profile.store().check(&saved, &query, &unavailable),
                    AdmissionReadback::ReservationHeld {
                        reservation: proof.clone(),
                        publication_fenced: false,
                        reason: Failure::ConfigurationUnavailable
                    }
                );
            }
        }
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
        let recovered =
            checked_continuation(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        assert_eq!(recovered, proof);
        let winner = admitted(cold.continue_admission(&saved, &recovered, &ARTIFACTS));
        assert_eq!(winner.attempt_id, reserved_attempt);
        assert_eq!(winner.request, request);
    }

    #[test]
    fn unavailable_frozen_start_configuration_holds_until_the_exact_configuration_returns() {
        assert_unavailable_configuration_holds(false);
    }

    #[test]
    fn unavailable_frozen_retry_configuration_holds_until_the_exact_configuration_returns() {
        assert_unavailable_configuration_holds(true);
    }

    fn assert_withdrawn_reservation_cannot_publish(retrying: bool) {
        let (profile, saved, execution, request, _) = interrupted_reservation(retrying);
        let cold = profile.store();
        let proof = checked_continuation(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        profile.forget_latest_reservation();
        let files = snapshot(profile.path());
        let effects = counts(&cold, saved.binding(), &execution);
        let reservations = profile.reservation_counts();
        assert_eq!(
            cold.continue_admission(&saved, &proof, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::OperationUnobserved
            }
        );
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
    }

    #[test]
    fn continuing_start_after_reservation_withdrawal_cannot_allocate_or_publish() {
        assert_withdrawn_reservation_cannot_publish(false);
    }

    #[test]
    fn continuing_retry_after_reservation_withdrawal_cannot_allocate_or_publish() {
        assert_withdrawn_reservation_cannot_publish(true);
    }

    #[test]
    fn a_legacy_reservation_cannot_continue_with_claimed_passage_authority() {
        let (profile, saved, execution, request, _) = interrupted_reservation(false);
        let cold = profile.store();
        let original = cold
            .custody(saved.binding(), Some(&request.operation_id))
            .unwrap()
            .operation
            .unwrap();
        let proof = original.reservation.continuation().unwrap();
        let mut claimed = serde_json::to_value(original.reservation).unwrap();
        assert_eq!(claimed.as_object().unwrap().len(), 6);
        claimed["passage_commitment"] = serde_json::json!({
            "operation": Uuid::new_v4(),
            "revision": 1,
            "evidence_digest": "a".repeat(64),
        });
        let claimed: AdmissionReservation = serde_json::from_value(claimed).unwrap();
        let claimed_proof = claimed.continuation().unwrap();
        assert_ne!(proof, claimed_proof);
        let files = snapshot(profile.path());
        let effects = counts(&cold, saved.binding(), &execution);
        let reservations = profile.reservation_counts();

        assert_eq!(
            cold.check(
                &saved,
                &AdmissionCheck::OriginalReservation {
                    reservation: claimed_proof.clone(),
                },
                &ARTIFACTS,
            ),
            AdmissionReadback::Unconfirmed {
                reason: Failure::ChangedIntent
            }
        );
        assert_eq!(
            cold.continue_admission(&saved, &claimed_proof, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::ChangedIntent
            }
        );
        assert_eq!(
            *checked_continuation(cold.check(
                &saved,
                &AdmissionCheck::OriginalReservation {
                    reservation: proof.clone()
                },
                &ARTIFACTS,
            )),
            proof
        );
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
    }

    fn assert_check_retains_original_after_replacement(retrying: bool) {
        let (profile, saved, execution, request, _) = interrupted_reservation(retrying);
        let cold = profile.store();
        let query = saved_check(saved.binding());
        let original = checked_continuation(cold.check(&saved, &query, &ARTIFACTS));
        let mut changed_scope = saved.binding().clone();
        changed_scope.lineage = SavedLineage::Legacy {
            proof: LegacyProof::SavedUnderV1,
        };
        let other = verified(&changed_scope);
        assert_eq!(
            cold.check(&other, &saved_check(&changed_scope), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::BindingUnconfirmed
            }
        );
        assert_eq!(
            cold.continue_admission(&other, &original, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::BindingUnconfirmed
            }
        );
        profile.substitute_reserved_attempt("substituted-attempt");
        let files = snapshot(profile.path());
        let effects = counts(&cold, saved.binding(), &execution);
        let reservations = profile.reservation_counts();
        assert_eq!(
            cold.continue_admission(&saved, &original, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::ChangedIntent
            }
        );
        assert!(
            cold.claim_launch(&saved, &request, &original.attempt_id)
                .is_err()
        );
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
        let exact = AdmissionCheck::OriginalReservation {
            reservation: *original.clone(),
        };
        let substituted = cold.check(&saved, &exact, &ARTIFACTS);
        profile.withhold_reservation_reads(true);
        assert_eq!(
            cold.check(&saved, &exact, &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable
            }
        );
        profile.withhold_reservation_reads(false);
        for changed in [
            AdmissionContinuation {
                requested_configuration: "b".repeat(64),
                ..*original.clone()
            },
            AdmissionContinuation {
                reservation_digest: "0".repeat(64),
                ..*original.clone()
            },
        ] {
            assert_eq!(
                cold.check(
                    &saved,
                    &AdmissionCheck::OriginalReservation {
                        reservation: changed
                    },
                    &ARTIFACTS
                ),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::ChangedIntent
                }
            );
        }
        profile.substitute_reserved_attempt(&original.attempt_id);
        assert_eq!(
            checked_continuation(cold.check(&saved, &exact, &ARTIFACTS)),
            original
        );
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
        assert!(
            matches!(
                substituted,
                AdmissionReadback::Unconfirmed {
                    reason: Failure::ChangedIntent
                }
            ),
            "exact Check must hold the original instead of adopting {substituted:?}"
        );
    }

    #[test]
    fn exact_start_check_holds_after_reservation_substitution_then_restores_original() {
        assert_check_retains_original_after_replacement(false);
    }

    #[test]
    fn exact_retry_check_holds_after_reservation_substitution_then_restores_original() {
        assert_check_retains_original_after_replacement(true);
    }

    #[test]
    fn cold_check_and_continue_require_the_retrys_exact_published_predecessor() {
        let (profile, saved, execution, request, _) = interrupted_reservation(true);
        let cold = profile.store();
        let query = saved_check(saved.binding());
        let proof = checked_continuation(cold.check(&saved, &query, &ARTIFACTS));
        profile.withhold_published_reservation_reads(true);
        let files = snapshot(profile.path());
        let effects = counts(&cold, saved.binding(), &execution);
        let reservations = profile.reservation_counts();
        assert_eq!(
            cold.check(&saved, &query, &ARTIFACTS),
            AdmissionReadback::ReservationHeld {
                reservation: proof.clone(),
                publication_fenced: false,
                reason: Failure::InspectionStateUnreadable,
            }
        );
        assert_eq!(
            cold.continue_admission(&saved, &proof, &ARTIFACTS),
            AdmissionResult::Unconfirmed {
                request: Box::new(request),
                reason: Failure::InspectionStateUnreadable,
            }
        );
        assert_eq!(snapshot(profile.path()), files);
        assert_eq!(counts(&cold, saved.binding(), &execution), effects);
        assert_eq!(profile.reservation_counts(), reservations);
        profile.withhold_published_reservation_reads(false);
        assert_eq!(
            checked_continuation(cold.check(&saved, &query, &ARTIFACTS)),
            proof
        );
    }

    fn checked_continuation(result: AdmissionReadback) -> Box<AdmissionContinuation> {
        match result {
            AdmissionReadback::StartReserved { continuation }
            | AdmissionReadback::RetryReserved { continuation } => continuation,
            other => panic!("expected an exact reservation, received {other:?}"),
        }
    }

    struct HeldLaunch<'a>(&'a (Mutex<bool>, Condvar));

    impl Drop for HeldLaunch<'_> {
        fn drop(&mut self) {
            *self.0.0.lock().unwrap() = true;
            self.0.1.notify_all();
        }
    }

    fn race(first: AdmissionIntent) {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let execution = Execution::default();
        let (intent, baseline) = match first {
            AdmissionIntent::Start {} => (AdmissionIntent::Start {}, 0),
            AdmissionIntent::Retry { .. } => {
                let prior = eligible(&store, &saved, &execution);
                (
                    AdmissionIntent::Retry {
                        expected_predecessor: prior.attempt_id,
                    },
                    1,
                )
            }
        };
        let barrier = Barrier::new(3);
        let post_admission = (Mutex::new(false), Condvar::new());
        let (send, receive) = mpsc::channel();
        thread::scope(|scope| {
            let release = HeldLaunch(&post_admission);
            for entry in ["editor-receipt", "exact-history"] {
                let store = profile.store();
                let request = AdmissionRequest {
                    operation_id: entry.into(),
                    binding: binding.clone(),
                    intent: intent.clone(),
                };
                let send = send.clone();
                let (pre, post, execution, saved) = (&barrier, &post_admission, &execution, &saved);
                scope.spawn(move || {
                    pre.wait();
                    let outcome = store.admit(saved, &request, CONFIGURATION, &ARTIFACTS);
                    send.send(outcome.clone()).unwrap();
                    if let AdmissionResult::Admitted { attempt } = outcome {
                        let released = post.0.lock().unwrap();
                        drop(post.1.wait_while(released, |allowed| !*allowed).unwrap());
                        execution.launch(&store, saved, &attempt).unwrap();
                    }
                });
            }
            barrier.wait();
            let results = [
                receive.recv_timeout(Duration::from_secs(5)).unwrap(),
                receive.recv_timeout(Duration::from_secs(5)).unwrap(),
            ];
            let winner = results
                .iter()
                .find_map(|result| match result {
                    AdmissionResult::Admitted { attempt } => Some(attempt),
                    _ => None,
                })
                .cloned();
            let held_counts = counts(&store, &binding, &execution);
            let held_bytes = snapshot(profile.path());
            let cold = profile.store();
            let recovered = cold.check(&saved, &saved_check(&binding), &ARTIFACTS);
            let passive_bytes = snapshot(profile.path());
            drop(release);
            let winner = winner.expect("one durable winner");
            assert_eq!(
                held_counts,
                (baseline + 1, baseline + 1, baseline, baseline)
            );
            assert_eq!(held_bytes, passive_bytes);
            let existing = AdmissionResult::Existing {
                attempt: winner.clone(),
            };
            let first_lock_refusal = AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable,
            };
            assert!(
                results.contains(&existing)
                    || (matches!(intent, AdmissionIntent::Start {})
                        && results.contains(&first_lock_refusal)),
                "unexpected simultaneous admission results: {results:?}"
            );
            assert_eq!(
                recovered,
                AdmissionReadback::Confirmed {
                    attempt: winner.clone()
                }
            );
            assert_eq!(winner.request.intent, intent);
            assert_eq!(winner.stage, Stage::Admitted);
        });
        assert_eq!(
            counts(&store, &binding, &execution),
            (baseline + 1, baseline + 1, baseline + 1, baseline + 1)
        );
    }

    #[test]
    fn simultaneous_fresh_starts_admit_once_while_the_winner_is_held_before_launch() {
        race(AdmissionIntent::Start {});
    }

    fn first_start_lock_order(loser_observes_no_lock: bool) {
        let profile = Profile::new();
        let winner_store = profile.store();
        let mut loser_store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let execution = Execution::default();
        let winning_request = start(&binding, "editor-receipt-start");
        let losing_request = start(&binding, "history-start");
        let (missing, observed_missing) = mpsc::channel();
        let (resume, wait_for_resume) = mpsc::channel();
        let wait_for_resume = Mutex::new(wait_for_resume);
        loser_store.on_missing_admission_lock = Some(Arc::new(move || {
            missing.send(()).unwrap();
            assert!(loser_observes_no_lock, "the winning lock should be present");
            wait_for_resume
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }));
        let (winner, loser, held_bytes) = thread::scope(|scope| {
            let submit_loser =
                || loser_store.admit(&saved, &losing_request, CONFIGURATION, &ARTIFACTS);
            let parked = loser_observes_no_lock.then(|| scope.spawn(submit_loser));
            if parked.is_some() {
                observed_missing
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
                assert!(snapshot(profile.path()).is_empty());
                assert_eq!(profile.established_count(), 0);
            }
            let winner = winner_store.admit(&saved, &winning_request, CONFIGURATION, &ARTIFACTS);
            let held_bytes = snapshot(profile.path());
            let loser = if let Some(parked) = parked {
                resume.send(()).unwrap();
                parked.join().unwrap()
            } else {
                submit_loser()
            };
            (winner, loser, held_bytes)
        });
        eprintln!("First Start winner: {winner:?}\nFirst Start rival: {loser:?}");
        let winner = admitted(winner);
        assert_eq!(winner.request, winning_request);
        assert_eq!(winner.stage, Stage::Admitted);
        if loser_observes_no_lock {
            assert_eq!(
                loser,
                AdmissionResult::Refused {
                    reason: Failure::InspectionStateUnreadable,
                }
            );
        } else {
            assert_eq!(
                loser,
                AdmissionResult::Existing {
                    attempt: Box::new(winner.clone()),
                }
            );
        }
        assert_eq!(counts(&winner_store, &binding, &execution), (1, 1, 0, 0));
        assert_eq!(profile.established_count(), 1);
        assert_eq!(snapshot(profile.path()), held_bytes);

        let cold = profile.store();
        assert_eq!(
            cold.check(&saved, &saved_check(&binding), &ARTIFACTS),
            AdmissionReadback::Confirmed {
                attempt: Box::new(winner.clone()),
            }
        );
        assert_eq!(
            cold.check(&saved, &original_check(&losing_request), &ARTIFACTS),
            AdmissionReadback::OperationAbsent {
                request: Box::new(losing_request)
            }
        );
        assert_eq!(snapshot(profile.path()), held_bytes);
        assert_eq!(counts(&cold, &binding, &execution), (1, 1, 0, 0));
        execution.launch(&winner_store, &saved, &winner).unwrap();
        assert_eq!(counts(&cold, &binding, &execution), (1, 1, 1, 1));
        assert_eq!(profile.established_count(), 1);
    }

    #[test]
    fn first_start_rival_that_misses_the_lock_before_publication_refuses_without_losing_the_winner()
    {
        first_start_lock_order(true);
    }

    #[test]
    fn first_start_rival_that_sees_the_lock_returns_the_exact_held_winner() {
        first_start_lock_order(false);
    }

    #[test]
    fn simultaneous_fresh_retries_against_one_exited_predecessor_admit_and_launch_once() {
        race(AdmissionIntent::Retry {
            expected_predecessor: "replaced-by-fixture".into(),
        });
    }

    #[test]
    fn delayed_retry_cannot_consume_the_predecessor_after_its_winner_becomes_eligible() {
        for (original_entry, competing_entry) in [
            ("editor-receipt", "exact-history"),
            ("exact-history", "editor-receipt"),
        ] {
            let profile = Profile::new();
            let store = profile.store();
            let binding = binding();
            let saved = verified(&binding);
            let execution = Execution::default();
            let prior = eligible(&store, &saved, &execution);
            let winning_request = retry(&binding, original_entry, &prior.attempt_id);
            let delayed = retry(&binding, competing_entry, &prior.attempt_id);
            let winner = admitted(store.admit(&saved, &winning_request, CONFIGURATION, &ARTIFACTS));
            execution.launch(&store, &saved, &winner).unwrap();
            store
                .end_attempt(
                    &saved,
                    &winner.attempt_id,
                    EndReason::RenderFailed,
                    Cleanup::Contained,
                )
                .unwrap();
            assert_eq!(counts(&store, &binding, &execution), (2, 2, 2, 2));
            let baseline = snapshot(profile.path());
            let cold = profile.store();
            let settled = confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
            assert!(settled.retry_eligible);

            let mut hidden_attribution =
                serde_json::from_slice::<serde_json::Value>(&baseline[RECORD_FILE]).unwrap();
            hidden_attribution["records"][0]["attempts"][1]["intent"]["expectedPredecessor"] =
                "unattributed".into();
            fs::write(
                profile.path().join(RECORD_FILE),
                serde_json::to_vec(&hidden_attribution).unwrap(),
            )
            .unwrap();
            let damaged_baseline = snapshot(profile.path());
            assert_eq!(
                cold.admit(&saved, &delayed, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Refused {
                    reason: Failure::AdmissionAmbiguous
                }
            );
            assert_eq!(
                cold.check(&saved, &saved_check(&binding), &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::AdmissionAmbiguous
                }
            );
            assert_eq!(snapshot(profile.path()), damaged_baseline);
            fs::write(profile.path().join(RECORD_FILE), &baseline[RECORD_FILE]).unwrap();

            assert_eq!(
                cold.admit(&saved, &delayed, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Superseded {
                    attempt: Box::new(settled.clone())
                }
            );
            assert_eq!(
                cold.admit(&saved, &winning_request, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Replay {
                    attempt: Box::new(settled.clone())
                }
            );
            assert_eq!(
                execution.launch(&cold, &saved, &winner),
                Err(Failure::AttemptFenced)
            );
            assert_eq!(
                cold.check(&saved, &original_check(&delayed), &ARTIFACTS),
                AdmissionReadback::OperationAbsent {
                    request: Box::new(delayed.clone())
                }
            );
            assert_eq!(snapshot(profile.path()), baseline);
            assert_eq!(counts(&cold, &binding, &execution), (2, 2, 2, 2));
            let successor = admitted(cold.admit(
                &saved,
                &retry(&binding, "fresh-confirmed-retry", &settled.attempt_id),
                CONFIGURATION,
                &ARTIFACTS,
            ));
            execution.launch(&cold, &saved, &successor).unwrap();
            assert_eq!(counts(&cold, &binding, &execution), (3, 3, 3, 3));
            let old = confirmed(cold.check(&saved, &original_check(&winning_request), &ARTIFACTS));
            assert_eq!(old.attempt_id, winner.attempt_id);
            assert_eq!(old.request.intent.predecessor(), Some(&prior.attempt_id));
            assert!(!old.retry_eligible);
            assert_eq!(
                confirmed(cold.check(&saved, &original_check(&prior.request), &ARTIFACTS))
                    .attempt_id,
                prior.attempt_id
            );
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum CompetitionPhase {
        Prelaunch,
        LostBeforeLaunch,
        Active,
        LostAfterLaunch,
        UnknownCleanup,
        Timeout,
        Interruption,
    }

    #[test]
    fn both_entries_and_both_actions_share_one_gate_through_each_unsettled_phase() {
        for phase in [
            CompetitionPhase::Prelaunch,
            CompetitionPhase::LostBeforeLaunch,
            CompetitionPhase::Active,
            CompetitionPhase::LostAfterLaunch,
            CompetitionPhase::UnknownCleanup,
            CompetitionPhase::Timeout,
            CompetitionPhase::Interruption,
        ] {
            for (origin, competitor) in [
                ("editor-receipt", "exact-history"),
                ("exact-history", "editor-receipt"),
            ] {
                for original_retry in [false, true] {
                    for competing_retry in [false, true] {
                        let profile = Profile::new();
                        let store = profile.store();
                        let binding = binding();
                        let saved = verified(&binding);
                        let execution = Execution::default();
                        let baseline = usize::from(original_retry);
                        let prior = original_retry.then(|| eligible(&store, &saved, &execution));
                        let request = match &prior {
                            Some(prior) => retry(&binding, origin, &prior.attempt_id),
                            None => start(&binding, origin),
                        };
                        let original =
                            admitted(store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
                        let after_launch = !matches!(
                            phase,
                            CompetitionPhase::Prelaunch | CompetitionPhase::LostBeforeLaunch
                        );
                        if after_launch {
                            execution.launch(&store, &saved, &original).unwrap();
                        }
                        let end = match phase {
                            CompetitionPhase::UnknownCleanup => Some(EndReason::RenderFailed),
                            CompetitionPhase::Timeout => Some(EndReason::TimedOut),
                            CompetitionPhase::Interruption => Some(EndReason::Interrupted),
                            _ => None,
                        };
                        if let Some(reason) = end {
                            store
                                .end_attempt(&saved, &original.attempt_id, reason, Cleanup::Unknown)
                                .unwrap();
                        }
                        let fresh = if competing_retry {
                            retry(
                                &binding,
                                competitor,
                                prior
                                    .as_ref()
                                    .map_or(&original.attempt_id, |prior| &prior.attempt_id),
                            )
                        } else {
                            start(&binding, competitor)
                        };
                        let preserved = snapshot(profile.path());
                        let cold = profile.store();
                        let checked =
                            confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
                        assert!(!checked.retry_eligible, "{phase:?}");
                        assert_eq!(checked.request, request);
                        assert_eq!(
                            cold.admit(&saved, &fresh, CONFIGURATION, &ARTIFACTS),
                            AdmissionResult::Existing {
                                attempt: Box::new(checked.clone())
                            },
                            "{phase:?}"
                        );
                        assert_eq!(
                            cold.admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
                            AdmissionResult::Replay {
                                attempt: Box::new(checked.clone())
                            }
                        );
                        assert_eq!(
                            cold.check(&saved, &original_check(&fresh), &ARTIFACTS),
                            AdmissionReadback::OperationAbsent {
                                request: Box::new(fresh.clone())
                            }
                        );
                        if end.is_some() {
                            let (pages, coverage) = verified_page_set(&saved, &original.attempt_id);
                            for instance in [&store, &cold] {
                                assert_eq!(
                                    instance.publish_text(
                                        &saved,
                                        &binding.content_digest,
                                        text_evidence(&binding, &pages)
                                    ),
                                    Err(Failure::AttemptFenced)
                                );
                                assert_eq!(
                                    instance.publish_pages(
                                        &saved,
                                        &binding.content_digest,
                                        pages.clone(),
                                        Some(&coverage),
                                        vec![],
                                        &ARTIFACTS
                                    ),
                                    Err(Failure::AttemptFenced)
                                );
                            }
                        }
                        assert_eq!(snapshot(profile.path()), preserved);
                        let work = baseline + usize::from(after_launch);
                        assert_eq!(
                            counts(&cold, &binding, &execution),
                            (baseline + 1, baseline + 1, work, work)
                        );
                        if after_launch {
                            assert_eq!(
                                execution.launch(&cold, &saved, &checked),
                                Err(Failure::AttemptFenced)
                            );
                        } else {
                            execution.launch(&cold, &saved, &checked).unwrap();
                        }
                        assert_eq!(
                            counts(&cold, &binding, &execution),
                            (baseline + 1, baseline + 1, baseline + 1, baseline + 1)
                        );
                        if end.is_some() {
                            cold.confirm_cleanup(&saved, &original.attempt_id, Cleanup::Contained)
                                .unwrap();
                            let explicit =
                                retry(&binding, "after-confirmed-cleanup", &checked.attempt_id);
                            let successor =
                                admitted(cold.admit(&saved, &explicit, CONFIGURATION, &ARTIFACTS));
                            execution.launch(&cold, &saved, &successor).unwrap();
                            assert_eq!(
                                counts(&cold, &binding, &execution),
                                (baseline + 2, baseline + 2, baseline + 2, baseline + 2)
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn unreadable_lost_admission_refuses_competing_actions_and_recovers_by_saved_scope() {
        for (original_entry, competing_entry) in [
            ("editor-receipt", "exact-history"),
            ("exact-history", "editor-receipt"),
        ] {
            for original_retry in [false, true] {
                for competing_retry in [false, true] {
                    let profile = Profile::new();
                    let store = profile.store();
                    let binding = binding();
                    let saved = verified(&binding);
                    let execution = Execution::default();
                    let earlier = original_retry.then(|| eligible(&store, &saved, &execution));
                    let original = match &earlier {
                        Some(prior) => retry(&binding, original_entry, &prior.attempt_id),
                        None => start(&binding, original_entry),
                    };
                    let launched =
                        admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
                    execution.launch(&store, &saved, &launched).unwrap();
                    let set = page_set(&launched.attempt_id);
                    let text = text_evidence(&binding, &set);
                    store
                        .publish_text(&saved, &binding.content_digest, text.clone())
                        .unwrap();
                    let origin_counts = counts(&store, &binding, &execution);
                    let committed = snapshot(profile.path());
                    let file = profile.path().join(RECORD_FILE);
                    fs::write(&file, b"incomplete readback").unwrap();
                    let blocked = snapshot(profile.path());

                    let fresh = if competing_retry {
                        retry(
                            &binding,
                            competing_entry,
                            earlier
                                .as_ref()
                                .map_or(&launched.attempt_id, |prior| &prior.attempt_id),
                        )
                    } else {
                        start(&binding, competing_entry)
                    };
                    let cold = profile.store();
                    assert_eq!(
                        cold.admit(&saved, &fresh, CONFIGURATION, &ARTIFACTS),
                        AdmissionResult::Refused {
                            reason: Failure::InspectionStateUnreadable
                        }
                    );
                    assert_eq!(
                        cold.check(&saved, &saved_check(&binding), &ARTIFACTS),
                        AdmissionReadback::Unconfirmed {
                            reason: Failure::InspectionStateUnreadable
                        }
                    );
                    assert_eq!(snapshot(profile.path()), blocked);

                    fs::write(file, &committed[RECORD_FILE]).unwrap();
                    let recovered =
                        confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
                    assert_eq!(recovered.request, original);
                    assert_eq!(recovered.attempt_id, launched.attempt_id);
                    assert_eq!(recovered.stage, Stage::TextCompared);
                    assert_eq!(recovered.text_evidence, Some(text));
                    assert_eq!(
                        cold.check(&saved, &original_check(&recovered.request), &ARTIFACTS),
                        AdmissionReadback::Confirmed {
                            attempt: Box::new(recovered.clone())
                        }
                    );
                    assert_eq!(
                        cold.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
                        AdmissionResult::Replay {
                            attempt: Box::new(recovered)
                        }
                    );
                    assert_eq!(
                        cold.check(&saved, &original_check(&fresh), &ARTIFACTS),
                        AdmissionReadback::OperationAbsent {
                            request: Box::new(fresh.clone())
                        }
                    );
                    assert_eq!(snapshot(profile.path()), committed);
                    assert_eq!(counts(&cold, &binding, &execution), origin_counts);
                }
            }
        }
    }

    #[test]
    fn timeouts_and_interruptions_fence_late_pages_while_keeping_confirmed_ordered_text() {
        for reason in [EndReason::TimedOut, EndReason::Interrupted] {
            let profile = Profile::new();
            let store = profile.store();
            let binding = binding();
            let saved = verified(&binding);
            let execution = Execution::default();
            let request = start(&binding, "initial-render");
            let launched = admitted(store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
            execution.launch(&store, &saved, &launched).unwrap();
            let (pages, coverage) = verified_page_set(&saved, &launched.attempt_id);
            let text = text_evidence(&binding, &pages);
            store
                .publish_text(&saved, &binding.content_digest, text.clone())
                .unwrap();
            store
                .end_attempt(&saved, &launched.attempt_id, reason, Cleanup::Unknown)
                .unwrap();
            let baseline = snapshot(profile.path());

            let cold = profile.store();
            for instance in [&store, &cold] {
                assert_eq!(
                    instance.publish_pages(
                        &saved,
                        &binding.content_digest,
                        pages.clone(),
                        Some(&coverage),
                        vec![],
                        &ARTIFACTS
                    ),
                    Err(Failure::AttemptFenced)
                );
                assert_eq!(
                    instance.publish_text(&saved, &binding.content_digest, text.clone()),
                    Err(Failure::AttemptFenced)
                );
                let recovered =
                    confirmed(instance.check(&saved, &original_check(&request), &ARTIFACTS));
                assert_eq!(recovered.stage, Stage::TextCompared);
                assert_eq!(
                    recovered.status,
                    AttemptStatus::Ended {
                        reason,
                        cleanup: Cleanup::Unknown
                    }
                );
                assert_eq!(recovered.text_evidence, Some(text.clone()));
                assert!(
                    recovered.text_evidence_current
                        && !recovered.evidence_current
                        && recovered.pages.is_none()
                );
            }
            assert_eq!(snapshot(profile.path()), baseline);
            assert_eq!(execution.counts(), (1, 1));
        }
    }

    #[test]
    fn scoped_check_distinguishes_confirmed_absence_unreadable_state_ambiguous_chain_and_changed_intent()
     {
        let profile = Profile::new();
        let store = profile.store();
        let mut binding = binding();
        binding.lineage = SavedLineage::Legacy {
            proof: LegacyProof::GenericSaveUnderV2,
        };
        let saved = verified(&binding);
        assert_eq!(
            store.check(&saved, &saved_check(&binding), &ARTIFACTS),
            AdmissionReadback::Uninspected
        );
        assert!(snapshot(profile.path()).is_empty());
        let request = start(&binding, "editor-receipt");
        let winner = admitted(store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
        let execution = Execution::default();
        execution.launch(&store, &saved, &winner).unwrap();
        let path = profile.path().join(RECORD_FILE);
        let original = fs::read(&path).unwrap();
        let loaded: serde_json::Value = serde_json::from_slice(&original).unwrap();
        let mut ambiguous = loaded.clone();
        let duplicate = ambiguous["records"][0]["attempts"][0].clone();
        ambiguous["records"][0]["attempts"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        let mut unsupported = loaded.clone();
        unsupported["version"] = (VERSION + 1).into();
        let mut partial = loaded;
        partial["records"][0]["attempts"][0]["stage"] = "pages_ready".into();
        for (corrupt, reason) in [
            (b"\x00".to_vec(), Failure::InspectionStateUnreadable),
            (
                serde_json::to_vec(&partial).unwrap(),
                Failure::InspectionStateUnreadable,
            ),
            (
                serde_json::to_vec(&unsupported).unwrap(),
                Failure::InspectionStateUnreadable,
            ),
            (
                serde_json::to_vec(&ambiguous).unwrap(),
                Failure::AdmissionAmbiguous,
            ),
        ] {
            fs::write(&path, corrupt).unwrap();
            let bytes = snapshot(profile.path());
            let cold = profile.store();
            assert_eq!(
                cold.check(&saved, &saved_check(&binding), &ARTIFACTS),
                AdmissionReadback::Unconfirmed { reason }
            );
            assert_eq!(
                cold.admit(
                    &saved,
                    &start(&binding, "competing"),
                    CONFIGURATION,
                    &ARTIFACTS
                ),
                AdmissionResult::Refused { reason }
            );
            assert_eq!(snapshot(profile.path()), bytes);
        }
        fs::write(path, original).unwrap();
        let mut foreign = binding.clone();
        foreign.opportunity.context = OpportunityContext::Panta {
            panta_context_id: "context".into(),
        };
        assert_eq!(
            store.check(&verified(&foreign), &saved_check(&foreign), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::BindingUnconfirmed
            }
        );
        let changed = retry(&binding, &request.operation_id, &winner.attempt_id);
        assert_eq!(
            store.admit(&saved, &changed, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::ChangedIntent
            }
        );
        let recovered = confirmed(store.check(&saved, &saved_check(&binding), &ARTIFACTS));
        assert_eq!(recovered.request, request);
        assert_eq!(recovered.attempt_id, winner.attempt_id);
        assert_eq!(recovered.stage, Stage::Rendering);
        assert_eq!(execution.counts(), (1, 1));
    }

    fn prepare_pages(store: &InspectionStore, saved: &VerifiedSavedVersion) -> PageSet {
        let initial = admitted(store.admit(
            saved,
            &start(saved.binding(), "start"),
            CONFIGURATION,
            &ARTIFACTS,
        ));
        Execution::default().launch(store, saved, &initial).unwrap();
        publish_attempt_pages(store, saved, &initial.attempt_id)
    }

    fn publish_attempt_pages(
        store: &InspectionStore,
        saved: &VerifiedSavedVersion,
        attempt_id: &str,
    ) -> PageSet {
        let (set, coverage) = verified_page_set(saved, attempt_id);
        let digest = &saved.binding().content_digest;
        store
            .publish_text(saved, digest, text_evidence(saved.binding(), &set))
            .unwrap();
        store
            .publish_pages(
                saved,
                digest,
                set.clone(),
                Some(&coverage),
                vec![],
                &ARTIFACTS,
            )
            .unwrap();
        set
    }

    #[test]
    fn a_valid_admission_chain_proves_the_distinct_losing_operation_is_absent() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let winning = start(&binding, "winning-start");
        let losing = start(&binding, "losing-start");
        let winner = admitted(store.admit(&saved, &winning, CONFIGURATION, &ARTIFACTS));
        let persisted = snapshot(profile.path());
        let cold = profile.store();
        let result = cold.check(&saved, &original_check(&losing), &ARTIFACTS);
        let unrelated = retry(&binding, &losing.operation_id, "unrelated-predecessor");
        assert_eq!(
            cold.check(&saved, &original_check(&unrelated), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::PredecessorUnconfirmed
            }
        );
        assert_eq!(snapshot(profile.path()), persisted);
        assert_eq!(
            confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS)),
            winner
        );
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "outcome": "operation_absent", "request": losing
            })
        );
    }

    fn assert_withdrawn_admission_holds(leaves: &[&str], cleanup_unknown: bool) {
        let profile = Profile::new();
        let withdrawn = tempfile::tempdir().unwrap();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let execution = Execution::default();
        let original = start(&binding, "original-start");
        let winner = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        execution.launch(&store, &saved, &winner).unwrap();
        if cleanup_unknown {
            store
                .end_attempt(
                    &saved,
                    &winner.attempt_id,
                    EndReason::Interrupted,
                    Cleanup::Unknown,
                )
                .unwrap();
        }
        let prior = snapshot(profile.path());
        let prior_read = store.check(&saved, &original_check(&original), &ARTIFACTS);
        let prior_counts = counts(&store, &binding, &execution);
        for leaf in leaves {
            fs::rename(profile.path().join(leaf), withdrawn.path().join(leaf)).unwrap();
        }
        let remaining = snapshot(profile.path());
        assert!(remaining.contains_key(LOCK_FILE));
        assert_eq!(remaining.len(), prior.len() - leaves.len());
        assert_eq!(profile.established_count(), 1);
        let cold = profile.store();
        let binding_read = cold.check(&saved, &saved_check(&binding), &ARTIFACTS);
        let exact_read = cold.check(&saved, &original_check(&original), &ARTIFACTS);
        let retry_result = cold.admit(
            &saved,
            &retry(&binding, "new-retry", &winner.attempt_id),
            CONFIGURATION,
            &ARTIFACTS,
        );
        let start_result = cold.admit(
            &saved,
            &start(&binding, "new-start"),
            CONFIGURATION,
            &ARTIFACTS,
        );
        for result in [&retry_result, &start_result] {
            if let AdmissionResult::Admitted { attempt } = result {
                execution.launch(&cold, &saved, attempt).unwrap();
            }
        }
        let held = if leaves.contains(&RECORD_FILE) && leaves.contains(&ADMISSION_WITNESS_FILE) {
            AdmissionReadback::ReservationHeld {
                reservation: Box::new(profile.reserved_continuation(&binding)),
                publication_fenced: true,
                reason: Failure::InspectionStateUnreadable,
            }
        } else {
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable,
            }
        };
        let refused = AdmissionResult::Refused {
            reason: Failure::InspectionStateUnreadable,
        };
        assert_eq!(
            (
                binding_read,
                exact_read,
                retry_result,
                start_result,
                snapshot(profile.path()) == remaining,
                execution.counts()
            ),
            (held.clone(), held, refused.clone(), refused, true, (1, 1))
        );
        for leaf in leaves {
            fs::rename(withdrawn.path().join(leaf), profile.path().join(leaf)).unwrap();
        }
        assert_eq!(
            cold.check(&saved, &saved_check(&binding), &ARTIFACTS),
            prior_read
        );
        assert_eq!(
            cold.check(&saved, &original_check(&original), &ARTIFACTS),
            prior_read
        );
        assert_eq!(snapshot(profile.path()), prior);
        assert_eq!(counts(&cold, &binding, &execution), prior_counts);
    }

    #[test]
    fn losing_both_admission_leaves_cannot_reinitialize_an_active_inspection() {
        assert_withdrawn_admission_holds(&[RECORD_FILE, ADMISSION_WITNESS_FILE], false);
    }

    #[test]
    fn losing_both_admission_leaves_cannot_bypass_unknown_cleanup() {
        assert_withdrawn_admission_holds(&[RECORD_FILE, ADMISSION_WITNESS_FILE], true);
    }

    fn assert_unpublished_reservation_recovers_only_the_original(lose_reply: bool) {
        for established_store in [false, true] {
            let profile = Profile::new();
            let saved = verified(&binding());
            let binding = saved.binding();
            let execution = Execution::default();
            let mut store = profile.store();
            if established_store {
                let mut other = binding.clone();
                other.file_version_id = "earlier-version".into();
                eligible(&store, &verified(&other), &execution);
            }
            let baseline = counts(&store, binding, &execution);
            let request = start(binding, "reserved-first-start");
            if lose_reply {
                profile.lose_reservation_reply();
            } else {
                store.fail_before_snapshot_publication = true;
            }
            let result = store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS);
            assert_eq!(
                profile.established_count(),
                1 + usize::from(established_store)
            );
            assert_eq!(counts(&store, binding, &execution), baseline);
            let reserved_attempt = profile.reserved_attempt(binding);
            let continuation = profile.reserved_continuation(binding);
            let persisted = snapshot(profile.path());
            profile.withhold_reservation_reads(true);
            let unavailable = AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable,
            };
            assert_eq!(
                profile
                    .store()
                    .check(&saved, &original_check(&request), &ARTIFACTS),
                unavailable
            );
            assert_eq!(snapshot(profile.path()), persisted);
            profile.withhold_reservation_reads(false);
            let mut readbacks = Vec::new();
            for entry in ["Editor receipt", "Document review history"] {
                let reopened = profile.store();
                assert_eq!(
                    reopened.check(&saved, &saved_check(binding), &ARTIFACTS),
                    AdmissionReadback::StartReserved {
                        continuation: Box::new(continuation.clone())
                    },
                    "{entry} recovers the original reservation as reserved"
                );
                for competing in [
                    start(binding, "competing-start"),
                    retry(binding, "competing-retry", "unverified-attempt"),
                ] {
                    assert!(
                        matches!(
                            reopened.admit(&saved, &competing, CONFIGURATION, &ARTIFACTS),
                            AdmissionResult::Refused { .. }
                        ),
                        "{entry} admitted a competing request"
                    );
                }
                readbacks.push(
                    serde_json::to_value(reopened.check(
                        &saved,
                        &original_check(&request),
                        &ARTIFACTS,
                    ))
                    .unwrap(),
                );
                assert_eq!(counts(&reopened, binding, &execution), baseline);
                assert_eq!(snapshot(profile.path()), persisted);
            }
            assert_eq!(
                serde_json::to_value(result).unwrap(),
                serde_json::json!({ "outcome": "unconfirmed", "request": request, "reason": "inspection_state_unreadable" })
            );
            assert_eq!(
                readbacks,
                vec![
                    serde_json::json!({
                        "outcome": "start_reserved", "continuation": continuation
                    });
                    2
                ]
            );

            let reopened = profile.store();
            assert_eq!(
                reopened.continue_admission(
                    &saved,
                    &continuation,
                    &Artifacts {
                        configuration: None,
                        ..ARTIFACTS
                    }
                ),
                AdmissionResult::Refused {
                    reason: Failure::ConfigurationUnavailable,
                }
            );
            assert_eq!(snapshot(profile.path()), persisted);
            let admitted = admitted(reopened.continue_admission(&saved, &continuation, &ARTIFACTS));
            assert_eq!(admitted.request, request);
            assert_eq!(admitted.attempt_id, reserved_attempt);
            assert_eq!(admitted.stage, Stage::Admitted);
            assert_eq!(
                profile.established_count(),
                1 + usize::from(established_store)
            );
            assert_eq!(
                counts(&reopened, binding, &execution),
                (1, 1, baseline.2, baseline.3)
            );
            execution.launch(&reopened, &saved, &admitted).unwrap();
            let cold = profile.store();
            assert!(matches!(
                cold.admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Replay { attempt } if attempt.request == request && attempt.attempt_id == admitted.attempt_id
            ));
            assert!(execution.launch(&cold, &saved, &admitted).is_err());
            assert_eq!(
                counts(&cold, binding, &execution),
                (1, 1, baseline.2 + 1, baseline.3 + 1)
            );
        }
    }

    #[test]
    fn lost_first_start_reservation_acknowledgement_keeps_exact_passive_recovery() {
        assert_unpublished_reservation_recovers_only_the_original(true);
    }

    #[test]
    fn first_start_snapshot_failure_after_reservation_keeps_exact_passive_recovery() {
        assert_unpublished_reservation_recovers_only_the_original(false);
    }

    #[test]
    fn unpublished_start_blocks_cross_binding_retry_and_preserves_original_check() {
        let profile = Profile::new();
        let other = verified(&binding());
        let mut original_binding = binding();
        original_binding.file_version_id = "reserved-version".into();
        let original = verified(&original_binding);
        let store = profile.store();
        let execution = Execution::default();
        let predecessor = eligible(&store, &other, &execution);
        let start = start(original.binding(), "shared-operation");
        let retry = retry(
            other.binding(),
            &start.operation_id,
            &predecessor.attempt_id,
        );
        profile.lose_reservation_reply();
        assert!(matches!(
            store.admit(&original, &start, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { request, .. } if *request == start
        ));
        let before = snapshot(profile.path());
        let cold = profile.store();
        let collision = cold.admit(&other, &retry, CONFIGURATION, &ARTIFACTS);
        assert_eq!(
            (
                collision,
                cold.check(&original, &original_check(&start), &ARTIFACTS),
                counts(&cold, other.binding(), &execution),
            ),
            (
                AdmissionResult::Refused {
                    reason: Failure::ChangedIntent
                },
                AdmissionReadback::StartReserved {
                    continuation: Box::new(profile.reserved_continuation(original.binding()))
                },
                (1, 1, 1, 1),
            )
        );
        assert_eq!(profile.reservation_counts(), (2, 1));
        assert_eq!(snapshot(profile.path()), before);
        let continuation =
            checked_continuation(cold.check(&original, &original_check(&start), &ARTIFACTS));
        let recovered = admitted(cold.continue_admission(&original, &continuation, &ARTIFACTS));
        assert_eq!(
            recovered.attempt_id,
            profile.reserved_attempt(original.binding())
        );
        assert_eq!(counts(&cold, original.binding(), &execution), (1, 1, 1, 1));
        execution.launch(&cold, &original, &recovered).unwrap();
        assert_eq!(counts(&cold, original.binding(), &execution), (1, 1, 2, 2));
    }

    #[test]
    fn published_retry_blocks_cross_binding_start_and_replays_its_original_attempt() {
        let profile = Profile::new();
        let execution = Execution::default();
        let saved = verified(&binding());
        let mut other_binding = binding();
        other_binding.file_version_id = "other-version".into();
        let other = verified(&other_binding);
        let store = profile.store();
        let predecessor = eligible(&store, &saved, &execution);
        let winner = retry(saved.binding(), "shared-operation", &predecessor.attempt_id);
        let winner_attempt = admitted(store.admit(&saved, &winner, CONFIGURATION, &ARTIFACTS));
        let before = snapshot(profile.path());
        let cold = profile.store();
        for (binding, competing) in [
            (&other, start(other.binding(), &winner.operation_id)),
            (&saved, start(saved.binding(), &winner.operation_id)),
            (
                &saved,
                retry(
                    saved.binding(),
                    &winner.operation_id,
                    &winner_attempt.attempt_id,
                ),
            ),
        ] {
            assert_eq!(
                cold.admit(binding, &competing, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Refused {
                    reason: Failure::ChangedIntent
                }
            );
        }
        assert_eq!(
            confirmed(cold.check(&saved, &original_check(&winner), &ARTIFACTS)),
            winner_attempt
        );
        assert_eq!(
            cold.admit(&saved, &winner, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Replay {
                attempt: Box::new(winner_attempt)
            }
        );
        assert_eq!(counts(&cold, saved.binding(), &execution), (2, 2, 1, 1));
        assert_eq!(snapshot(profile.path()), before);
    }

    #[test]
    fn unpublished_start_with_missing_or_replaced_lock_holds_until_original_lock_returns() {
        for replaced in [false, true] {
            let profile = Profile::new();
            let saved = verified(&binding());
            let original = start(saved.binding(), "reserved-start");
            let store = profile.store();
            profile.lose_reservation_reply();
            assert!(matches!(
                store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Unconfirmed { .. }
            ));
            let continuation =
                checked_continuation(store.check(&saved, &original_check(&original), &ARTIFACTS));
            let lock = profile.path().join(LOCK_FILE);
            let original_lock = profile.path().join("detached-lock");
            fs::rename(&lock, &original_lock).unwrap();
            if replaced {
                let mut copy = open_owned(&lock, true, true).unwrap();
                copy.write_all(&fs::read(&original_lock).unwrap()).unwrap();
            }
            let before = snapshot(profile.path());
            let execution = Execution::default();
            for reader in [&store, &profile.store()] {
                let result = reader.check(&saved, &original_check(&original), &ARTIFACTS);
                assert_eq!(
                    result,
                    AdmissionReadback::ReservationHeld {
                        reservation: continuation.clone(),
                        publication_fenced: false,
                        reason: Failure::InspectionStateUnreadable,
                    }
                );
                assert!(matches!(
                    reader.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
                    AdmissionResult::Refused { .. } | AdmissionResult::Unconfirmed { .. }
                ));
                assert_eq!(
                    reader.check(&saved, &saved_check(saved.binding()), &ARTIFACTS),
                    result
                );
                assert!(matches!(
                    reader.continue_admission(&saved, &continuation, &ARTIFACTS),
                    AdmissionResult::Refused { .. } | AdmissionResult::Unconfirmed { .. }
                ));
            }
            assert_eq!(counts(&store, saved.binding(), &execution), (0, 0, 0, 0));
            assert_eq!(profile.reservation_counts(), (1, 0));
            assert_eq!(snapshot(profile.path()), before);
            if replaced {
                fs::remove_file(&lock).unwrap();
            }
            fs::rename(&original_lock, &lock).unwrap();
            assert_eq!(
                profile
                    .store()
                    .check(&saved, &original_check(&original), &ARTIFACTS),
                AdmissionReadback::StartReserved { continuation }
            );
        }
    }

    #[test]
    fn lost_retry_reservation_acknowledgement_holds_before_local_allocation() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let execution = Execution::default();
        let predecessor = eligible(&store, &saved, &execution);
        let original = retry(saved.binding(), "reserved-retry", &predecessor.attempt_id);
        let before = snapshot(profile.path());
        profile.lose_reservation_reply();
        assert!(matches!(
            store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { request, .. } if *request == original
        ));
        assert_eq!(snapshot(profile.path()), before);
        assert_eq!(counts(&store, saved.binding(), &execution), (1, 1, 1, 1));
        let cold = profile.store();
        let mut other_binding = binding();
        other_binding.file_version_id = "other-version".into();
        let other = verified(&other_binding);
        for (binding, competing) in [
            (&other, start(other.binding(), &original.operation_id)),
            (&saved, start(saved.binding(), &original.operation_id)),
            (
                &saved,
                retry(
                    saved.binding(),
                    &original.operation_id,
                    "different-predecessor",
                ),
            ),
        ] {
            assert_eq!(
                cold.admit(binding, &competing, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Refused {
                    reason: Failure::ChangedIntent
                }
            );
        }
        let readback = cold.check(&saved, &original_check(&original), &ARTIFACTS);
        assert_eq!(
            readback,
            AdmissionReadback::RetryReserved {
                continuation: Box::new(profile.reserved_continuation(saved.binding()))
            }
        );
        let original_id = profile.reserved_attempt(saved.binding());
        assert!(
            !confirmed(cold.check(&saved, &original_check(&predecessor.request), &ARTIFACTS))
                .retry_eligible
        );
        assert!(matches!(
            cold.admit(
                &saved,
                &retry(saved.binding(), "competing-retry", &predecessor.attempt_id),
                CONFIGURATION,
                &ARTIFACTS
            ),
            AdmissionResult::Refused { .. } | AdmissionResult::Unconfirmed { .. }
        ));
        assert_eq!(profile.reservation_counts(), (2, 1));
        assert_eq!(snapshot(profile.path()), before);
        let continuation = checked_continuation(readback);
        let admitted = admitted(cold.continue_admission(&saved, &continuation, &ARTIFACTS));
        assert_eq!(admitted.request, original);
        assert_eq!(admitted.attempt_id, original_id);
        assert_eq!(profile.reservation_counts(), (2, 2));
        assert_eq!(counts(&cold, saved.binding(), &execution), (2, 2, 1, 1));
        execution.launch(&cold, &saved, &admitted).unwrap();
        assert_eq!(counts(&cold, saved.binding(), &execution), (2, 2, 2, 2));
    }

    #[test]
    fn retry_absence_and_current_predecessor_require_available_profile_custody() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let execution = Execution::default();
        let predecessor = eligible(&store, &saved, &execution);
        let original = retry(saved.binding(), "disputed-retry", &predecessor.attempt_id);
        let exact = original_check(&original);
        let winner = AdmissionCheck::AdmissionWinner {
            request: original.clone(),
        };
        let before = snapshot(profile.path());
        let cold = profile.store();
        profile.withhold_reservation_reads(true);
        for query in [&exact, &winner] {
            assert_eq!(
                cold.check(&saved, query, &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable
                }
            );
        }
        profile.withhold_reservation_reads(false);
        assert_eq!(
            cold.check(&saved, &exact, &ARTIFACTS),
            AdmissionReadback::OperationAbsent {
                request: Box::new(original.clone())
            }
        );
        assert!(matches!(cold.check(&saved, &winner, &ARTIFACTS),
            AdmissionReadback::RetryPredecessorEligible { request, attempt }
                if *request == original && attempt.attempt_id == predecessor.attempt_id && attempt.retry_eligible));
        assert_eq!(profile.reservation_counts(), (1, 1));
        assert_eq!(counts(&cold, saved.binding(), &execution), (1, 1, 1, 1));
        assert_eq!(snapshot(profile.path()), before);
    }

    #[test]
    fn contradictory_provider_history_cannot_authorize_replay_or_a_fresh_retry() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let execution = Execution::default();
        let predecessor = eligible(&store, &saved, &execution);
        let original = retry(saved.binding(), "published-retry", &predecessor.attempt_id);
        let published = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        profile.forget_latest_reservation();
        let before = snapshot(profile.path());
        let cold = profile.store();
        let competing = retry(saved.binding(), "competing-retry", &published.attempt_id);
        for request in [&original, &competing] {
            assert_eq!(
                cold.admit(&saved, request, CONFIGURATION, &ARTIFACTS),
                AdmissionResult::Refused {
                    reason: Failure::AdmissionAmbiguous
                }
            );
            assert_eq!(
                cold.check(&saved, &original_check(request), &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::AdmissionAmbiguous
                }
            );
        }
        assert_eq!(profile.reservation_counts(), (1, 1));
        assert_eq!(counts(&cold, saved.binding(), &execution), (2, 2, 1, 1));
        assert_eq!(snapshot(profile.path()), before);
    }

    #[test]
    fn a_stale_navigation_cannot_displace_a_distinct_pending_or_committed_visit() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let first = profile.store();
        let pages = prepare_pages(&first, &saved);
        let query = saved_check(saved.binding());
        let original = confirmed(first.check(&saved, &query, &ARTIFACTS)).request;
        let position = |index: usize| ResumePosition {
            evidence: pages.key.clone(),
            page: pages.pages[index].key.clone(),
        };
        let newer = position(1);
        let stale = position(0);
        let writer = profile.store();
        let order = reserved_position(&writer, &saved, &newer, &original.operation_id, 0);
        let pending = snapshot(profile.path());
        let stale_visit = PositionVisit {
            id: "older-navigation".into(),
            predecessor_id: Some("unrelated-earlier-visit".into()),
        };
        assert_eq!(
            first.reserve_position(
                &saved,
                stale.clone(),
                &original.operation_id,
                0,
                stale_visit.clone()
            ),
            PositionReservation::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(snapshot(profile.path()), pending);
        // Even a visit to the same ordinal cannot adopt the other's pending order as its basis.
        assert_eq!(
            first.reserve_position(
                &saved,
                newer.clone(),
                &original.operation_id,
                order.revision,
                stale_visit.clone()
            ),
            PositionReservation::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(snapshot(profile.path()), pending);
        assert_eq!(
            writer.view_page(&saved, newer.clone(), order.clone(), &ARTIFACTS),
            PositionWrite::Saved {
                position: Box::new(newer.clone()),
                order
            }
        );
        let published = snapshot(profile.path());
        for predecessor_id in [None, stale_visit.predecessor_id.clone()] {
            let visit = PositionVisit {
                predecessor_id,
                ..stale_visit.clone()
            };
            assert_eq!(
                first.reserve_position(&saved, stale.clone(), &original.operation_id, 0, visit),
                PositionReservation::Refused {
                    reason: Failure::RevisionChanged
                }
            );
        }
        assert_eq!(snapshot(profile.path()), published);
        let cold = profile.store();
        let restored = confirmed(cold.check(&saved, &query, &ARTIFACTS));
        assert_eq!(restored.position, Some(newer));
        assert_eq!(restored.position_revision, 1);
        assert!(restored.checks.is_empty() && restored.decision.is_none());
        let later = reserved_position(&cold, &saved, &stale, &original.operation_id, 1);
        assert_eq!(later.revision, 2);
        let newer_basis = PositionVisit {
            predecessor_id: later.visit_id.clone(),
            ..stale_visit
        };
        assert_eq!(
            cold.view_page(&saved, stale.clone(), later.clone(), &ARTIFACTS),
            PositionWrite::Saved {
                position: Box::new(stale),
                order: later
            }
        );
        assert_eq!(
            cold.reserve_position(
                &saved,
                restored.position.unwrap(),
                &original.operation_id,
                0,
                newer_basis
            ),
            PositionReservation::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(profile.reservation_counts(), (1, 1));
    }

    #[cfg(unix)]
    fn assert_passive_read_releases_its_profile_lock(
        profile: &Profile,
        saved: &VerifiedSavedVersion,
        query: &AdmissionCheck,
        busy: AdmissionReadback,
        settled: AdmissionReadback,
    ) {
        let store = profile.store();
        let before = snapshot(profile.path());
        let lock = store.bind_lock(None, false).unwrap().unwrap();
        // A fork before exec inherits the open file description, just as this duplicate does.
        let inherited = lock.held.file.try_clone().unwrap();
        assert_eq!(store.check(saved, query, &ARTIFACTS), busy);
        let other_profile = Profile::new();
        assert_ne!(other_profile.path(), profile.path());
        assert_eq!(
            other_profile
                .store()
                .check(saved, &saved_check(saved.binding()), &ARTIFACTS),
            AdmissionReadback::Uninspected
        );
        drop(lock);
        let after_release = store.check(saved, query, &ARTIFACTS);
        assert_eq!(snapshot(profile.path()), before);
        drop(inherited);
        assert_eq!(store.check(saved, query, &ARTIFACTS), settled);
        assert_eq!(after_release, settled);
    }

    #[cfg(unix)]
    #[test]
    fn released_lock_with_an_inherited_handle_allows_exact_retry_recovery() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let predecessor = eligible(&store, &saved, &Execution::default());
        let original = retry(saved.binding(), "reserved-retry", &predecessor.attempt_id);
        profile.lose_reservation_reply();
        assert!(matches!(
            store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { request, .. } if *request == original
        ));
        let continuation = Box::new(profile.reserved_continuation(saved.binding()));
        assert_passive_read_releases_its_profile_lock(
            &profile,
            &saved,
            &original_check(&original),
            AdmissionReadback::ReservationHeld {
                reservation: continuation.clone(),
                publication_fenced: false,
                reason: Failure::InspectionStateUnreadable,
            },
            AdmissionReadback::RetryReserved { continuation },
        );
    }

    #[cfg(unix)]
    #[test]
    fn released_lock_with_an_inherited_handle_allows_settled_passive_check() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let original = start(saved.binding(), "confirmed-start");
        let store = profile.store();
        admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        let query = saved_check(saved.binding());
        let settled = store.check(&saved, &query, &ARTIFACTS);
        assert!(matches!(settled, AdmissionReadback::Confirmed { .. }));
        assert_passive_read_releases_its_profile_lock(
            &profile,
            &saved,
            &query,
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable,
            },
            settled,
        );
    }

    #[cfg(unix)]
    #[test]
    fn released_lock_with_an_inherited_handle_exposes_contradictory_history() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let predecessor = eligible(&store, &saved, &Execution::default());
        let original = retry(saved.binding(), "published-retry", &predecessor.attempt_id);
        admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        profile.forget_latest_reservation();
        assert_passive_read_releases_its_profile_lock(
            &profile,
            &saved,
            &original_check(&original),
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable,
            },
            AdmissionReadback::Unconfirmed {
                reason: Failure::AdmissionAmbiguous,
            },
        );
    }

    #[test]
    fn passive_check_holds_an_unpublished_reservation_while_its_lock_is_occupied() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let original = start(saved.binding(), "reserved-start");
        profile.lose_reservation_reply();
        assert!(matches!(
            store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed { .. }
        ));
        let query = original_check(&original);
        let before = snapshot(profile.path());
        let lock = store.bind_lock(None, false).unwrap().unwrap();
        assert_eq!(
            profile.store().check(&saved, &query, &ARTIFACTS),
            AdmissionReadback::ReservationHeld {
                reservation: Box::new(profile.reserved_continuation(saved.binding())),
                publication_fenced: false,
                reason: Failure::InspectionStateUnreadable
            }
        );
        drop(lock);
        assert_eq!(
            profile.store().check(&saved, &query, &ARTIFACTS),
            AdmissionReadback::StartReserved {
                continuation: Box::new(profile.reserved_continuation(saved.binding()))
            }
        );
        assert_eq!(snapshot(profile.path()), before);
        assert_eq!(profile.reservation_counts(), (1, 0));
    }

    #[test]
    fn definite_first_use_reservation_refusal_leaves_a_distinct_start_available() {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        profile.refuse_reservation();
        let refused = start(binding, "refused-first-start");
        assert_eq!(
            store.admit(&saved, &refused, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        let before = snapshot(profile.path());
        let cold = profile.store();
        assert_eq!(
            cold.check(&saved, &saved_check(binding), &ARTIFACTS),
            AdmissionReadback::Uninspected
        );
        assert!(matches!(
            cold.check(&saved, &original_check(&refused), &ARTIFACTS),
            AdmissionReadback::Unconfirmed { .. }
        ));
        assert_eq!(counts(&cold, binding, &execution), (0, 0, 0, 0));
        assert_eq!(profile.established_count(), 0);
        assert_eq!(snapshot(profile.path()), before);
        let deliberate = start(binding, "fresh-first-start");
        let winner = admitted(cold.admit(&saved, &deliberate, CONFIGURATION, &ARTIFACTS));
        assert_eq!(winner.request, deliberate);
        assert_eq!(counts(&cold, binding, &execution), (1, 1, 0, 0));
        assert_eq!(profile.established_count(), 1);
        execution.launch(&cold, &saved, &winner).unwrap();
        assert_eq!(counts(&cold, binding, &execution), (1, 1, 1, 1));
    }

    fn assert_fenced_original_remains_held(retrying: bool) {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        let request = if retrying {
            let predecessor = eligible(&store, &saved, &execution);
            retry(binding, "fenced-retry", &predecessor.attempt_id)
        } else {
            start(binding, "fenced-start")
        };
        let baseline = counts(&store, binding, &execution);
        profile.lose_publication_fence_reply();
        assert_eq!(
            store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed {
                request: Box::new(request.clone()),
                reason: Failure::InspectionStateUnreadable,
            }
        );
        let before = snapshot(profile.path());
        let proof = profile.reserved_continuation(binding);
        let reservations = if retrying { (2, 2) } else { (1, 1) };
        let mut readbacks = Vec::new();
        for entry in ["Editor receipt", "Document review history"] {
            let cold = profile.store();
            for query in [saved_check(binding), original_check(&request)] {
                readbacks.push((entry, cold.check(&saved, &query, &ARTIFACTS)));
            }
            for competing in [
                start(binding, "fresh-start"),
                retry(binding, "fresh-retry", &proof.attempt_id),
            ] {
                assert!(matches!(
                    cold.admit(&saved, &competing, CONFIGURATION, &ARTIFACTS),
                    AdmissionResult::Refused { .. }
                ));
            }
            assert!(matches!(
                cold.continue_admission(&saved, &proof, &ARTIFACTS),
                AdmissionResult::Unconfirmed { .. }
            ));
            assert!(
                cold.claim_launch(&saved, &request, &proof.attempt_id)
                    .is_err()
            );
            assert_eq!(counts(&cold, binding, &execution), baseline);
            assert_eq!(profile.reservation_counts(), reservations);
            assert_eq!(snapshot(profile.path()), before);
        }
        profile.withhold_reservation_reads(true);
        assert_eq!(
            profile
                .store()
                .check(&saved, &saved_check(binding), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable
            }
        );
        profile.withhold_reservation_reads(false);
        profile.contradict_reservation_custody(true);
        for query in [saved_check(binding), original_check(&request)] {
            assert_eq!(
                profile.store().check(&saved, &query, &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::AdmissionAmbiguous
                }
            );
        }
        profile.contradict_reservation_custody(false);
        assert_eq!(counts(&store, binding, &execution), baseline);
        assert_eq!(profile.reservation_counts(), reservations);
        assert_eq!(snapshot(profile.path()), before);
        for (entry, reply) in readbacks {
            assert_eq!(
                reply,
                AdmissionReadback::ReservationHeld {
                    reservation: Box::new(proof.clone()),
                    publication_fenced: true,
                    reason: Failure::InspectionStateUnreadable,
                },
                "{entry} must keep the original fenced reservation and withhold publication"
            );
        }
    }

    #[test]
    fn cold_check_attributes_fenced_start_after_publication_acknowledgement_loss() {
        assert_fenced_original_remains_held(false);
    }

    #[test]
    fn cold_check_attributes_fenced_retry_after_publication_acknowledgement_loss() {
        assert_fenced_original_remains_held(true);
    }

    fn assert_snapshot_cut_readback(retrying: bool, exact: bool) {
        let profile = Profile::new();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        let mut interrupted = profile.store();
        let predecessor = retrying.then(|| eligible(&interrupted, &saved, &execution));
        let original = match &predecessor {
            Some(prior) => retry(binding, "interrupted-retry", &prior.attempt_id),
            None => start(binding, "interrupted-first-start"),
        };
        let prior_files = snapshot(profile.path());
        assert_eq!(
            counts(&interrupted, binding, &execution),
            if retrying { (1, 1, 1, 1) } else { (0, 0, 0, 0) }
        );
        interrupted.fail_after_witness_sync = true;
        assert_eq!(
            interrupted.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed {
                request: Box::new(original.clone()),
                reason: Failure::InspectionStateUnreadable,
            }
        );
        let entry = profile.reserved_entry(binding);
        assert_eq!(entry.phase, ReservationPhase::PublicationFenced);
        assert_eq!(entry.reservation.first_snapshot, !retrying);
        let proof = entry.reservation.continuation().unwrap();
        assert_eq!(proof.request, original);
        let before = snapshot(profile.path());
        assert_eq!(
            before[ADMISSION_WITNESS_FILE],
            entry.reservation.store_witness.as_bytes()
        );
        assert_eq!(before.get(RECORD_FILE), prior_files.get(RECORD_FILE));
        let reservations = if retrying { (2, 2) } else { (1, 1) };
        assert_eq!(profile.reservation_counts(), reservations);

        let mut queries = vec![saved_check(binding)];
        if exact {
            queries = vec![
                original_check(&original),
                AdmissionCheck::OriginalReservation {
                    reservation: proof.clone(),
                },
            ];
        }
        let mut observed = Vec::new();
        for label in ["Editor receipt", "Document review history"] {
            let cold = profile.store();
            for query in &queries {
                observed.push((label, query, cold.check(&saved, query, &ARTIFACTS)));
            }
            if let Some(prior) = &predecessor {
                let historical =
                    confirmed(cold.check(&saved, &original_check(&prior.request), &ARTIFACTS));
                assert_eq!(historical.attempt_id, prior.attempt_id);
                assert!(!historical.retry_eligible);
            }
            for competing in [
                start(binding, "competing-start"),
                retry(
                    binding,
                    "competing-retry",
                    original.intent.predecessor().unwrap_or(&proof.attempt_id),
                ),
            ] {
                assert!(matches!(
                    cold.admit(&saved, &competing, CONFIGURATION, &ARTIFACTS),
                    AdmissionResult::Refused { .. }
                ));
            }
            for reply in [
                cold.admit(&saved, &original, CONFIGURATION, &ARTIFACTS),
                cold.continue_admission(&saved, &proof, &ARTIFACTS),
            ] {
                assert!(matches!(
                    reply,
                    AdmissionResult::Refused {
                        reason: Failure::InspectionStateUnreadable
                    } | AdmissionResult::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable,
                        ..
                    }
                ));
            }
            assert!(
                cold.claim_launch(&saved, &original, &proof.attempt_id)
                    .is_err()
            );
            assert_eq!(execution.counts(), if retrying { (1, 1) } else { (0, 0) });
            assert_eq!(snapshot(profile.path()), before);
            assert_eq!(profile.reservation_counts(), reservations);
        }
        let check_unconfirmed = |store: &InspectionStore, reason| {
            for query in &queries {
                assert_eq!(
                    store.check(&saved, query, &ARTIFACTS),
                    AdmissionReadback::Unconfirmed { reason }
                );
            }
        };
        let cold = profile.store();
        let unreadable = Failure::InspectionStateUnreadable;
        check_unconfirmed(&InspectionStore::new(profile.path(), None), unreadable);
        profile.withhold_reservation_reads(true);
        check_unconfirmed(&cold, unreadable);
        profile.withhold_reservation_reads(false);
        profile.contradict_reservation_custody(true);
        check_unconfirmed(&cold, Failure::AdmissionAmbiguous);
        profile.contradict_reservation_custody(false);
        if !retrying {
            let lock_path = profile.path().join(LOCK_FILE);
            let lock = open_owned(&lock_path, true, false).unwrap();
            lock.lock().unwrap();
            check_unconfirmed(&cold, unreadable);
            drop(lock);
            let detached = tempfile::tempdir().unwrap();
            let original_lock = detached.path().join(LOCK_FILE);
            fs::rename(&lock_path, &original_lock).unwrap();
            fs::write(&lock_path, &before[LOCK_FILE]).unwrap();
            check_unconfirmed(&cold, unreadable);
            fs::remove_file(&lock_path).unwrap();
            fs::rename(&original_lock, &lock_path).unwrap();

            let witness = profile.path().join(ADMISSION_WITNESS_FILE);
            fs::write(&witness, Uuid::new_v4().as_bytes()).unwrap();
            check_unconfirmed(&cold, unreadable);
            fs::write(&witness, &before[ADMISSION_WITNESS_FILE]).unwrap();
        }
        assert_eq!(snapshot(profile.path()), before);
        assert_eq!(profile.reservation_counts(), reservations);
        assert_eq!(profile.reserved_entry(binding), entry);
        for (label, query, reply) in observed {
            assert_eq!(
                reply,
                AdmissionReadback::ReservationHeld {
                    reservation: Box::new(proof.clone()),
                    publication_fenced: true,
                    reason: unreadable,
                },
                "{label} must keep the original fenced reservation and hold snapshot publication for {query:?}"
            );
        }
    }

    #[test]
    fn saved_binding_check_recovers_fenced_first_start_with_only_its_synced_witness() {
        assert_snapshot_cut_readback(false, false);
    }

    #[test]
    fn exact_check_recovers_fenced_first_start_with_only_its_synced_witness() {
        assert_snapshot_cut_readback(false, true);
    }

    #[test]
    fn fenced_retry_before_snapshot_replacement_keeps_its_exact_predecessor_and_zero_new_effects() {
        assert_snapshot_cut_readback(true, false);
        assert_snapshot_cut_readback(true, true);
    }

    #[test]
    fn a_lost_snapshot_claim_reply_holds_witness_only_state_without_proof_of_nonpublication() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let binding = saved.binding();
        let request = start(binding, "start-with-lost-snapshot-claim-reply");
        profile.lose_snapshot_claim_reply();
        assert_eq!(
            profile
                .store()
                .admit(&saved, &request, CONFIGURATION, &ARTIFACTS),
            AdmissionResult::Unconfirmed {
                request: Box::new(request.clone()),
                reason: Failure::InspectionStateUnreadable,
            }
        );
        let entry = profile.reserved_entry(binding);
        assert_eq!(entry.phase, ReservationPhase::SnapshotPublicationClaimed);
        let files = snapshot(profile.path());
        assert!(!files.contains_key(RECORD_FILE));
        assert_eq!(
            files[ADMISSION_WITNESS_FILE],
            entry.reservation.store_witness.as_bytes()
        );
        let cold = profile.store();
        let proof = profile.reserved_continuation(binding);
        for query in [
            saved_check(binding),
            original_check(&request),
            AdmissionCheck::OriginalReservation {
                reservation: proof.clone(),
            },
        ] {
            assert_eq!(
                cold.check(&saved, &query, &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable
                }
            );
        }
        assert_eq!(
            cold.continue_admission(&saved, &proof, &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert!(
            cold.claim_launch(&saved, &request, &proof.attempt_id)
                .is_err()
        );
        assert_eq!(profile.reservation_counts(), (1, 1));
        assert_eq!(profile.reserved_entry(binding), entry);
        assert_eq!(snapshot(profile.path()), files);
    }

    #[test]
    fn passive_check_holds_a_busy_first_admission_before_provider_reservation() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let binding = saved.binding();
        let execution = Execution::default();
        let request = start(binding, "first-start");
        let (entered, release) = profile.pause_before_reservation();
        profile.refuse_reservation();
        let (before, during, readbacks, effects, reservations, admission) =
            thread::scope(|scope| {
                let admission =
                    scope.spawn(|| store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
                entered.recv_timeout(Duration::from_secs(5)).unwrap();
                let before = snapshot(profile.path());
                let readbacks = ["Editor receipt", "Document review history"].map(|entry| {
                    let reader = profile.store();
                    let results = [saved_check(binding), original_check(&request)]
                        .map(|query| reader.check(&saved, &query, &ARTIFACTS));
                    (entry, results)
                });
                let during = snapshot(profile.path());
                let effects = counts(&store, binding, &execution);
                let reservations = profile.reservation_counts();
                release.send(()).unwrap();
                (
                    before,
                    during,
                    readbacks,
                    effects,
                    reservations,
                    admission.join().unwrap(),
                )
            });
        assert_eq!(
            before.keys().map(String::as_str).collect::<Vec<_>>(),
            [LOCK_FILE]
        );
        assert_eq!(during, before);
        assert_eq!(effects, (0, 0, 0, 0));
        assert_eq!(reservations, (0, 0));
        assert_eq!(
            admission,
            AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(
            profile
                .store()
                .check(&saved, &saved_check(binding), &ARTIFACTS),
            AdmissionReadback::Uninspected
        );
        assert_eq!(snapshot(profile.path()), before);
        for (entry, results) in readbacks {
            assert_eq!(
                results,
                [
                    AdmissionReadback::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable
                    },
                    AdmissionReadback::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable
                    }
                ],
                "{entry} must hold while first admission owns the lock"
            );
        }
    }

    #[test]
    fn passive_check_holds_an_unreadable_first_admission_lock_while_provider_history_is_unused() {
        let profile = Profile::new();
        let saved = verified(&binding());
        let store = profile.store();
        let binding = saved.binding();
        let execution = Execution::default();
        let request = start(binding, "first-start");
        let mut lock = open_owned(&profile.path().join(LOCK_FILE), true, true).unwrap();
        lock.write_all(b"invalid lock witness").unwrap();
        let before = snapshot(profile.path());
        let readbacks = [saved_check(binding), original_check(&request)]
            .map(|query| profile.store().check(&saved, &query, &ARTIFACTS));
        assert_eq!(snapshot(profile.path()), before);
        assert_eq!(counts(&store, binding, &execution), (0, 0, 0, 0));
        assert_eq!(profile.reservation_counts(), (0, 0));
        assert!(
            readbacks.iter().all(|reply| matches!(
                reply,
                AdmissionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable
                }
            )),
            "an unreadable lock cannot establish unused scope: {readbacks:?}"
        );
    }

    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    #[test]
    fn prelaunch_refusal_requires_the_exact_request_and_can_win_before_launch() {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let execution = Execution::default();
        let request = start(saved.binding(), "original-preflight");
        let attempt = admitted(store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
        let before = snapshot(profile.path());
        let different = start(saved.binding(), "different-preflight");
        assert_eq!(
            store.refuse_unclaimed_launch(
                &saved,
                &different,
                &attempt.attempt_id,
                EndReason::CustodyUnconfirmed,
            ),
            Err(Failure::ChangedIntent)
        );
        assert_eq!(snapshot(profile.path()), before);
        store
            .refuse_unclaimed_launch(
                &saved,
                &request,
                &attempt.attempt_id,
                EndReason::CustodyUnconfirmed,
            )
            .unwrap();
        assert_eq!(
            store.claim_launch(&saved, &request, &attempt.attempt_id),
            Err(Failure::AttemptFenced)
        );
        let cold = profile.store();
        let held = confirmed(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        assert_eq!(held.stage, Stage::Admitted);
        assert_eq!(
            held.status,
            AttemptStatus::Ended {
                reason: EndReason::CustodyUnconfirmed,
                cleanup: Cleanup::Exited,
            }
        );
        assert!(held.retry_eligible);
        assert_eq!(counts(&cold, saved.binding(), &execution), (1, 1, 0, 0));
        let next = retry(
            saved.binding(),
            "deliberate-preflight-retry",
            &attempt.attempt_id,
        );
        let admitted = admitted(cold.admit(&saved, &next, CONFIGURATION, &ARTIFACTS));
        execution.launch(&cold, &saved, &admitted).unwrap();
        assert_eq!(counts(&cold, saved.binding(), &execution), (2, 2, 1, 1));
    }

    #[test]
    fn definitely_refused_retry_reads_the_exact_eligible_predecessor_without_allocating() {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        let first = eligible(&store, &saved, &execution);
        let refused = retry(binding, "refused-retry", &first.attempt_id);
        assert_eq!(
            store.admit(&saved, &refused, "invalid-configuration", &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::EvidenceUnconfirmed
            }
        );
        let before = snapshot(profile.path());
        let cold = profile.store();
        let predecessor = confirmed(cold.check(&saved, &saved_check(binding), &ARTIFACTS));
        assert!(predecessor.retry_eligible);
        let proof = cold.check(
            &saved,
            &AdmissionCheck::AdmissionWinner {
                request: refused.clone(),
            },
            &ARTIFACTS,
        );
        assert_eq!(counts(&cold, binding, &execution), (1, 1, 1, 1));
        assert_eq!(snapshot(profile.path()), before);
        assert_eq!(
            serde_json::to_value(proof).unwrap(),
            serde_json::json!({
                "outcome": "retry_predecessor_eligible", "request": refused, "attempt": predecessor,
            })
        );
        let deliberate = retry(binding, "new-deliberate-retry", &first.attempt_id);
        let next = admitted(cold.admit(&saved, &deliberate, CONFIGURATION, &ARTIFACTS));
        assert_eq!(next.request, deliberate);
        assert_eq!(counts(&cold, binding, &execution), (2, 2, 1, 1));
        execution.launch(&cold, &saved, &next).unwrap();
        assert_eq!(counts(&cold, binding, &execution), (2, 2, 2, 2));
    }

    fn assert_published_sync_failure_is_disputed(retry_first: bool) {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        let request = if retry_first {
            let predecessor = eligible(&store, &saved, &execution);
            retry(binding, "sync-disputed-retry", &predecessor.attempt_id)
        } else {
            start(binding, "sync-disputed-start")
        };
        let baseline = counts(&store, binding, &execution);
        assert_eq!(
            store.admit(&saved, &request, "invalid-configuration", &ARTIFACTS),
            AdmissionResult::Refused {
                reason: Failure::EvidenceUnconfirmed
            }
        );
        assert_eq!(counts(&store, binding, &execution), baseline);
        assert_eq!(profile.established_count(), usize::from(retry_first));
        let mut faulting = profile.store();
        faulting.fail_published_snapshot_sync = true;
        let result = faulting.admit(&saved, &request, CONFIGURATION, &ARTIFACTS);
        let persisted = snapshot(profile.path());
        let cold = profile.store();
        let original = confirmed(cold.check(&saved, &original_check(&request), &ARTIFACTS));
        assert_eq!(original.request, request);
        assert_eq!(original.stage, Stage::Admitted);
        assert_eq!(
            confirmed(cold.check(&saved, &saved_check(binding), &ARTIFACTS)),
            original
        );
        assert_eq!(
            counts(&cold, binding, &execution),
            (baseline.0 + 1, baseline.1 + 1, baseline.2, baseline.3)
        );
        assert_eq!(snapshot(profile.path()), persisted);
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({ "outcome": "unconfirmed", "request": request, "reason": "inspection_state_unreadable" })
        );
    }

    #[test]
    fn start_snapshot_sync_failure_after_publication_reports_the_exact_dispute() {
        assert_published_sync_failure_is_disputed(false);
    }

    #[test]
    fn retry_snapshot_sync_failure_after_publication_reports_the_exact_dispute() {
        assert_published_sync_failure_is_disputed(true);
    }

    #[test]
    fn passive_winner_check_finds_the_retry_child_of_the_actual_predecessor_after_a_successor() {
        let profile = Profile::new();
        let store = profile.store();
        let saved = verified(&binding());
        let binding = saved.binding();
        let execution = Execution::default();
        let first = eligible(&store, &saved, &execution);
        let winner_request = retry(binding, "winning-retry", &first.attempt_id);
        let winner = admitted(store.admit(&saved, &winner_request, CONFIGURATION, &ARTIFACTS));
        execution.launch(&store, &saved, &winner).unwrap();
        let text = text_evidence(binding, &page_set(&winner.attempt_id));
        store
            .publish_text(&saved, &binding.content_digest, text.clone())
            .unwrap();
        store
            .end_attempt(
                &saved,
                &winner.attempt_id,
                EndReason::RenderFailed,
                Cleanup::Exited,
            )
            .unwrap();
        let successor_request = retry(binding, "later-retry", &winner.attempt_id);
        let successor =
            admitted(store.admit(&saved, &successor_request, CONFIGURATION, &ARTIFACTS));
        execution.launch(&store, &saved, &successor).unwrap();
        store
            .end_attempt(
                &saved,
                &successor.attempt_id,
                EndReason::RenderFailed,
                Cleanup::Exited,
            )
            .unwrap();
        let losing = retry(binding, "losing-retry", &first.attempt_id);
        let cold = profile.store();
        let prior = snapshot(profile.path());
        assert_eq!(counts(&cold, binding, &execution), (3, 3, 3, 3));
        assert_eq!(
            cold.check(&saved, &original_check(&losing), &ARTIFACTS),
            AdmissionReadback::OperationAbsent {
                request: Box::new(losing.clone())
            }
        );
        let current = confirmed(cold.check(&saved, &saved_check(binding), &ARTIFACTS));
        assert_eq!(current.request, successor_request);
        assert!(current.retry_eligible);
        let query = AdmissionCheck::AdmissionWinner {
            request: losing.clone(),
        };
        let wire = serde_json::json!({ "kind": "admission_winner", "request": losing });
        assert_eq!(
            serde_json::from_value::<AdmissionCheck>(wire).unwrap(),
            query
        );
        let historical = confirmed(cold.check(&saved, &query, &ARTIFACTS));
        assert_eq!(historical.request, winner_request);
        assert_eq!(historical.attempt_id, winner.attempt_id);
        assert!(!historical.retry_eligible);
        assert_eq!(historical.text_evidence, Some(text));
        assert!(historical.text_evidence_current);

        let unrelated = retry(binding, "unrelated-retry", "unverified-predecessor");
        for (request, reason) in [
            (unrelated, Failure::PredecessorUnconfirmed),
            (successor_request, Failure::ChangedIntent),
        ] {
            assert_eq!(
                cold.check(
                    &saved,
                    &AdmissionCheck::AdmissionWinner { request },
                    &ARTIFACTS
                ),
                AdmissionReadback::Unconfirmed { reason }
            );
        }
        assert_eq!(snapshot(profile.path()), prior);
        assert_eq!(counts(&cold, binding, &execution), (3, 3, 3, 3));
    }

    #[test]
    fn withdrawn_snapshot_cannot_reinitialize_an_active_inspection() {
        assert_withdrawn_admission_holds(&[RECORD_FILE], false);
    }

    #[test]
    fn withdrawn_snapshot_cannot_bypass_unknown_cleanup() {
        assert_withdrawn_admission_holds(&[RECORD_FILE], true);
    }

    #[test]
    fn a_lock_without_prior_admission_preserves_first_use_and_passive_reads() {
        for lock_only in [false, true] {
            let profile = Profile::new();
            let store = profile.store();
            let binding = binding();
            let saved = verified(&binding);
            let execution = Execution::default();
            let request = start(&binding, "first-start");
            if lock_only {
                assert_eq!(
                    store.admit(&saved, &request, "invalid-configuration", &ARTIFACTS),
                    AdmissionResult::Refused {
                        reason: Failure::EvidenceUnconfirmed
                    }
                );
            }
            let before = snapshot(profile.path());
            assert_eq!(before.len(), usize::from(lock_only));
            assert_eq!(before.contains_key(LOCK_FILE), lock_only);
            assert_eq!(
                store.check(&saved, &saved_check(&binding), &ARTIFACTS),
                AdmissionReadback::Uninspected
            );
            assert_eq!(
                store.check(&saved, &original_check(&request), &ARTIFACTS),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::OperationUnobserved
                }
            );
            assert_eq!(snapshot(profile.path()), before);
            let winner = admitted(store.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
            assert_eq!(counts(&store, &binding, &execution), (1, 1, 0, 0));
            let bytes = snapshot(profile.path());
            let data: Snapshot = serde_json::from_slice(&bytes[RECORD_FILE]).unwrap();
            assert_eq!(
                data.admission_witness.as_bytes(),
                bytes[ADMISSION_WITNESS_FILE].as_slice()
            );
            assert_eq!(data.records[0].attempts[0].id, winner.attempt_id);
            execution.launch(&store, &saved, &winner).unwrap();
            assert_eq!(counts(&store, &binding, &execution), (1, 1, 1, 1));
        }
    }

    #[test]
    fn an_unused_binding_cannot_replace_the_missing_shared_inspection_snapshot() {
        let profile = Profile::new();
        let withdrawn = tempfile::tempdir().unwrap();
        let store = profile.store();
        let original_binding = binding();
        let saved = verified(&original_binding);
        let mut other_binding = original_binding.clone();
        other_binding.file_version_id = "other-saved-version".into();
        let other_saved = verified(&other_binding);
        let original = start(&original_binding, "established-start");
        let other = start(&other_binding, "other-start");
        let winner = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        let execution = Execution::default();
        execution.launch(&store, &saved, &winner).unwrap();
        let prior = store.check(&saved, &original_check(&original), &ARTIFACTS);
        for leaf in [RECORD_FILE, ADMISSION_WITNESS_FILE] {
            fs::rename(profile.path().join(leaf), withdrawn.path().join(leaf)).unwrap();
        }
        let remaining = snapshot(profile.path());
        let cold = profile.store();
        let read = cold.check(&other_saved, &saved_check(&other_binding), &ARTIFACTS);
        let admission = cold.admit(&other_saved, &other, CONFIGURATION, &ARTIFACTS);
        assert_eq!(
            (read, admission),
            (
                AdmissionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable
                },
                AdmissionResult::Refused {
                    reason: Failure::InspectionStateUnreadable
                },
            ),
            "binding-level first use cannot authorize replacing the whole established snapshot"
        );
        assert_eq!(snapshot(profile.path()), remaining);
        assert_eq!(profile.established_count(), 1);
        assert_eq!(execution.counts(), (1, 1));
        for leaf in [RECORD_FILE, ADMISSION_WITNESS_FILE] {
            fs::rename(withdrawn.path().join(leaf), profile.path().join(leaf)).unwrap();
        }
        assert_eq!(
            cold.check(&saved, &original_check(&original), &ARTIFACTS),
            prior
        );
        assert_eq!(
            cold.check(&other_saved, &saved_check(&other_binding), &ARTIFACTS),
            AdmissionReadback::Uninspected
        );
        let admitted_other = admitted(cold.admit(&other_saved, &other, CONFIGURATION, &ARTIFACTS));
        assert_eq!(admitted_other.request, other);
        assert_eq!(
            cold.check(&saved, &original_check(&original), &ARTIFACTS),
            prior
        );
        assert_eq!(profile.established_count(), 2);
        assert_eq!(counts(&cold, &original_binding, &execution), (1, 1, 1, 1));
        assert_eq!(counts(&cold, &other_binding, &execution), (1, 1, 1, 1));
    }

    #[test]
    fn empty_or_lock_only_storage_without_positive_history_cannot_prove_first_use() {
        for lock_only in [false, true] {
            let profile = Profile::new();
            if lock_only {
                open_owned(&profile.path().join(LOCK_FILE), true, true).unwrap();
            }
            let store = InspectionStore::new(profile.path(), None);
            let saved = verified(&binding());
            let request = start(saved.binding(), "new-start");
            let retry = retry(saved.binding(), "new-retry", "unverified-predecessor");
            let bytes = snapshot(profile.path());
            for query in [saved_check(saved.binding()), original_check(&request)] {
                assert_eq!(
                    store.check(&saved, &query, &ARTIFACTS),
                    AdmissionReadback::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable
                    }
                );
            }
            for intent in [&request, &retry] {
                assert_eq!(
                    store.admit(&saved, intent, CONFIGURATION, &ARTIFACTS),
                    AdmissionResult::Refused {
                        reason: Failure::InspectionStateUnreadable
                    }
                );
            }
            assert_eq!(snapshot(profile.path()), bytes);
            assert_eq!(profile.established_count(), 0);

            let proven = profile.store();
            assert_eq!(
                proven.check(&saved, &saved_check(saved.binding()), &ARTIFACTS),
                AdmissionReadback::Uninspected
            );
            assert_eq!(profile.established_count(), 0);
            let receipt = admitted(proven.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
            assert_eq!(receipt.request, request);
            assert_eq!(profile.established_count(), 1);
            assert_eq!(
                counts(&proven, saved.binding(), &Execution::default()),
                (1, 1, 0, 0)
            );
        }
    }

    #[test]
    fn an_established_snapshot_requires_its_intact_admission_witness() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let execution = Execution::default();
        let original = start(&binding, "established-start");
        let winner = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
        execution.launch(&store, &saved, &winner).unwrap();
        let established = snapshot(profile.path());
        let witness = &established[ADMISSION_WITNESS_FILE];
        let wrong_witness = Uuid::new_v4();
        let path = profile.path().join(ADMISSION_WITNESS_FILE);
        for fault in [
            Some(&[][..]),
            Some(&witness[..15]),
            Some(wrong_witness.as_bytes().as_slice()),
            None,
        ] {
            if let Some(bytes) = fault {
                fs::write(&path, bytes).unwrap();
            } else {
                fs::remove_file(&path).unwrap();
            }
            let blocked = snapshot(profile.path());
            let cold = profile.store();
            for query in [saved_check(&binding), original_check(&original)] {
                assert_eq!(
                    cold.check(&saved, &query, &ARTIFACTS),
                    AdmissionReadback::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable
                    }
                );
            }
            assert_eq!(
                cold.admit(
                    &saved,
                    &start(&binding, "fresh-start"),
                    CONFIGURATION,
                    &ARTIFACTS
                ),
                AdmissionResult::Refused {
                    reason: Failure::InspectionStateUnreadable
                }
            );
            assert_eq!(snapshot(profile.path()), blocked);
            assert_eq!(execution.counts(), (1, 1));
        }
        fs::remove_file(profile.path().join(LOCK_FILE)).unwrap();
        fs::remove_file(profile.path().join(RECORD_FILE)).unwrap();
        let mut witness_file = open_owned(&path, true, true).unwrap();
        witness_file.write_all(witness).unwrap();
        let witness_only = snapshot(profile.path());
        assert_eq!(
            store.check(&saved, &saved_check(&binding), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(
            store.admit(
                &saved,
                &start(&binding, "fresh-start"),
                CONFIGURATION,
                &ARTIFACTS
            ),
            AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(snapshot(profile.path()), witness_only);
        assert_eq!(execution.counts(), (1, 1));
    }

    #[test]
    fn failed_first_snapshot_publication_leaves_a_durable_hold_without_launch_authority() {
        let input = Profile::new();
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let request = start(&binding, "first-start");
        let source = input.store();
        admitted(source.admit(&saved, &request, CONFIGURATION, &ARTIFACTS));
        let snapshot_to_publish = source.load_snapshot().unwrap().unwrap();
        let lock = open_owned(&profile.path().join(LOCK_FILE), true, true).unwrap();
        lock.lock().unwrap();
        let lock_owner = StoreFile::bind(profile.path(), LOCK_FILE, true).unwrap();
        let destination = profile.path().join(RECORD_FILE);
        fs::create_dir(&destination).unwrap();
        assert_eq!(
            store.save(&snapshot_to_publish, &lock_owner, true, None, || Ok(())),
            Err(ChangeFailure::Refused(Failure::InspectionStateUnreadable))
        );
        fs::remove_dir(&destination).unwrap();
        drop(lock);
        let persisted = snapshot(profile.path());
        assert_eq!(persisted.len(), 2);
        assert_eq!(
            persisted[ADMISSION_WITNESS_FILE],
            snapshot_to_publish.admission_witness.as_bytes()
        );
        let cold = profile.store();
        let execution = Execution::default();
        let result = cold.admit(&saved, &request, CONFIGURATION, &ARTIFACTS);
        if let AdmissionResult::Admitted { attempt } = &result {
            execution.launch(&cold, &saved, attempt).unwrap();
        }
        assert_eq!(
            result,
            AdmissionResult::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(
            cold.check(&saved, &original_check(&request), &ARTIFACTS),
            AdmissionReadback::Unconfirmed {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(snapshot(profile.path()), persisted);
        assert_eq!(execution.counts(), (0, 0));
    }

    #[test]
    fn cold_binding_preserves_the_exact_durable_refusal_for_passive_decision_check() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let set = prepare_pages(&store, &saved);
        let revision = credit_all(&store, &saved, &set);
        let request = reviewed(&binding, &set, "refused-review", revision);
        assert_eq!(
            store.begin_decision(&saved, &request, &ARTIFACTS),
            DecisionReadback::Pending {
                request: request.clone()
            }
        );
        let refused = DecisionReadback::Refused {
            request: request.clone(),
            reason: Failure::EvidenceUnconfirmed,
        };
        assert_eq!(
            store.settle_decision(&saved, &request, &reviewer(), &Artifacts::MISSING_PAGES),
            refused
        );

        let persisted = snapshot(profile.path());
        let cold = profile.store();
        let recovered = confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
        assert!(recovered.evidence_current);
        assert!(set.has_all_checks(&recovered.checks));
        assert_eq!(recovered.settlement_revision, revision);
        assert!(recovered.decision.is_none());
        assert_eq!(cold.check_decision(&saved, &request), refused);
        let mut changed_pages = request.clone();
        changed_pages.evidence.page_set_digest = "9".repeat(64);
        assert_eq!(
            cold.check_decision(&saved, &changed_pages),
            DecisionReadback::Unconfirmed {
                reason: Failure::ChangedIntent
            }
        );
        assert_eq!(snapshot(profile.path()), persisted);
        assert_eq!(
            serde_json::to_value(recovered).unwrap()["decisionRecovery"],
            serde_json::to_value(refused).unwrap()
        );
    }

    #[test]
    fn a_complete_flag_cannot_settle_review_for_a_substituted_page_set() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let mut set = prepare_pages(&store, &saved);
        let revision = credit_all(&store, &saved, &set);
        let original = fs::read(profile.path().join(RECORD_FILE)).unwrap();
        let mut persisted: serde_json::Value = serde_json::from_slice(&original).unwrap();
        set.pages[0].key.image_digest = sha256(b"unrelated page image");
        let attempt = &mut persisted["records"][0]["attempts"][0];
        attempt["pages"] = serde_json::to_value(&set).unwrap();
        for check in attempt["checks"].as_array_mut().unwrap() {
            if check["page"]["ordinal"] == 1 {
                check["page"] = serde_json::to_value(&set.pages[0].key).unwrap();
            }
        }
        fs::write(
            profile.path().join(RECORD_FILE),
            serde_json::to_vec(&persisted).unwrap(),
        )
        .unwrap();
        let cold = profile.store();
        let submitted = reviewed(&binding, &set, "review-substituted-pages", revision);
        let begin = cold.begin_decision(&saved, &submitted, &ARTIFACTS);
        let result = if matches!(begin, DecisionReadback::Pending { .. }) {
            cold.settle_decision(&saved, &submitted, &reviewer(), &ARTIFACTS)
        } else {
            begin
        };
        assert!(
            matches!(
                result,
                DecisionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable
                }
            ),
            "substituted page set was allowed to reach or settle a decision: {result:?}"
        );
    }

    fn credit_all(store: &InspectionStore, saved: &VerifiedSavedVersion, set: &PageSet) -> u32 {
        let mut revision = 0;
        for page in &set.pages {
            for kind in CheckKind::required(page.key.ordinal, set.pages.len()) {
                revision = store
                    .record_check(
                        saved,
                        &set.key,
                        PageCheck {
                            page: page.key.clone(),
                            kind,
                            state: CheckState::Completed,
                        },
                        &ARTIFACTS,
                    )
                    .unwrap();
            }
        }
        revision
    }

    #[test]
    fn late_older_position_is_refused_after_newer_publication_with_or_without_acknowledgement() {
        for lose_acknowledgement in [false, true] {
            let profile = Profile::new();
            let store = profile.store();
            let binding = binding();
            let saved = verified(&binding);
            let original = start(&binding, "ordered-page-inspection");
            let attempt = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
            let execution = Execution::default();
            execution.launch(&store, &saved, &attempt).unwrap();
            let pages = publish_attempt_pages(&store, &saved, &attempt.attempt_id);
            let text = text_evidence(&binding, &pages);
            let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
            let first = ResumePosition {
                evidence: pages.key.clone(),
                page: pages.pages[0].key.clone(),
            };
            let last = ResumePosition {
                evidence: pages.key.clone(),
                page: pages.pages[1].key.clone(),
            };
            let first_order = reserved_position(&store, &saved, &first, &original.operation_id, 0);
            let last_order = reserved_visit(
                &store,
                &saved,
                &last,
                &original.operation_id,
                0,
                Some(&first_order),
            );
            assert_eq!((first_order.revision, last_order.revision), (1, 2));
            let saved_reply = PositionWrite::Saved {
                position: Box::new(last.clone()),
                order: last_order.clone(),
            };
            let mut writer = profile.store();
            writer.fail_published_snapshot_sync = lose_acknowledgement;
            let baseline = snapshot(profile.path());
            let reservation = profile.reserved_entry(&binding);

            let published = std::thread::scope(|scope| {
                let (dispatched, waiting) = mpsc::channel();
                let (resume, permit) = mpsc::channel();
                let delayed_store = profile.store();
                let saved = &saved;
                let artifacts = &artifacts;
                let first = first.clone();
                let earlier = scope.spawn(move || {
                    dispatched.send(()).unwrap();
                    permit.recv().unwrap();
                    delayed_store.view_page(saved, first, first_order, artifacts)
                });
                waiting.recv().unwrap();
                let returned = writer.view_page(saved, last.clone(), last_order.clone(), artifacts);
                let published = snapshot(profile.path());
                resume.send(()).unwrap();
                let older_reply = earlier.join().unwrap();
                let expected = if lose_acknowledgement {
                    PositionWrite::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable,
                    }
                } else {
                    saved_reply.clone()
                };
                assert_eq!(returned, expected);
                assert_eq!(
                    older_reply,
                    PositionWrite::Refused {
                        reason: Failure::RevisionChanged
                    }
                );
                published
            });
            assert_ne!(published, baseline);
            assert_eq!(artifacts.read_counts(), (1, 1, 0));
            assert_eq!(snapshot(profile.path()), published);

            let cold = profile.store();
            let mut wrong_operation = last_order.clone();
            wrong_operation.operation_id = "different-operation".into();
            assert_eq!(
                cold.view_page(&saved, last.clone(), wrong_operation, &artifacts),
                PositionWrite::Refused {
                    reason: Failure::ChangedIntent
                },
            );
            assert_eq!(
                cold.view_page(&saved, first, last_order.clone(), &artifacts),
                PositionWrite::Refused {
                    reason: Failure::RevisionChanged
                },
            );
            let mut stale_evidence = last.clone();
            stale_evidence.evidence.page_set_digest = sha256(b"earlier page manifest");
            assert_eq!(
                cold.view_page(
                    &saved,
                    stale_evidence,
                    PositionOrder {
                        revision: 3,
                        ..last_order.clone()
                    },
                    &artifacts
                ),
                PositionWrite::Refused {
                    reason: Failure::EvidenceUnconfirmed
                },
            );
            assert_eq!(
                cold.view_page(&saved, last.clone(), last_order, &artifacts),
                saved_reply
            );
            assert_eq!(artifacts.read_counts(), (2, 2, 0));
            for (index, query) in [saved_check(&binding), original_check(&original)]
                .into_iter()
                .enumerate()
            {
                let read = confirmed(profile.store().check(&saved, &query, &artifacts));
                assert_eq!(read.request, original);
                assert_eq!(read.attempt_id, attempt.attempt_id);
                assert_eq!(read.pages.as_ref(), Some(&pages));
                assert_eq!(read.position.as_ref(), Some(&last));
                assert_eq!(read.position_revision, 2);
                assert_eq!(read.settlement_revision, 0);
                assert!(read.checks.is_empty());
                assert!(read.findings.is_empty());
                assert!(read.decision.is_none());
                assert_eq!(artifacts.read_counts(), (index + 3, index + 3, index + 1));
            }
            assert_eq!(snapshot(profile.path()), published);
            assert_eq!(counts(&cold, &binding, &execution), (1, 1, 1, 1));
            assert_eq!(profile.reservation_counts(), (1, 1));
            assert_eq!(profile.reserved_entry(&binding), reservation);
        }
    }

    #[test]
    fn native_visit_orders_survive_reopen_and_both_publication_orders() {
        for earlier_first in [true, false] {
            for lose_acknowledgement in [false, true] {
                let profile = Profile::new();
                let binding = binding();
                let saved = verified(&binding);
                let original = start(&binding, "reading-position");
                let first_store = profile.store();
                let attempt =
                    admitted(first_store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
                let execution = Execution::default();
                execution.launch(&first_store, &saved, &attempt).unwrap();
                let pages = publish_attempt_pages(&first_store, &saved, &attempt.attempt_id);
                let text = text_evidence(&binding, &pages);
                let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
                let positions: Vec<_> = pages
                    .pages
                    .iter()
                    .map(|page| ResumePosition {
                        evidence: pages.key.clone(),
                        page: page.key.clone(),
                    })
                    .collect();
                let [earlier, later] = positions.as_slice() else {
                    panic!("expected exactly two fixture pages");
                };
                let initial_order =
                    reserved_position(&first_store, &saved, later, &original.operation_id, 0);
                assert!(matches!(
                    first_store.view_page(&saved, later.clone(), initial_order, &artifacts),
                    PositionWrite::Saved { .. }
                ));
                let baseline = snapshot(profile.path());
                let earlier_order =
                    reserved_position(&first_store, &saved, earlier, &original.operation_id, 1);
                drop(first_store);

                let reopened = profile.store();
                let issued = snapshot(profile.path());
                assert_ne!(issued, baseline);
                let read = confirmed(reopened.check(&saved, &saved_check(&binding), &artifacts));
                assert_eq!(read.position.as_ref(), Some(later));
                assert_eq!(read.position_revision, 1);
                assert_eq!(snapshot(profile.path()), issued);
                let later_order = reserved_visit(
                    &reopened,
                    &saved,
                    later,
                    &original.operation_id,
                    1,
                    Some(&earlier_order),
                );
                assert_eq!((earlier_order.revision, later_order.revision), (2, 3));
                assert_eq!(artifacts.read_counts(), (2, 2, 1));
                let reserved = snapshot(profile.path());
                let provider_entry = profile.reserved_entry(&binding);
                drop(reopened);

                let earlier_writer = profile.store();
                let mut later_writer = profile.store();
                later_writer.fail_published_snapshot_sync = lose_acknowledgement;
                let publish_earlier = || {
                    earlier_writer.view_page(
                        &saved,
                        earlier.clone(),
                        earlier_order.clone(),
                        &artifacts,
                    )
                };
                let publish_later = || {
                    later_writer.view_page(&saved, later.clone(), later_order.clone(), &artifacts)
                };
                let later_reply = if earlier_first {
                    assert_eq!(
                        publish_earlier(),
                        PositionWrite::Saved {
                            position: Box::new(earlier.clone()),
                            order: earlier_order.clone(),
                        }
                    );
                    assert_ne!(snapshot(profile.path()), reserved);
                    publish_later()
                } else {
                    let reply = publish_later();
                    let published = snapshot(profile.path());
                    assert_eq!(
                        publish_earlier(),
                        PositionWrite::Refused {
                            reason: Failure::RevisionChanged
                        }
                    );
                    assert_eq!(snapshot(profile.path()), published);
                    reply
                };
                let expected_later = if lose_acknowledgement {
                    PositionWrite::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable,
                    }
                } else {
                    PositionWrite::Saved {
                        position: Box::new(later.clone()),
                        order: later_order,
                    }
                };
                assert_eq!(later_reply, expected_later);
                let published = snapshot(profile.path());
                assert_ne!(published, reserved);
                let reads = if earlier_first { 4 } else { 3 };
                assert_eq!(artifacts.read_counts(), (reads, reads, 1));
                for (index, query) in [saved_check(&binding), original_check(&original)]
                    .iter()
                    .enumerate()
                {
                    let read = confirmed(profile.store().check(&saved, query, &artifacts));
                    assert_eq!(read.request, original);
                    assert_eq!(read.pages.as_ref(), Some(&pages));
                    assert_eq!(read.position.as_ref(), Some(later));
                    assert_eq!(read.position_revision, 3);
                    assert_eq!(read.settlement_revision, 0);
                    assert!(
                        read.checks.is_empty()
                            && read.findings.is_empty()
                            && read.decision.is_none()
                    );
                    assert_eq!(
                        artifacts.read_counts(),
                        (reads + index + 1, reads + index + 1, index + 2)
                    );
                    assert_eq!(snapshot(profile.path()), published);
                }
                assert_eq!(counts(&profile.store(), &binding, &execution), (1, 1, 1, 1));
                assert_eq!(profile.reserved_entry(&binding), provider_entry);
                assert_eq!(profile.reservation_counts(), (1, 1));
            }
        }
    }

    const POSITION_CAPTURED: &str = "position-check-captured";
    const POSITION_READBACK: &str = "position-check-readback";
    const POSITION_REPLAY: &str = "position-replay";
    const POSITION_BRIDGE_READ: &str = "position-read";
    const POSITION_OUTCOMES: [(&str, u32, u32); 3] = [
        ("saved", 2, 2),
        ("refused before publication", 1, 1),
        ("unconfirmed after publication", 2, 2),
    ];

    fn write_position_record(marker: &str, payload: &impl Serialize) {
        // Serial libtest can print the case name without a terminating newline.
        println!("\n{marker} {}", serde_json::to_string(payload).unwrap());
    }

    fn position_record(line: &str) -> Option<(&str, &str)> {
        let marker = line.split_whitespace().next()?;
        if !matches!(
            marker,
            POSITION_CAPTURED | POSITION_READBACK | POSITION_REPLAY | POSITION_BRIDGE_READ
        ) {
            return None;
        }
        let rest = line.strip_prefix(marker)?;
        Some((marker, rest.strip_prefix(' ').unwrap_or("")))
    }

    fn position_case_records<'a>(
        output: &'a str,
        expected: &[&str],
    ) -> std::result::Result<Vec<&'a str>, String> {
        let runs: Vec<_> = output
            .lines()
            .enumerate()
            .filter(|(_, line)| line.starts_with("running "))
            .collect();
        let results: Vec<_> = output
            .lines()
            .enumerate()
            .filter(|(_, line)| line.starts_with("test result:"))
            .collect();
        if runs.len() != 1
            || runs[0].1 != "running 1 test"
            || results.len() != 1
            || !results[0]
                .1
                .starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; ")
            || runs[0].0 >= results[0].0
        {
            return Err(format!(
                "expected one successful position test case: {output}"
            ));
        }
        let records: Vec<_> = output
            .lines()
            .enumerate()
            .filter_map(|(index, line)| position_record(line).map(|record| (index, record)))
            .collect();
        if records
            .iter()
            .any(|(index, _)| *index <= runs[0].0 || *index >= results[0].0)
            || !records
                .iter()
                .map(|(_, (marker, _))| *marker)
                .eq(expected.iter().copied())
        {
            return Err(format!(
                "expected position records {expected:?} in order: {output}"
            ));
        }
        Ok(records
            .into_iter()
            .map(|(_, (_, payload))| payload)
            .collect())
    }

    fn position_payload<T: serde::de::DeserializeOwned>(
        payload: &str,
    ) -> std::result::Result<T, String> {
        serde_json::from_str(payload)
            .map_err(|error| format!("invalid position record: {error}: {payload}"))
    }

    struct HeldPositionReply {
        child: Child,
        lines: mpsc::Receiver<std::io::Result<String>>,
        reader: Option<thread::JoinHandle<()>>,
        output: String,
    }

    impl HeldPositionReply {
        fn new(mut child: Child) -> Self {
            let stdout = child.stdout.take().unwrap();
            let (send, lines) = mpsc::channel();
            let reader = thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if send.send(line).is_err() {
                        break;
                    }
                }
            });
            Self {
                child,
                lines,
                reader: Some(reader),
                output: String::new(),
            }
        }

        fn stop_and_reap(&mut self) -> std::io::Result<process::ExitStatus> {
            drop(self.child.stdin.take());
            if !matches!(self.child.try_wait(), Ok(Some(_))) {
                let _ = self.child.kill();
            }
            let status = self.child.wait();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
            status
        }

        fn captured(&mut self, timeout: Duration) -> std::result::Result<(), String> {
            let deadline = Instant::now() + timeout;
            let result = loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break Err("timed out waiting for the position snapshot".into());
                }
                let line = match self.lines.recv_timeout(remaining) {
                    Ok(Ok(line)) => line,
                    Ok(Err(error)) => break Err(format!("position child output failed: {error}")),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        break Err("timed out waiting for the position snapshot".into());
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break Err("position child exited without capturing a snapshot".into());
                    }
                };
                self.output.push_str(&line);
                self.output.push('\n');
                if let Some((marker, payload)) = position_record(&line) {
                    if marker != POSITION_CAPTURED {
                        break Err(format!("unexpected position record before capture: {line}"));
                    }
                    break match position_payload::<u32>(payload) {
                        Ok(pid) if pid == self.child.id() => Ok(()),
                        _ => Err(format!(
                            "invalid position capture from child {}: {line}",
                            self.child.id()
                        )),
                    };
                }
            };
            if let Err(reason) = result {
                let status = self.stop_and_reap();
                for line in self.lines.try_iter().flatten() {
                    self.output.push_str(&line);
                    self.output.push('\n');
                }
                return Err(format!(
                    "{reason}; position child {} cleanup: {status:?}\n{}",
                    self.child.id(),
                    self.output
                ));
            }
            Ok(())
        }

        fn release(mut self) -> AttemptReadback {
            self.child.stdin.take().unwrap().write_all(&[1]).unwrap();
            for line in &self.lines {
                self.output.push_str(&line.unwrap());
                self.output.push('\n');
            }
            assert!(self.child.wait().unwrap().success(), "{}", self.output);
            let records =
                position_case_records(&self.output, &[POSITION_CAPTURED, POSITION_READBACK])
                    .unwrap();
            let (pid, read): (u32, AttemptReadback) = position_payload(records[1]).unwrap();
            assert_eq!(pid, self.child.id());
            assert_ne!(pid, process::id());
            read
        }
    }

    impl Drop for HeldPositionReply {
        fn drop(&mut self) {
            let _ = self.stop_and_reap();
        }
    }

    #[test]
    fn position_child_records_require_one_executed_case_and_ordered_evidence() {
        let summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s";
        let output = |records: &str| {
            format!(
                "running 1 test\ntest state::tests::reading_position ... {records}\nok\n{summary}\n"
            )
        };
        let capture = format!("\n{POSITION_CAPTURED} 41");
        let read = format!("\n{POSITION_READBACK} [41,{{}}]");
        let expected = [POSITION_CAPTURED, POSITION_READBACK];
        let valid_order = output(&format!("{capture}{read}"));
        let records = position_case_records(&valid_order, &expected).unwrap();
        assert_eq!(position_payload::<u32>(records[0]).unwrap(), 41);
        assert!(position_payload::<(u32, AttemptReadback)>(records[1]).is_err());

        for invalid in [
            output(&read),
            output(&capture),
            output(&format!("{capture}{capture}{read}")),
            output(&format!("{capture}{read}{read}")),
            output(&format!("{read}{capture}")),
            output(&format!("unrelated {POSITION_CAPTURED} 41{read}")),
            output(&format!("{capture}\n{POSITION_REPLAY} []{read}")),
            format!("{valid_order}{capture}\n"),
        ] {
            assert!(
                position_case_records(&invalid, &expected).is_err(),
                "{invalid}"
            );
        }
        for malformed in ["", "41 trailing", "[41]"] {
            let line = format!("{POSITION_CAPTURED} {malformed}");
            let (_, payload) = position_record(&line).unwrap();
            assert!(position_payload::<u32>(payload).is_err(), "{line}");
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "state::tests::no_position_case_selected",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(child.status.success(), "{child:?}");
        let output = String::from_utf8(child.stdout).unwrap();
        assert!(
            output.lines().any(|line| line == "running 0 tests"),
            "{output}"
        );
        assert!(position_case_records(&output, &[]).is_err());
    }

    #[test]
    fn position_capture_without_readiness_reaps_the_waiting_child() {
        const WAIT: &str = "KAREERO_TEST_POSITION_WAIT_WITHOUT_CAPTURE";
        const TEST: &str =
            "state::tests::position_capture_without_readiness_reaps_the_waiting_child";
        if std::env::var_os(WAIT).is_some() {
            println!("\nwaiting for position release without a snapshot");
            std::io::stdout().flush().unwrap();
            let _ = std::io::stdin().read_exact(&mut [0]);
            return;
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env(WAIT, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut held = HeldPositionReply::new(child);
        let started = Instant::now();
        let diagnostic = held.captured(Duration::from_secs(5)).unwrap_err();
        assert!(started.elapsed() < Duration::from_secs(15));
        assert!(
            diagnostic.contains("timed out waiting for the position snapshot"),
            "{diagnostic}"
        );
        assert!(
            diagnostic.contains("waiting for position release without a snapshot"),
            "{diagnostic}"
        );
        assert!(held.child.stdin.is_none());
        assert!(held.child.try_wait().unwrap().is_some());
        assert!(held.reader.is_none());
    }

    #[test]
    fn deliberate_position_survives_cold_process_reopen_while_the_original_check_reply_is_held() {
        const DRIVER: &str = "KAREERO_TEST_POSITION_REPLAY";
        const PROFILE: &str = "KAREERO_TEST_POSITION_PROFILE";
        const CUSTODY: &str = "KAREERO_TEST_POSITION_CUSTODY";
        const HELD_REPLY: &str = "KAREERO_TEST_HOLD_POSITION_CHECK_REPLY";
        const TEST: &str = "state::tests::deliberate_position_survives_cold_process_reopen_while_the_original_check_reply_is_held";

        // Run the replay and its child spawns away from the rest of the parallel store tests.
        if std::env::var_os(DRIVER).is_none() {
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", TEST, "--nocapture"])
                .env(DRIVER, "1")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let pid = child.id();
            let result = child.wait_with_output().unwrap();
            assert!(result.status.success(), "{result:?}");
            let output = String::from_utf8(result.stdout).unwrap();
            let records = position_case_records(&output, &[POSITION_REPLAY; 3]).unwrap();
            for (record, (expected, page, revision)) in records.into_iter().zip(POSITION_OUTCOMES) {
                let (actual, outcome, cold_page, cold_revision): (u32, String, u32, u32) =
                    position_payload(record).unwrap();
                assert_eq!(actual, pid);
                assert_ne!(actual, process::id());
                assert_eq!(
                    (outcome.as_str(), cold_page, cold_revision),
                    (expected, page, revision)
                );
                println!(
                    "{outcome}: original reply page 1 revision 1; cold page {cold_page} revision {cold_revision} before and after the late reply"
                );
            }
            return;
        }

        let binding = binding();
        let saved = verified(&binding);
        let original = start(&binding, "position-with-held-check");
        if let Some(directory) = std::env::var_os(PROFILE) {
            let (attempt_id, store_witness, file, nonce): (
                Id,
                Uuid,
                crate::store_file::Witness,
                Uuid,
            ) = serde_json::from_str(&std::env::var(CUSTODY).unwrap()).unwrap();
            let (pages, _) = verified_page_set(&saved, &attempt_id);
            let text = text_evidence(&binding, &pages);
            let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
            let root = Path::new(&directory);
            let store = reopen_with_published_admission(
                root,
                AdmissionReservation {
                    request: original.clone(),
                    attempt_id,
                    requested_configuration: CONFIGURATION.into(),
                    store_witness,
                    first_snapshot: true,
                    passage_commitment: None,
                    lock: AdmissionLockWitness { file, nonce },
                },
            );
            let hold_reply = std::env::var_os(HELD_REPLY).is_some();
            let query = if hold_reply {
                original_check(&original)
            } else {
                saved_check(&binding)
            };
            let before = snapshot(root);
            assert_eq!(
                InspectionStore::new(root, None).check(&saved, &query, &artifacts),
                AdmissionReadback::Unconfirmed {
                    reason: Failure::InspectionStateUnreadable,
                }
            );
            let read = confirmed(store.check(&saved, &query, &artifacts));
            assert_eq!(artifacts.read_counts(), (1, 1, 1));
            assert_eq!(snapshot(root), before);
            if hold_reply {
                // Withhold delivery after Check has captured its snapshot and released the store.
                write_position_record(POSITION_CAPTURED, &process::id());
                std::io::stdout().flush().unwrap();
                std::io::stdin().read_exact(&mut [0]).unwrap();
            }
            write_position_record(POSITION_READBACK, &(process::id(), read));
            return;
        }

        for (outcome, _, _) in POSITION_OUTCOMES {
            let profile = Profile::new();
            let store = profile.store();
            let attempt = admitted(store.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
            let execution = Execution::default();
            execution.launch(&store, &saved, &attempt).unwrap();
            let pages = publish_attempt_pages(&store, &saved, &attempt.attempt_id);
            let text = text_evidence(&binding, &pages);
            let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
            let position = |index: usize| ResumePosition {
                evidence: pages.key.clone(),
                page: pages.pages[index].key.clone(),
            };
            let first = position(0);
            let next = position(1);
            let order = reserved_position(&store, &saved, &first, &original.operation_id, 0);
            let first_visit_id = order.visit_id.clone();
            assert_eq!(
                store.view_page(&saved, first.clone(), order.clone(), &artifacts),
                PositionWrite::Saved {
                    position: Box::new(first.clone()),
                    order,
                }
            );
            let provider_entry = profile.reserved_entry(&binding);
            assert_eq!(
                provider_entry.phase,
                ReservationPhase::SnapshotPublicationClaimed
            );
            let reservation = &provider_entry.reservation;
            assert!(reservation.first_snapshot);
            let custody = serde_json::to_string(&(
                &reservation.attempt_id,
                reservation.store_witness,
                reservation.lock.file,
                reservation.lock.nonce,
            ))
            .unwrap();
            let spawn_read = |hold_reply| {
                let mut command = Command::new(std::env::current_exe().unwrap());
                command
                    .args(["--exact", TEST, "--nocapture"])
                    .env(PROFILE, profile.path())
                    .env(CUSTODY, &custody)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped());
                if hold_reply {
                    command.env(HELD_REPLY, "1");
                }
                command.spawn().unwrap()
            };
            let cold_read = || {
                let child = spawn_read(false);
                let pid = child.id();
                let output = child.wait_with_output().unwrap();
                assert!(output.status.success(), "{output:?}");
                let records = position_case_records(
                    std::str::from_utf8(&output.stdout).unwrap(),
                    &[POSITION_READBACK],
                )
                .unwrap();
                let (actual, read): (u32, AttemptReadback) = position_payload(records[0]).unwrap();
                assert_eq!(actual, pid);
                assert_ne!(actual, process::id());
                read
            };

            let before = snapshot(profile.path());
            let mut late = HeldPositionReply::new(spawn_read(true));
            late.captured(Duration::from_secs(30)).unwrap();
            assert_eq!(snapshot(profile.path()), before);
            let order = reserved_position(&store, &saved, &next, &original.operation_id, 1);
            assert_eq!(order.revision, 2);
            let visit_id = order.visit_id.clone();
            let reserved = snapshot(profile.path());
            assert_ne!(reserved, before);

            let mut writer = profile.store();
            writer.fail_before_snapshot_publication = outcome == "refused before publication";
            writer.fail_published_snapshot_sync = outcome == "unconfirmed after publication";
            let response = writer.view_page(&saved, next.clone(), order.clone(), &artifacts);
            assert_eq!(
                response,
                match outcome {
                    "saved" => PositionWrite::Saved {
                        position: Box::new(next.clone()),
                        order,
                    },
                    "refused before publication" => PositionWrite::Refused {
                        reason: Failure::InspectionStateUnreadable,
                    },
                    _ => PositionWrite::Unconfirmed {
                        reason: Failure::InspectionStateUnreadable,
                    },
                }
            );
            let published = snapshot(profile.path());
            let did_publish = outcome != "refused before publication";
            assert_eq!(published != reserved, did_publish);
            let first_cold = cold_read();
            assert_eq!(late.child.try_wait().unwrap(), None);

            let old = late.release();
            assert_eq!(old.position.as_ref(), Some(&first));
            assert_eq!(old.position_revision, 1);
            assert_eq!(old.position_visit_id, first_visit_id);
            assert_eq!(old.request, original);
            assert_eq!(old.attempt_id, attempt.attempt_id);
            assert_eq!(old.pages.as_ref(), Some(&pages));
            assert_eq!(old.settlement_revision, 0);
            assert!(old.checks.is_empty() && old.findings.is_empty() && old.decision.is_none());

            let mut expected = old;
            if did_publish {
                expected.position = Some(next);
                expected.position_revision = 2;
                expected.position_visit_id = visit_id;
            }
            assert_eq!(first_cold, expected);
            assert_eq!(cold_read(), expected);
            assert_eq!(snapshot(profile.path()), published);
            assert_eq!(artifacts.read_counts(), (2, 2, 0));
            assert_eq!(counts(&store, &binding, &execution), (1, 1, 1, 1));
            assert_eq!(profile.reserved_entry(&binding), provider_entry);
            assert_eq!(profile.reservation_counts(), (1, 1));
            write_position_record(
                POSITION_REPLAY,
                &(
                    process::id(),
                    outcome,
                    expected.position.unwrap().page.ordinal,
                    expected.position_revision,
                ),
            );
        }
    }

    #[test]
    fn a_delayed_reservation_cannot_consume_the_fence_after_a_newer_visit() {
        for earlier_reaches_store_first in [true, false] {
            let profile = Profile::new();
            let binding = binding();
            let saved = verified(&binding);
            let original = start(&binding, "delayed-reading-position");
            let first = profile.store();
            let attempt = admitted(first.admit(&saved, &original, CONFIGURATION, &ARTIFACTS));
            let execution = Execution::default();
            execution.launch(&first, &saved, &attempt).unwrap();
            let pages = publish_attempt_pages(&first, &saved, &attempt.attempt_id);
            let text = text_evidence(&binding, &pages);
            let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
            let earlier = ResumePosition {
                evidence: pages.key.clone(),
                page: pages.pages[0].key.clone(),
            };
            let later = ResumePosition {
                evidence: pages.key.clone(),
                page: pages.pages[1].key.clone(),
            };
            let baseline = snapshot(profile.path());
            let late_command = PositionVisit {
                id: "delayed-navigation".into(),
                predecessor_id: None,
            };
            let later_order = if earlier_reaches_store_first {
                // The exact earlier order was issued, but the renderer never receives its reply.
                let earlier_order =
                    reserved_position(&first, &saved, &earlier, &original.operation_id, 0);
                let issued = snapshot(profile.path());
                assert_ne!(issued, baseline);
                drop(first);
                let reopened = profile.store();
                assert_eq!(
                    reopened.reserve_position(
                        &saved,
                        later.clone(),
                        &original.operation_id,
                        0,
                        late_command.clone()
                    ),
                    PositionReservation::Refused {
                        reason: Failure::RevisionChanged
                    }
                );
                assert_eq!(snapshot(profile.path()), issued);
                reserved_visit(
                    &reopened,
                    &saved,
                    &later,
                    &original.operation_id,
                    0,
                    Some(&earlier_order),
                )
            } else {
                drop(first);
                reserved_position(&profile.store(), &saved, &later, &original.operation_id, 0)
            };
            assert_eq!(
                later_order.revision,
                if earlier_reaches_store_first { 2 } else { 1 }
            );
            let issued = snapshot(profile.path());
            assert_eq!(artifacts.read_counts(), (0, 0, 0));
            let writer = profile.store();
            assert_eq!(
                writer.view_page(&saved, later.clone(), later_order.clone(), &artifacts),
                PositionWrite::Saved {
                    position: Box::new(later.clone()),
                    order: later_order.clone()
                }
            );
            let published = snapshot(profile.path());
            assert_ne!(issued, published);
            // Repeat the exact old delivery after publication and a fresh store open.
            let cold = profile.store();
            assert_eq!(
                cold.reserve_position(
                    &saved,
                    earlier.clone(),
                    &original.operation_id,
                    0,
                    late_command.clone()
                ),
                PositionReservation::Refused {
                    reason: Failure::RevisionChanged
                }
            );
            assert_eq!(
                cold.reserve_position(
                    &saved,
                    earlier.clone(),
                    &original.operation_id,
                    later_order.revision + 1,
                    late_command
                ),
                PositionReservation::Refused {
                    reason: Failure::RevisionChanged
                }
            );
            assert_eq!(snapshot(profile.path()), published);
            assert_eq!(artifacts.read_counts(), (1, 1, 0));
            for (index, query) in [saved_check(&binding), original_check(&original)]
                .iter()
                .enumerate()
            {
                let read = confirmed(profile.store().check(&saved, query, &artifacts));
                assert_eq!(read.request, original);
                assert_eq!(read.attempt_id, attempt.attempt_id);
                assert_eq!(read.pages.as_ref(), Some(&pages));
                assert_eq!(read.position.as_ref(), Some(&later));
                assert_eq!(read.position_revision, later_order.revision);
                assert_eq!(read.settlement_revision, 0);
                assert!(
                    read.checks.is_empty() && read.findings.is_empty() && read.decision.is_none()
                );
                assert_eq!(snapshot(profile.path()), published);
                assert_eq!(artifacts.read_counts(), (index + 2, index + 2, index + 1));
            }
            assert_eq!(counts(&cold, &binding, &execution), (1, 1, 1, 1));
            assert_eq!(profile.reservation_counts(), (1, 1));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reading_position_process_bridge() {
        use serde_json::{Value, json};

        #[derive(Deserialize, Serialize)]
        #[serde(deny_unknown_fields)]
        struct PositionBridgeRead {
            pid: u32,
            check: AdmissionReadback,
            attempts: usize,
            pending: Vec<PendingPosition>,
            snapshot: Hash,
        }

        fn send(path: &Path, value: &Value) {
            let temporary = path.with_extension("pending");
            fs::write(&temporary, serde_json::to_vec(value).unwrap()).unwrap();
            fs::rename(temporary, path).unwrap();
        }

        fn receive(path: &Path) -> Value {
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                match fs::read(path) {
                    Ok(bytes) => return serde_json::from_slice(&bytes).unwrap(),
                    Err(error)
                        if error.kind() == ErrorKind::NotFound && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(error) => panic!("missing bridge input {}: {error}", path.display()),
                }
            }
        }

        let Some(mailbox) = std::env::var_os("INSPECTION_POSITION_MAILBOX").map(PathBuf::from)
        else {
            return;
        };
        let binding = binding();
        let saved = verified(&binding);
        let spawn = |role: &str| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "state::tests::reading_position_process_bridge",
                    "--nocapture",
                ])
                .env("INSPECTION_POSITION_ROLE", role);
            command
        };

        if let Ok(role) = std::env::var("INSPECTION_POSITION_ROLE") {
            let (root, request, attempt_id, store_witness, file, nonce, position): (
                PathBuf,
                AdmissionRequest,
                Id,
                Uuid,
                crate::store_file::Witness,
                Uuid,
                ResumePosition,
            ) = serde_json::from_value(receive(&mailbox.join("custody.json"))).unwrap();
            let operation = request.operation_id.clone();
            let store = reopen_with_published_admission(
                &root,
                AdmissionReservation {
                    request,
                    attempt_id,
                    store_witness,
                    lock: AdmissionLockWitness { file, nonce },
                    first_snapshot: true,
                    requested_configuration: CONFIGURATION.into(),
                    passage_commitment: None,
                },
            );
            if role == "read" {
                let durable = store.load_snapshot().unwrap().unwrap();
                let record = durable.record(&binding).unwrap().unwrap();
                let attempt = record.attempts.last().unwrap();
                let result = store.check(&saved, &saved_check(&binding), &ARTIFACTS);
                write_position_record(
                    POSITION_BRIDGE_READ,
                    &json!({
                        "pid": process::id(), "check": result, "attempts": record.attempts.len(),
                        "pending": attempt.pending_positions,
                        "snapshot": sha256(&fs::read(root.join(RECORD_FILE)).unwrap()),
                    }),
                );
                return;
            }
            assert_eq!(role, "owner");
            let order = reserved_position(&store, &saved, &position, &operation, 1);
            send(
                &mailbox.join("owner.json"),
                &json!({"pid": process::id(), "order": order}),
            );
            let route = receive(&mailbox.join("release.json"));
            if route == "refusal" {
                let pages = confirmed(store.check(&saved, &saved_check(&binding), &ARTIFACTS))
                    .pages
                    .unwrap();
                let artifact = FilePageEvidence::new(&mailbox, &pages);
                let before = artifact.confirms(&binding, &pages);
                let held = artifact.path.with_extension("held");
                fs::rename(&artifact.path, &held).unwrap();
                let missing = !artifact.confirms(&binding, &pages);
                let write = store.view_page(&saved, position.clone(), order.clone(), &artifact);
                fs::rename(held, &artifact.path).unwrap();
                let restored = artifact.confirms(&binding, &pages);
                send(
                    &mailbox.join("refusal.json"),
                    &json!({
                        "pid": process::id(), "order": order, "write": write,
                        "before": before, "missing": missing, "restored": restored,
                    }),
                );
                receive(&mailbox.join("late.json"));
            }
            let mut store = store;
            store.fail_published_snapshot_sync = route == "uncertain";
            let write = store.view_page(&saved, position, order.clone(), &ARTIFACTS);
            send(
                &mailbox.join("owner-write.json"),
                &json!({
                    "pid": process::id(), "order": order, "write": write,
                }),
            );
            return;
        }

        let profile = Profile::new();
        let store = profile.store();
        let attempt =
            admitted(store.admit(&saved, &start(&binding, "start"), CONFIGURATION, &ARTIFACTS));
        Execution::default()
            .launch(&store, &saved, &attempt)
            .unwrap();
        let (pages, coverage) = position_page_set(&saved, &attempt.attempt_id);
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
                &ARTIFACTS,
            )
            .unwrap();
        let position = |index: usize| ResumePosition {
            evidence: pages.key.clone(),
            page: pages.pages[index].key.clone(),
        };
        let first = position(0);
        let order = reserved_position(&store, &saved, &first, "start", 0);
        assert!(matches!(
            store.view_page(&saved, first, order, &ARTIFACTS),
            PositionWrite::Saved { .. }
        ));
        let original = profile.reserved_entry(&binding).reservation;
        send(
            &mailbox.join("custody.json"),
            &json!((
                profile.path(),
                &original.request,
                &original.attempt_id,
                original.store_witness,
                original.lock.file,
                original.lock.nonce,
                position(2)
            )),
        );
        let (_, document, _, _) =
            crate::ordered_content::tests::position_pages(&saved, &original.attempt_id);
        let texts: Vec<_> = document
            .pages
            .into_iter()
            .map(|page| page.raw_text)
            .collect();
        send(
            &mailbox.join("ready.json"),
            &json!({"binding": binding, "pages": pages, "texts": texts, "pid": process::id()}),
        );

        let mut owner: Option<Child> = None;
        for sequence in 1.. {
            #[derive(Deserialize)]
            #[serde(tag = "command", rename_all = "snake_case")]
            enum Step {
                Check {
                    query: Box<AdmissionCheck>,
                },
                Reserve {
                    position: ResumePosition,
                    operation: Id,
                    basis: u32,
                    visit: PositionVisit,
                },
                Save {
                    position: ResumePosition,
                    order: PositionOrder,
                },
                Read,
                Hold,
                WithholdOwnerWitness,
                Alive,
                Refuse,
                Exit,
                Publish {
                    route: String,
                },
                Stop,
            }
            let input = mailbox.join(format!("request-{sequence}.json"));
            let step = serde_json::from_value(receive(&input)).unwrap();
            let response = match step {
                Step::Check { query } => json!(store.check(&saved, query.as_ref(), &ARTIFACTS)),
                Step::Reserve {
                    position,
                    operation,
                    basis,
                    visit,
                } => {
                    json!(store.reserve_position(&saved, position, &operation, basis, visit))
                }
                Step::Save { position, order } => {
                    json!(store.view_page(&saved, position, order, &ARTIFACTS))
                }
                Step::Read => {
                    let child = spawn("read").stdout(Stdio::piped()).spawn().unwrap();
                    let pid = child.id();
                    let output = child.wait_with_output().unwrap();
                    assert!(output.status.success(), "{output:?}");
                    let text = std::str::from_utf8(&output.stdout).unwrap();
                    let records = position_case_records(text, &[POSITION_BRIDGE_READ]).unwrap();
                    let result: PositionBridgeRead = position_payload(records[0]).unwrap();
                    assert_eq!(result.pid, pid);
                    assert_ne!(result.pid, process::id());
                    let mut result = serde_json::to_value(result).unwrap();
                    result["exitCode"] = json!(output.status.code());
                    result
                }
                Step::Hold => {
                    let child = spawn("owner").spawn().unwrap();
                    let reserved = receive(&mailbox.join("owner.json"));
                    assert_eq!(reserved["pid"], child.id());
                    assert!(owner.replace(child).is_none());
                    reserved
                }
                Step::WithholdOwnerWitness => {
                    // This fixture represents an order from the earlier storage format.
                    // The native child is paused after Reserve while the fixture is prepared.
                    let mut loaded = store.load_snapshot().unwrap().unwrap();
                    let pending = loaded.records[0].attempts[0]
                        .pending_positions
                        .last_mut()
                        .unwrap();
                    assert!(pending.owner.take().is_some());
                    let order = pending.order(&original.request.operation_id);
                    fs::write(
                        profile.path().join(RECORD_FILE),
                        serde_json::to_vec(&loaded).unwrap(),
                    )
                    .unwrap();
                    json!(order)
                }
                Step::Alive => {
                    let child = owner.as_mut().unwrap();
                    json!({"pid": child.id(), "alive": child.try_wait().unwrap().is_none()})
                }
                Step::Refuse => {
                    send(&mailbox.join("release.json"), &json!("refusal"));
                    receive(&mailbox.join("refusal.json"))
                }
                Step::Exit => {
                    use std::os::unix::process::ExitStatusExt;
                    let mut child = owner.take().unwrap();
                    assert!(child.try_wait().unwrap().is_none());
                    assert!(!mailbox.join("release.json").exists());
                    child.kill().unwrap();
                    json!({"pid": child.id(), "signal": child.wait().unwrap().signal(), "saveReleased": false})
                }
                Step::Publish { route } => {
                    let mut child = owner.take().unwrap();
                    if route == "late" {
                        send(&mailbox.join("late.json"), &json!(true));
                    } else {
                        send(&mailbox.join("release.json"), &json!(route));
                    }
                    let mut written = receive(&mailbox.join("owner-write.json"));
                    written["exitCode"] = json!(child.wait().unwrap().code());
                    assert_eq!(written["pid"], child.id());
                    written
                }
                Step::Stop => {
                    if let Some(mut child) = owner.take() {
                        child.kill().unwrap();
                        child.wait().unwrap();
                    }
                    send(
                        &mailbox.join(format!("reply-{sequence}.json")),
                        &json!(true),
                    );
                    break;
                }
            };
            send(&mailbox.join(format!("reply-{sequence}.json")), &response);
        }
    }

    #[test]
    fn reopened_position_orders_require_native_issuance_and_exact_custody() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let pages = prepare_pages(&store, &saved);
        let original = start(&binding, "start");
        let text = text_evidence(&binding, &pages);
        let artifacts = ObservedArtifacts::new(&binding, &pages, &text);
        let position = ResumePosition {
            evidence: pages.key.clone(),
            page: pages.pages[0].key.clone(),
        };
        let other_page = ResumePosition {
            evidence: pages.key.clone(),
            page: pages.pages[1].key.clone(),
        };
        let baseline = snapshot(profile.path());
        let unissued = PositionOrder {
            operation_id: original.operation_id.clone(),
            revision: 1,
            visit_id: None,
        };
        let unverified = PositionVisit {
            id: "unverified-visit".into(),
            predecessor_id: None,
        };
        assert_eq!(
            profile
                .store()
                .view_page(&saved, position.clone(), unissued.clone(), &artifacts),
            PositionWrite::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(
            store.reserve_position(
                &saved,
                position.clone(),
                "foreign-operation",
                0,
                unverified.clone()
            ),
            PositionReservation::Refused {
                reason: Failure::ChangedIntent
            }
        );
        let mut detached = position.clone();
        detached.evidence.page_set_digest = sha256(b"unrelated manifest");
        assert_eq!(
            store.reserve_position(
                &saved,
                detached,
                &original.operation_id,
                0,
                unverified.clone()
            ),
            PositionReservation::Refused {
                reason: Failure::EvidenceUnconfirmed
            }
        );
        assert_eq!(snapshot(profile.path()), baseline);
        assert_eq!(artifacts.read_counts(), (0, 0, 0));

        let mut uncertain_writer = profile.store();
        uncertain_writer.fail_published_snapshot_sync = true;
        let older = PositionVisit {
            id: "uncertain-reservation".into(),
            predecessor_id: None,
        };
        assert_eq!(
            uncertain_writer.reserve_position(
                &saved,
                position.clone(),
                &original.operation_id,
                0,
                older.clone()
            ),
            PositionReservation::Unconfirmed {
                reason: Failure::InspectionStateUnreadable
            }
        );
        let issued = snapshot(profile.path());
        assert_ne!(issued, baseline);
        let cold = profile.store();
        assert_eq!(
            cold.view_page(&saved, position.clone(), unissued.clone(), &artifacts),
            PositionWrite::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(
            cold.view_page(&saved, other_page, unissued.clone(), &artifacts),
            PositionWrite::Refused {
                reason: Failure::RevisionChanged
            }
        );
        let unavailable = InspectionStore::new(profile.path(), None);
        assert_eq!(
            unavailable.reserve_position(
                &saved,
                position.clone(),
                &original.operation_id,
                1,
                unverified.clone()
            ),
            PositionReservation::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        assert_eq!(
            unavailable.view_page(&saved, position.clone(), unissued.clone(), &artifacts),
            PositionWrite::Refused {
                reason: Failure::InspectionStateUnreadable
            }
        );
        profile.contradict_reservation_custody(true);
        assert!(matches!(
            cold.reserve_position(
                &saved,
                position.clone(),
                &original.operation_id,
                1,
                unverified
            ),
            PositionReservation::Refused { .. }
        ));
        profile.contradict_reservation_custody(false);
        assert_eq!(snapshot(profile.path()), issued);
        assert_eq!(artifacts.read_counts(), (0, 0, 0));

        let prior = PositionOrder {
            visit_id: Some(older.id),
            ..unissued.clone()
        };
        let order = reserved_visit(
            &cold,
            &saved,
            &position,
            &original.operation_id,
            0,
            Some(&prior),
        );
        assert_eq!(order.revision, 2);
        let recovered = snapshot(profile.path());
        assert_eq!(
            cold.view_page(&saved, position.clone(), unissued, &artifacts),
            PositionWrite::Refused {
                reason: Failure::RevisionChanged
            }
        );
        assert_eq!(snapshot(profile.path()), recovered);
        assert_eq!(artifacts.read_counts(), (0, 0, 0));
        assert_eq!(
            cold.view_page(&saved, position.clone(), order.clone(), &artifacts),
            PositionWrite::Saved {
                position: Box::new(position.clone()),
                order
            }
        );
        let read = confirmed(
            profile
                .store()
                .check(&saved, &original_check(&original), &artifacts),
        );
        assert_eq!(read.position, Some(position));
        assert_eq!(read.position_revision, 2);
        assert_eq!(read.settlement_revision, 0);
        assert_eq!(artifacts.read_counts(), (2, 2, 1));
        assert_eq!(profile.reservation_counts(), (1, 1));
    }

    #[test]
    fn a_stored_position_without_a_visit_revision_remains_readable_and_can_be_replaced() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let pages = prepare_pages(&store, &saved);
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&fs::read(profile.path().join(RECORD_FILE)).unwrap()).unwrap();
        let former = ResumePosition {
            evidence: pages.key.clone(),
            page: pages.pages[0].key.clone(),
        };
        let attempt = legacy["records"][0]["attempts"][0].as_object_mut().unwrap();
        attempt.remove("positionRevision").unwrap();
        attempt.insert("position".into(), serde_json::to_value(&former).unwrap());
        fs::write(
            profile.path().join(RECORD_FILE),
            serde_json::to_vec(&legacy).unwrap(),
        )
        .unwrap();
        let bytes = snapshot(profile.path());

        let cold = profile.store();
        let read = confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
        assert_eq!(read.position, Some(former));
        assert_eq!(read.position_revision, 0);
        assert_eq!(snapshot(profile.path()), bytes);
        let position = ResumePosition {
            evidence: pages.key,
            page: pages.pages[1].key.clone(),
        };
        let order = reserved_position(&cold, &saved, &position, &read.request.operation_id, 0);
        assert_eq!(order.revision, 1);
        assert_eq!(
            cold.view_page(&saved, position.clone(), order.clone(), &ARTIFACTS),
            PositionWrite::Saved {
                position: Box::new(position.clone()),
                order
            },
        );
        let resumed = confirmed(
            profile
                .store()
                .check(&saved, &saved_check(&binding), &ARTIFACTS),
        );
        assert_eq!(resumed.position, Some(position));
        assert_eq!(resumed.position_revision, 1);
        assert!(resumed.checks.is_empty());
        assert_eq!(resumed.settlement_revision, 0);
    }

    #[test]
    fn explicit_page_visit_changes_only_position_and_late_results_cannot_advance_text_evidence() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let set = prepare_pages(&store, &saved);
        let position = ResumePosition {
            evidence: set.key.clone(),
            page: set.pages[1].key.clone(),
        };
        let cold = profile.store();
        let original = confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
        let order = reserved_position(&store, &saved, &position, &original.request.operation_id, 0);
        assert_eq!(order.revision, 1);
        assert_eq!(
            store.view_page(&saved, position.clone(), order.clone(), &ARTIFACTS),
            PositionWrite::Saved {
                position: Box::new(position.clone()),
                order: order.clone()
            },
        );
        let cold = profile.store();
        let read = confirmed(cold.check(&saved, &saved_check(&binding), &ARTIFACTS));
        assert_eq!(read.position, Some(position));
        assert_eq!(read.position_revision, 1);
        assert_eq!(read.settlement_revision, 0);
        assert!(read.checks.is_empty());
        assert!(read.decision.is_none());
        let mut forged = read.position.unwrap();
        forged.page.image_digest = "0".repeat(64);
        assert_eq!(
            cold.view_page(
                &saved,
                forged,
                PositionOrder {
                    revision: 2,
                    ..order
                },
                &ARTIFACTS
            ),
            PositionWrite::Refused {
                reason: Failure::EvidenceUnconfirmed
            },
        );
        assert_eq!(
            cold.publish_text(
                &saved,
                &binding.content_digest,
                text_evidence(&binding, &set)
            ),
            Err(Failure::AttemptFenced)
        );
    }

    #[test]
    fn decision_settlement_serializes_concerns_and_page_checks_in_both_orders() {
        for change_first in [false, true] {
            for record_concern in [false, true] {
                let profile = Profile::new();
                let store = profile.store();
                let binding = binding();
                let saved = verified(&binding);
                let set = prepare_pages(&store, &saved);
                let revision = credit_all(&store, &saved, &set);
                let request = reviewed(&binding, &set, "decision", revision);
                let pending = DecisionReadback::Pending {
                    request: request.clone(),
                };
                assert_eq!(store.begin_decision(&saved, &request, &ARTIFACTS), pending);
                let cold = profile.store();
                assert_eq!(cold.check_decision(&saved, &request), pending);
                let competitor = reviewed(&binding, &set, "competing-decision", revision);
                assert_eq!(
                    cold.begin_decision(&saved, &competitor, &ARTIFACTS),
                    DecisionReadback::Unconfirmed {
                        reason: Failure::DecisionPending
                    }
                );

                let change = || {
                    if record_concern {
                        cold.record_finding(&saved, &set.key, concern(&set), &ARTIFACTS)
                    } else {
                        cold.record_check(
                            &saved,
                            &set.key,
                            PageCheck {
                                page: set.pages[1].key.clone(),
                                kind: CheckKind::Glyphs,
                                state: CheckState::Problem,
                            },
                            &ARTIFACTS,
                        )
                    }
                };
                if change_first {
                    assert_eq!(change(), Ok(revision + 1));
                }
                let settled = store.settle_decision(&saved, &request, &reviewer(), &ARTIFACTS);
                if change_first {
                    assert_eq!(
                        settled,
                        DecisionReadback::Refused {
                            request: request.clone(),
                            reason: Failure::RevisionChanged
                        }
                    );
                } else {
                    assert!(
                        matches!(&settled, DecisionReadback::Committed { decision } if decision.page_count == 2)
                    );
                    assert_eq!(change(), Err(Failure::AttemptFenced));
                }
                let baseline = snapshot(profile.path());
                assert_eq!(cold.check_decision(&saved, &request), settled);
                assert_eq!(
                    cold.settle_decision(&saved, &request, &reviewer(), &Artifacts::MISSING_PAGES),
                    settled
                );
                let mut changed = request.clone();
                changed.disposition = Disposition::Incomplete {
                    finding: concern(&set),
                };
                assert_eq!(
                    cold.check_decision(&saved, &changed),
                    DecisionReadback::Unconfirmed {
                        reason: Failure::ChangedIntent
                    }
                );
                assert_eq!(snapshot(profile.path()), baseline);
            }
        }
    }

    #[test]
    fn settlement_rechecks_artifacts_and_requires_cross_page_credit() {
        let profile = Profile::new();
        let store = profile.store();
        let binding = binding();
        let saved = verified(&binding);
        let set = prepare_pages(&store, &saved);
        let no_credit = reviewed(&binding, &set, "unchecked-decision", 0);
        assert!(matches!(
            store.begin_decision(&saved, &no_credit, &ARTIFACTS),
            DecisionReadback::Pending { .. }
        ));
        assert_eq!(
            store.settle_decision(&saved, &no_credit, &reviewer(), &ARTIFACTS),
            DecisionReadback::Refused {
                request: no_credit,
                reason: Failure::ReviewIncomplete
            }
        );
        let revision = credit_all(&store, &saved, &set);
        let stale = reviewed(&binding, &set, "stale-check-snapshot", revision - 1);
        let refused = DecisionReadback::Refused {
            request: stale.clone(),
            reason: Failure::RevisionChanged,
        };
        assert_eq!(store.begin_decision(&saved, &stale, &ARTIFACTS), refused);
        assert_eq!(store.check_decision(&saved, &stale), refused);
        let request = reviewed(&binding, &set, "artifact-fault", revision);
        assert!(matches!(
            store.begin_decision(&saved, &request, &ARTIFACTS),
            DecisionReadback::Pending { .. }
        ));
        assert_eq!(
            store.settle_decision(&saved, &request, &reviewer(), &Artifacts::MISSING_PAGES),
            DecisionReadback::Refused {
                request,
                reason: Failure::EvidenceUnconfirmed
            }
        );
    }
}
