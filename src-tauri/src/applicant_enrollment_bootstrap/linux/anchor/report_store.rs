//! A report-specific first-use witness under the already held applicant owner.
//! The report database and its persistent journal cannot establish their own custody.
use super::*;
use crate::{
    applicant_enrollment_review::FreshWritingSetup,
    prior_application_history::ReportWritingNamespace, saved_goal_entries::ApplicantSelection,
};
use private_sqlite::{PreparedPair, PreparedPairCustody, PreparedPairUse, PrivateStore};
use std::os::fd::AsFd;
use writing_store::{absent, append_owner, create_empty, matches, named, read_record};

const RECORD: &CStr = c"prior-application-reports.owner";
const SPENT: &CStr = c"prior-application-reports.spent";
const MAIN: &CStr = c"prior-application-reports.sqlite3";
const JOURNAL: &CStr = c"prior-application-reports.sqlite3-journal";
const WAL: &CStr = c"prior-application-reports.sqlite3-wal";
const SHM: &CStr = c"prior-application-reports.sqlite3-shm";
const NAMES: &[&CStr] = &[MAIN, JOURNAL, WAL, SHM];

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
    phase: Phase,
}

impl OwnerRecord {
    fn unused(owner: &HeldWritingOwner<'_>, file: &File) -> Result<Self, Unconfirmed> {
        let profile = ObjectWitness::original(owner.profile, true)?;
        if profile == *owner.workspace_original || owner.workspace_original == owner.original {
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

    fn complete(&self, main: ObjectWitness, journal: ObjectWitness) -> Result<Self, Unconfirmed> {
        let Phase::Reserved { spent } = &self.phase else {
            return Err(Unconfirmed);
        };
        if main == journal
            || main == self.record
            || journal == self.record
            || &main == spent
            || &journal == spent
        {
            return Err(Unconfirmed);
        }
        Ok(self.with_phase(Phase::Complete {
            spent: spent.clone(),
            main,
            journal,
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
            && named(parent, SPENT, false, &self.identity)
            && read_record(&self.file).ok().as_ref() == Some(&self.bytes)
            && self.name.current()
            && self.original.current()
            && self.content.current()
    }

    fn open(owner: &HeldWritingOwner<'_>, identity: &OwnerRecord) -> Result<Self, Unconfirmed> {
        let expected = identity.spent().ok_or(Unconfirmed)?;
        let name = NamespaceContinuity::observe(owner.control_parent, &[SPENT])?;
        let file = open_child(
            owner.control_parent,
            SPENT,
            libc::O_RDONLY | libc::O_NONBLOCK,
        )?;
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        let content = OriginalContinuity::new()?;
        content.observe_database(&file)?;
        let found = ObjectWitness::original(&file, false)?;
        if &found != expected || found == identity.record {
            return Err(Unconfirmed);
        }
        let witness = Self {
            file,
            identity: found,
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

    fn consume(record: &RecordView<'_>, live: &dyn Fn() -> bool) -> Result<Self, Unconfirmed> {
        let owner = record.owner;
        let mut creation = ExpectedDirectoryCreation::observe_file(owner.control_parent, SPENT)?;
        if !live() || !record.current() || !absent(owner.control_parent, SPENT) {
            return Err(Unconfirmed);
        }
        let file = create_empty(owner.control_parent, SPENT)?;
        creation.confirm()?;
        if !live() {
            return Err(Unconfirmed);
        }
        let identity = ObjectWitness::original(&file, false)?;
        if identity == record.identity.record {
            return Err(Unconfirmed);
        }
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        let name = NamespaceContinuity::observe(owner.control_parent, &[SPENT])?;
        if !live() || !record.record_current() || !original.current() || !name.current() {
            return Err(Unconfirmed);
        }
        let bytes = spent_line(&record.identity, &identity)?;
        let content = append_owner(&file, owner.control_parent, &[], &bytes)?;
        let witness = Self {
            file,
            identity,
            bytes,
            name,
            original,
            content,
        };
        creation.confirm()?;
        if !live() || !record.record_current() || !witness.current(owner.control_parent) {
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
    fn open(owner: &'a HeldWritingOwner<'a>, writable: bool) -> Result<Self, Unconfirmed> {
        let name = NamespaceContinuity::observe(owner.control_parent, &[RECORD])?;
        let file = open_child(
            owner.control_parent,
            RECORD,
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
        let unused = OwnerRecord::unused(owner, &file)?;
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
                || spent == &unused.record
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
                let Phase::Complete { main, journal, .. } = &complete.phase else {
                    return Err(Unconfirmed);
                };
                if complete != reserved.complete(main.clone(), journal.clone())? {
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
            Consumption::Spent(SpentWitness::open(owner, &identity)?)
        } else {
            Consumption::Unused(NamespaceContinuity::observe(
                owner.control_parent,
                &[SPENT],
            )?)
        };

        let view = Self {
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
        self.owner.current()
            && self.name.current()
            && self.original.current()
            && self.content.current()
            && matches(&self.file, false, &self.identity.record)
            && named(
                self.owner.control_parent,
                RECORD,
                false,
                &self.identity.record,
            )
            && read_record(&self.file).ok().as_ref() == Some(&self.bytes)
            && self.name.current()
            && self.original.current()
            && self.content.current()
            && self.owner.current()
    }

    fn current(&self) -> bool {
        let consumption = match &self.consumption {
            Consumption::Unused(names) => {
                self.identity.spent().is_none()
                    && names.current()
                    && absent(self.owner.control_parent, SPENT)
                    && names.current()
            }
            Consumption::Spent(witness) => {
                self.identity
                    .spent()
                    .is_none_or(|id| id == &witness.identity)
                    && witness.current(self.owner.control_parent)
            }
        };
        self.record_current() && consumption && self.record_current()
    }

    fn consume(&mut self, live: &dyn Fn() -> bool) -> Result<ObjectWitness, Unconfirmed> {
        let witness = SpentWitness::consume(self, live)?;
        let identity = witness.identity.clone();
        self.consumption = Consumption::Spent(witness);
        (live() && self.current())
            .then_some(identity)
            .ok_or(Unconfirmed)
    }

    fn append(&mut self, next: OwnerRecord, live: &dyn Fn() -> bool) -> Result<(), Unconfirmed> {
        if !live() || !self.current() {
            return Err(Unconfirmed);
        }
        let line = next.line()?;
        self.content = append_owner(&self.file, self.owner.control_parent, &self.bytes, &line)?;
        self.bytes.extend(line);
        self.identity = next;
        (live() && self.current()).then_some(()).ok_or(Unconfirmed)
    }
}

fn report_names_absent(owner: &HeldWritingOwner<'_>) -> bool {
    NAMES.iter().all(|name| absent(owner.directory, name))
}

/// The settled enrollment alone cannot issue this witness. The caller must
/// possess the live fresh confirmation proof, which is not recoverable later.
pub(crate) fn issue_unused(
    config: &Path,
    profile: &Path,
    setup: &FreshWritingSetup,
) -> Result<(), Unconfirmed> {
    with_protected_writing(config, profile, WritingAccess::Write, |owner| {
        let proof =
            || setup.current_for_reports() && setup.receipt() == owner.receipt && owner.current();
        let mut creation = ExpectedDirectoryCreation::observe_file(owner.control_parent, RECORD)?;
        let record_absence = NamespaceContinuity::observe(owner.control_parent, &[RECORD])?;
        let spent_absence = NamespaceContinuity::observe(owner.control_parent, &[SPENT])?;
        let names = NamespaceContinuity::observe(owner.directory, NAMES)?;
        if !proof()
            || !record_absence.current()
            || !spent_absence.current()
            || !names.current()
            || !absent(owner.control_parent, RECORD)
            || !absent(owner.control_parent, SPENT)
            || !report_names_absent(owner)
        {
            return Err(Unconfirmed);
        }
        let file = create_empty(owner.control_parent, RECORD)?;
        creation.confirm()?;
        let identity = OwnerRecord::unused(owner, &file)?;
        let original = OriginalContinuity::new()?;
        original.observe(&file, false)?;
        if !proof()
            || !original.current()
            || !names.current()
            || !spent_absence.current()
            || !absent(owner.control_parent, SPENT)
            || !report_names_absent(owner)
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
            || !absent(owner.control_parent, SPENT)
            || !named(owner.control_parent, RECORD, false, &identity.record)
            || !report_names_absent(owner)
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
                leaf_name: MAIN.to_str().expect("fixed report name"),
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
    entry_current: &'a dyn Fn() -> bool,
    record: &'a RecordView<'a>,
    names: NamespaceContinuity,
    objects: Option<PairObjects<'a>>,
}

impl ReportCustody<'_> {
    fn current(&self) -> bool {
        if !(self.entry_current)() || !self.record.current() || !self.names.current() {
            return false;
        }
        let owner = self.record.owner;
        let joined = match (&self.record.identity.phase, &self.objects) {
            (Phase::Unused, None) => report_names_absent(owner),
            (Phase::Complete { main, journal, .. }, Some(objects)) => {
                objects.originals.current()
                    && matches(objects.main, false, main)
                    && matches(objects.journal, false, journal)
                    && objects
                        .write_journal
                        .is_none_or(|file| matches(file, false, journal))
                    && named(owner.directory, MAIN, false, main)
                    && named(owner.directory, JOURNAL, false, journal)
                    && absent(owner.directory, WAL)
                    && absent(owner.directory, SHM)
                    && match &objects.content {
                        Contents::Passive(proof) => proof.current(),
                        Contents::Writing(proof) => proof.current(),
                    }
                    && objects.originals.current()
            }
            _ => false,
        };
        joined && self.names.current() && self.record.current() && (self.entry_current)()
    }
}

impl PreparedPairCustody for ReportCustody<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.current()
            && self
                .objects
                .as_ref()
                .is_none_or(|objects| match &objects.content {
                    Contents::Passive(_) => true,
                    Contents::Writing(proof) => {
                        at != PreparedPairUse::BeforeClose
                            || proof.finish_pager_write(objects.main, objects.journal)
                    }
                })
            && self.current()
    }

    fn admit_content_writes(&self) -> bool {
        matches!(self.record.owner.access, WritingAccess::Write)
            && self.current()
            && self.objects.as_ref().is_some_and(|objects| {
                matches!(&objects.content,
                Contents::Writing(proof) if proof.begin_pager_write())
            })
            && self.current()
    }
}

impl ReportWritingNamespace for ReportCustody<'_> {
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
    live: &dyn Fn() -> bool,
    visit: impl FnOnce(Option<ReportPair<'_>>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if !live() {
        return Err(Unconfirmed);
    }
    let record = RecordView::open(owner, false)?;
    let names = NamespaceContinuity::observe(owner.directory, NAMES)?;
    if matches!(record.identity.phase, Phase::Unused) {
        let custody = ReportCustody {
            entry_current: live,
            record: &record,
            names,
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
    let main = open_child(owner.directory, MAIN, libc::O_PATH)?;
    let journal_pin = open_child(owner.directory, JOURNAL, libc::O_PATH)?;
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
    if !live() || !record.current() || !names.current() || !originals.current() {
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
        owner,
        main: &main,
        journal: &journal,
        write_journal: write_journal.as_ref(),
    };
    let custody = ReportCustody {
        entry_current: live,
        record: &record,
        names,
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

/// Invoked only after a deliberate, previously unclaimed form Save has bound its
/// intent. Consume the unused witness durably before any SQLite file is created.
/// The pair commitment and this creation observation remain held through `visit`.
pub(crate) fn prepare_first_then<T>(
    owner: &HeldWritingOwner<'_>,
    live: &dyn Fn() -> bool,
    visit: impl FnOnce(ReportPair<'_>, &ReportCustody<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    if !live() || !matches!(owner.access, WritingAccess::Write) {
        return Err(Unconfirmed);
    }
    let mut record = RecordView::open(owner, true)?;
    if !matches!(record.identity.phase, Phase::Unused) {
        return Err(Unconfirmed);
    }
    let absent_before = NamespaceContinuity::observe(owner.directory, NAMES)?;
    let mut main_creation = ExpectedDirectoryCreation::observe_file(owner.directory, MAIN)?;
    let mut journal_creation = ExpectedDirectoryCreation::observe_file(owner.directory, JOURNAL)?;
    let sidecars = NamespaceContinuity::observe(owner.directory, &[WAL, SHM])?;
    if !live() || !record.current() || !absent_before.current() || !report_names_absent(owner) {
        return Err(Unconfirmed);
    }
    let spent = record.consume(live)?;
    record.append(record.identity.with_phase(Phase::Reserved { spent }), live)?;
    if !live() || !record.current() || !absent_before.current() || !report_names_absent(owner) {
        return Err(Unconfirmed);
    }
    let main = create_empty(owner.directory, MAIN)?;
    let main_id = ObjectWitness::original(&main, false)?;
    let originals = OriginalContinuity::new()?;
    originals.observe(&main, false)?;
    main_creation.confirm()?;
    main.sync_all()?;
    owner.directory.sync_all()?;
    if !live()
        || !record.current()
        || !originals.current()
        || !sidecars.current()
        || !absent(owner.directory, JOURNAL)
    {
        return Err(Unconfirmed);
    }
    let journal = create_empty(owner.directory, JOURNAL)?;
    let journal_id = ObjectWitness::original(&journal, false)?;
    originals.observe(&journal, false)?;
    journal_creation.confirm()?;
    journal.sync_all()?;
    owner.directory.sync_all()?;
    let names = NamespaceContinuity::observe(owner.directory, NAMES)?;
    let current = || {
        live()
            && names.current()
            && originals.current()
            && sidecars.current()
            && named(owner.directory, MAIN, false, &main_id)
            && named(owner.directory, JOURNAL, false, &journal_id)
            && absent(owner.directory, WAL)
            && absent(owner.directory, SHM)
    };
    if !record.current()
        || !current()
        || main.metadata()?.len() != 0
        || journal.metadata()?.len() != 0
    {
        return Err(Unconfirmed);
    }
    // Do not keep ordinary main/journal file descriptors open across the pager.
    drop(main);
    drop(journal);
    main_creation.confirm()?;
    journal_creation.confirm()?;
    record.append(
        record
            .identity
            .complete(main_id.clone(), journal_id.clone())?,
        live,
    )?;
    if !record.current() || !current() {
        return Err(Unconfirmed);
    }
    let value = with_existing_scoped(owner, live, |pair, custody| {
        visit(pair.ok_or(Unconfirmed)?, custody)
    })?;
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
