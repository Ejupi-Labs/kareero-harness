//! Produce only the next specified frame under the original company write hold.
use super::{super::company_consent::ConfirmedFollow, *};
use std::ffi::CString;

pub(in super::super) struct CompanyAppend {
    pub(in super::super) bytes: Vec<u8>,
    pub(in super::super) resulted_in: Lifecycle,
}

impl CompanyAppend {
    fn encode(prior: Option<&Lifecycle>, frame: Frame) -> Result<Self, Unconfirmed> {
        if !frame.shape_is_supported() {
            return Err(Unconfirmed);
        }
        let payload = serde_json::to_vec(&frame).map_err(|_| Unconfirmed)?;
        if payload.is_empty() || payload.len() > MAX_PAYLOAD {
            return Err(Unconfirmed);
        }
        let length = u32::try_from(payload.len()).map_err(|_| Unconfirmed)?;
        let mut bytes = Vec::new();
        if prior.is_none() {
            bytes.extend_from_slice(DISCRIMINATOR);
        }
        let frame_at = bytes.len();
        bytes.extend(length.to_le_bytes());
        bytes.extend(Sha256::digest(&payload));
        bytes.extend(payload);
        let mut digest = Sha256::new();
        digest.update(CHAIN_FRAME);
        digest.update(frame.previous.0);
        digest.update(&bytes[frame_at..]);
        let mut frames = prior.map_or_else(Vec::new, |prior| prior.frames.clone());
        frames.push((frame, digest.finalize().into()));
        Ok(Self {
            bytes,
            resulted_in: Lifecycle { frames },
        })
    }
}

impl Lifecycle {
    pub(in super::super) fn start(
        follow: &ConfirmedFollow,
        prefix: [u8; 32],
        writing_root: &ObjectWitness,
    ) -> Result<CompanyAppend, Unconfirmed> {
        let owner = follow.owner();
        let namespace = distinct_id(&[follow.request()]);
        let migration = distinct_id(&[follow.request(), namespace]);
        let intent = follow.migration_digest(namespace, migration)?;
        CompanyAppend::encode(
            None,
            Frame {
                version: 1,
                seq: 1,
                previous: Self::seed(prefix, owner.settlement_digest, owner.registry_scope),
                event: Event::MigrationStarted,
                applicant: Hex(*owner.applicant.as_bytes()),
                enrollment: Hex(*owner.enrollment.as_bytes()),
                selection: Hex(*owner.selection.as_bytes()),
                enrollment_operation: Hex(*owner.enrollment_operation.as_bytes()),
                original_control_digest: Hex(owner.original_control_digest),
                settlement_digest: Hex(owner.settlement_digest),
                registry_scope: Hex(owner.registry_scope),
                writing_child: Hex(*owner.writing_child.as_bytes()),
                writing_root: writing_root.clone(),
                namespace: Hex(*namespace.as_bytes()),
                migration_operation: Hex(*migration.as_bytes()),
                migration_intent: Hex(intent),
                provisioning_operation: None,
                provisioning_intent: None,
                directory: None,
                main: None,
                journal: None,
                store_schema: None,
                store_scope: None,
            },
        )
    }

    pub(in super::super) fn settle_migration(&self) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::MigrationSettled, |_| Ok(()))
    }

    pub(in super::super) fn started_for(
        &self,
        follow: &ConfirmedFollow,
    ) -> Result<bool, Unconfirmed> {
        began(&self.frames, follow)
    }

    /// Whether the request began an attempt which was abandoned since.
    pub(in super::super) fn began_abandoned_attempt(
        &self,
        follow: &ConfirmedFollow,
    ) -> Result<bool, Unconfirmed> {
        began(&self.frames[..self.latest_attempt()], follow)
    }

    /// Abandon the latest attempt. Its folder and files stay as they are.
    pub(in super::super) fn set_up_again(&self) -> Result<CompanyAppend, Unconfirmed> {
        let (previous, head) = self.frames.last().ok_or(Unconfirmed)?;
        let mut used: Vec<Uuid> = self
            .frames
            .iter()
            .flat_map(|(frame, _)| frame.identifiers())
            .map(|id| Uuid::from_bytes(id.0))
            .collect();
        let namespace = distinct_id(&used);
        used.push(namespace);
        let migration = distinct_id(&used);
        let mut next = previous.clone();
        next.version = 2;
        next.seq = next.seq.checked_add(1).ok_or(Unconfirmed)?;
        next.event = Event::SetUpAgain;
        next.previous = Hex(*head);
        next.namespace = Hex(*namespace.as_bytes());
        next.migration_operation = Hex(*migration.as_bytes());
        next.migration_intent =
            set_up_intent(next.previous, next.namespace, next.migration_operation);
        next.provisioning_operation = None;
        next.provisioning_intent = None;
        next.directory = None;
        next.main = None;
        next.journal = None;
        next.store_schema = None;
        next.store_scope = None;
        if !next.event.may_follow(previous.event) || !next.renews(&self.frames) {
            return Err(Unconfirmed);
        }
        CompanyAppend::encode(Some(self), next)
    }

    pub(in super::super) fn start_provisioning(
        &self,
        follow: &ConfirmedFollow,
    ) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::ProvisioningStarted, |next| {
            let namespace = Uuid::from_bytes(next.namespace.0);
            let migration = Uuid::from_bytes(next.migration_operation.0);
            let operation = distinct_id(&[follow.request(), namespace, migration]);
            let intent = follow.provisioning_digest(
                namespace,
                migration,
                next.migration_intent.0,
                operation,
            )?;
            next.provisioning_operation = Some(Hex(*operation.as_bytes()));
            next.provisioning_intent = Some(Hex(intent));
            Ok(())
        })
    }

    pub(in super::super) fn record_directory(
        &self,
        witness: ObjectWitness,
    ) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::DirectoryCreated, |next| {
            next.directory = Some(witness);
            Ok(())
        })
    }

    pub(in super::super) fn record_main(
        &self,
        witness: ObjectWitness,
    ) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::MainCreated, |next| {
            next.main = Some(witness);
            Ok(())
        })
    }

    pub(in super::super) fn record_journal(
        &self,
        witness: ObjectWitness,
    ) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::JournalCreated, |next| {
            next.journal = Some(witness);
            next.store_schema = Some(1);
            next.store_scope = Some(Hex(next.ready_pair().map_err(|_| Unconfirmed)?.scope));
            Ok(())
        })
    }

    pub(in super::super) fn publish_ready(&self) -> Result<CompanyAppend, Unconfirmed> {
        self.next(Event::Ready, |_| Ok(()))
    }

    /// The folder names of the attempts which were abandoned.
    pub(in super::super) fn abandoned_folders(&self) -> Result<Vec<CString>, Unconfirmed> {
        let mut folders = self.namespaces();
        folders.pop();
        folders
            .into_iter()
            .map(crate::applicant_enrollment_bootstrap::linux::company_shelf::namespace_name)
            .collect()
    }

    pub(in super::super) fn namespace(&self) -> Result<Uuid, Unconfirmed> {
        Ok(Uuid::from_bytes(
            self.frames.last().ok_or(Unconfirmed)?.0.namespace.0,
        ))
    }

    pub(in super::super) fn established_pair(&self) -> Result<ReadyShelf, Unconfirmed> {
        self.frames
            .last()
            .ok_or(Unconfirmed)?
            .0
            .ready_pair()
            .map_err(|_| Unconfirmed)
    }

    fn next(
        &self,
        event: Event,
        advance: impl FnOnce(&mut Frame) -> Result<(), Unconfirmed>,
    ) -> Result<CompanyAppend, Unconfirmed> {
        let (previous, head) = self.frames.last().ok_or(Unconfirmed)?;
        let mut next = previous.clone();
        next.version = 1;
        next.seq = next.seq.checked_add(1).ok_or(Unconfirmed)?;
        next.event = event;
        next.previous = Hex(*head);
        advance(&mut next)?;
        if !event.may_follow(previous.event) || !next.continues(previous) {
            return Err(Unconfirmed);
        }
        CompanyAppend::encode(Some(self), next)
    }
}

/// Whether the request is the one which an attempt in `entries` recorded.
fn began(entries: &[(Frame, [u8; 32])], follow: &ConfirmedFollow) -> Result<bool, Unconfirmed> {
    for (frame, _) in entries {
        let namespace = Uuid::from_bytes(frame.namespace.0);
        let migration = Uuid::from_bytes(frame.migration_operation.0);
        let began = match (frame.event, frame.provisioning_operation) {
            (Event::MigrationStarted, _) => {
                follow.migration_digest(namespace, migration)? == frame.migration_intent.0
            }
            (Event::ProvisioningStarted, Some(operation)) => {
                let intent = follow.provisioning_digest(
                    namespace,
                    migration,
                    frame.migration_intent.0,
                    Uuid::from_bytes(operation.0),
                )?;
                frame.provisioning_intent == Some(Hex(intent))
            }
            _ => false,
        };
        if began {
            return Ok(true);
        }
    }
    Ok(false)
}

fn distinct_id(excluded: &[Uuid]) -> Uuid {
    loop {
        let id = Uuid::new_v4();
        if !excluded.contains(&id) {
            return id;
        }
    }
}

#[derive(Clone, Copy)]
pub(in super::super) enum RegistryTransition {
    Migrate,
    Reserve,
    Ready,
    /// Give the row to the attempt which set up again began.
    Reset,
}

impl RegistryTransition {
    // Match the exact earlier authoritative version, including every immutable
    // field. No replacement-of-singleton or repair can satisfy this update.
    fn prior(
        self,
        chain: &Lifecycle,
        rows: &PreparedRows<'_>,
    ) -> Result<bool, PrivateStoreUnavailable> {
        if matches!(self, Self::Migrate) {
            return Ok(chain.frames.len() == 1);
        }
        self.target(chain)?;
        match self {
            Self::Migrate => Ok(false),
            Self::Reserve => Ok(chain.registry_row(rows, true)? == CompanyRow::NeverUsed),
            Self::Ready => Ok(chain.registry_row(rows, true)? == CompanyRow::Provisioning),
            Self::Reset => chain.abandoned_row(rows),
        }
    }

    pub(in super::super) fn require_target(
        self,
        chain: &Lifecycle,
        rows: &PreparedRows<'_>,
    ) -> Result<(), PrivateStoreUnavailable> {
        let (frame, phase, head) = self.target(chain)?;
        if frame.matches_row(rows, phase, head)? {
            Ok(())
        } else {
            Err(PrivateStoreUnavailable)
        }
    }

    fn target(
        self,
        chain: &Lifecycle,
    ) -> Result<(&Frame, &'static str, &[u8; 32]), PrivateStoreUnavailable> {
        let (last, head) = chain.frames.last().ok_or(PrivateStoreUnavailable)?;
        let phase = match (self, last.event) {
            (Self::Migrate, Event::MigrationStarted) => "never_used",
            (Self::Reserve, Event::ProvisioningStarted) => "provisioning",
            (Self::Ready, Event::JournalCreated) => "ready",
            (Self::Reset, Event::SetUpAgain) => "never_used",
            _ => return Err(PrivateStoreUnavailable),
        };
        Ok((last, phase, head))
    }

    pub(in super::super) fn apply(
        self,
        chain: &Lifecycle,
        rows: &PreparedRows<'_>,
        create_extension: impl FnOnce() -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<(), PrivateStoreUnavailable> {
        if !self.prior(chain, rows)? {
            return Err(PrivateStoreUnavailable);
        }
        let blob =
            |value: &ObjectWitness| serde_json::to_vec(value).map_err(|_| PrivateStoreUnavailable);
        let optional_blob = |value: &Option<ObjectWitness>| value.as_ref().map(blob).transpose();
        let (frame, phase, head) = self.target(chain)?;
        let changed = match self {
            Self::Migrate => {
                create_extension()?;
                rows.execute(
                    "INSERT INTO applicant_followed_companies VALUES (1,1,'never_used',?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,NULL,NULL,NULL,NULL,NULL,NULL,NULL)",
                    rusqlite::params![head.as_slice(), frame.applicant.0.as_slice(), frame.enrollment.0.as_slice(),
                        frame.selection.0.as_slice(), frame.enrollment_operation.0.as_slice(),
                        frame.original_control_digest.0.as_slice(), frame.settlement_digest.0.as_slice(),
                        frame.registry_scope.0.as_slice(), frame.writing_child.0.as_slice(), blob(&frame.writing_root)?,
                        frame.namespace.0.as_slice(), frame.migration_operation.0.as_slice(), frame.migration_intent.0.as_slice()],
                )?
            }
            Self::Reserve => rows.execute(
                "UPDATE applicant_followed_companies SET phase='provisioning',chain_head=?1,
                 provisioning_operation=?2,provisioning_intent=?3 WHERE slot=1 AND phase='never_used'",
                rusqlite::params![head.as_slice(), frame.provisioning_operation.as_ref().map(|value| value.0.as_slice()),
                    frame.provisioning_intent.as_ref().map(|value| value.0.as_slice())],
            )?,
            Self::Ready => rows.execute(
                "UPDATE applicant_followed_companies SET phase='ready',chain_head=?1,directory=?2,
                 main=?3,journal=?4,store_schema=?5,store_scope=?6 WHERE slot=1 AND phase='provisioning'",
                rusqlite::params![head.as_slice(), optional_blob(&frame.directory)?, optional_blob(&frame.main)?,
                    optional_blob(&frame.journal)?, frame.store_schema, frame.store_scope.as_ref().map(|value| value.0.as_slice())],
            )?,
            Self::Reset => rows.execute(
                "UPDATE applicant_followed_companies SET phase='never_used',chain_head=?1,namespace=?2,
                 migration_operation=?3,migration_intent=?4,provisioning_operation=NULL,
                 provisioning_intent=NULL WHERE slot=1 AND phase IN ('never_used','provisioning')",
                rusqlite::params![head.as_slice(), frame.namespace.0.as_slice(),
                    frame.migration_operation.0.as_slice(), frame.migration_intent.0.as_slice()],
            )?,
        };
        if changed != 1 || !frame.matches_row(rows, phase, head)? {
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    }
}
