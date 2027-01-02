//! Exclusive native custody for the original followed-company lifecycle.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    company_consent::{ConfirmedFollow, OwnerBinding},
    company_lifecycle::{
        CompanyAppend, Lifecycle, ReadyShelf, RegistryTransition, ShelfAttestation,
        length_of_whole_entries,
    },
    company_shelf::{
        CompanyReader, JOURNAL as COMPANY_JOURNAL, MAIN, MAX_BYTES, SHM, WAL,
        follow::{
            SavedCompany, SourceCheckCut, SourceCheckResponse, SourceEvidence, apply_source_check,
            require_source_evidence, retry_available,
        },
        initialize_company_store, namespace_name, no_other_company_namespace,
        qualify_company_store,
    },
};
use crate::recorded_object::RecordedObject;
use private_sqlite::{
    PreparedPair, PreparedRows, PrivateStore, PrivateStoreUnavailable, read_prepared_pair,
    write_prepared_pair,
};
use std::cell::{Cell, RefCell};
use std::os::fd::AsFd;

/// Enter exclusive original account, settlement and prepared registry custody
/// before the caller can hold the native navigation or original goal.
pub(crate) fn with_original_company_writer<T>(
    config: &Path,
    profile: &Path,
    visit: impl FnOnce(OriginalCompanyWriter<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_company_owner(config, profile, RegistryAccess::FollowCompany, visit)
}

/// A source check only changes an existing company association. Opening
/// the account log or registry journal for writing would itself invalidate
/// the pending owner's read witnesses even when no content was changed.
pub(crate) fn with_original_source_writer<T>(
    config: &Path,
    profile: &Path,
    visit: impl FnOnce(OriginalCompanyWriter<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_company_owner(config, profile, RegistryAccess::ExistingCompany, visit)
}

fn with_company_owner<T>(
    config: &Path,
    profile: &Path,
    access: RegistryAccess,
    visit: impl FnOnce(OriginalCompanyWriter<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    returning::with_account_control(
        config,
        profile,
        libc::LOCK_EX,
        |origin, settlement, _, _| {
            let _settlement_lock = settlement.lock_exclusive()?;
            let registry = PreparedRegistryRead::admit_original(origin, access)?;
            // Keep this descriptor open until the guarded callback and its pagers close.
            let _registry_lock = lock_original(&registry.main)?;
            let evidence = settlement.evidence();
            let owner = company_owner_binding(settlement, &registry)?;
            let first = registry
                .pair()?
                .read_returning_enrollment(
                    &registry,
                    &origin.original.reviewed,
                    evidence,
                    |_| Ok(()),
                    true,
                    None,
                )
                .map_err(|_| Unconfirmed)?;
            if first.active != evidence.receipt || !registry.current() {
                return Err(Unconfirmed);
            }
            visit(OriginalCompanyWriter {
                registry,
                settlement,
                owner,
            })
        },
    )
}

/// A first follow also writes to the enrollment's own log and registry. Without
/// them the confirmed profile cannot be read, so end what a stop left there.
pub(crate) fn restore_stopped_follow_records(
    config: &Path,
    profile: &Path,
) -> Result<(), Unconfirmed> {
    returning::with_account_control(
        config,
        profile,
        libc::LOCK_EX,
        |origin, settlement, _, _| {
            let _settlement_lock = settlement.lock_exclusive()?;
            remove_partial_entry(origin)?;
            let registry =
                PreparedRegistryRead::admit_original(origin, RegistryAccess::FollowCompany)?;
            // Without a follow, the registry belongs to enrollment's own steps.
            if registry.preparation.lifecycle.is_none() {
                return Ok(());
            }
            let _registry_lock = lock_original(&registry.main)?;
            if !stopped_save::interrupted_transaction(&registry.main, &registry.journal)? {
                return Ok(());
            }
            let writable = registry.writable.as_ref().ok_or(Unconfirmed)?;
            let custody = RegistryWriteCustody {
                registry: &registry,
                current: &|| registry.current(),
            };
            if !custody.admit_content_writes() {
                return Err(Unconfirmed);
            }
            stopped_save::end_stopped_transaction(
                &registry.journal,
                &writable.journal,
                registry.pair()?.prepared(),
                &custody,
            )
        },
    )
}

fn remove_partial_entry(origin: &HeldControl<'_>) -> Result<(), Unconfirmed> {
    let log = OpenOptions::new()
        .read(true)
        .write(true)
        .open(descriptor_path(&origin.control))?;
    crate::applicant_enrollment_bootstrap::linux::lock_without_waiting(&log, libc::LOCK_EX)?;
    origin.original.origin.control.rejoin(&log, false)?;
    let limit = MAX_CONTROL_BYTES + 65_536;
    let mut bytes = Vec::new();
    (&log).take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Unconfirmed);
    }
    if let Some(length) = length_of_whole_entries(&bytes) {
        log.set_len(length as u64)?;
        log.sync_all()?;
    }
    Ok(())
}

pub(crate) struct OriginalCompanyWriter<'a> {
    registry: PreparedRegistryRead<'a>,
    settlement: &'a settlement::HeldSettlement,
    owner: OwnerBinding,
}

impl OriginalCompanyWriter<'_> {
    pub(crate) fn original_profile(&self) -> Result<&File, Unconfirmed> {
        Ok(self.registry.pair()?.parent)
    }

    pub(crate) fn owner(&self) -> &OwnerBinding {
        &self.owner
    }

    pub(crate) fn selection(&self) -> ApplicantSelection {
        ApplicantSelection {
            applicant_id: self.owner.applicant,
            enrollment_generation: self.owner.enrollment,
            selection_generation: self.owner.selection,
        }
    }

    /// The caller retains navigation and the original goal while this one
    /// storage decision runs. The predicate must not reopen either pager.
    pub(crate) fn write_company_follow<T>(
        self,
        follow: &ConfirmedFollow,
        current_goal: &dyn Fn(&ApplicantSelection, Uuid) -> bool,
        effect: impl FnOnce(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<(), PrivateStoreUnavailable>,
        confirm: impl Fn(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, Unconfirmed> {
        self.write_follow(follow, current_goal, None, effect, confirm)
    }

    pub(crate) fn retry_company_follow<T>(
        self,
        follow: &ConfirmedFollow,
        expected: &ShelfAttestation,
        refused_before_effect: &Cell<bool>,
        current_goal: &dyn Fn(&ApplicantSelection, Uuid) -> bool,
        effect: impl FnOnce(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<(), PrivateStoreUnavailable>,
        confirm: impl Fn(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, Unconfirmed> {
        self.write_follow(
            follow,
            current_goal,
            Some((expected, refused_before_effect)),
            effect,
            confirm,
        )
    }

    fn write_follow<T>(
        self,
        follow: &ConfirmedFollow,
        current_goal: &dyn Fn(&ApplicantSelection, Uuid) -> bool,
        retry: Option<(&ShelfAttestation, &Cell<bool>)>,
        effect: impl FnOnce(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<(), PrivateStoreUnavailable>,
        confirm: impl Fn(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<T, PrivateStoreUnavailable>,
    ) -> Result<T, Unconfirmed> {
        let selection = self.selection();
        let Self {
            mut registry,
            settlement,
            owner,
        } = self;
        let evidence = settlement.evidence();
        let current = || current_goal(&selection, follow.goal());
        if registry.writable.is_none()
            || &owner != follow.owner()
            || follow.goal().is_nil()
            || !current()
        {
            return Err(Unconfirmed);
        }
        let guard = WritingDirectory::hold(&registry, evidence, owner.writing_child, &current)?;
        let initial = guard.attestation(&registry, settlement)?;
        if retry.is_some_and(|(expected, _)| expected != &initial) {
            return Err(Unconfirmed);
        }
        // No request of an abandoned attempt can ever run.
        if let Some(chain) = registry.preparation.lifecycle.as_ref()
            && chain.began_abandoned_attempt(follow)?
        {
            return Err(Unconfirmed);
        }
        let (ready, creation) = match initial {
            ShelfAttestation::Unextended => {
                let started = Lifecycle::start(
                    follow,
                    registry.preparation.prefix_digest,
                    &evidence.writing_original,
                )?;
                let name = namespace_name(started.resulted_in.namespace()?)?;
                let empty = EmptyNamespace::observe(&guard, name, Vec::new())?;
                registry.append_company(started, &|registry| {
                    guard.current(registry) && empty.current()
                })?;
                guard
                    .change_registry(&registry, RegistryTransition::Migrate, &|| empty.current())?;
                let settled = registry.chain()?.settle_migration()?;
                registry.append_company(settled, &|registry| {
                    guard.current(registry) && empty.current()
                })?;
                if !matches!(
                    guard.attestation(&registry, settlement)?,
                    ShelfAttestation::NeverUsed { .. }
                ) {
                    return Err(Unconfirmed);
                }
                let (ready, created) = provision(&mut registry, &guard, empty, follow)?;
                (ready, Some(created))
            }
            ShelfAttestation::NeverUsed { namespace, .. } => {
                // A previous migration can qualify the namespace for a
                // later explicit Follow. It cannot replay the earlier
                // frozen request that stopped after migration.
                if registry.chain()?.started_for(follow)? {
                    return Err(Unconfirmed);
                }
                let empty = EmptyNamespace::observe(
                    &guard,
                    namespace_name(namespace)?,
                    registry.chain()?.abandoned_folders()?,
                )?;
                let (ready, created) = provision(&mut registry, &guard, empty, follow)?;
                (ready, Some(created))
            }
            ShelfAttestation::Ready(ready) => (*ready, None),
            ShelfAttestation::Unavailable => return Err(Unconfirmed),
        };
        let fresh = creation.is_some();
        let mut pair = CompanyWritePair::open(&guard, &ready, creation.as_ref())?;
        if fresh && (pair.main.metadata()?.len() != 0 || pair.read_journal.metadata()?.len() != 0) {
            return Err(Unconfirmed);
        }
        let owner_current = || guard.current(&registry);
        // An exact already recorded request is returned from a passive
        // transaction. A conflicting request can never re-enter the writer.
        if !fresh {
            let custody = PairWriteCustody {
                pair: &pair,
                owner_current: &owner_current,
            };
            let (prior, blocked) = read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
                qualify_company_store(rows, &ready)?;
                if retry.is_some() {
                    return Ok((None, !retry_available(rows, &ready, follow)?));
                }
                if request_exists(rows, follow)? {
                    require_outcome(rows, follow, false)?;
                    Ok((Some(confirm(rows, &ready, fresh)?), false))
                } else {
                    Ok((None, false))
                }
            })
            .map_err(|_| Unconfirmed)?;
            if blocked {
                if let Some((_, refused_before_effect)) = retry
                    && pair.current()
                    && owner_current()
                {
                    refused_before_effect.set(true);
                }
                return Err(Unconfirmed);
            }
            if let Some(original) = prior {
                return Ok(original);
            }
        }
        pair.open_write_journal()?;
        let custody = PairWriteCustody {
            pair: &pair,
            owner_current: &owner_current,
        };
        let saved = write_prepared_pair(pair.prepared(true)?, &custody, |rows| {
            if fresh {
                initialize_company_store(rows, &ready)?;
            } else {
                qualify_company_store(rows, &ready)?;
                if request_exists(rows, follow)? {
                    return Err(PrivateStoreUnavailable);
                }
            }
            effect(rows, &ready, fresh)?;
            qualify_company_store(rows, &ready)?;
            require_outcome(rows, follow, fresh)?;
            confirm(rows, &ready, fresh)?;
            Ok(())
        });
        if !matches!(saved, PreparedPairResult::CommittedCandidate(())) {
            return Err(Unconfirmed);
        }
        // Commit and actual close are required before the domain can
        // confirm an original, and before the independent Ready event.
        let recovered = |rows: &PreparedRows<'_>| {
            qualify_company_store(rows, &ready)?;
            require_outcome(rows, follow, fresh)?;
            confirm(rows, &ready, fresh)
        };
        let candidate = read_prepared_pair(pair.prepared(false)?, &custody, recovered)
            .map_err(|_| Unconfirmed)?;
        if fresh {
            let physical = || pair.current();
            guard.change_registry(&registry, RegistryTransition::Ready, &physical)?;
            let publication = registry.chain()?.publish_ready()?;
            registry.append_company(publication, &|registry| {
                guard.current(registry) && pair.current()
            })?;
            if guard.attestation(&registry, settlement)?
                != ShelfAttestation::Ready(Box::new(ready.clone()))
            {
                return Err(Unconfirmed);
            }
            // A fresh pair rejoins the published witnesses and reads the
            // exact original outcome again; the pre-publication value was
            // useful only as admission to the final two effects.
            let reopened = CompanyWritePair::open(&guard, &ready, creation.as_ref())?;
            let owner_current = || guard.current(&registry);
            let final_custody = PairWriteCustody {
                pair: &reopened,
                owner_current: &owner_current,
            };
            return read_prepared_pair(reopened.prepared(false)?, &final_custody, recovered)
                .map_err(|_| Unconfirmed);
        }
        Ok(candidate)
    }

    /// End a transaction which a stopped save left in the company store.
    pub(crate) fn restore_company_store(self) -> Result<(), Unconfirmed> {
        let Self {
            registry,
            settlement,
            owner,
        } = self;
        let current = || true;
        let guard = WritingDirectory::hold(
            &registry,
            settlement.evidence(),
            owner.writing_child,
            &current,
        )?;
        let ShelfAttestation::Ready(ready) = guard.attestation(&registry, settlement)? else {
            return Ok(());
        };
        end_stopped_list_save(&registry, &guard, &ready)
    }

    /// The caller has claimed the selected detail once and completed its
    /// separate network request. This path can only update an original Ready
    /// association. Both predicates must remain non-reentrant during pager IO.
    pub(crate) fn check_company_source(
        self,
        goal: Uuid,
        saved: &SavedCompany,
        expected: &SourceEvidence,
        response: SourceCheckResponse,
        current_goal: &dyn Fn(&ApplicantSelection, Uuid) -> bool,
        pre_effect: &dyn Fn(SourceCheckCut) -> bool,
    ) -> Result<SourceEvidence, Unconfirmed> {
        let selection = self.selection();
        let Self {
            registry,
            settlement,
            owner,
        } = self;
        let current = || current_goal(&selection, goal);
        if registry.writable.is_some() || goal.is_nil() || saved != expected.saved() || !current() {
            return Err(Unconfirmed);
        }
        let guard = WritingDirectory::hold(
            &registry,
            settlement.evidence(),
            owner.writing_child,
            &current,
        )?;
        let ShelfAttestation::Ready(ready) = guard.attestation(&registry, settlement)? else {
            return Err(Unconfirmed);
        };
        let owner_current = || guard.current(&registry);
        if !owner_current() || !pre_effect(SourceCheckCut::Verify) {
            return Err(Unconfirmed);
        }
        let mut pair = CompanyWritePair::open(&guard, &ready, None)?;
        {
            let custody = SourceCheckCustody::new(&pair, &owner_current, pre_effect);
            read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
                require_source_evidence(rows, &ready, goal, saved, expected)
            })
            .map_err(|_| Unconfirmed)?;
        }
        // Keep the independent earlier-read witness through passive validation
        // and journal open. The pinned VFS consumes it at actual write admission.
        if !owner_current() || !pair.current() || !pre_effect(SourceCheckCut::Verify) {
            return Err(Unconfirmed);
        }
        pair.open_write_journal()?;
        let custody = SourceCheckCustody::new(&pair, &owner_current, pre_effect);
        let PreparedPairResult::CommittedCandidate(committed) =
            write_prepared_pair(pair.prepared(true)?, &custody, |rows| {
                apply_source_check(rows, &ready, goal, saved, expected, response)
            })
        else {
            return Err(Unconfirmed);
        };
        if !custody.admitted.get() || !owner_current() || !pair.current() {
            return Err(Unconfirmed);
        }
        read_prepared_pair(pair.prepared(false)?, &custody, |rows| {
            require_source_evidence(rows, &ready, goal, saved, &committed)
        })
        .map_err(|_| Unconfirmed)?;
        (owner_current() && pair.current())
            .then_some(committed)
            .ok_or(Unconfirmed)
    }
}

// Existing low-level writer controls retain their original callback format.
#[cfg(test)]
pub(crate) fn write_company_follow<T>(
    config: &Path,
    profile: &Path,
    follow: &ConfirmedFollow,
    current_goal: &dyn Fn(&ApplicantSelection, Uuid) -> bool,
    effect: impl FnOnce(&PreparedRows<'_>, &ReadyShelf, bool) -> Result<(), PrivateStoreUnavailable>,
    confirm: impl Fn(&PreparedRows<'_>, &ReadyShelf) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, Unconfirmed> {
    with_original_company_writer(config, profile, |writer| {
        writer.write_company_follow(follow, current_goal, effect, |rows, ready, _| {
            confirm(rows, ready)
        })
    })
}

fn request_exists(
    rows: &PreparedRows<'_>,
    follow: &ConfirmedFollow,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_follow_outcomes WHERE request=?1)",
        [follow.request().as_bytes().as_slice()],
        |row| row.get(0),
    )?)
}

fn require_outcome(
    rows: &PreparedRows<'_>,
    follow: &ConfirmedFollow,
    first: bool,
) -> Result<(), PrivateStoreUnavailable> {
    let exact: bool = rows.query_row(
        "SELECT EXISTS(SELECT 1 FROM followed_company_follow_outcomes AS r
          JOIN followed_company_follows AS f ON f.id=r.association AND f.goal=r.goal AND f.company=r.company
          JOIN followed_company_observations AS o ON (o.id,o.association,o.company)=(r.original_observation,r.association,r.company)
          WHERE r.request=?1 AND r.goal=?2 AND r.intent_digest=?3 AND f.reviewed_observation=o.id
            AND EXISTS (SELECT 1 FROM followed_company_follow_outcomes AS saved
                        WHERE saved.association=f.id AND saved.goal=f.goal AND saved.company=f.company
                          AND saved.original_observation=o.id AND saved.outcome='saved')
            AND (?4=0 OR (r.outcome='saved' AND (SELECT count(*) FROM followed_company_follows)=1
                AND (SELECT count(*) FROM followed_company_identities)=1
                AND (SELECT count(*) FROM followed_company_observations)=1
                AND (SELECT count(*) FROM followed_company_follow_outcomes)=1)))",
        rusqlite::params![follow.request().as_bytes().as_slice(), follow.goal().as_bytes().as_slice(), follow.intent_for_store(rows)?.as_slice(), first],
        |row| row.get(0),
    )?;
    exact.then_some(()).ok_or(PrivateStoreUnavailable)
}

/// Undo the transaction of a later save which stopped, on the original pair.
fn end_stopped_list_save(
    registry: &PreparedRegistryRead<'_>,
    guard: &WritingDirectory<'_>,
    ready: &ReadyShelf,
) -> Result<(), Unconfirmed> {
    let mut pair = CompanyWritePair::open(guard, ready, None)?;
    if !stopped_save::interrupted_transaction(&pair.main, &pair.read_journal)? {
        return Ok(());
    }
    pair.open_write_journal()?;
    let owner_current = || guard.current(registry);
    let custody = PairWriteCustody {
        pair: &pair,
        owner_current: &owner_current,
    };
    if !custody.admit_content_writes() {
        return Err(Unconfirmed);
    }
    stopped_save::end_stopped_transaction(
        &pair.read_journal,
        pair.write_journal.as_ref().ok_or(Unconfirmed)?,
        pair.prepared(true)?,
        &custody,
    )
}

impl PreparedRegistryRead<'_> {
    fn chain(&self) -> Result<&Lifecycle, Unconfirmed> {
        self.preparation.lifecycle.as_ref().ok_or(Unconfirmed)
    }

    fn append_company(
        &mut self,
        next: CompanyAppend,
        check: &dyn Fn(&Self) -> bool,
    ) -> Result<(), Unconfirmed> {
        if !self.current() || !check(self) {
            return Err(Unconfirmed);
        }
        let mut current = File::open(descriptor_path(&self.control_log))?;
        let limit = MAX_CONTROL_BYTES + 65_536;
        let mut expected = Vec::new();
        (&mut current).take(limit + 1).read_to_end(&mut expected)?;
        if expected.len() as u64 > limit
            || <[u8; 32]>::from(Sha256::digest(&expected)) != self.preparation.complete_digest
        {
            return Err(Unconfirmed);
        }
        expected.extend(&next.bytes);
        let predicted = read_existing_preparation(expected.as_slice())?;
        if predicted.prefix_digest != self.preparation.prefix_digest
            || predicted.lifecycle.as_ref() != Some(&next.resulted_in)
            || !self.current()
            || !check(self)
        {
            return Err(Unconfirmed);
        }
        (&self.control_log).write_all(&next.bytes)?;
        self.control_log.sync_all()?;

        let observation = OriginalContinuity::new()?;
        observation.observe(&self.control_log, true)?;
        let durable = read_existing_preparation(File::open(descriptor_path(&self.control_log))?)?;
        if durable.complete_digest != predicted.complete_digest {
            return Err(Unconfirmed);
        }
        self.writable.as_mut().ok_or(Unconfirmed)?.control_contents = observation;
        self.preparation = durable;
        (self.current() && check(self))
            .then_some(())
            .ok_or(Unconfirmed)
    }
}

struct WritingDirectory<'a> {
    root: File,
    location: PathBuf,
    original: &'a settlement::OriginalEnrollment,
    namespace: OriginalContinuity,
    current_goal: &'a dyn Fn() -> bool,
}

impl<'a> WritingDirectory<'a> {
    fn hold(
        registry: &PreparedRegistryRead<'_>,
        evidence: &'a settlement::OriginalEnrollment,
        child: Uuid,
        current_goal: &'a dyn Fn() -> bool,
    ) -> Result<Self, Unconfirmed> {
        let original_registry = registry.pair()?;
        let writing_name =
            super::super::super::registry::writing_child_name(evidence.writing_child)?;
        let location = original_registry
            .parent_path
            .join(original_registry.workspace_name)
            .join(writing_name.to_str().map_err(|_| Unconfirmed)?);
        let root = original_registry.open_writing_root(child, &evidence.writing_original)?;
        let held = Self {
            root: lock_original(&root)?,
            location,
            original: evidence,
            namespace: OriginalContinuity::new()?,
            current_goal,
        };
        held.namespace.observe(&held.root, false)?;
        Ok(held)
    }

    fn current(&self, registry: &PreparedRegistryRead<'_>) -> bool {
        (self.current_goal)()
            && self.namespace.current()
            && registry.current()
            && self
                .original
                .writing_original
                .rejoin(&self.root, true)
                .is_ok()
            && registry
                .pair()
                .and_then(|pair| {
                    pair.open_writing_root(
                        self.original.writing_child,
                        &self.original.writing_original,
                    )
                })
                .is_ok()
            && self.namespace.current()
            && (self.current_goal)()
    }

    fn attestation(
        &self,
        registry: &PreparedRegistryRead<'_>,
        settlement: &settlement::HeldSettlement,
    ) -> Result<ShelfAttestation, Unconfirmed> {
        let (original_control_digest, settlement_digest) = settlement.company_original_digests();
        let company = CompanyContext {
            lifecycle: registry.preparation.lifecycle.as_ref(),
            prefix_digest: registry.preparation.prefix_digest,
            original_control_digest,
            settlement_digest,
        };
        let current = || self.current(registry);
        let original = registry
            .pair()?
            .read_returning_enrollment(
                &WhileCurrent(&current),
                &registry.allocated.control.original.reviewed,
                self.original,
                |_| Ok(()),
                true,
                Some(company),
            )
            .map_err(|_| Unconfirmed)?;
        if current() {
            Ok(original.company)
        } else {
            Err(Unconfirmed)
        }
    }

    fn change_registry(
        &self,
        registry: &PreparedRegistryRead<'_>,
        transition: RegistryTransition,
        physical_current: &dyn Fn() -> bool,
    ) -> Result<(), Unconfirmed> {
        let custody = RegistryWriteCustody {
            registry,
            current: &|| self.current(registry) && physical_current(),
        };
        registry.pair()?.write_company_transition(
            &custody,
            &registry.writable.as_ref().ok_or(Unconfirmed)?.journal,
            registry.chain()?,
            transition,
        )
    }
}

struct WhileCurrent<'a>(&'a dyn Fn() -> bool);

impl PreparedPairCustody for WhileCurrent<'_> {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        (self.0)()
    }
}

struct RegistryWriteCustody<'a, 'outer> {
    registry: &'a PreparedRegistryRead<'outer>,
    current: &'a dyn Fn() -> bool,
}

impl PreparedPairCustody for RegistryWriteCustody<'_, '_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        (self.current)()
            && (at != PreparedPairUse::BeforeClose
                || self.registry.writable.as_ref().is_some_and(|writer| {
                    writer
                        .database
                        .finish_pager_write(&self.registry.main, &self.registry.journal)
                }))
            && (self.current)()
    }

    fn admit_content_writes(&self) -> bool {
        (self.current)()
            && self
                .registry
                .writable
                .as_ref()
                .is_some_and(|writer| writer.database.begin_pager_write())
            && (self.current)()
    }
}

struct EmptyNamespace<'a, 'original> {
    guard: &'a WritingDirectory<'original>,
    name: CString,
    /// Folders of abandoned attempts, which may stay beside the new one.
    abandoned: Vec<CString>,
    names: NamespaceContinuity,
}

impl<'a, 'original> EmptyNamespace<'a, 'original> {
    fn observe(
        guard: &'a WritingDirectory<'original>,
        name: CString,
        abandoned: Vec<CString>,
    ) -> Result<Self, Unconfirmed> {
        let names = NamespaceContinuity::observe_all(&guard.root)?;
        let empty = Self {
            guard,
            name,
            abandoned,
            names,
        };
        empty.current().then_some(empty).ok_or(Unconfirmed)
    }

    fn current(&self) -> bool {
        self.names.current()
            && only_folders(&self.guard.root, &self.abandoned, None)
            && self.names.current()
    }

    fn create(self, current: impl Fn() -> bool) -> Result<NewCompanyDirectory, Unconfirmed> {
        let parent = &self.guard.root;
        let other_names = NamespaceContinuity::observe_except(parent, &self.name)?;
        let mut creation = ExpectedDirectoryCreation::observe(parent, &self.name)?;
        if !self.current() || !current() {
            return Err(Unconfirmed);
        }
        if unsafe { libc::mkdirat(parent.as_raw_fd(), self.name.as_ptr(), 0o700) } != 0 {
            return Err(Unconfirmed);
        }
        let directory = open_child(parent, &self.name, DIRECTORY)?;
        let witness = ObjectWitness::original(&directory, true)?;
        creation.confirm()?;
        require_empty(&directory)?;
        directory.sync_all()?;
        parent.sync_all()?;
        let created = NewCompanyDirectory {
            abandoned: self.abandoned,
            name: self.name,
            directory,
            witness,
            creation: RefCell::new(creation),
            other_names,
        };
        (created.current(parent) && current())
            .then_some(created)
            .ok_or(Unconfirmed)
    }
}

struct NewCompanyDirectory {
    abandoned: Vec<CString>,
    name: CString,
    directory: File,
    witness: ObjectWitness,
    creation: RefCell<ExpectedDirectoryCreation>,
    other_names: NamespaceContinuity,
}

impl NewCompanyDirectory {
    fn current(&self, parent: &File) -> bool {
        self.other_names.current()
            && only_folders(parent, &self.abandoned, Some(&self.name))
            && named_directory(parent, &self.name).ok().as_ref() == Some(&self.witness)
            && self.creation.borrow_mut().confirm().is_ok()
    }
}

/// Whether no company folder but these is under the writing folder.
fn only_folders(parent: &File, abandoned: &[CString], current: Option<&CStr>) -> bool {
    let allowed: Vec<&CStr> = abandoned
        .iter()
        .map(CString::as_c_str)
        .chain(current)
        .collect();
    matches!(no_other_company_namespace(parent, &allowed), Ok(true))
}

fn named_directory(parent: &File, name: &CStr) -> Result<ObjectWitness, Unconfirmed> {
    let directory = open_child(parent, name, libc::O_PATH | libc::O_DIRECTORY)?;
    ObjectWitness::original(&directory, true)
}

struct NewCompanyLeaf {
    name: &'static CStr,
    witness: ObjectWitness,
    creation: RefCell<ExpectedDirectoryCreation>,
}

impl NewCompanyLeaf {
    fn create(
        parent: &File,
        name: &'static CStr,
        current: impl Fn() -> bool,
    ) -> Result<Self, Unconfirmed> {
        let mut creation = ExpectedDirectoryCreation::observe_file(parent, name)?;
        if !current() || !matches!(observed_leaf(parent, name), Ok(None)) {
            return Err(Unconfirmed);
        }
        let file = open_child(parent, name, NEW_FILE)?;
        let witness = ObjectWitness::original(&file, false)?;
        creation.confirm()?;
        if file.metadata()?.len() != 0 {
            return Err(Unconfirmed);
        }
        file.sync_all()?;
        parent.sync_all()?;
        let leaf = Self {
            name,
            witness,
            creation: RefCell::new(creation),
        };
        (leaf.current(parent) && current())
            .then_some(leaf)
            .ok_or(Unconfirmed)
    }

    fn current(&self, parent: &File) -> bool {
        observed_leaf(parent, self.name).ok().flatten().as_ref() == Some(&self.witness)
            && self.creation.borrow_mut().confirm().is_ok()
    }
}

struct CreatedCompanyPair {
    directory: NewCompanyDirectory,
    main: NewCompanyLeaf,
    journal: NewCompanyLeaf,
    absent: AbsentReadNames,
}

impl CreatedCompanyPair {
    fn current(&self, writing_root: &File) -> bool {
        self.directory.current(writing_root)
            && self.absent.current()
            && self.main.current(&self.directory.directory)
            && self.journal.current(&self.directory.directory)
    }
}

fn provision(
    registry: &mut PreparedRegistryRead<'_>,
    root: &WritingDirectory<'_>,
    empty: EmptyNamespace<'_, '_>,
    follow: &ConfirmedFollow,
) -> Result<(ReadyShelf, CreatedCompanyPair), Unconfirmed> {
    let start = registry.chain()?.start_provisioning(follow)?;
    registry.append_company(start, &|registry| root.current(registry) && empty.current())?;
    root.change_registry(registry, RegistryTransition::Reserve, &|| empty.current())?;

    let directory = empty.create(|| root.current(registry))?;
    let absent = AbsentReadNames::observe(&directory.directory, &[WAL, SHM])?;
    let frame = registry
        .chain()?
        .record_directory(directory.witness.clone())?;
    registry.append_company(frame, &|registry| {
        root.current(registry) && directory.current(&root.root) && absent.current()
    })?;

    let main = NewCompanyLeaf::create(&directory.directory, MAIN, || {
        root.current(registry) && directory.current(&root.root) && absent.current()
    })?;
    let frame = registry.chain()?.record_main(main.witness.clone())?;
    registry.append_company(frame, &|registry| {
        root.current(registry)
            && directory.current(&root.root)
            && main.current(&directory.directory)
            && absent.current()
    })?;

    let journal = NewCompanyLeaf::create(&directory.directory, COMPANY_JOURNAL, || {
        root.current(registry)
            && directory.current(&root.root)
            && main.current(&directory.directory)
            && absent.current()
    })?;
    let created = CreatedCompanyPair {
        directory,
        main,
        journal,
        absent,
    };
    let frame = registry
        .chain()?
        .record_journal(created.journal.witness.clone())?;
    registry.append_company(frame, &|registry| {
        root.current(registry) && created.current(&root.root)
    })?;
    Ok((registry.chain()?.established_pair()?, created))
}

mod stopped_follow;
pub(crate) use stopped_follow::StoppedFollow;
mod application_history;
pub(crate) use application_history::ApplicationHistoryWrite;
mod open_application;
pub(crate) use open_application::DraftWrite;
mod priorities;
pub(crate) use priorities::PriorityWrite;

struct CompanyWritePair<'a, 'owner> {
    root: &'owner File,
    location: &'owner Path,
    ready: &'a ReadyShelf,
    created: Option<&'a CreatedCompanyPair>,
    namespace: CString,
    directory: File,
    main: File,
    read_journal: File,
    write_journal: Option<File>,
    names: NamespaceContinuity,
    pair_names: NamespaceContinuity,
    sidecars: AbsentReadNames,
    originals: OriginalContinuity,
    content: PreparedRegistryContent,
}

impl<'a, 'owner> CompanyWritePair<'a, 'owner> {
    fn open(
        root: &'owner WritingDirectory<'_>,
        ready: &'a ReadyShelf,
        created: Option<&'a CreatedCompanyPair>,
    ) -> Result<Self, Unconfirmed> {
        Self::at(&root.root, &root.location, ready, created)
    }

    fn at(
        root: &'owner File,
        location: &'owner Path,
        ready: &'a ReadyShelf,
        created: Option<&'a CreatedCompanyPair>,
    ) -> Result<Self, Unconfirmed> {
        let namespace = namespace_name(ready.namespace)?;
        let names = NamespaceContinuity::observe(root, &[&namespace])?;
        let directory = open_child(root, &namespace, DIRECTORY)?;
        ready.directory.rejoin(&directory, true)?;
        let sidecars = AbsentReadNames::observe(&directory, &[WAL, SHM])?;
        let originals = OriginalContinuity::new()?;
        originals.observe(&directory, false)?;
        let pair_names = NamespaceContinuity::observe(&directory, &[MAIN, COMPANY_JOURNAL])?;
        let main = open_child(&directory, MAIN, libc::O_PATH)?;
        let journal = open_child(&directory, COMPANY_JOURNAL, libc::O_PATH)?;
        originals.observe(&main, false)?;
        originals.observe(&journal, false)?;
        ready.main.rejoin(&main, false)?;
        ready.journal.rejoin(&journal, false)?;
        let content = PreparedRegistryContent::new()?;
        content.watch(&main)?;
        content.watch(&journal)?;
        let read_journal = File::open(descriptor_path(&journal))?;
        let pair = Self {
            root,
            location,
            ready,
            created,
            namespace,
            directory,
            main,
            read_journal,
            write_journal: None,
            names,
            pair_names,
            sidecars,
            originals,
            content,
        };
        pair.current().then_some(pair).ok_or(Unconfirmed)
    }

    fn open_write_journal(&mut self) -> Result<(), Unconfirmed> {
        if self.write_journal.is_some() || !self.current() {
            return Err(Unconfirmed);
        }
        let journal = OpenOptions::new()
            .read(true)
            .write(true)
            .open(descriptor_path(&self.read_journal))?;
        self.write_journal = Some(journal);
        self.current().then_some(()).ok_or(Unconfirmed)
    }

    fn prepared(&self, writable: bool) -> Result<PreparedPair<'_>, Unconfirmed> {
        Ok(PreparedPair {
            main: PrivateStore {
                root_path: self.location,
                root: self.root.as_fd(),
                directory_name: self.namespace.to_str().map_err(|_| Unconfirmed)?,
                directory: self.directory.as_fd(),
                leaf_name: MAIN.to_str().map_err(|_| Unconfirmed)?,
                leaf: self.main.as_fd(),
            },
            journal: if writable {
                self.write_journal.as_ref().ok_or(Unconfirmed)?.as_fd()
            } else {
                self.read_journal.as_fd()
            },
        })
    }

    fn current(&self) -> bool {
        let named = |name, expected: &ObjectWitness| {
            observed_leaf(&self.directory, name)
                .is_ok_and(|leaf| leaf.is_some_and(|leaf| expected.is_same_object(&leaf)))
        };
        let original = |file, expected: &ObjectWitness| {
            expected.rejoin(file, false).is_ok()
                && file.metadata().is_ok_and(|meta| meta.len() <= MAX_BYTES)
        };
        self.watches_current()
            && self
                .created
                .is_none_or(|created| created.current(self.root))
            && named_directory(self.root, &self.namespace)
                .is_ok_and(|found| self.ready.directory.is_same_object(&found))
            && self.ready.directory.rejoin(&self.directory, true).is_ok()
            && named(MAIN, &self.ready.main)
            && named(COMPANY_JOURNAL, &self.ready.journal)
            && original(&self.main, &self.ready.main)
            && original(&self.read_journal, &self.ready.journal)
            && self
                .write_journal
                .as_ref()
                .is_none_or(|journal| original(journal, &self.ready.journal))
            && !self.ready.main.is_same_object(&self.ready.journal)
            && self.watches_current()
    }

    /// Every armed watch of this pair. A watch keeps a change which it has
    /// seen, so this also refuses an object that was put back.
    fn watches_current(&self) -> bool {
        self.names.current()
            && self.pair_names.current()
            && self.sidecars.current()
            && self.originals.current()
            && self.content.current()
    }
}

struct PairWriteCustody<'a, 'pair, 'owner> {
    pair: &'a CompanyWritePair<'pair, 'owner>,
    owner_current: &'a dyn Fn() -> bool,
}

impl PreparedPairCustody for PairWriteCustody<'_, '_, '_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        (self.owner_current)()
            && self.pair.current()
            && (at != PreparedPairUse::BeforeClose
                || self
                    .pair
                    .content
                    .finish_pager_write(&self.pair.main, &self.pair.read_journal))
            && self.pair.current()
            && (self.owner_current)()
    }

    fn admit_content_writes(&self) -> bool {
        (self.owner_current)()
            && self.pair.current()
            && self.pair.content.begin_pager_write()
            && self.pair.current()
            && (self.owner_current)()
    }
}

struct SourceCheckCustody<'a, 'pair, 'owner> {
    held: PairWriteCustody<'a, 'pair, 'owner>,
    pre_effect: &'a dyn Fn(SourceCheckCut) -> bool,
    admitted: Cell<bool>,
}

impl<'a, 'pair, 'owner> SourceCheckCustody<'a, 'pair, 'owner> {
    fn new(
        pair: &'a CompanyWritePair<'pair, 'owner>,
        owner_current: &'a dyn Fn() -> bool,
        pre_effect: &'a dyn Fn(SourceCheckCut) -> bool,
    ) -> Self {
        Self {
            held: PairWriteCustody {
                pair,
                owner_current,
            },
            pre_effect,
            admitted: Cell::new(false),
        }
    }
}

impl PreparedPairCustody for SourceCheckCustody<'_, '_, '_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.held.originals_current(at)
            && (self.admitted.get() || (self.pre_effect)(SourceCheckCut::Verify))
    }

    fn admit_content_writes(&self) -> bool {
        if self.admitted.get()
            || !self.originals_current(PreparedPairUse::OriginalObjects)
            || !(self.pre_effect)(SourceCheckCut::BeginOwnChanges)
            || !self.held.admit_content_writes()
        {
            return false;
        }
        self.admitted.set(true);
        true
    }
}

/// One read of a company page for the held applicant. Each answer verifies the
/// complete applicant route once before and once after the company files and
/// the visit which holds the page.
pub(crate) struct ReviewedPageReader<'a> {
    owner: &'a HeldWritingOwner<'a>,
    visit: &'a dyn VisitCheck,
}

impl<'a> ReviewedPageReader<'a> {
    pub(crate) fn new(owner: &'a HeldWritingOwner<'a>, visit: &'a dyn VisitCheck) -> Self {
        Self { owner, visit }
    }

    pub(crate) fn of_priorities(
        owner: &'a HeldCompanyPrioritiesOwner<'a>,
        visit: &'a dyn VisitCheck,
    ) -> Self {
        Self::new(owner.0, visit)
    }
}

impl CompanyReader for ReviewedPageReader<'_> {
    fn check(&self) -> Result<(), Unavailable> {
        (self.visit.current() && self.owner.current())
            .then_some(())
            .ok_or(Unavailable)
    }

    fn verify_around(&self, own: &dyn Fn() -> bool, still: &dyn Fn() -> bool) -> bool {
        let visit_current = || self.visit.current_between_routes();
        self.owner.verify_around(
            || self.owner.own_facts_current() && visit_current() && own(),
            || still() && visit_current(),
        )
    }
}

/// One write of a reviewed company page for the held applicant. Each answer
/// verifies the complete applicant route once before and once after the pair,
/// the visit which holds the page and the review which the person sees.
struct ReviewedPageCustody<'a, 'pair, 'owner> {
    owner: &'a HeldWritingOwner<'a>,
    pair: &'a CompanyWritePair<'pair, 'owner>,
    visit: &'a dyn VisitCheck,
    /// Needed until this write is admitted. Its own changes end the review.
    review: &'a dyn VisitCheck,
    admitted: Cell<bool>,
}

impl<'a, 'pair, 'owner> ReviewedPageCustody<'a, 'pair, 'owner> {
    fn new(
        owner: &'a HeldWritingOwner<'a>,
        pair: &'a CompanyWritePair<'pair, 'owner>,
        visit: &'a dyn VisitCheck,
        review: &'a dyn VisitCheck,
    ) -> Self {
        Self {
            owner,
            pair,
            visit,
            review,
            admitted: Cell::new(false),
        }
    }

    fn visit_current(&self) -> bool {
        self.visit.current_between_routes()
            && (self.admitted.get() || self.review.current_between_routes())
    }

    /// Answer one file operation. `change` moves the content watches to the
    /// next stage of a write between two readings of all own facts.
    fn answer(&self, change: Option<&dyn Fn() -> bool>) -> bool {
        let facts =
            || self.owner.own_facts_current() && self.visit_current() && self.pair.current();
        self.owner.verify_around(
            || facts() && change.is_none_or(|change| change() && facts()),
            || self.pair.watches_current() && self.visit_current(),
        )
    }
}

impl PreparedPairCustody for ReviewedPageCustody<'_, '_, '_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        if at == PreparedPairUse::BeforeClose {
            return self.answer(Some(&|| {
                self.pair
                    .content
                    .finish_pager_write(&self.pair.main, &self.pair.read_journal)
            }));
        }
        self.answer(None)
    }

    fn admit_content_writes(&self) -> bool {
        if self.admitted.get() || !self.answer(Some(&|| self.pair.content.begin_pager_write())) {
            return false;
        }
        self.admitted.set(true);
        true
    }
}
