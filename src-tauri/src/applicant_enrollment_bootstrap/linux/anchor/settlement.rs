//! Publish evidence of the original closed writer under its independent control.
//! The completion frame can only be written after syncing the published name.
use super::{continuity::EventQueue, *};
use std::os::unix::fs::FileExt;

const STAGED: &CStr = c"applicant-settlement.pending";
const PUBLISHED: &CStr = c"applicant-settlement";
const HEADER: &[u8] = b"kareero-applicant-settlement-v1\n";
const COMPLETION: &[u8] = b"kareero-settlement-complete-v1\n";
const MAX_BYTES: usize = 8192;

#[derive(Serialize)]
pub(super) struct OriginalEnrollment<'a> {
    pub(super) presentation: Uuid,
    pub(super) preparation_digest: [u8; 32],
    pub(super) writing_child: Uuid,
    pub(super) writing_original: &'a ObjectWitness,
    pub(super) receipt: &'a EnrollmentReceipt,
}

#[derive(Serialize)]
struct Body<'a> {
    version: u8,
    kind: &'static str,
    outcome: &'static str,
    original_control_digest: [u8; 32],
    parent: &'a ObjectWitness,
    file: &'a ObjectWitness,
    enrollment: OriginalEnrollment<'a>,
}

pub(super) struct PublishedSettlement {
    file: ObjectWitness,
    bytes: Vec<u8>,
}

impl PublishedSettlement {
    pub(super) fn matches(&self, parent: &File) -> bool {
        let compare = || -> Result<bool, Unconfirmed> {
            let file = open_child(parent, PUBLISHED, libc::O_RDONLY | libc::O_NONBLOCK)?;
            let continuity = OriginalContinuity::new()?;
            continuity.observe(&file, true)?;
            Ok(observed_leaf(parent, STAGED)?.is_none()
                && matches_record(&file, &self.file, &self.bytes)?
                && observed_leaf(parent, PUBLISHED)?.as_ref() == Some(&self.file)
                && continuity.current())
        };
        compare().unwrap_or(false)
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
    enrollment: OriginalEnrollment<'_>,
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
            kind: "enrollment",
            outcome: "selected",
            original_control_digest: Sha256::digest(origin).into(),
            parent: &control.original.origin.control_parent,
            file: &original,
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
