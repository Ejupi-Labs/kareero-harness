//! The independent record follows the original file, the winning Save
//! transaction and the exact generated document. No page is credited here.
use super::super::{BoundDatabase, Reviews, StoreKind, StoredDocument, filename};
use super::super::{FILE, initialize_materials, schema_version};
use super::*;
#[cfg(test)]
use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::FreshWorkspace;
use crate::career_document_db::{original_handle, reserved_byte_held};
use crate::saved_cv_inspection::contract::{SavedLineage, sha256};
use historical_file::ClaimedDraft;

// Compiled by the ordinary qualification feature but deliberately uncalled by the app.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod reservation_guard;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        ObjectWitness, Unconfirmed, anchor::workspace_birth::MaterialsOwner,
    },
    store_file::StoreFile,
};
use std::fs::File;

mod evidence;
use evidence::ExportLedger;
pub(crate) use evidence::ExportUse;
use evidence::OriginReservation;
pub(crate) use evidence::verify_materials_origin;

/// The observation callback belongs to the controlled child. It never crosses
/// the desktop command boundary and cannot replace a writer or a returned value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Milestone {
    BeforeStoreReservation,
    ReservedStore,
    CreatedStore,
    InitializedStore,
    StoreSettled,
    BeforeClaim,
    ReservedClaim,
    PendingCommit,
    Committed,
    Claimed,
    Imported,
    Completed,
}

#[cfg(test)]
impl Milestone {
    pub(super) const ALL: [Self; 12] = [
        Self::BeforeStoreReservation,
        Self::ReservedStore,
        Self::CreatedStore,
        Self::InitializedStore,
        Self::StoreSettled,
        Self::BeforeClaim,
        Self::ReservedClaim,
        Self::PendingCommit,
        Self::Committed,
        Self::Claimed,
        Self::Imported,
        Self::Completed,
    ];

    pub(super) fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|step| format!("{step:?}") == name)
    }

    pub(super) fn during_creation(self) -> bool {
        matches!(
            self,
            Self::BeforeStoreReservation
                | Self::ReservedStore
                | Self::CreatedStore
                | Self::InitializedStore
                | Self::StoreSettled
        )
    }
}

fn require(condition: bool) -> Result<(), Unconfirmed> {
    condition.then_some(()).ok_or(Unconfirmed)
}

#[cfg(test)]
pub(super) fn create(owner: &MaterialsOwner<'_>, fresh: FreshWorkspace) -> Result<(), Unconfirmed> {
    create_observed(owner, fresh, &|_| {})
}

#[cfg(test)]
pub(super) fn create_observed(
    owner: &MaterialsOwner<'_>,
    fresh: FreshWorkspace,
    observe: &dyn Fn(Milestone),
) -> Result<(), Unconfirmed> {
    fresh.verify(owner)?;
    create_admitted(owner, &|step| {
        observe(step);
        Ok(())
    })?;
    check_origin(owner)
}

/// A separate ordinary, borrowed preparation owner supplies its one-use grant.
pub(crate) fn create_ordinary(
    owner: &MaterialsOwner<'_>,
    fresh: crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::OrdinaryFreshWorkspace<'_>,
    observe: &dyn Fn(&str) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    fresh.verify(owner)?;
    create_admitted(owner, &|step| {
        observe(match step {
            Milestone::BeforeStoreReservation => "before-materials-reservation",
            Milestone::ReservedStore => "materials-reserved",
            Milestone::CreatedStore => "materials-created",
            Milestone::InitializedStore => "materials-initialized",
            Milestone::StoreSettled => "materials-settled",
            _ => return Err(Unconfirmed),
        })
    })?;
    check_ordinary_origin(owner, ExportUse::Pristine)
}

fn create_admitted(
    owner: &MaterialsOwner<'_>,
    observe: &dyn Fn(Milestone) -> Result<(), Unconfirmed>,
) -> Result<(), Unconfirmed> {
    observe(Milestone::BeforeStoreReservation)?;
    let reserved = OriginReservation::reserve(owner)?;
    observe(Milestone::ReservedStore)?;
    let first = evidence::create_store(owner)?;
    let issued = initialize(owner, &first, observe);
    let closed = evidence::checked_close(first);
    let original = issued?;
    closed?;
    observe(Milestone::InitializedStore)?;
    reserved.settle(owner, &original)?;
    observe(Milestone::StoreSettled)?;
    Ok(())
}

fn initialize(
    owner: &MaterialsOwner<'_>,
    first: &File,
    observe: &dyn Fn(Milestone) -> Result<(), Unconfirmed>,
) -> Result<ObjectWitness, Unconfirmed> {
    let root = owner.workspace();
    let original = ObjectWitness::original(first, false)?;
    owner.observe_materials_original(first, false)?;
    observe(Milestone::CreatedStore)?;
    evidence::store_current(owner, &original)?;
    require(first.metadata()?.len() == 0)?;
    let mut bound =
        career_document_db::connect_new_materials(root, FILE, first).map_err(|_| Unconfirmed)?;
    let named = &bound.witness;
    let intact = |db: &Connection| {
        evidence::store_current(owner, &original)?;
        require(original_handle(db) && named.matches_handle(first).map_err(|_| Unconfirmed)?)?;
        career_document_db::check_binding(named, root, FILE).map_err(|_| Unconfirmed)
    };
    intact(&bound.db)?;
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Unconfirmed)?;
    let (_, identity) = named.witness().map_err(|_| Unconfirmed)?;
    intact(&tx)?;
    require(
        !tx.is_autocommit()
            && reserved_byte_held(identity)
            && first.metadata()?.len() == 0
            && schema_version(&tx).map_err(|_| Unconfirmed)? == (0, 0, 0),
    )?;
    initialize_materials(&tx).map_err(|_| Unconfirmed)?;
    storage_schema::recognize(&tx).map_err(|_| Unconfirmed)?;
    intact(&tx)?;
    require(!tx.is_autocommit() && reserved_byte_held(identity))?;
    tx.commit().map_err(|_| Unconfirmed)?;
    require(bound.db.is_autocommit())?;
    bound.recheck().map_err(|_| Unconfirmed)?;
    storage_schema::recognize(&bound.db).map_err(|_| Unconfirmed)?;
    intact(&bound.db)?;
    bound.db.close().map_err(|_| Unconfirmed)?;
    first.sync_all()?;
    owner.directory().sync_all()?;
    evidence::store_current(owner, &original)?;
    require(named.matches_handle(first).map_err(|_| Unconfirmed)?)?;
    career_document_db::check_read_snapshot(named, root, FILE).map_err(|_| Unconfirmed)?;
    Ok(original)
}

struct Original {
    object: ObjectWitness,
    current: crate::store_file::Witness,
}

impl Original {
    fn open(owner: &MaterialsOwner<'_>) -> Result<Self, Unconfirmed> {
        owner.recheck()?;
        let root = owner.workspace();
        let bound = StoreFile::bind(root, FILE, true).map_err(|_| Unconfirmed)?;
        career_document_db::check_read_snapshot(&bound, root, FILE).map_err(|_| Unconfirmed)?;
        let current = bound.witness().map_err(|_| Unconfirmed)?;
        let object = evidence::identify_store(owner)?;
        let original = Self { object, current };
        original.binding(owner, &bound)?;
        Ok(original)
    }

    fn binding(&self, owner: &MaterialsOwner<'_>, named: &StoreFile) -> Result<(), Unconfirmed> {
        evidence::store_current(owner, &self.object)?;
        require(named.witness().map_err(|_| Unconfirmed)? == self.current)?;
        career_document_db::check_binding(named, owner.workspace(), FILE).map_err(|_| Unconfirmed)
    }

    fn settled(&self, owner: &MaterialsOwner<'_>) -> Result<(), Unconfirmed> {
        let named = StoreFile::bind(owner.workspace(), FILE, true).map_err(|_| Unconfirmed)?;
        self.binding(owner, &named)?;
        career_document_db::check_read_snapshot(&named, owner.workspace(), FILE)
            .map_err(|_| Unconfirmed)
    }
}

#[cfg(test)]
pub(super) fn check_origin(owner: &MaterialsOwner<'_>) -> Result<(), Unconfirmed> {
    let original = Original::open(owner)?;
    let _ = ExportLedger::open(owner, &original.object)?;
    check_bound_materials(owner, &original)
}

// Closing SQLite only consumes the connection. Returning drops the rest of
// the bound store, including its non-reentrant Materials guard, before the
// pristine catalogue can be independently reopened.
fn check_bound_materials(
    owner: &MaterialsOwner<'_>,
    original: &Original,
) -> Result<(), Unconfirmed> {
    let bound = store(owner.workspace(), false)
        .map_err(|_| Unconfirmed)?
        .ok_or(Unconfirmed)?;
    original.binding(owner, &bound.witness)?;
    require(original_handle(&bound.db))?;
    bound.db.close().map_err(|_| Unconfirmed)?;
    original.settled(owner)
}

pub(crate) fn check_ordinary_origin(
    owner: &MaterialsOwner<'_>,
    purpose: ExportUse,
) -> Result<(), Unconfirmed> {
    let original = Original::open(owner)?;
    let pristine = purpose == ExportUse::Pristine;
    if pristine {
        evidence::check_initial_origin(owner, &original.object)?;
    } else {
        let _ = ExportLedger::open_for(owner, &original.object, purpose)?;
    }
    check_bound_materials(owner, &original)?;
    if pristine {
        let original = Original::open(owner)?;
        let mut bound = store(owner.workspace(), false)
            .map_err(|_| Unconfirmed)?
            .ok_or(Unconfirmed)?;
        let tx = bound.db.transaction().map_err(|_| Unconfirmed)?;
        let (_, version, _) = schema_version(&tx).map_err(|_| Unconfirmed)?;
        let rows: i64 = tx
            .query_row("SELECT count(*) FROM material_reviews", [], |row| {
                row.get(0)
            })
            .map_err(|_| Unconfirmed)?;
        require(version == 1 && rows == 0 && original_handle(&tx))?;
        storage_schema::recognize(&tx).map_err(|_| Unconfirmed)?;
        original.binding(owner, &bound.witness)?;
        tx.commit().map_err(|_| Unconfirmed)?;
        bound.db.close().map_err(|_| Unconfirmed)?;
        original.settled(owner)?;
    }
    owner.recheck()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ClaimBinding {
    goal: Uuid,
    draft: Uuid,
    review: Operation,
    frozen_source: String,
    import_token: String,
    content: String,
    bytes: u32,
}

impl ClaimBinding {
    fn new(input: &ExportInput, stored: &Stored) -> Result<Self, Unconfirmed> {
        validate_export(input).map_err(|_| Unconfirmed)?;
        let goal =
            Uuid::parse_str(&input.scope.context.selection.goal_id).map_err(|_| Unconfirmed)?;
        let frozen_source =
            evidence_digest(&(&input.scope, &stored.draft)).map_err(|_| Unconfirmed)?;
        let result = Self {
            goal,
            draft: input.draft_id,
            review: input.revision.clone(),
            frozen_source,
            import_token: sha256(stored.token.as_bytes()),
            content: stored.digest.clone(),
            bytes: stored.bytes.len().try_into().map_err(|_| Unconfirmed)?,
        };
        require(
            result.valid() && !stored.token.is_empty() && sha256(&stored.bytes) == result.content,
        )?;
        Ok(result)
    }

    fn from_claim(db: &Connection, input: &ExportInput) -> Result<Self, Unconfirmed> {
        let stored = claimed_export(db, input)
            .map_err(|_| Unconfirmed)?
            .ok_or(Unconfirmed)?;
        Self::new(input, &stored)
    }

    fn operation(&self) -> Uuid {
        self.review.operation_id
    }

    fn valid(&self) -> bool {
        valid_id(self.goal)
            && valid_id(self.draft)
            && validate_operation(&self.review).is_ok()
            && digest_text(&self.frozen_source)
            && digest_text(&self.import_token)
            && digest_text(&self.content)
            && (1..=512 * 1024).contains(&self.bytes)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FileBinding {
    operation: Uuid,
    document: StoredDocument,
    saved_lineage: String,
}

impl FileBinding {
    fn valid_for(&self, claim: &ClaimBinding) -> bool {
        let file = &self.document;
        self.operation == claim.operation()
            && digest_text(&self.saved_lineage)
            && file.filename == filename(&Kind::Cv)
            && file.format == "docx"
            && file.interpretation == "document"
            && file.byte_length == claim.bytes
            && file.content_digest == claim.content
            && file.parent_version_id.is_none()
            && Uuid::parse_str(&file.file_version_id).is_ok_and(valid_id)
            && file.duplicate_of.as_ref().is_none_or(|id| {
                id != &file.file_version_id && Uuid::parse_str(id).is_ok_and(valid_id)
            })
    }
}

/// Independently re-read the ordinary claim, its full ancestry and the generated
/// document. A display receipt, even with identical words, is only a lookup key.
fn resolve(
    owner: &MaterialsOwner<'_>,
    original: &Original,
    entry: SavedCvEntry<'_>,
) -> Result<(ClaimBinding, FileBinding, HistoricalSavedCv, ClaimedDraft), Unconfirmed> {
    let root = owner.workspace();
    original.settled(owner)?;
    let (saved, snapshot) =
        historical_file::read_saved_cv_with_claim(root, entry, true).map_err(|_| Unconfirmed)?;
    original.settled(owner)?;
    let claim = read_with_store(root, |db, named| {
        original
            .binding(owner, named)
            .map_err(|_| Error::StoreUnavailable)?;
        if !original_handle(db) {
            return Err(Error::StoreUnavailable);
        }
        let input = match entry {
            SavedCvEntry::Receipt(receipt) => ExportInput {
                scope: receipt.binding.scope.clone(),
                draft_id: receipt.binding.draft_id,
                revision: receipt.revision.clone(),
            },
            SavedCvEntry::History { anchor, .. } => {
                let draft = draft_for_history(db, anchor)?.ok_or(Error::ReviewUnavailable)?;
                ExportInput {
                    scope: draft.scope,
                    draft_id: draft.id,
                    revision: anchor.review.clone(),
                }
            }
        };
        let result = ClaimBinding::from_claim(db, &input).map_err(|_| Error::ReviewUnavailable)?;
        original
            .binding(owner, named)
            .map_err(|_| Error::StoreUnavailable)?;
        Ok(result)
    })
    .map_err(|_| Unconfirmed)?
    .ok_or(Unconfirmed)?;
    let document = match entry {
        SavedCvEntry::Receipt(receipt) => &receipt.document,
        SavedCvEntry::History { document, .. } => document,
    };
    let binding = saved.version.binding();
    let content = saved.content.as_ref().ok_or(Unconfirmed)?;
    require(
        ClaimBinding::new(&snapshot.input, &snapshot.material)? == claim
            && binding.valid()
            && binding.file_version_id == document.file_version_id
            && binding.review.operation_id == claim.operation().to_string()
            && binding.review.review_digest == claim.review.review_digest
            && binding.opportunity.goal_id == claim.goal.to_string()
            && matches!(&binding.lineage, SavedLineage::Draft { draft_id, .. } if draft_id == &claim.draft.to_string())
            && sha256(saved.token.as_bytes()) == claim.import_token
            && sha256(&content.bytes) == claim.content
            && content.bytes.len() == claim.bytes as usize,
    )?;
    let file = FileBinding {
        operation: claim.operation(),
        document: document.clone(),
        saved_lineage: evidence_digest(binding).map_err(|_| Unconfirmed)?,
    };
    require(file.valid_for(&claim))?;
    original.settled(owner)?;
    Ok((claim, file, saved, snapshot))
}

pub(super) fn verify(
    owner: &MaterialsOwner<'_>,
    entry: SavedCvEntry<'_>,
) -> Result<HistoricalSavedCv, Unconfirmed> {
    let original = Original::open(owner)?;
    let ledger = ExportLedger::open(owner, &original.object)?;
    let (claim, file, saved, _) = resolve(owner, &original, entry)?;
    ledger.verify(owner, &claim, &file)?;
    original.settled(owner)?;
    Ok(saved)
}

/// Only this transaction's winner can publish the later phases. The ordinary
/// receipt is independent of evidence, including after a lost acknowledgement.
pub(super) struct WinningSave<'a, 'scope> {
    owner: &'a MaterialsOwner<'scope>,
    #[cfg(test)]
    observe: &'a dyn Fn(Milestone),
    reserved: Option<(Original, ExportLedger, ClaimBinding)>,
    claimed: bool,
    imported: bool,
}

impl WinningSave<'_, '_> {
    fn point(&self, _milestone: Milestone) {
        #[cfg(test)]
        (self.observe)(_milestone);
    }

    pub(super) fn marker(&self) -> Result<BoundDatabase, Error> {
        self.owner.recheck().map_err(|_| Error::StoreUnavailable)?;
        if !self.owner.writable() {
            return Err(Error::StoreUnavailable);
        }
        let root = self.owner.workspace();
        let marker = career_document_db::open_for_reservation(root, FILE, StoreKind::Materials)
            .map_err(|_| Error::StoreUnavailable)?
            .ok_or(Error::StoreUnavailable)?;
        if !original_handle(&marker.db) || !storage_schema::recognize(&marker.db)?.has_cv_drafts() {
            return Err(Error::StoreUnavailable);
        }
        marker.recheck().map_err(|_| Error::StoreUnavailable)?;
        Ok(marker)
    }

    fn exclusive(
        &self,
        original: &Original,
        db: &Connection,
        named: &StoreFile,
    ) -> Result<(), Unconfirmed> {
        original.binding(self.owner, named)?;
        require(
            self.owner.writable()
                && !db.is_autocommit()
                && original_handle(db)
                && reserved_byte_held(original.current.1),
        )
    }

    pub(super) fn reserve(
        &mut self,
        db: &Connection,
        named: &StoreFile,
        input: &ExportInput,
        stored: &Stored,
    ) -> Result<(), Unconfirmed> {
        self.point(Milestone::BeforeClaim);
        let original = Original::open(self.owner)?;
        self.exclusive(&original, db, named)?;
        require(
            self.reserved.is_none()
                && !stored.save_attempted
                && !has_exact_file_claim(db, input.draft_id, &input.revision)
                    .map_err(|_| Unconfirmed)?,
        )?;
        let claim = ClaimBinding::new(input, stored)?;
        let mut ledger = ExportLedger::open(self.owner, &original.object)?;
        ledger.reserve(self.owner, &claim)?;
        self.exclusive(&original, db, named)?;
        self.reserved = Some((original, ledger, claim));
        self.point(Milestone::ReservedClaim);
        Ok(())
    }

    pub(super) fn pending(
        &self,
        db: &Connection,
        named: &StoreFile,
        input: &ExportInput,
    ) -> Result<(), Unconfirmed> {
        let (original, _, expected) = self.reserved.as_ref().ok_or(Unconfirmed)?;
        self.exclusive(original, db, named)?;
        require(ClaimBinding::from_claim(db, input)? == *expected)?;
        self.point(Milestone::PendingCommit);
        self.exclusive(original, db, named)
    }

    pub(super) fn committed(
        &mut self,
        mut marker: BoundDatabase,
        input: &ExportInput,
    ) -> Result<(), Unconfirmed> {
        self.point(Milestone::Committed);
        let (original, ledger, expected) = self.reserved.as_mut().ok_or(Unconfirmed)?;
        let owner = self.owner;
        original.binding(owner, &marker.witness)?;
        require(marker.db.is_autocommit() && original_handle(&marker.db))?;
        let tx = marker.db.transaction().map_err(|_| Unconfirmed)?;
        require(ClaimBinding::from_claim(&tx, input)? == *expected && original_handle(&tx))?;
        original.binding(owner, &marker.witness)?;
        tx.commit().map_err(|_| Unconfirmed)?;
        marker.recheck().map_err(|_| Unconfirmed)?;
        marker.db.close().map_err(|_| Unconfirmed)?;
        original.settled(owner)?;
        ledger.claimed(owner, expected)?;
        self.claimed = true;
        self.point(Milestone::Claimed);
        Ok(())
    }

    pub(super) fn imported(&mut self) {
        self.imported = self.claimed;
        self.point(Milestone::Imported);
    }

    fn finish(&mut self, receipt: &ExportReceipt) -> Result<(), Unconfirmed> {
        let entry = SavedCvEntry::Receipt(receipt);
        if self.imported {
            let (original, ledger, expected) = self.reserved.as_mut().ok_or(Unconfirmed)?;
            let (claim, file, _, _) = resolve(self.owner, original, entry)?;
            require(claim == *expected)?;
            ledger.complete(self.owner, &claim, &file)?;
            self.point(Milestone::Completed);
        }
        // A replay, a losing contender or a recovered receipt can only read.
        // None of them can publish a missing step.
        verify(self.owner, entry).map(|_| ())
    }
}

type SaveResult = (Result<ExportReceipt, Error>, Result<(), Unconfirmed>);

#[cfg(test)]
pub(super) fn save(
    owner: &MaterialsOwner<'_>,
    reviews: &Reviews,
    input: ExportInput,
) -> SaveResult {
    save_observed(owner, reviews, input, &|_| {})
}

#[cfg(test)]
pub(super) fn save_observed(
    owner: &MaterialsOwner<'_>,
    reviews: &Reviews,
    input: ExportInput,
    observe: &dyn Fn(Milestone),
) -> SaveResult {
    save_inner(owner, reviews, input, observe)
}

pub(super) fn save_published(
    owner: &MaterialsOwner<'_>,
    reviews: &Reviews,
    input: ExportInput,
) -> Result<ExportReceipt, Error> {
    save_inner(
        owner,
        reviews,
        input,
        #[cfg(test)]
        &|_| {},
    )
    .0
}

fn save_inner(
    owner: &MaterialsOwner<'_>,
    reviews: &Reviews,
    input: ExportInput,
    #[cfg(test)] observe: &dyn Fn(Milestone),
) -> SaveResult {
    if owner.recheck().is_err() {
        return (Err(Error::StoreUnavailable), Err(Unconfirmed));
    }
    let mut trace = WinningSave {
        owner,
        #[cfg(test)]
        observe,
        reserved: None,
        claimed: false,
        imported: false,
    };
    let receipt = save_with_claim(
        reviews,
        owner.workspace(),
        input,
        crate::campaign::now,
        Some(&mut trace),
    );
    let proof = receipt
        .as_ref()
        .map_err(|_| Unconfirmed)
        .and_then(|saved| trace.finish(saved));
    (receipt, proof)
}
