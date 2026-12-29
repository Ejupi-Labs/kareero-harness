//! Produce only the next specified frame under the original company write hold.
use super::{super::company_consent::ConfirmedFollow, *};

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
        let start = &self.frames.first().ok_or(Unconfirmed)?.0;
        let namespace = Uuid::from_bytes(start.namespace.0);
        let migration = Uuid::from_bytes(start.migration_operation.0);
        Ok(follow.migration_digest(namespace, migration)? == start.migration_intent.0)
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
        next.seq += 1;
        next.event = event;
        next.previous = Hex(*head);
        advance(&mut next)?;
        if !next.continues(previous) {
            return Err(Unconfirmed);
        }
        CompanyAppend::encode(Some(self), next)
    }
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
}

impl RegistryTransition {
    // Match the exact earlier authoritative version, including every immutable
    // field. No replacement-of-singleton or repair can satisfy this update.
    fn prior(
        self,
        chain: &Lifecycle,
        rows: &PreparedRows<'_>,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let frames = &chain.frames;
        match self {
            Self::Migrate => Ok(frames.len() == 1),
            Self::Reserve if frames.len() == 3 => {
                frames[1].0.matches_row(rows, "never_used", &frames[0].1)
            }
            Self::Ready if frames.len() == 6 => {
                frames[2].0.matches_row(rows, "provisioning", &frames[2].1)
            }
            _ => Ok(false),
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
        let frames = &chain.frames;
        match self {
            Self::Migrate if frames.len() == 1 => Ok((&frames[0].0, "never_used", &frames[0].1)),
            Self::Reserve if frames.len() == 3 => Ok((&frames[2].0, "provisioning", &frames[2].1)),
            Self::Ready if frames.len() == 6 => Ok((&frames[5].0, "ready", &frames[5].1)),
            _ => Err(PrivateStoreUnavailable),
        }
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
        };
        if changed != 1 || !frame.matches_row(rows, phase, head)? {
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    }
}
