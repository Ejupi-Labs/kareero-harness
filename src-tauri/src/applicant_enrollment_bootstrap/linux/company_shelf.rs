//! Followed companies under the independently held applicant writing root.
//! Passive reads and exclusive first use share one versioned data format.
use super::{
    ObjectWitness, Unconfirmed,
    anchor::{NamespaceContinuity, OriginalContinuity},
    company_lifecycle::{ReadyShelf, ShelfAttestation},
    descriptor_path, observed_leaf, open_child,
};
use crate::{
    recorded_object::RecordedObject,
    saved_goal_entries::{CompanyWritingRoot, Unavailable, VisitCheck, VisitParts},
};
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairUse, PrivateStore, read_prepared_pair,
};
use std::{
    ffi::{CStr, CString},
    fs::File,
    os::fd::AsFd,
};
use uuid::Uuid;

mod check;
#[cfg(feature = "protected-employer-discovery")]
mod discovery;
#[cfg(feature = "protected-employer-discovery")]
pub(crate) use discovery::{DiscoveryCompanies, with_discovery_companies};
pub(crate) mod application_history;
pub(crate) mod follow;
pub(crate) mod open_application;
pub(crate) use check::{
    CompanyAnswer, CompanyRead, EvidenceWatch, PendingFollowCheck, PendingFollowRetry,
};

/// A qualified listing is private until final release. The entry issues a
/// fresh, scoped handle instead of returning the native row identities.
#[derive(Eq, PartialEq)]
pub(crate) enum CompanyListing {
    Unavailable,
    FirstReview,
    Empty,
    Available {
        companies: Vec<follow::SavedCompany>,
    },
}
pub(crate) mod priorities;
mod priority_log;
mod projection;
mod schema;
#[cfg(test)]
mod test_pair;

#[cfg(test)]
mod reader_counts {
    use std::sync::atomic::{AtomicUsize, Ordering};
    pub(super) static ADMITTED: AtomicUsize = AtomicUsize::new(0);
    pub(super) static SNAPSHOT: AtomicUsize = AtomicUsize::new(0);
    pub(super) static CLOSED: AtomicUsize = AtomicUsize::new(0);
    pub(super) static BEFORE_ATTEMPT: AtomicUsize = AtomicUsize::new(0);
    pub(super) static BEFORE_PASS: AtomicUsize = AtomicUsize::new(0);
    pub(super) static AFTER_ATTEMPT: AtomicUsize = AtomicUsize::new(0);
    pub(super) static AFTER_PASS: AtomicUsize = AtomicUsize::new(0);
    pub(super) static FINAL_ATTEMPT: AtomicUsize = AtomicUsize::new(0);
    pub(super) static FINAL_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
    type Cut = (super::CompanyReaderCut, std::path::PathBuf);
    static CUT: std::sync::Mutex<Option<Cut>> = std::sync::Mutex::new(None);
    pub(super) fn arm(at: super::CompanyReaderCut, original: std::path::PathBuf) {
        assert!(CUT.lock().unwrap().replace((at, original)).is_none());
    }
    pub(super) fn observe(at: super::CompanyReaderCut) {
        let mut pending = CUT.lock().unwrap();
        if pending.as_ref().is_some_and(|(point, _)| *point == at) {
            let (_, original) = pending.take().unwrap();
            let moved = original.with_file_name("disposable-company-close-cut");
            assert!(!moved.exists());
            std::fs::rename(&original, &moved).unwrap();
            std::fs::rename(&moved, &original).unwrap();
        }
    }
    pub(super) fn consumed() -> bool {
        CUT.lock().unwrap().is_none()
    }

    pub(super) fn close_snapshot() -> [usize; 6] {
        [
            &BEFORE_ATTEMPT,
            &BEFORE_PASS,
            &AFTER_ATTEMPT,
            &AFTER_PASS,
            &FINAL_ATTEMPT,
            &FINAL_ORIGINAL,
        ]
        .map(|counter| counter.load(Ordering::Relaxed))
    }
    pub(super) fn increment(counter: &AtomicUsize) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
    pub(super) fn snapshot() -> [usize; 3] {
        [&ADMITTED, &SNAPSHOT, &CLOSED].map(|counter| counter.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
pub(crate) fn company_reader_counts() -> [usize; 3] {
    reader_counts::snapshot()
}

#[cfg(test)]
pub(crate) fn company_reader_close_counts() -> [usize; 6] {
    reader_counts::close_snapshot()
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CompanyReaderCut {
    BeforeClose,
    AfterClose,
    FinalOriginal,
}

#[cfg(test)]
pub(crate) fn arm_company_reader_close_cut(at: CompanyReaderCut, original: std::path::PathBuf) {
    reader_counts::arm(at, original);
}

#[cfg(test)]
pub(crate) fn company_reader_close_cut_consumed() -> bool {
    reader_counts::consumed()
}

pub(super) fn check_reviewed_observation(
    value: &super::company_consent::ReviewedObservation,
) -> Result<(), Unconfirmed> {
    projection::check_reviewed_observation(value).map_err(|_| Unconfirmed)
}

pub(super) const MAIN: &CStr = c"followed-companies.sqlite3";
pub(super) const JOURNAL: &CStr = c"followed-companies.sqlite3-journal";
pub(super) const WAL: &CStr = c"followed-companies.sqlite3-wal";
pub(super) const SHM: &CStr = c"followed-companies.sqlite3-shm";
pub(super) const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WRITING_ROOT_ENTRIES: usize = 1024;

pub(super) fn initialize_company_store(
    rows: &private_sqlite::PreparedRows<'_>,
    ready: &ReadyShelf,
) -> Result<(), private_sqlite::PrivateStoreUnavailable> {
    schema::initialize(rows, ready)?;
    qualify_company_store(rows, ready)
}

pub(super) fn stores_openings(
    rows: &private_sqlite::PreparedRows<'_>,
) -> Result<bool, private_sqlite::PrivateStoreUnavailable> {
    Ok(schema::StoreVersion::read(rows)? == schema::StoreVersion::Openings)
}

pub(super) fn qualify_company_store(
    rows: &private_sqlite::PreparedRows<'_>,
    ready: &ReadyShelf,
) -> Result<(), private_sqlite::PrivateStoreUnavailable> {
    projection::qualify_store(rows, ready)
}

pub(super) fn namespace_name(namespace: Uuid) -> Result<CString, Unconfirmed> {
    if namespace.is_nil() {
        return Err(Unconfirmed);
    }
    CString::new(format!("followed-companies-{}", namespace.simple())).map_err(|_| Unconfirmed)
}

fn absent(parent: &File, name: &CStr) -> bool {
    observed_leaf(parent, name).is_ok_and(|found| found.is_none())
}

pub(super) fn no_apparent_company_namespace(directory: &File) -> Result<bool, Unconfirmed> {
    no_other_company_namespace(directory, &[])
}

/// Whether the only company folders are those of attempts which were abandoned
/// before the shelf which `attestation` describes.
pub(super) fn only_abandoned_company_namespaces(
    directory: &File,
    attestation: &ShelfAttestation,
) -> Result<bool, Unconfirmed> {
    let abandoned = match attestation {
        ShelfAttestation::NeverUsed { abandoned, .. } => abandoned.as_slice(),
        _ => &[],
    };
    let names = abandoned
        .iter()
        .map(|namespace| namespace_name(*namespace))
        .collect::<Result<Vec<_>, _>>()?;
    let names: Vec<&CStr> = names.iter().map(CString::as_c_str).collect();
    no_other_company_namespace(directory, &names)
}

/// This check only excludes other names. The caller must separately prove
/// absence or the original physical identity of the nominated directory.
pub(super) fn no_other_company_namespace(
    directory: &File,
    allowed: &[&CStr],
) -> Result<bool, Unconfirmed> {
    let mut entries = std::fs::read_dir(descriptor_path(directory))?;
    for _ in 0..MAX_WRITING_ROOT_ENTRIES {
        let Some(entry) = entries.next() else {
            return Ok(true);
        };
        let name = entry?.file_name();
        let name = name.as_encoded_bytes();
        if name.starts_with(b"followed-companies")
            && !allowed.iter().any(|allowed| allowed.to_bytes() == name)
        {
            return Ok(false);
        }
    }
    Ok(entries.next().is_none())
}

#[derive(Clone)]
enum DomainContinuity {
    Unextended(NamespaceContinuity),
    NeverUsed(NamespaceContinuity),
    Ready {
        namespace: NamespaceContinuity,
        names: NamespaceContinuity,
        originals: OriginalContinuity,
    },
}
impl DomainContinuity {
    fn current(&self) -> bool {
        match self {
            Self::Unextended(names) | Self::NeverUsed(names) => names.current(),
            Self::Ready {
                namespace,
                names,
                originals,
            } => namespace.current() && names.current() && originals.current(),
        }
    }
}

/// A protected domain result contains no held descriptor, account fence or
/// reusable authority after its synchronous computation. The release phase
/// must independently read the same live domain under fresh owner custody.
pub(crate) struct PendingCompanyRead {
    goal: Uuid,
    attestation: ShelfAttestation,
    result: CompanyListing,
    continuity: Option<DomainContinuity>,
}

impl PendingCompanyRead {
    pub(crate) fn review_eligible(&self) -> bool {
        self.continuity
            .as_ref()
            .is_some_and(DomainContinuity::current)
    }

    #[cfg(test)]
    pub(crate) fn first_review_eligible(&self) -> bool {
        matches!(&self.continuity, Some(DomainContinuity::Unextended(names)) if names.current())
    }

    pub(crate) fn read(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Self {
        let admitted = Self::read_original(root, goal, owner_current);
        let (result, continuity) = match admitted {
            Ok((result, continuity)) => (result, Some(continuity)),
            Err(_) => (CompanyListing::Unavailable, None),
        };
        Self {
            goal,
            attestation: root.attestation.clone(),
            result,
            continuity,
        }
    }

    fn read_original(
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> Result<(CompanyListing, DomainContinuity), Unconfirmed> {
        owner_current().map_err(|_| Unconfirmed)?;
        if goal.is_nil() {
            return Err(Unconfirmed);
        }
        match &root.attestation {
            ShelfAttestation::Unavailable => Err(Unconfirmed),
            ShelfAttestation::Unextended => {
                let names = NamespaceContinuity::observe_all(root.directory)?;
                if !no_apparent_company_namespace(root.directory)? || !names.current() {
                    return Err(Unconfirmed);
                }
                owner_current().map_err(|_| Unconfirmed)?;
                if !no_apparent_company_namespace(root.directory)? || !names.current() {
                    return Err(Unconfirmed);
                }
                // Invitation to review only. No count or setup until consent.
                Ok((
                    CompanyListing::FirstReview,
                    DomainContinuity::Unextended(names),
                ))
            }
            ShelfAttestation::NeverUsed { namespace, .. } => {
                let name = namespace_name(*namespace)?;
                let continuity = NamespaceContinuity::observe(root.directory, &[&name])?;
                if !absent(root.directory, &name) || !continuity.current() {
                    return Err(Unconfirmed);
                }
                owner_current().map_err(|_| Unconfirmed)?;
                if !absent(root.directory, &name) || !continuity.current() {
                    return Err(Unconfirmed);
                }
                Ok((
                    CompanyListing::Empty,
                    DomainContinuity::NeverUsed(continuity),
                ))
            }
            ShelfAttestation::Ready(ready) => {
                let original = CompanyPair::open(root, ready, &owner_current)?;
                #[cfg(test)]
                reader_counts::increment(&reader_counts::ADMITTED);
                let companies = read_prepared_pair(original.prepared()?, &original, |rows| {
                    #[cfg(test)]
                    reader_counts::increment(&reader_counts::SNAPSHOT);
                    // A rejected domain projection is a value until the
                    // independently held prepared read has closed successfully.
                    Ok(follow::saved_companies(rows, ready, goal))
                })
                .map_err(|_| Unconfirmed)?;
                #[cfg(test)]
                reader_counts::increment(&reader_counts::CLOSED);
                #[cfg(test)]
                {
                    reader_counts::increment(&reader_counts::FINAL_ATTEMPT);
                    reader_counts::observe(CompanyReaderCut::FinalOriginal);
                }
                if !original.current() {
                    return Err(Unconfirmed);
                }
                #[cfg(test)]
                reader_counts::increment(&reader_counts::FINAL_ORIGINAL);
                let companies = companies.map_err(|_| Unconfirmed)?;
                let result = if companies.is_empty() {
                    CompanyListing::Empty
                } else {
                    CompanyListing::Available { companies }
                };
                Ok((result, original.continuity.clone()))
            }
        }
    }

    pub(crate) fn release(
        self,
        root: &CompanyWritingRoot<'_>,
        goal: Uuid,
        owner_current: &dyn Fn() -> Result<(), Unavailable>,
    ) -> ReleasedCompanyRead {
        let Some(prior) = self.continuity else {
            return ReleasedCompanyRead::unavailable();
        };
        if goal != self.goal || root.attestation != self.attestation || !prior.current() {
            return ReleasedCompanyRead::unavailable();
        }
        let fresh = Self::read(root, goal, owner_current);
        let Some(current) = fresh.continuity else {
            return ReleasedCompanyRead::unavailable();
        };
        if fresh.attestation != self.attestation
            || fresh.result != self.result
            || !current.current()
            || !prior.current()
        {
            return ReleasedCompanyRead::unavailable();
        }
        ReleasedCompanyRead {
            result: self.result,
            continuity: Some((prior, current)),
        }
    }
}

/// Keep both deny-only domain witnesses until the original applicant and goal
/// have completed their own fresh release. The intervening owner boundary is
/// part of this protected use even though the pair has already closed.
pub(crate) struct ReleasedCompanyRead {
    result: CompanyListing,
    continuity: Option<(DomainContinuity, DomainContinuity)>,
}
impl ReleasedCompanyRead {
    /// A proved original without a company namespace can review a page.
    /// No setup occurs until the applicant confirms the complete proposal.
    pub(crate) fn finish_review(self) -> Result<bool, Unavailable> {
        let (prior, fresh) = self.continuity.ok_or(Unavailable)?;
        if !prior.current() || !fresh.current() {
            return Err(Unavailable);
        }
        match (&prior, &fresh) {
            (DomainContinuity::Unextended(_), DomainContinuity::Unextended(_))
            | (DomainContinuity::NeverUsed(_), DomainContinuity::NeverUsed(_)) => Ok(true),
            (DomainContinuity::Ready { .. }, DomainContinuity::Ready { .. }) => Ok(false),
            _ => Err(Unavailable),
        }
    }

    fn unavailable() -> Self {
        Self {
            result: CompanyListing::Unavailable,
            continuity: None,
        }
    }

    pub(crate) fn finish(self) -> CompanyListing {
        if self
            .continuity
            .as_ref()
            .is_some_and(|(prior, fresh)| prior.current() && fresh.current())
        {
            self.result
        } else {
            CompanyListing::Unavailable
        }
    }
}

/// Check the displayed employer in the held original files, close its read
/// snapshot and keep observing both files through the consumer's transaction.
/// No second SQLite snapshot runs inside this read. `reader` answers for this
/// read and verifies everything which `owner` does.
pub(crate) fn with_verified_employer<T>(
    root: &CompanyWritingRoot<'_>,
    owner: &dyn VisitCheck,
    reader: &dyn CompanyReader,
    verify: impl FnOnce(&private_sqlite::PreparedRows<'_>, &ReadyShelf) -> Result<(), Unavailable>,
    visit: impl FnOnce(&dyn VisitCheck) -> Result<T, Unavailable>,
) -> Result<T, Unavailable> {
    let ShelfAttestation::Ready(ready) = &root.attestation else {
        return Err(Unavailable);
    };
    reader.check()?;
    let original = CompanyPair::open(root, ready, reader).map_err(|_| Unavailable)?;
    let pair = original.prepared().map_err(|_| Unavailable)?;
    read_prepared_pair(pair, &original, |rows| Ok(verify(rows, ready)))
        .map_err(|_| Unavailable)??;
    let current = VisitParts {
        full: || original.current() && root.review_continuity.current(),
        between_routes: || {
            owner.current_between_routes()
                && original.own_facts_current()
                && root.review_continuity.current()
        },
    };
    if !current.current() {
        return Err(Unavailable);
    }
    let outcome = visit(&current)?;
    current.current().then_some(outcome).ok_or(Unavailable)
}

/// Who holds the company files open for one read.
pub(crate) trait CompanyReader {
    /// Every fact of the owner and the visit, including the applicant route.
    fn check(&self) -> Result<(), Unavailable>;
    /// Answer one file operation. `own` proves the company files between two
    /// checks of the owner, and `still` compares their watches last.
    fn verify_around(&self, own: &dyn Fn() -> bool, still: &dyn Fn() -> bool) -> bool {
        self.check().is_ok() && own() && self.check().is_ok() && still()
    }
}

impl<F: Fn() -> Result<(), Unavailable>> CompanyReader for F {
    fn check(&self) -> Result<(), Unavailable> {
        self()
    }
}

struct CompanyPair<'a> {
    root: &'a CompanyWritingRoot<'a>,
    ready: &'a ReadyShelf,
    reader: &'a dyn CompanyReader,
    name: CString,
    directory: File,
    main: File,
    journal: File,
    continuity: DomainContinuity,
}

impl<'a> CompanyPair<'a> {
    fn open(
        root: &'a CompanyWritingRoot<'a>,
        ready: &'a ReadyShelf,
        reader: &'a dyn CompanyReader,
    ) -> Result<Self, Unconfirmed> {
        let name = namespace_name(ready.namespace)?;
        let namespace = NamespaceContinuity::observe(root.directory, &[&name])?;
        // A named directory or leaf is not permitted to supply contents until
        // its exact original object and type have been established by metadata.
        let directory = open_child(root.directory, &name, libc::O_PATH | libc::O_DIRECTORY)?;
        ready.directory.rejoin(&directory, true)?;
        let names = NamespaceContinuity::observe(&directory, &[MAIN, JOURNAL, WAL, SHM])?;
        let main = open_child(&directory, MAIN, libc::O_PATH)?;
        let pinned_journal = open_child(&directory, JOURNAL, libc::O_PATH)?;
        ready.main.rejoin(&main, false)?;
        ready.journal.rejoin(&pinned_journal, false)?;
        if ready.main.is_same_object(&ready.journal)
            || main.metadata()?.len() > MAX_BYTES
            || pinned_journal.metadata()?.len() > MAX_BYTES
        {
            return Err(Unconfirmed);
        }
        let originals = OriginalContinuity::new()?;
        originals.observe(&directory, false)?;
        originals.observe(&main, true)?;
        originals.observe(&pinned_journal, true)?;
        // Reopen only from the verified descriptors, never from a fresh name.
        // ObjectWitness has already required the pinned journal to be regular.
        let directory = File::open(descriptor_path(&directory))?;
        let journal = File::open(descriptor_path(&pinned_journal))?;
        ready.directory.rejoin(&directory, true)?;
        ready.journal.rejoin(&journal, false)?;
        let pair = Self {
            root,
            ready,
            reader,
            name,
            directory,
            main,
            journal,
            continuity: DomainContinuity::Ready {
                namespace,
                names,
                originals,
            },
        };
        pair.current().then_some(pair).ok_or(Unconfirmed)
    }

    fn prepared(&self) -> Result<PreparedPair<'_>, Unconfirmed> {
        Ok(PreparedPair {
            main: PrivateStore {
                root_path: &self.root.location,
                root: self.root.directory.as_fd(),
                directory_name: self.name.to_str().map_err(|_| Unconfirmed)?,
                directory: self.directory.as_fd(),
                leaf_name: "followed-companies.sqlite3",
                leaf: self.main.as_fd(),
            },
            journal: self.journal.as_fd(),
        })
    }

    fn current(&self) -> bool {
        self.reader.check().is_ok() && self.own_facts_current() && self.reader.check().is_ok()
    }

    /// Everything these company files prove, without the owner who lent them.
    fn own_facts_current(&self) -> bool {
        let matches = |file: &File, directory: bool, expected: &ObjectWitness| {
            expected.rejoin(file, directory).is_ok()
        };
        let found = |name, expected: &ObjectWitness| {
            observed_leaf(&self.directory, name)
                .is_ok_and(|leaf| leaf.is_some_and(|leaf| expected.is_same_object(&leaf)))
        };
        matches(self.root.directory, true, self.root.original)
            && matches(&self.directory, true, &self.ready.directory)
            && matches(&self.main, false, &self.ready.main)
            && matches(&self.journal, false, &self.ready.journal)
            && !self.ready.main.is_same_object(&self.ready.journal)
            && open_child(
                self.root.directory,
                &self.name,
                libc::O_PATH | libc::O_DIRECTORY,
            )
            .is_ok_and(|directory| matches(&directory, true, &self.ready.directory))
            && found(MAIN, &self.ready.main)
            && found(JOURNAL, &self.ready.journal)
            && self
                .main
                .metadata()
                .is_ok_and(|meta| meta.len() <= MAX_BYTES)
            && self
                .journal
                .metadata()
                .is_ok_and(|meta| meta.len() <= MAX_BYTES)
            && absent(&self.directory, WAL)
            && absent(&self.directory, SHM)
            && self.continuity.current()
    }
}
impl PreparedPairCustody for CompanyPair<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        #[cfg(not(test))]
        let _ = at;
        #[cfg(test)]
        let counters = match at {
            PreparedPairUse::BeforeClose => {
                Some((&reader_counts::BEFORE_ATTEMPT, &reader_counts::BEFORE_PASS))
            }
            PreparedPairUse::AfterClose => {
                Some((&reader_counts::AFTER_ATTEMPT, &reader_counts::AFTER_PASS))
            }
            _ => None,
        };
        #[cfg(test)]
        if let Some((attempt, _)) = counters {
            reader_counts::increment(attempt);
        }
        #[cfg(test)]
        match at {
            PreparedPairUse::BeforeClose => reader_counts::observe(CompanyReaderCut::BeforeClose),
            PreparedPairUse::AfterClose => reader_counts::observe(CompanyReaderCut::AfterClose),
            _ => (),
        }
        let current = self
            .reader
            .verify_around(&|| self.own_facts_current(), &|| self.continuity.current());
        #[cfg(test)]
        if current && let Some((_, passed)) = counters {
            reader_counts::increment(passed);
        }
        current
    }
}

#[cfg(test)]
mod company_namespace_tests {
    use super::*;
    use std::{
        fs,
        os::unix::{ffi::OsStrExt, fs::symlink},
    };

    #[test]
    fn only_the_original_nominated_name_can_be_present_during_provisioning() {
        let home = tempfile::tempdir().unwrap();
        let held = File::open(home.path()).unwrap();
        let allowed = namespace_name(Uuid::new_v4()).unwrap();
        let accepted = home
            .path()
            .join(std::ffi::OsStr::from_bytes(allowed.to_bytes()));
        fs::create_dir(home.path().join("writing-preferences")).unwrap();
        assert!(no_apparent_company_namespace(&held).unwrap());
        fs::create_dir(&accepted).unwrap();
        assert!(!no_apparent_company_namespace(&held).unwrap());
        assert!(no_other_company_namespace(&held, &[&allowed]).unwrap());
        let stray = home.path().join("followed-companies-unknown");
        symlink("does-not-exist", &stray).unwrap();
        assert!(!no_other_company_namespace(&held, &[&allowed]).unwrap());
        fs::remove_file(stray).unwrap();
        assert!(no_other_company_namespace(&held, &[&allowed]).unwrap());
        assert!(namespace_name(Uuid::nil()).is_err());
    }
}
