//! Original account witnesses for reports, employer decisions and private experiences.
//! These stores share file qualification. Each has its own pair and first-use proof.
use super::stopped_save;
use super::*;
use crate::{
    applicant_enrollment_review::FreshWritingSetup,
    prior_application_history::ReportWritingNamespace,
    recorded_object::RecordedObject,
    saved_goal_entries::{ApplicantSelection, VisitCheck},
};
use private_sqlite::{PreparedPair, PreparedPairCustody, PreparedPairUse, PrivateStore};
use std::os::fd::AsFd;
use writing_store::{absent, append_owner, create_empty, matches, named, read_record};

// The native caller is integrated separately from first-use qualification.
#[allow(dead_code)]
pub(crate) mod exclusion_store;
pub(crate) mod experience_store;
pub(crate) mod stopped_first_save;
struct StoreNames {
    purpose: StorePurpose,
    record: &'static CStr,
    spent: &'static CStr,
    files: &'static [&'static CStr; 4],
    requests: Option<&'static CStr>,
}

#[derive(Clone, Copy)]
enum StorePurpose {
    Reports,
    Exclusions,
    Experiences,
}

const REPORTS: StoreNames = StoreNames {
    purpose: StorePurpose::Reports,
    record: c"prior-application-reports.owner",
    spent: c"prior-application-reports.spent",
    files: &[
        c"prior-application-reports.sqlite3",
        c"prior-application-reports.sqlite3-journal",
        c"prior-application-reports.sqlite3-wal",
        c"prior-application-reports.sqlite3-shm",
    ],
    requests: None,
};
const EXCLUSIONS: StoreNames = StoreNames {
    purpose: StorePurpose::Exclusions,
    record: c"employer-exclusions.owner",
    spent: c"employer-exclusions.spent",
    files: &[
        c"employer-exclusions.sqlite3",
        c"employer-exclusions.sqlite3-journal",
        c"employer-exclusions.sqlite3-wal",
        c"employer-exclusions.sqlite3-shm",
    ],
    requests: Some(c"employer-exclusions.requests"),
};
const EXPERIENCES: StoreNames = StoreNames {
    purpose: StorePurpose::Experiences,
    record: c"private-employer-experiences.owner",
    spent: c"private-employer-experiences.spent",
    files: &[
        c"private-employer-experiences.sqlite3",
        c"private-employer-experiences.sqlite3-journal",
        c"private-employer-experiences.sqlite3-wal",
        c"private-employer-experiences.sqlite3-shm",
    ],
    requests: None,
};

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExclusionIdentity {
    pub(crate) workspace: Uuid,
    pub(crate) lineage: Uuid,
}

impl ExclusionIdentity {
    fn new() -> Self {
        Self {
            workspace: Uuid::new_v4(),
            lineage: Uuid::new_v4(),
        }
    }

    fn valid(self, receipt: &EnrollmentReceipt) -> bool {
        let issued = [
            receipt.applicant_id,
            receipt.operation_id,
            receipt.enrollment_generation,
            receipt.selection_generation,
        ];
        self.lineage != self.workspace
            && [self.workspace, self.lineage]
                .iter()
                .all(|id| id.get_version_num() == 4 && !issued.contains(id))
    }
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Phase {
    Unused,
    Reserved {
        spent: ObjectWitness,
    },
    Complete {
        spent: ObjectWitness,
        main: ObjectWitness,
        journal: ObjectWitness,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        requests: Option<ObjectWitness>,
    },
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnerRecord {
    version: u8,
    principal: u32,
    receipt: EnrollmentReceipt,
    record: ObjectWitness,
    profile: ObjectWitness,
    workspace: ObjectWitness,
    writing_directory: ObjectWitness,
    control_parent: ObjectWitness,
    settlement: ObjectWitness,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exclusions: Option<ExclusionIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private_experience: Option<Uuid>,
    phase: Phase,
}

impl OwnerRecord {
    fn unused(
        owner: &HeldWritingOwner<'_>,
        file: &File,
        exclusions: Option<ExclusionIdentity>,
        private_experience: Option<Uuid>,
    ) -> Result<Self, Unconfirmed> {
        if exclusions.is_some_and(|id| !id.valid(owner.receipt))
            || private_experience.is_some_and(|id| {
                id.get_version_num() != 4
                    || id.get_variant() != uuid::Variant::RFC4122
                    || [
                        owner.receipt.applicant_id,
                        owner.receipt.operation_id,
                        owner.receipt.enrollment_generation,
                        owner.receipt.selection_generation,
                    ]
                    .contains(&id)
            })
        {
            return Err(Unconfirmed);
        }
        let profile = ObjectWitness::original(owner.profile, true)?;
        if profile.is_same_object(owner.workspace_original)
            || owner.workspace_original.is_same_object(owner.original)
        {
            return Err(Unconfirmed);
        }
        Ok(Self {
            version: 1,
            principal: owner.principal,
            receipt: owner.receipt.clone(),
            record: ObjectWitness::original(file, false)?,
            profile,
            workspace: owner.workspace_original.clone(),
            writing_directory: owner.original.clone(),
            control_parent: owner.control_original.clone(),
            settlement: owner.settlement.clone(),
            exclusions,
            private_experience,
            phase: Phase::Unused,
        })
    }

    fn line(&self) -> Result<Vec<u8>, Unconfirmed> {
        let mut bytes = serde_json::to_vec(self).map_err(|_| Unconfirmed)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    fn with_phase(&self, phase: Phase) -> Self {
        Self {
            phase,
            ..self.clone()
        }
    }

    fn spent(&self) -> Option<&ObjectWitness> {
        match &self.phase {
            Phase::Unused => None,
            Phase::Reserved { spent } | Phase::Complete { spent, .. } => Some(spent),
        }
    }

    fn complete(
        &self,
        main: ObjectWitness,
        journal: ObjectWitness,
        requests: Option<ObjectWitness>,
    ) -> Result<Self, Unconfirmed> {
        let Phase::Reserved { spent } = &self.phase else {
            return Err(Unconfirmed);
        };
        let taken = [&self.record, spent];
        if main.is_same_object(&journal)
            || [&main, &journal]
                .iter()
                .any(|id| taken.iter().any(|other| id.is_same_object(other)))
            || self.exclusions.is_some() != requests.is_some()
            || requests.as_ref().is_some_and(|id| {
                [&main, &journal, &self.record, spent]
                    .iter()
                    .any(|other| id.is_same_object(other))
            })
        {
            return Err(Unconfirmed);
        }
        Ok(self.with_phase(Phase::Complete {
            spent: spent.clone(),
            main,
            journal,
            requests,
        }))
    }
}

/// The consumed marker binds the original unused witness and is separately bound
/// by the reservation and completed owner record. Losing either one cannot
/// turn a previously consumed witness back into positive first-use evidence.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpentRecord<'a> {
    version: u8,
    marker: &'a ObjectWitness,
    unused: OwnerRecord,
}

fn spent_line(identity: &OwnerRecord, marker: &ObjectWitness) -> Result<Vec<u8>, Unconfirmed> {
    let mut bytes = serde_json::to_vec(&SpentRecord {
        version: 1,
        marker,
        unused: identity.with_phase(Phase::Unused),
    })
    .map_err(|_| Unconfirmed)?;
    bytes.push(b'\n');
    Ok(bytes)
}

struct SpentWitness {
    leaf: &'static CStr,
    file: File,
    identity: ObjectWitness,
    bytes: Vec<u8>,
    name: NamespaceContinuity,
    original: OriginalContinuity,
    content: OriginalContinuity,
}

impl SpentWitness {
    fn current(&self, parent: &File) -> bool {
        self.name.current()
            && self.original.current()
            && self.content.current()
            && matches(&self.file, false, &self.identity)
            && named(parent, self.leaf, false, &self.identity)
            && read_record(&self.file).ok().as_ref() == Some(&self.bytes)
            && self.name.current()
            && self.original.current()
            && self.content.current()
    }

    fn open(
        owner: &HeldWritingOwner<'_>,
        identity: &OwnerRecord,
        leaf: &'static CStr,
    ) -> Result<Self, Unconfirmed> {
        let expected = identity.spent().ok_or(Unconfirmed)?;
        let name = NamespaceContinuity::observe(owner.control_parent, &[leaf])?;
        let file = open_child(
            owner.control_parent,
            leaf,
            libc::O_RDONLY | libc::O_NONBLOCK,
        )?;
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        let content = OriginalContinuity::new()?;
        content.observe_database(&file)?;
        let found = ObjectWitness::original(&file, false)?;
        if !found.is_same_object(expected) || found.is_same_object(&identity.record) {
            return Err(Unconfirmed);
        }
        let witness = Self {
            leaf,
            file,
            identity: expected.clone(),
            bytes: spent_line(identity, expected)?,
            name,
            original,
            content,
        };
        witness
            .current(owner.control_parent)
            .then_some(witness)
            .ok_or(Unconfirmed)
    }

    fn consume(record: &RecordView<'_>, live: &dyn VisitCheck) -> Result<Self, Unconfirmed> {
        let owner = record.owner;
        let leaf = record.store.spent;
        let mut creation = ExpectedDirectoryCreation::observe_file(owner.control_parent, leaf)?;
        if !live.current() || !record.current() || !absent(owner.control_parent, leaf) {
            return Err(Unconfirmed);
        }
        let file = create_empty(owner.control_parent, leaf)?;
        creation.confirm()?;
        if !live.current() {
            return Err(Unconfirmed);
        }
        let identity = ObjectWitness::original(&file, false)?;
        if identity.is_same_object(&record.identity.record) {
            return Err(Unconfirmed);
        }
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        let name = NamespaceContinuity::observe(owner.control_parent, &[leaf])?;
        if !live.current() || !record.record_current() || !original.current() || !name.current() {
            return Err(Unconfirmed);
        }
        let bytes = spent_line(&record.identity, &identity)?;
        let content = append_owner(&file, owner.control_parent, &[], &bytes)?;
        let witness = Self {
            leaf,
            file,
            identity,
            bytes,
            name,
            original,
            content,
        };
        creation.confirm()?;
        if !live.current() || !record.record_current() || !witness.current(owner.control_parent) {
            return Err(Unconfirmed);
        }
        Ok(witness)
    }
}

enum Consumption {
    Unused(NamespaceContinuity),
    Spent(SpentWitness),
}

struct RecordView<'a> {
    store: &'static StoreNames,
    owner: &'a HeldWritingOwner<'a>,
    file: File,
    identity: OwnerRecord,
    bytes: Vec<u8>,
    name: NamespaceContinuity,
    original: OriginalContinuity,
    content: OriginalContinuity,
    consumption: Consumption,
}

impl<'a> RecordView<'a> {
    fn open(
        owner: &'a HeldWritingOwner<'a>,
        store: &'static StoreNames,
        writable: bool,
    ) -> Result<Self, Unconfirmed> {
        let name = NamespaceContinuity::observe(owner.control_parent, &[store.record])?;
        let file = open_child(
            owner.control_parent,
            store.record,
            (if writable {
                libc::O_RDWR
            } else {
                libc::O_RDONLY
            }) | libc::O_NONBLOCK,
        )?;
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        let content = OriginalContinuity::new()?;
        content.observe_database(&file)?;
        let bytes = read_record(&file)?;
        // Only the independently named, pinned account file supplies durable domain IDs.
        // Recreate every other field from today's original account before using them.
        let first = bytes
            .split(|byte| *byte == b'\n')
            .next()
            .ok_or(Unconfirmed)?;
        let unused = recorded_unused(owner, store, &file, first)?;
        let mut expected = unused.line()?;
        let identity = if expected == bytes {
            unused
        } else {
            let rest = bytes.strip_prefix(expected.as_slice()).ok_or(Unconfirmed)?;
            let end = rest
                .iter()
                .position(|byte| *byte == b'\n')
                .ok_or(Unconfirmed)?;
            let reserved: OwnerRecord =
                serde_json::from_slice(&rest[..end]).map_err(|_| Unconfirmed)?;
            let Phase::Reserved { spent } = &reserved.phase else {
                return Err(Unconfirmed);
            };
            if reserved
                != unused.with_phase(Phase::Reserved {
                    spent: spent.clone(),
                })
                || spent.is_same_object(&unused.record)
            {
                return Err(Unconfirmed);
            }
            expected.extend(reserved.line()?);
            if expected == bytes {
                reserved
            } else {
                let complete: OwnerRecord = serde_json::from_slice(
                    bytes
                        .strip_prefix(expected.as_slice())
                        .ok_or(Unconfirmed)?
                        .strip_suffix(b"\n")
                        .ok_or(Unconfirmed)?,
                )
                .map_err(|_| Unconfirmed)?;
                let Phase::Complete {
                    main,
                    journal,
                    requests,
                    ..
                } = &complete.phase
                else {
                    return Err(Unconfirmed);
                };
                if complete != reserved.complete(main.clone(), journal.clone(), requests.clone())? {
                    return Err(Unconfirmed);
                }
                expected.extend(complete.line()?);
                if expected != bytes {
                    return Err(Unconfirmed);
                }
                complete
            }
        };
        let consumption = if identity.spent().is_some() {
            Consumption::Spent(SpentWitness::open(owner, &identity, store.spent)?)
        } else {
            Consumption::Unused(NamespaceContinuity::observe(
                owner.control_parent,
                &[store.spent],
            )?)
        };

        let view = Self {
            store,
            owner,
            file,
            identity,
            bytes,
            name,
            original,
            content,
            consumption,
        };
        view.current().then_some(view).ok_or(Unconfirmed)
    }

    fn record_current(&self) -> bool {
        self.owner.current() && self.recorded_facts_current() && self.owner.current()
    }

    /// The store's own owner record, without the owner who lent it.
    fn recorded_facts_current(&self) -> bool {
        self.name.current()
            && self.original.current()
            && self.content.current()
            && matches(&self.file, false, &self.identity.record)
            && named(
                self.owner.control_parent,
                self.store.record,
                false,
                &self.identity.record,
            )
            && read_record(&self.file).ok().as_ref() == Some(&self.bytes)
            && self.name.current()
            && self.original.current()
            && self.content.current()
    }

    /// The first use of this store is still unused, or still the one spent.
    fn consumption_current(&self) -> bool {
        match &self.consumption {
            Consumption::Unused(names) => {
                self.identity.spent().is_none()
                    && names.current()
                    && absent(self.owner.control_parent, self.store.spent)
                    && names.current()
            }
            Consumption::Spent(witness) => {
                self.identity
                    .spent()
                    .is_none_or(|id| id == &witness.identity)
                    && witness.current(self.owner.control_parent)
            }
        }
    }

    fn current(&self) -> bool {
        let consumption = self.consumption_current();
        self.record_current() && consumption && self.record_current()
    }

    /// Everything this record proves, for a guard which verifies the
    /// applicant route itself before and after this call.
    fn own_facts_current(&self) -> bool {
        self.owner.own_facts_current()
            && self.recorded_facts_current()
            && self.consumption_current()
    }

    fn consume(&mut self, live: &dyn VisitCheck) -> Result<ObjectWitness, Unconfirmed> {
        let witness = SpentWitness::consume(self, live)?;
        let identity = witness.identity.clone();
        self.consumption = Consumption::Spent(witness);
        (live.current() && self.current())
            .then_some(identity)
            .ok_or(Unconfirmed)
    }

    fn append(&mut self, next: OwnerRecord, live: &dyn VisitCheck) -> Result<(), Unconfirmed> {
        if !live.current() || !self.current() {
            return Err(Unconfirmed);
        }
        let line = next.line()?;
        self.content = append_owner(&self.file, self.owner.control_parent, &self.bytes, &line)?;
        self.bytes.extend(line);
        self.identity = next;
        (live.current() && self.current())
            .then_some(())
            .ok_or(Unconfirmed)
    }
}

/// The unused line which this account and store must have recorded, as `first`
/// gives it for the durable identifiers and the recorded witnesses.
fn recorded_unused(
    owner: &HeldWritingOwner<'_>,
    store: &StoreNames,
    file: &File,
    first: &[u8],
) -> Result<OwnerRecord, Unconfirmed> {
    let previous: OwnerRecord = serde_json::from_slice(first).map_err(|_| Unconfirmed)?;
    let (exclusions, experience) = match store.purpose {
        StorePurpose::Reports => (None, None),
        StorePurpose::Exclusions => (Some(previous.exclusions.ok_or(Unconfirmed)?), None),
        StorePurpose::Experiences => (None, Some(previous.private_experience.ok_or(Unconfirmed)?)),
    };
    let mut unused = OwnerRecord::unused(owner, file, exclusions, experience)?;
    // Later comparisons and the store's scope use the recorded witnesses.
    unused.record = previous.record.rejoin(file, false)?.clone();
    unused.profile = previous.profile.rejoin(owner.profile, true)?.clone();
    Ok(unused)
}

impl StoreNames {
    fn unused(&self, owner: &HeldWritingOwner<'_>) -> bool {
        self.files.iter().all(|name| absent(owner.directory, name))
            && self
                .requests
                .is_none_or(|name| absent(owner.control_parent, name))
    }

    fn observe_requests(
        &self,
        owner: &HeldWritingOwner<'_>,
    ) -> Result<Option<NamespaceContinuity>, Unconfirmed> {
        self.requests
            .map(|leaf| NamespaceContinuity::observe(owner.control_parent, &[leaf]))
            .transpose()
    }
}

/// The settled enrollment alone cannot issue this witness. The caller must
/// possess the live fresh confirmation proof, which is not recoverable later.
pub(crate) fn issue_unused(
    config: &Path,
    profile: &Path,
    setup: &FreshWritingSetup,
) -> Result<(), Unconfirmed> {
    issue_for(&REPORTS, config, profile, setup)
}

fn issue_for(
    store: &'static StoreNames,
    config: &Path,
    profile: &Path,
    setup: &FreshWritingSetup,
) -> Result<(), Unconfirmed> {
    with_protected_writing(config, profile, WritingAccess::Write, |owner| {
        let marker = store.observe_requests(owner)?;
        let proof = || {
            let approved = match store.purpose {
                StorePurpose::Reports => setup.current_for_reports(),
                StorePurpose::Exclusions => setup.current_for_employer_decisions(),
                StorePurpose::Experiences => setup.current_for_private_experiences(),
            };
            approved
                && setup.receipt() == owner.receipt
                && owner.current()
                && marker.as_ref().is_none_or(NamespaceContinuity::current)
        };
        let mut creation =
            ExpectedDirectoryCreation::observe_file(owner.control_parent, store.record)?;
        let record_absence = NamespaceContinuity::observe(owner.control_parent, &[store.record])?;
        let spent_absence = NamespaceContinuity::observe(owner.control_parent, &[store.spent])?;
        let names = NamespaceContinuity::observe(owner.directory, store.files)?;
        if !proof()
            || !record_absence.current()
            || !spent_absence.current()
            || !names.current()
            || !absent(owner.control_parent, store.record)
            || !absent(owner.control_parent, store.spent)
            || !store.unused(owner)
        {
            return Err(Unconfirmed);
        }
        let file = create_empty(owner.control_parent, store.record)?;
        creation.confirm()?;
        let identity = OwnerRecord::unused(
            owner,
            &file,
            store.requests.map(|_| ExclusionIdentity::new()),
            matches!(store.purpose, StorePurpose::Experiences).then(Uuid::new_v4),
        )?;
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        if !proof()
            || !original.current()
            || !names.current()
            || !spent_absence.current()
            || !absent(owner.control_parent, store.spent)
            || !store.unused(owner)
        {
            return Err(Unconfirmed);
        }
        let line = identity.line()?;
        let content = append_owner(&file, owner.control_parent, &[], &line)?;
        creation.confirm()?;
        if !proof()
            || !original.current()
            || !content.current()
            || !names.current()
            || !spent_absence.current()
            || !absent(owner.control_parent, store.spent)
            || !named(owner.control_parent, store.record, false, &identity.record)
            || !store.unused(owner)
            || read_record(&file)? != line
        {
            return Err(Unconfirmed);
        }
        Ok(())
    })
}

/// The two descriptors keep the original object available to the native pager
/// with a read-only journal for passive checks and the writer's separate journal.
pub(crate) struct ReportPair<'a> {
    store: &'static StoreNames,
    owner: &'a HeldWritingOwner<'a>,
    main: &'a File,
    journal: &'a File,
    write_journal: Option<&'a File>,
}

impl ReportPair<'_> {
    fn prepared<'a>(&'a self, journal: &'a File) -> PreparedPair<'a> {
        PreparedPair {
            main: PrivateStore {
                root_path: &self.owner.workspace_location,
                root: self.owner.workspace.as_fd(),
                directory_name: &self.owner.writing_name,
                directory: self.owner.directory.as_fd(),
                leaf_name: self.store.files[0]
                    .to_str()
                    .expect("fixed account file name"),
                leaf: self.main.as_fd(),
            },
            journal: journal.as_fd(),
        }
    }

    pub(crate) fn read(&self) -> PreparedPair<'_> {
        self.prepared(self.journal)
    }
    pub(crate) fn write(&self) -> Result<PreparedPair<'_>, Unconfirmed> {
        Ok(self.prepared(self.write_journal.ok_or(Unconfirmed)?))
    }
}

enum Contents {
    Passive(OriginalContinuity),
    Writing(PreparedRegistryContent),
}

struct PairObjects<'a> {
    main: &'a File,
    journal: &'a File,
    write_journal: Option<&'a File>,
    originals: OriginalContinuity,
    content: Contents,
}

pub(crate) struct ReportCustody<'a> {
    entry: &'a dyn VisitCheck,
    record: &'a RecordView<'a>,
    names: NamespaceContinuity,
    request_names: Option<NamespaceContinuity>,
    objects: Option<PairObjects<'a>>,
}

impl ReportCustody<'_> {
    /// Full path checks bracket the visitor. Inside another pager's final cut,
    /// rely on the same already armed object, content and namespace watches.
    fn discovery_current(&self) -> bool {
        self.entry.current() && self.passive_watches_current()
    }

    /// The same for a guard which verifies the applicant route around it.
    fn discovery_current_between_routes(&self) -> bool {
        self.entry.current_between_routes() && self.passive_watches_current()
    }

    fn passive_watches_current(&self) -> bool {
        self.watches_current()
            && self
                .objects
                .as_ref()
                .is_none_or(|objects| matches!(objects.content, Contents::Passive(_)))
    }

    /// Every armed watch of this store and its owner. A watch keeps a change
    /// which it has seen, so this also refuses an object that was put back.
    fn watches_current(&self) -> bool {
        let record = self.record;
        let consumption = match &record.consumption {
            Consumption::Unused(names) => names.current(),
            Consumption::Spent(witness) => {
                witness.name.current() && witness.original.current() && witness.content.current()
            }
        };
        record.owner.discovery_current()
            && record.name.current()
            && record.original.current()
            && record.content.current()
            && consumption
            && self.names.current()
            && self
                .request_names
                .as_ref()
                .is_none_or(NamespaceContinuity::current)
            && self.objects.as_ref().is_none_or(|objects| {
                objects.originals.current()
                    && match &objects.content {
                        Contents::Passive(proof) => proof.current(),
                        Contents::Writing(proof) => proof.current(),
                    }
            })
    }

    fn current(&self) -> bool {
        self.entry.current()
            && self.record.current()
            && self.pair_facts_current()
            && self.record.current()
            && self.entry.current()
    }

    /// The database, its journal and the names around them, without the
    /// record which names them.
    fn pair_facts_current(&self) -> bool {
        if !self.names.current() {
            return false;
        }
        let owner = self.record.owner;
        let store = self.record.store;
        let requests_current = || {
            self.request_names
                .as_ref()
                .is_none_or(NamespaceContinuity::current)
        };
        if !requests_current() {
            return false;
        }
        let joined = match (&self.record.identity.phase, &self.objects) {
            (Phase::Unused, None) => store.unused(owner),
            (
                Phase::Complete {
                    main,
                    journal,
                    requests,
                    ..
                },
                Some(objects),
            ) => {
                let originals = match (store.requests, requests) {
                    (None, None) => true,
                    (Some(leaf), Some(id)) => named(owner.control_parent, leaf, false, id),
                    _ => false,
                };
                originals
                    && objects.originals.current()
                    && matches(objects.main, false, main)
                    && matches(objects.journal, false, journal)
                    && objects
                        .write_journal
                        .is_none_or(|file| matches(file, false, journal))
                    && named(owner.directory, store.files[0], false, main)
                    && named(owner.directory, store.files[1], false, journal)
                    && absent(owner.directory, store.files[2])
                    && absent(owner.directory, store.files[3])
                    && match &objects.content {
                        Contents::Passive(proof) => proof.current(),
                        Contents::Writing(proof) => proof.current(),
                    }
                    && objects.originals.current()
            }
            _ => false,
        };
        joined && requests_current() && self.names.current()
    }

    /// Everything this store and its visit prove, for `verify_around`.
    fn own_facts_current(&self) -> bool {
        self.entry.current_between_routes()
            && self.record.own_facts_current()
            && self.pair_facts_current()
    }

    /// Answer one file operation. `change` moves the content watches to the
    /// next stage of a write between two readings of all own facts.
    fn answer(&self, own: &dyn Fn() -> bool, change: Option<&dyn Fn() -> bool>) -> bool {
        let facts = || self.own_facts_current() && own();
        self.record.owner.verify_around(
            || facts() && change.is_none_or(|change| change() && facts()),
            || self.watches_current() && self.entry.current_between_routes() && own(),
        )
    }
}

impl PreparedPairCustody for ReportCustody<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.originals_current_with(at, &|| true)
    }

    fn admit_content_writes(&self) -> bool {
        self.admit_content_writes_with(&|| true)
    }
}

impl ReportWritingNamespace for ReportCustody<'_> {
    fn recorded_devices(&self) -> Option<[u64; 4]> {
        let record = &self.record.identity;
        let Phase::Complete { main, journal, .. } = &record.phase else {
            return None;
        };
        Some(
            [&record.workspace, &record.writing_directory, main, journal]
                .map(ObjectWitness::device),
        )
    }
    fn selection(&self) -> ApplicantSelection {
        let receipt = self.record.owner.receipt;
        ApplicantSelection {
            applicant_id: receipt.applicant_id,
            enrollment_generation: receipt.enrollment_generation,
            selection_generation: receipt.selection_generation,
        }
    }
    fn original_profile(&self) -> &File {
        self.record.owner.profile
    }
    fn original_workspace(&self) -> &File {
        self.record.owner.workspace
    }
    fn committed_writing_directory(&self) -> &File {
        self.record.owner.directory
    }
    fn originals_current_with(&self, at: PreparedPairUse, own: &dyn Fn() -> bool) -> bool {
        if at == PreparedPairUse::BeforeClose
            && let Some(PairObjects {
                main,
                journal,
                content: Contents::Writing(proof),
                ..
            }) = &self.objects
        {
            return self.answer(own, Some(&|| proof.finish_pager_write(main, journal)));
        }
        self.answer(own, None)
    }
    fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool {
        let Some(PairObjects {
            content: Contents::Writing(proof),
            ..
        }) = &self.objects
        else {
            return false;
        };
        matches!(self.record.owner.access, WritingAccess::Write)
            && self.answer(own, Some(&|| proof.begin_pager_write()))
    }
}

/// No initialization or recovery occurs here. The exact unused witness can
/// supply a supported empty projection, and a committed record must rejoin both files.
#[cfg(test)]
pub(crate) fn with_existing<T>(
    owner: &HeldWritingOwner<'_>,
    visit: impl FnOnce(Option<ReportPair<'_>>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_existing_scoped(owner, &|| true, visit)
}

pub(crate) fn with_existing_scoped<T>(
    owner: &HeldWritingOwner<'_>,
    live: &dyn VisitCheck,
    visit: impl FnOnce(Option<ReportPair<'_>>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_store(owner, &REPORTS, live, visit)
}

fn with_store<T>(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
    visit: impl FnOnce(Option<ReportPair<'_>>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if !live.current() {
        return Err(Unconfirmed);
    }
    let request_names = store.observe_requests(owner)?;
    let record = RecordView::open(owner, store, false)?;
    let names = NamespaceContinuity::observe(owner.directory, store.files)?;
    if matches!(record.identity.phase, Phase::Unused) {
        let custody = ReportCustody {
            entry: live,
            record: &record,
            names,
            request_names,
            objects: None,
        };
        if !custody.current() {
            return Err(Unconfirmed);
        }
        let result = visit(None, &custody)?;
        return custody.current().then_some(result).ok_or(Unconfirmed);
    }
    let Phase::Complete {
        main: original_main,
        journal: original_journal,
        ..
    } = &record.identity.phase
    else {
        return Err(Unconfirmed);
    };
    // The main pin cannot release SQLite POSIX locks when other checked names
    // are opened or closed during a held operation.
    let main = open_child(owner.directory, store.files[0], libc::O_PATH)?;
    let journal_pin = open_child(owner.directory, store.files[1], libc::O_PATH)?;
    if !matches(&main, false, original_main) || !matches(&journal_pin, false, original_journal) {
        return Err(Unconfirmed);
    }
    let originals = OriginalContinuity::new()?;
    originals.observe(&main, false)?;
    originals.observe(&journal_pin, false)?;
    let writing = matches!(owner.access, WritingAccess::Write);
    let content = if writing {
        let proof = PreparedRegistryContent::new()?;
        proof.watch(&main)?;
        proof.watch(&journal_pin)?;
        Contents::Writing(proof)
    } else {
        let proof = OriginalContinuity::new()?;
        proof.observe(&main, true)?;
        proof.observe(&journal_pin, true)?;
        Contents::Passive(proof)
    };
    if !live.current() || !record.current() || !names.current() || !originals.current() {
        return Err(Unconfirmed);
    }
    // Reopen only the verified regular journal. The prepared pager requires
    // ordinary descriptors with the access mode of the held owner.
    let journal = File::open(descriptor_path(&journal_pin))?;
    let write_journal = if writing {
        Some(
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(descriptor_path(&journal_pin))?,
        )
    } else {
        None
    };
    let pair = ReportPair {
        store,
        owner,
        main: &main,
        journal: &journal,
        write_journal: write_journal.as_ref(),
    };
    let custody = ReportCustody {
        entry: live,
        record: &record,
        names,
        request_names,
        objects: Some(PairObjects {
            main: &main,
            journal: &journal,
            write_journal: write_journal.as_ref(),
            originals,
            content,
        }),
    };
    if !custody.current() {
        return Err(Unconfirmed);
    }
    let result = visit(Some(pair), &custody)?;
    custody.current().then_some(result).ok_or(Unconfirmed)
}

/// End a transaction which a stopped save left in the report, exclusion and
/// private note stores, each by itself and in that order.
pub(super) fn restore_stopped(config: &Path, profile: &Path) -> [Result<(), Unconfirmed>; 3] {
    [&REPORTS, &EXCLUSIONS, &EXPERIENCES].map(|store| {
        with_protected_writing(config, profile, WritingAccess::Write, |owner| {
            end_stopped(owner, store, &|| true)
        })
    })
}

/// SQLite's own rollback of the transaction which a stopped save left in a
/// store whose creation is complete.
fn end_stopped(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
) -> Result<(), Unconfirmed> {
    with_store(owner, store, live, |pair, custody| {
        let Some(pair) = pair else {
            return Ok(());
        };
        if !stopped_save::interrupted_transaction(pair.main, pair.journal)? {
            return Ok(());
        }
        if !custody.admit_content_writes() {
            return Err(Unconfirmed);
        }
        stopped_save::end_stopped_transaction(
            pair.journal,
            pair.write_journal.ok_or(Unconfirmed)?,
            pair.write()?,
            custody,
        )
    })
}

/// Invoked only after a deliberate, previously unclaimed form Save has bound its
/// intent. Consume the unused witness durably before any SQLite file is created.
/// The pair commitment and this creation observation remain held through `visit`.
pub(crate) fn prepare_first_then<T>(
    owner: &HeldWritingOwner<'_>,
    live: &dyn VisitCheck,
    visit: impl FnOnce(ReportPair<'_>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    prepare_store(owner, &REPORTS, live, visit)
}

/// Where the report files of an account are, for tests which stop a save.
#[cfg(test)]
pub(crate) fn writing_directory(config: &Path, profile: &Path) -> PathBuf {
    with_protected_writing(config, profile, WritingAccess::Read, |owner| {
        Ok(owner.workspace_location.join(&owner.writing_name))
    })
    .unwrap()
}

/// Why the reports cannot be read, when the page can say so or offer an action.
/// Nothing is written.
pub(crate) fn stopped(
    owner: &HeldWritingOwner<'_>,
) -> Result<Option<stopped_first_save::Stopped>, Unconfirmed> {
    stopped_first_save::stopped(owner, &REPORTS)
}

/// The person's deliberate completion of a first save which stopped. `format`
/// adds the empty tables, which needs the posting the person is on. A complete
/// store is left alone and `format` is not run.
pub(crate) fn complete_first_then(
    owner: &HeldWritingOwner<'_>,
    live: &dyn VisitCheck,
    format: impl FnOnce(ReportPair<'_>, &ReportCustody<'_>) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    if !stopped_first_save::complete_creation(owner, &REPORTS, live)? {
        return Ok(());
    }
    with_store(owner, &REPORTS, live, |pair, custody| {
        format(pair.ok_or(Unconfirmed)?, custody)
    })
}

/// The person's deliberate undoing of a later save which stopped.
pub(crate) fn finish_save(
    owner: &HeldWritingOwner<'_>,
    live: &dyn VisitCheck,
) -> Result<(), Unconfirmed> {
    stopped_first_save::finish_save(owner, &REPORTS, live)
}

fn prepare_store<T>(
    owner: &HeldWritingOwner<'_>,
    store: &'static StoreNames,
    live: &dyn VisitCheck,
    visit: impl FnOnce(ReportPair<'_>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if !live.current() || !matches!(owner.access, WritingAccess::Write) {
        return Err(Unconfirmed);
    }
    let request_absence = store.observe_requests(owner)?;
    let mut record = RecordView::open(owner, store, true)?;
    if !matches!(record.identity.phase, Phase::Unused) {
        return Err(Unconfirmed);
    }
    let absent_before = NamespaceContinuity::observe(owner.directory, store.files)?;
    let mut main_creation =
        ExpectedDirectoryCreation::observe_file(owner.directory, store.files[0])?;
    let mut journal_creation =
        ExpectedDirectoryCreation::observe_file(owner.directory, store.files[1])?;
    let sidecars =
        NamespaceContinuity::observe(owner.directory, &[store.files[2], store.files[3]])?;
    if !live.current() || !record.current() || !absent_before.current() || !store.unused(owner) {
        return Err(Unconfirmed);
    }
    let spent = record.consume(live)?;
    record.append(record.identity.with_phase(Phase::Reserved { spent }), live)?;
    if !live.current() || !record.current() || !absent_before.current() || !store.unused(owner) {
        return Err(Unconfirmed);
    }
    let mut request_creation = store
        .requests
        .map(|leaf| ExpectedDirectoryCreation::observe_file(owner.control_parent, leaf))
        .transpose()?;
    if !request_absence
        .as_ref()
        .is_none_or(NamespaceContinuity::current)
        || !live.current()
        || !record.current()
    {
        return Err(Unconfirmed);
    }
    let requests = if let Some(leaf) = store.requests {
        let file = create_empty(owner.control_parent, leaf)?;
        let witness = ObjectWitness::original(&file, false)?;
        request_creation.as_mut().ok_or(Unconfirmed)?.confirm()?;
        file.sync_all()?;
        owner.control_parent.sync_all()?;
        Some((file, witness))
    } else {
        None
    };
    if !live.current() || !record.current() || !absent_before.current() {
        return Err(Unconfirmed);
    }
    let main = create_empty(owner.directory, store.files[0])?;
    let main_id = ObjectWitness::original(&main, false)?;
    let originals = OriginalContinuity::new()?;
    originals.observe(&main, false)?;
    if let Some((file, _)) = &requests {
        originals.observe(file, false)?;
    }
    main_creation.confirm()?;
    main.sync_all()?;
    owner.directory.sync_all()?;
    if !live.current()
        || !record.current()
        || !originals.current()
        || !sidecars.current()
        || !absent(owner.directory, store.files[1])
    {
        return Err(Unconfirmed);
    }
    let journal = create_empty(owner.directory, store.files[1])?;
    let journal_id = ObjectWitness::original(&journal, false)?;
    originals.observe(&journal, false)?;
    journal_creation.confirm()?;
    journal.sync_all()?;
    owner.directory.sync_all()?;
    let names = NamespaceContinuity::observe(owner.directory, store.files)?;
    let current = || {
        live.current()
            && names.current()
            && originals.current()
            && sidecars.current()
            && match (&requests, store.requests) {
                (Some((file, identity)), Some(leaf)) => {
                    matches(file, false, identity)
                        && named(owner.control_parent, leaf, false, identity)
                }
                (None, None) => true,
                _ => false,
            }
            && named(owner.directory, store.files[0], false, &main_id)
            && named(owner.directory, store.files[1], false, &journal_id)
            && absent(owner.directory, store.files[2])
            && absent(owner.directory, store.files[3])
    };
    if !record.current()
        || !current()
        || main.metadata()?.len() != 0
        || journal.metadata()?.len() != 0
        || requests
            .as_ref()
            .is_some_and(|(file, _)| !file.metadata().is_ok_and(|info| info.len() == 0))
    {
        return Err(Unconfirmed);
    }
    // Do not keep ordinary main/journal file descriptors open across the pager.
    drop(main);
    drop(journal);
    main_creation.confirm()?;
    journal_creation.confirm()?;
    if let Some(creation) = &mut request_creation {
        creation.confirm()?;
    }
    record.append(
        record.identity.complete(
            main_id.clone(),
            journal_id.clone(),
            requests.as_ref().map(|(_, id)| id.clone()),
        )?,
        live,
    )?;
    if !record.current() || !current() {
        return Err(Unconfirmed);
    }
    let value = with_store(owner, store, live, |pair, custody| {
        visit(pair.ok_or(Unconfirmed)?, custody)
    })?;
    if let Some(creation) = &mut request_creation {
        creation.confirm()?;
    }
    main_creation.confirm()?;
    journal_creation.confirm()?;
    if !record.current() || !current() {
        return Err(Unconfirmed);
    }
    Ok(value)
}

#[cfg(test)]
pub(crate) fn prepare_first(owner: &HeldWritingOwner<'_>) -> Result<(), Unconfirmed> {
    prepare_first_then(owner, &|| true, |_, _| Ok(()))
}
