//! Publish evidence of the original closed writer under its independent control.
//! The completion frame can only be written after syncing the published name.
use super::{continuity::EventQueue, *};
use std::os::unix::fs::FileExt;

pub(super) const STAGED: &CStr = c"applicant-settlement.pending";
const PUBLISHED: &CStr = c"applicant-settlement";
const HEADER: &[u8] = b"kareero-applicant-settlement-v1\n";
const COMPLETION: &[u8] = b"kareero-settlement-complete-v1\n";
const MAX_BYTES: usize = 8192;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct OriginalEnrollment {
    pub(in super::super) presentation: Uuid,
    pub(in super::super) preparation_digest: [u8; 32],
    pub(in super::super) writing_child: Uuid,
    pub(in super::super) writing_original: ObjectWitness,
    pub(in super::super) receipt: EnrollmentReceipt,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Enrollment,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Selected,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Body {
    version: u8,
    kind: Kind,
    outcome: Outcome,
    original_control_digest: [u8; 32],
    parent: ObjectWitness,
    file: ObjectWitness,
    enrollment: OriginalEnrollment,
}

pub(super) struct HeldSettlement {
    body: Body,
    continuity: OriginalContinuity,
    file: File,
    completed_digest: [u8; 32],
}

impl HeldSettlement {
    pub(super) fn lock_exclusive(&self) -> Result<File, Unconfirmed> {
        lock_original(&self.file)
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(super) fn lock_shared(&self) -> Result<File, Unconfirmed> {
        lock_original_with_mode(&self.file, libc::LOCK_SH)
    }

    pub(super) fn open(parent: &File, origin: &[u8; 32]) -> Result<Self, Unconfirmed> {
        let file = open_child(parent, PUBLISHED, libc::O_RDONLY | libc::O_NONBLOCK)?;
        let continuity = OriginalContinuity::new()?;
        continuity.observe(&file, true)?;
        let mut bytes = Vec::new();
        (&file)
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        let payload = bytes.strip_prefix(HEADER).ok_or(Unconfirmed)?;
        let length = u32::from_le_bytes(
            payload
                .get(..4)
                .ok_or(Unconfirmed)?
                .try_into()
                .map_err(|_| Unconfirmed)?,
        ) as usize;
        if bytes.len() > MAX_BYTES || length > MAX_BYTES {
            return Err(Unconfirmed);
        }
        let (body_bytes, trailer) = payload[4..].split_at_checked(length).ok_or(Unconfirmed)?;
        let digest = trailer.strip_prefix(COMPLETION).ok_or(Unconfirmed)?;
        if digest.len() != 32 || &Sha256::digest(&bytes[..bytes.len() - 32])[..] != digest {
            return Err(Unconfirmed);
        }
        // The trailer follows parent sync. Its visibility proves neither its
        // own file sync nor this reader's custody or original registry result.
        let body: Body = serde_json::from_slice(body_bytes).map_err(|_| Unconfirmed)?;
        if body.version != 1
            || &body.original_control_digest != origin
            || serde_json::to_vec(&body).map_err(|_| Unconfirmed)? != body_bytes
            || body.enrollment.presentation.is_nil()
            || body.enrollment.writing_child.is_nil()
            || body.enrollment.receipt.operation_id.is_nil()
            || body.enrollment.receipt.applicant_id.is_nil()
            || body.enrollment.receipt.enrollment_generation.is_nil()
            || body.enrollment.receipt.selection_generation.is_nil()
        {
            return Err(Unconfirmed);
        }
        let held = Self {
            body,
            continuity,
            file,
            completed_digest: Sha256::digest(&bytes).into(),
        };
        held.current(parent).then_some(held).ok_or(Unconfirmed)
    }

    pub(super) fn current(&self, parent: &File) -> bool {
        self.continuity.current()
            && ObjectWitness::original(parent, true)
                .as_ref()
                .is_ok_and(|w| w == &self.body.parent)
            && ObjectWitness::original(&self.file, false)
                .as_ref()
                .is_ok_and(|w| w == &self.body.file)
            && observed_leaf(parent, STAGED).is_ok_and(|found| found.is_none())
            && observed_leaf(parent, PUBLISHED).ok().flatten().as_ref() == Some(&self.body.file)
            && self.continuity.current()
    }

    pub(super) fn continuity(&self) -> OriginalContinuity {
        self.continuity.clone()
    }

    pub(super) fn evidence(&self) -> &OriginalEnrollment {
        &self.body.enrollment
    }

    pub(super) fn company_original_digests(&self) -> ([u8; 32], [u8; 32]) {
        (self.body.original_control_digest, self.completed_digest)
    }

    pub(super) fn identity(&self) -> &ObjectWitness {
        &self.body.file
    }
}

pub(super) struct PublishedSettlement {
    file: ObjectWitness,
    bytes: Vec<u8>,
}

pub(super) struct PublishedSettlementContinuity {
    file: OriginalContinuity,
    staging: AbsentReadNames,
}

impl PublishedSettlementContinuity {
    pub(super) fn current(&self) -> bool {
        self.file.current() && self.staging.current() && self.file.current()
    }
}

impl PublishedSettlement {
    pub(super) fn matches(&self, parent: &File) -> bool {
        self.matching_file_continuity(parent).is_some()
    }

    fn matching_file_continuity(&self, parent: &File) -> Option<OriginalContinuity> {
        let compare = || -> Result<Option<OriginalContinuity>, Unconfirmed> {
            let file = open_child(parent, PUBLISHED, libc::O_RDONLY | libc::O_NONBLOCK)?;
            let continuity = OriginalContinuity::new()?;
            continuity.observe(&file, true)?;
            Ok((observed_leaf(parent, STAGED)?.is_none()
                && matches_record(&file, &self.file, &self.bytes)?
                && observed_leaf(parent, PUBLISHED)?.as_ref() == Some(&self.file)
                && continuity.current())
            .then_some(continuity))
        };
        compare().ok().flatten()
    }

    pub(super) fn matching_continuity(
        &self,
        parent: &File,
    ) -> Option<PublishedSettlementContinuity> {
        let staging = AbsentReadNames::observe(parent, &[STAGED]).ok()?;
        let file = self.matching_file_continuity(parent)?;
        let observed = PublishedSettlementContinuity { file, staging };
        observed.current().then_some(observed)
    }
}

fn matches_record(
    file: &File,
    original: &ObjectWitness,
    expected: &[u8],
) -> Result<bool, Unconfirmed> {
    if expected.len() > MAX_BYTES
        || ObjectWitness::original(file, false)? != *original
        || file.metadata()?.len() != expected.len() as u64
    {
        return Ok(false);
    }
    let mut bytes = vec![0; expected.len()];
    file.read_exact_at(&mut bytes, 0)?;
    Ok(bytes == expected && file.metadata()?.len() == expected.len() as u64)
}

#[derive(Clone, Copy, PartialEq)]
enum PublicationStep {
    Absent,
    Staged,
    Moving,
    Published,
}

struct PublicationNames {
    events: EventQueue,
    step: PublicationStep,
}

impl PublicationNames {
    fn observe(parent: &File) -> Result<Self, Unconfirmed> {
        let events = EventQueue::open()?;
        events.watch(
            parent,
            libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
        )?;
        Ok(Self {
            events,
            step: PublicationStep::Absent,
        })
    }

    fn require(&mut self, expected: PublicationStep) -> Result<(), Unconfirmed> {
        self.events.drain(|mask, name| {
            let staged = name == STAGED.to_bytes();
            let published = name == PUBLISHED.to_bytes();
            self.step = match (self.step, mask) {
                (PublicationStep::Absent, libc::IN_CREATE) if staged => PublicationStep::Staged,
                (PublicationStep::Staged, libc::IN_MOVED_FROM) if staged => PublicationStep::Moving,
                (PublicationStep::Moving, libc::IN_MOVED_TO) if published => {
                    PublicationStep::Published
                }
                _ if !staged && !published => self.step,
                _ => return Err(Unconfirmed),
            };
            Ok(())
        })?;
        (self.step == expected).then_some(()).ok_or(Unconfirmed)
    }
}

pub(super) fn publish(
    control: &HeldControl<'_>,
    enrollment: OriginalEnrollment,
    originals_current: impl Fn() -> bool,
    mut observe: impl FnMut(Cut),
) -> Result<PublishedSettlement, Unconfirmed> {
    observe(Cut::BeforeSettlementStaging);
    let parent = control.path.last();
    let review = control.review.as_ref();
    let admit = || {
        let guard = review.hold_named_storage_effect().ok_or(Unconfirmed)?;
        originals_current().then_some(guard).ok_or(Unconfirmed)
    };
    let mut names = PublicationNames::observe(parent)?;
    let (mut file, original, mut bytes) = {
        let _admitted = admit()?;
        observe(Cut::SettlementStagingAdmitted);
        names.require(PublicationStep::Absent)?;
        if observed_leaf(parent, PUBLISHED)?.is_some() {
            return Err(Unconfirmed);
        }
        let mut file = open_child(parent, STAGED, NEW_FILE)?;
        names.require(PublicationStep::Staged)?;
        let original = ObjectWitness::original(&file, false)?;
        let origin = serde_json::to_vec(&control.original).map_err(|_| Unconfirmed)?;
        let body = serde_json::to_vec(&Body {
            version: 1,
            kind: Kind::Enrollment,
            outcome: Outcome::Selected,
            original_control_digest: Sha256::digest(origin).into(),
            parent: control.original.origin.control_parent.clone(),
            file: original.clone(),
            enrollment,
        })
        .map_err(|_| Unconfirmed)?;
        if HEADER.len() + 4 + body.len() + COMPLETION.len() + 32 > MAX_BYTES {
            return Err(Unconfirmed);
        }
        let mut bytes = HEADER.to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&body);
        file.write_all(&bytes)?;
        observe(Cut::SettlementBodyWritten);
        file.sync_all()?;
        parent.sync_all()?;
        (file, original, bytes)
    };
    observe(Cut::SettlementStaged);
    {
        let _admitted = admit()?;
        observe(Cut::SettlementPublicationAdmitted);
        names.require(PublicationStep::Staged)?;
        if observed_leaf(parent, STAGED)?.as_ref() != Some(&original)
            || !matches_record(&file, &original, &bytes)?
        {
            return Err(Unconfirmed);
        }
        if unsafe {
            libc::renameat2(
                parent.as_raw_fd(),
                STAGED.as_ptr(),
                parent.as_raw_fd(),
                PUBLISHED.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } != 0
        {
            return Err(Unconfirmed);
        }
        observe(Cut::SettlementNameVisible);
        parent.sync_all()?;
        names.require(PublicationStep::Published)?;
    }
    observe(Cut::SettlementParentSynced);
    {
        let _admitted = admit()?;
        observe(Cut::SettlementCompletionAdmitted);
        names.require(PublicationStep::Published)?;
        if observed_leaf(parent, PUBLISHED)?.as_ref() != Some(&original)
            || !matches_record(&file, &original, &bytes)?
        {
            return Err(Unconfirmed);
        }
        bytes.extend_from_slice(COMPLETION);
        let digest = Sha256::digest(&bytes);
        file.write_all(COMPLETION)?;
        observe(Cut::SettlementCompletionStarted);
        file.write_all(&digest)?;
        observe(Cut::SettlementCompletionVisible);
        file.sync_all()?;
        bytes.extend_from_slice(&digest);
        drop(file);
        let published = PublishedSettlement {
            file: original,
            bytes,
        };
        if !published.matches(parent) || !originals_current() {
            return Err(Unconfirmed);
        }
        names.require(PublicationStep::Published)?;
        observe(Cut::SettlementComplete);
        Ok(published)
    }
}
