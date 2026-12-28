//! Independent native reservation authority for one positively provisioned profile generation.
use super::contract::*;
#[cfg(all(test, target_os = "linux"))]
use crate::campaign_materials::historical_inspection::OriginalMaterials;
use crate::store_file::Witness;
#[cfg(test)]
use crate::{
    campaign_materials::{
        draft_order::{SavedCvEntry, read_historical_saved_cv},
        historical_inspection::LegacySaveProof,
    },
    career_document_db::{self, BoundDatabase, StoreKind},
    store_file::{ProfileLifecycle, StoreFile},
};
#[cfg(test)]
use rusqlite::TransactionBehavior;
use rusqlite::{Connection, OptionalExtension};
#[cfg(any(test, target_os = "linux"))]
use rusqlite::{Transaction, params};
use serde::{Deserialize, Serialize};
#[cfg(all(test, unix))]
use std::sync::Arc;
#[cfg(test)]
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    sync::Weak,
};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod bound_reservation_actor;

const LEAF: &str = "saved-cv-inspection-custody.sqlite3";
const PROVISION: &str = "saved-cv-inspection-provision.json";
const APPLICATION: i64 = 0x4b434943;
const VERSION: i64 = 1;
const MAX_RECORD_BYTES: usize = 8 * 1024;
const MAX_RESERVATIONS: i64 = 4096;
const PROFILE_SCHEMA: &str = "CREATE TABLE inspection_profile(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,reservations INTEGER NOT NULL CHECK(reservations>=0),first_operation TEXT) STRICT";
const RESERVATION_SCHEMA: &str = "CREATE TABLE inspection_reservations(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,attempt TEXT NOT NULL UNIQUE,payload TEXT NOT NULL,digest TEXT NOT NULL,phase INTEGER NOT NULL CHECK(phase IN (0,1,2))) STRICT";
const BINDING_INDEX: &str =
    "CREATE INDEX inspection_reservations_by_file ON inspection_reservations(file_version,ordinal)";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CustodyUnavailable;
type Result<T> = std::result::Result<T, CustodyUnavailable>;

trait Checked<T> {
    fn checked(self) -> Result<T>;
}

impl<T, E> Checked<T> for std::result::Result<T, E> {
    fn checked(self) -> Result<T> {
        self.map_err(|_| CustodyUnavailable)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProvisionRecord {
    version: i64,
    generation: Uuid,
    ledger: Witness,
    provision: Witness,
}

/// The profile owner must retain this generation independently for cold recovery.
/// Opening an existing app directory or an absent custody leaf supplies no provisioning authority.
#[cfg_attr(test, derive(Clone))]
pub(crate) struct InspectionProfile {
    root: PathBuf,
    record: ProvisionRecord,
}

impl InspectionProfile {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

/// A held physical-profile gate acquired with independent writer authority.
#[cfg(test)]
pub(crate) struct FirstInspectionGuard(ProfileLifecycle);

/// Independent evidence that all possible Materials upgrades for this physical
/// profile and generation participate in the ordering protocol. Registration
/// alone cannot provide this evidence. Production has no issuer yet.
#[cfg(all(test, unix))]
pub(crate) struct FirstInspectionAuthority {
    profile: ProvisionRecord,
}

#[cfg(all(test, unix))]
impl FirstInspectionAuthority {
    #[cfg(test)]
    pub(crate) fn for_controlled_writers(profile: &InspectionProfile) -> Self {
        Self {
            profile: profile.record.clone(),
        }
    }

    pub(crate) fn enter(&self, profile: &InspectionProfile) -> Result<Arc<FirstInspectionGuard>> {
        if self.profile != profile.record {
            return Err(CustodyUnavailable);
        }
        let order = ProfileLifecycle::for_inspection(profile.root()).checked()?;
        order.recheck(self.profile.ledger.0).checked()?;
        Ok(Arc::new(FirstInspectionGuard(order)))
    }
}

#[cfg(test)]
impl InspectionProfile {
    /// A native provisioning boundary for a genuinely new directory. No existing directory,
    /// including an empty one or an interrupted earlier provision, can use this entry again.
    pub(crate) fn provision_new(root: &Path) -> Result<Self> {
        let parent = root
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or(CustodyUnavailable)?;
        let directory = fs::DirBuilder::new();
        #[cfg(unix)]
        let directory = {
            use std::os::unix::fs::DirBuilderExt;
            let mut directory = directory;
            directory.mode(0o700);
            directory
        };
        directory.create(root).checked()?;
        sync_directory(parent)?;
        Self::initialize_new_root(root)
    }

    fn initialize_new_root(root: &Path) -> Result<Self> {
        let mut manifest = new_private_file(&root.join(PROVISION))?;
        let provision = StoreFile::bind(root, PROVISION, true).checked()?;
        if !provision.matches_handle(&manifest).checked()? {
            return Err(CustodyUnavailable);
        }
        // Make the begun provision durable before changing the independent ledger.
        manifest.sync_all().checked()?;
        sync_directory(root)?;
        new_private_file(&root.join(LEAF))?;
        let mut bound = career_document_db::open(root, LEAF, true, StoreKind::InspectionCustody)
            .checked()?
            .ok_or(CustodyUnavailable)?;
        let expected = ProvisionRecord {
            version: VERSION,
            generation: Uuid::new_v4(),
            ledger: bound.witness.witness().checked()?,
            provision: provision.witness().checked()?,
        };
        if expected.ledger.0 != expected.provision.0 {
            return Err(CustodyUnavailable);
        }
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .checked()?;
        for schema in [PROFILE_SCHEMA, RESERVATION_SCHEMA, BINDING_INDEX] {
            tx.execute(schema, []).checked()?;
        }
        tx.pragma_update(None, "application_id", APPLICATION)
            .checked()?;
        tx.pragma_update(None, "user_version", VERSION).checked()?;
        tx.execute(
            "INSERT INTO inspection_profile VALUES(1,?1,0,NULL)",
            [expected.generation.to_string()],
        )
        .checked()?;
        verify_schema(&tx)?;
        tx.commit().checked()?;
        bound.recheck().checked()?;
        drop(bound);
        sync_directory(root)?;
        manifest
            .write_all(&serde_json::to_vec(&expected).checked()?)
            .checked()?;
        manifest.sync_all().checked()?;
        provision.recheck().checked()?;
        sync_directory(root)?;
        Self::open_provisioned(root, expected.generation)
    }

    /// The caller obtains the expected generation from trusted native ownership, never from a
    /// renderer or solely from the profile's own marker. There is deliberately no restore API.
    pub(crate) fn open_provisioned(root: &Path, expected_generation: Uuid) -> Result<Self> {
        let (bytes, identity) = read_private(root, PROVISION, 1024)?;
        let record: ProvisionRecord = serde_json::from_slice(&bytes).checked()?;
        if record.version != VERSION
            || record.generation != expected_generation
            || !v4(record.generation)
            || record.provision != identity
            || record.ledger.0 != identity.0
        {
            return Err(CustodyUnavailable);
        }
        let profile = Self {
            root: root.to_owned(),
            record,
        };
        profile.read(|_, _| Ok(()))?;
        Ok(profile)
    }

    pub(crate) fn generation(&self) -> Uuid {
        self.record.generation
    }

    pub(crate) fn prepare_saved_draft(
        &self,
        entry: SavedCvEntry<'_>,
    ) -> Result<(VerifiedSavedVersion, NativeInspectionCustody)> {
        let saved = read_historical_saved_cv(&self.root, entry)
            .checked()?
            .version;
        let supplier = self.supplier(&saved, None);
        Ok((saved, supplier))
    }

    #[cfg(unix)]
    pub(crate) fn for_still_v1_save(
        &self,
        verified: &VerifiedSavedVersion,
        proof: LegacySaveProof,
        order: &Arc<FirstInspectionGuard>,
        #[cfg(target_os = "linux")] original: &Arc<OriginalMaterials>,
    ) -> Result<NativeInspectionCustody> {
        order.0.recheck(self.record.ledger.0).checked()?;
        let mut supplier = self.legacy_supplier(verified, proof)?;
        supplier.fresh_order = Arc::downgrade(order);
        #[cfg(target_os = "linux")]
        {
            supplier.original = Arc::downgrade(original);
        }
        Ok(supplier)
    }

    fn legacy_supplier(
        &self,
        verified: &VerifiedSavedVersion,
        proof: LegacySaveProof,
    ) -> Result<NativeInspectionCustody> {
        if proof.binding() != verified.binding() || proof.materials().0 != self.record.ledger.0 {
            return Err(CustodyUnavailable);
        }
        Ok(self.supplier(verified, Some(proof)))
    }

    pub(crate) fn for_recorded_v1_save(
        &self,
        verified: &VerifiedSavedVersion,
    ) -> Result<NativeInspectionCustody> {
        let proof = self.recorded_legacy(
            verified.binding().file_version_id.as_str(),
            &verified.binding().review,
        )?;
        self.legacy_supplier(verified, proof)
    }

    pub(crate) fn recorded_legacy(
        &self,
        file_version: &str,
        review: &ReviewKey,
    ) -> Result<LegacySaveProof> {
        self.read(|tx, state| {
            let entry = latest_for_file(tx, file_version, &self.record, state)?
                .ok_or(CustodyUnavailable)?;
            let proof = entry.proof.ok_or(CustodyUnavailable)?;
            if &proof.binding().review == review {
                Ok(proof)
            } else {
                Err(CustodyUnavailable)
            }
        })
    }

    fn supplier(
        &self,
        verified: &VerifiedSavedVersion,
        legacy: Option<LegacySaveProof>,
    ) -> NativeInspectionCustody {
        NativeInspectionCustody {
            profile: self.clone(),
            binding: verified.binding().clone(),
            legacy,
            fresh_order: Weak::new(),
            #[cfg(target_os = "linux")]
            original: Weak::new(),
        }
    }

    fn check_provision(&self, bound: &BoundDatabase) -> Result<()> {
        let (bytes, identity) = read_private(&self.root, PROVISION, 1024)?;
        let actual: ProvisionRecord = serde_json::from_slice(&bytes).checked()?;
        if identity != self.record.provision
            || actual != self.record
            || bound.witness.witness().checked()? != self.record.ledger
        {
            return Err(CustodyUnavailable);
        }
        bound.recheck().checked()
    }

    fn connect(&self, write: bool) -> Result<BoundDatabase> {
        let db = if write {
            career_document_db::open_existing_writer(&self.root, LEAF, StoreKind::InspectionCustody)
        } else {
            career_document_db::open(&self.root, LEAF, false, StoreKind::InspectionCustody)
        }
        .checked()?
        .ok_or(CustodyUnavailable)?;
        self.check_connection(db)
    }

    fn check_connection(&self, db: BoundDatabase) -> Result<BoundDatabase> {
        db.db
            .pragma_update(None, "trusted_schema", "OFF")
            .checked()?;
        self.check_provision(&db)?;
        Ok(db)
    }

    fn reservation_connection(&self, legacy_start: bool) -> Result<BoundDatabase> {
        #[cfg(target_os = "linux")]
        if legacy_start {
            let db = career_document_db::open_for_reservation(
                self.root(),
                LEAF,
                StoreKind::InspectionCustody,
            )
            .checked()?
            .ok_or(CustodyUnavailable)?;
            return self.check_connection(db);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = legacy_start;
        self.connect(true)
    }

    fn read<T>(
        &self,
        action: impl FnOnce(&Transaction<'_>, &LedgerState) -> Result<T>,
    ) -> Result<T> {
        let mut bound = self.connect(false)?;
        let tx = bound.db.transaction().checked()?;
        let state = ledger_state(&tx, &self.record)?;
        let result = action(&tx, &state)?;
        tx.commit().checked()?;
        self.check_provision(&bound)?;
        Ok(result)
    }
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct NativeInspectionCustody {
    profile: InspectionProfile,
    binding: SavedBinding,
    legacy: Option<LegacySaveProof>,
    fresh_order: Weak<FirstInspectionGuard>,
    #[cfg(target_os = "linux")]
    original: Weak<OriginalMaterials>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DurableReservation<Legacy> {
    generation: Uuid,
    reservation: AdmissionReservation,
    legacy: Option<Legacy>,
}

struct Entry<Legacy> {
    value: ReservedAdmission,
    proof: Option<Legacy>,
}

#[cfg(test)]
struct LedgerState {
    count: i64,
    store: Option<AdmissionStoreCustody>,
}

#[cfg(test)]
fn verify_schema(db: &Connection) -> Result<()> {
    verify_version_schema(db, VERSION)
}

fn verify_version_schema(db: &Connection, expected_version: i64) -> Result<()> {
    let schemas = [
        ("inspection_profile", PROFILE_SCHEMA),
        ("inspection_reservations", RESERVATION_SCHEMA),
        ("inspection_reservations_by_file", BINDING_INDEX),
    ];
    #[cfg(target_os = "linux")]
    let schemas = match expected_version {
        VERSION => schemas.to_vec(),
        passages::VERSION => schemas.into_iter().chain(passages::SCHEMA).collect(),
        _ => return Err(CustodyUnavailable),
    };
    #[cfg(not(target_os = "linux"))]
    if expected_version != VERSION {
        return Err(CustodyUnavailable);
    }
    let (application, version, objects): (i64, i64, i64) = db.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).checked()?;
    if (application, version, usize::try_from(objects).checked()?)
        != (APPLICATION, expected_version, schemas.len())
    {
        return Err(CustodyUnavailable);
    }
    for (name, expected) in schemas {
        let sql: String = db
            .query_row("SELECT sql FROM sqlite_schema WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .checked()?;
        if sql != expected {
            return Err(CustodyUnavailable);
        }
    }
    Ok(())
}

fn ledger_head(db: &Connection, profile: &ProvisionRecord) -> Result<(i64, Option<String>)> {
    verify_version_schema(db, profile.version)?;
    let (generation, count, first): (String, i64, Option<String>) = db.query_row(
        "SELECT generation,reservations,first_operation FROM inspection_profile WHERE singleton=1",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
    ).checked()?;
    if generation != profile.generation.to_string() || !(0..=MAX_RESERVATIONS).contains(&count) {
        return Err(CustodyUnavailable);
    }
    let (profiles, actual, min, max): (i64, i64, i64, i64) = db.query_row(
        "SELECT (SELECT count(*) FROM inspection_profile),count(*),coalesce(min(ordinal),0),coalesce(max(ordinal),0) FROM inspection_reservations",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
    ).checked()?;
    if (profiles, actual, min, max) != (1, count, i64::from(count > 0), count) {
        return Err(CustodyUnavailable);
    }
    Ok((count, first))
}

#[cfg(test)]
fn ledger_state(db: &Connection, profile: &ProvisionRecord) -> Result<LedgerState> {
    let (count, first) = ledger_head(db, profile)?;
    let store = match (count, first) {
        (0, None) => None,
        (1.., Some(first)) => {
            let entry = read_entry(db, "ordinal=1 AND operation=?1", &first, profile)?
                .ok_or(CustodyUnavailable)?;
            if !entry.value.reservation.first_snapshot {
                return Err(CustodyUnavailable);
            }
            Some(reservation_store(&entry.value.reservation))
        }
        _ => return Err(CustodyUnavailable),
    };
    Ok(LedgerState { count, store })
}

fn read_stored_entry<Legacy: serde::de::DeserializeOwned + Serialize>(
    db: &Connection,
    predicate: &str,
    key: &str,
    profile: &ProvisionRecord,
) -> Result<Option<Entry<Legacy>>> {
    let sql = format!(
        "SELECT operation,file_version,attempt,phase,CASE WHEN length(CAST(payload AS BLOB))<={MAX_RECORD_BYTES} THEN payload END,digest FROM inspection_reservations WHERE {predicate} ORDER BY ordinal DESC LIMIT 1"
    );
    let row: Option<(String, String, String, i64, Option<String>, String)> = db
        .query_row(&sql, [key], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .optional()
        .checked()?;
    let Some((operation, file, attempt, phase, payload, digest)) = row else {
        return Ok(None);
    };
    let payload = payload.ok_or(CustodyUnavailable)?;
    let saved: DurableReservation<Legacy> = serde_json::from_str(&payload).checked()?;
    if serde_json::to_string(&saved).checked()? != payload {
        return Err(CustodyUnavailable);
    }
    let reservation = saved.reservation;
    if saved.generation != profile.generation
        || sha256(payload.as_bytes()) != digest
        || !valid_reservation(&reservation, profile)
        || operation != reservation.request.operation_id
        || file != reservation.request.binding.file_version_id
        || attempt != reservation.attempt_id
    {
        return Err(CustodyUnavailable);
    }
    let phase = match phase {
        0 => ReservationPhase::Unpublished,
        1 => ReservationPhase::PublicationFenced,
        2 => ReservationPhase::SnapshotPublicationClaimed,
        _ => return Err(CustodyUnavailable),
    };
    Ok(Some(Entry {
        value: ReservedAdmission { reservation, phase },
        proof: saved.legacy,
    }))
}

#[cfg(test)]
fn read_entry(
    db: &Connection,
    predicate: &str,
    key: &str,
    profile: &ProvisionRecord,
) -> Result<Option<Entry<LegacySaveProof>>> {
    let entry = read_stored_entry::<LegacySaveProof>(db, predicate, key, profile)?;
    if entry.as_ref().is_some_and(|entry| {
        !proof_matches(
            &entry.value.reservation.request.binding,
            entry.proof.as_ref(),
            profile,
        )
    }) {
        return Err(CustodyUnavailable);
    }
    Ok(entry)
}

#[cfg(test)]
fn reservation_store(reservation: &AdmissionReservation) -> AdmissionStoreCustody {
    AdmissionStoreCustody {
        lock: reservation.lock,
        snapshot_witness: reservation.store_witness,
    }
}

#[cfg(test)]
fn latest_for_file(
    db: &Connection,
    file: &str,
    profile: &ProvisionRecord,
    state: &LedgerState,
) -> Result<Option<Entry<LegacySaveProof>>> {
    let latest = read_entry(db, "file_version=?1", file, profile)?;
    if latest
        .as_ref()
        .is_some_and(|entry| Some(reservation_store(&entry.value.reservation)) != state.store)
    {
        return Err(CustodyUnavailable);
    }
    Ok(latest)
}

fn v4(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn passage_provision(profile: &ProvisionRecord) -> bool {
    #[cfg(target_os = "linux")]
    {
        profile.version == passages::VERSION
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = profile;
        false
    }
}

fn valid_reservation(r: &AdmissionReservation, profile: &ProvisionRecord) -> bool {
    r.request.valid()
        && valid_id(&r.attempt_id)
        && valid_hash(&r.requested_configuration)
        && v4(r.lock.nonce)
        && v4(r.store_witness)
        && (r.passage_commitment.is_none()
            || (passage_provision(profile)
                && r.first_snapshot
                && r.request.intent.predecessor().is_none()))
        && r.lock.file.0 == profile.ledger.0
        && r.request
            .intent
            .predecessor()
            .is_none_or(|id| id != &r.attempt_id && !r.first_snapshot)
}

#[cfg(any(test, target_os = "linux"))]
fn insert_reservation<L: Serialize>(
    tx: &Transaction<'_>,
    profile: &ProvisionRecord,
    count: i64,
    reservation: &AdmissionReservation,
    legacy: Option<L>,
) -> Result<bool> {
    let payload = serde_json::to_string(&DurableReservation {
        generation: profile.generation,
        reservation: reservation.clone(),
        legacy,
    })
    .checked()?;
    if payload.len() > MAX_RECORD_BYTES {
        return Err(CustodyUnavailable);
    }
    tx.execute(
        "INSERT INTO inspection_reservations VALUES(?1,?2,?3,?4,?5,?6,0)",
        params![
            count + 1,
            reservation.request.operation_id,
            reservation.request.binding.file_version_id,
            reservation.attempt_id,
            payload,
            sha256(payload.as_bytes())
        ],
    )
    .checked()?;
    let changed = tx.execute(
        "UPDATE inspection_profile SET reservations=?1,first_operation=coalesce(first_operation,?2) WHERE singleton=1 AND reservations=?3",
        params![count + 1, reservation.request.operation_id, count],
    ).checked()?;
    Ok(changed == 1)
}

#[cfg(test)]
fn proof_matches(
    binding: &SavedBinding,
    proof: Option<&LegacySaveProof>,
    profile: &ProvisionRecord,
) -> bool {
    match (&binding.lineage, proof) {
        (SavedLineage::Draft { .. }, None) => true,
        (
            SavedLineage::Legacy {
                proof: LegacyProof::SavedUnderV1,
            },
            Some(proof),
        ) => proof.binding() == binding && proof.materials().0 == profile.ledger.0,
        _ => false,
    }
}

#[cfg(test)]
fn new_private_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).checked()
}

#[cfg(test)]
fn read_private(root: &Path, leaf: &str, max: u64) -> Result<(Vec<u8>, Witness)> {
    let owner = StoreFile::bind(root, leaf, true).checked()?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(root.join(leaf)).checked()?;
    if !owner.matches_handle(&file).checked()? {
        return Err(CustodyUnavailable);
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).checked()?;
    if bytes.len() as u64 > max {
        return Err(CustodyUnavailable);
    }
    Ok((bytes, owner.witness().checked()?))
}

#[cfg(test)]
fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .checked()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn leaf_absent(root: &Path, leaf: &str) -> bool {
    std::fs::symlink_metadata(root.join(leaf)).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

#[cfg(test)]
impl NativeInspectionCustody {
    fn commit_reservation(
        &self,
        reservation: &AdmissionReservation,
        order: Option<&FirstInspectionGuard>,
        original_intact: &dyn Fn() -> bool,
    ) -> ReservationResult {
        use ReservationResult::*;
        let Ok(mut bound) = self.profile.reservation_connection(order.is_some()) else {
            return Refused;
        };
        let Ok(tx) = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
        else {
            #[cfg(all(test, target_os = "linux"))]
            crate::career_document_db::tests::reservation_probe::observed(
                "custody transaction refused",
            );
            return Refused;
        };
        if self.reserve_record(&tx, reservation) != Ok(true) {
            return Refused;
        }
        #[cfg(all(test, target_os = "linux"))]
        crate::campaign_materials::draft_order::tests::pause_at(
            self.profile.root(),
            "before-original-provider-commit",
        );
        if !self.current_lock(reservation.lock)
            || order.is_some_and(|guard| guard.0.recheck(self.profile.record.ledger.0).is_err())
            || career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf).is_err()
        {
            return Refused;
        }
        // The original stays in its existing transaction. No new source lookup here.
        if !original_intact() {
            return Uncertain;
        }
        if tx.commit().is_err() {
            return Uncertain;
        }
        #[cfg(all(test, target_os = "linux"))]
        crate::campaign_materials::draft_order::tests::pause_at(
            self.profile.root(),
            "after-original-provider-commit",
        );
        if self.profile.check_provision(&bound).is_err()
            || !self.current_lock(reservation.lock)
            || order.is_some_and(|guard| guard.0.recheck(self.profile.record.ledger.0).is_err())
        {
            Uncertain
        } else {
            Confirmed
        }
    }

    fn current_lock(&self, witness: AdmissionLockWitness) -> bool {
        read_private(&self.profile.root, INSPECTION_LOCK_FILE, 16).is_ok_and(|(bytes, identity)| {
            identity == witness.file && bytes == witness.nonce.as_bytes()
        })
    }

    fn empty_snapshot(&self) -> bool {
        leaf_absent(&self.profile.root, INSPECTION_SNAPSHOT_FILE)
            && leaf_absent(&self.profile.root, INSPECTION_SNAPSHOT_WITNESS_FILE)
    }

    fn snapshot_witness_matches(&self, store: AdmissionStoreCustody) -> bool {
        read_private(&self.profile.root, INSPECTION_SNAPSHOT_WITNESS_FILE, 16).is_ok_and(
            |(bytes, identity)| {
                identity.0 == store.lock.file.0 && bytes == store.snapshot_witness.as_bytes()
            },
        )
    }

    fn existing_snapshot(&self, store: AdmissionStoreCustody) -> bool {
        self.current_lock(store.lock)
            && self.snapshot_witness_matches(store)
            && StoreFile::bind(&self.profile.root, INSPECTION_SNAPSHOT_FILE, true)
                .and_then(|file| file.witness())
                .is_ok_and(|identity| identity.0 == store.lock.file.0)
    }

    fn reserve_record(&self, tx: &Transaction<'_>, r: &AdmissionReservation) -> Result<bool> {
        let state = ledger_state(tx, &self.profile.record)?;
        let store = reservation_store(r);
        let first = state.store.is_none();
        if r.first_snapshot != first
            || state.count >= MAX_RESERVATIONS
            || !self.current_lock(r.lock)
        {
            return Ok(false);
        }
        if first {
            if !self.empty_snapshot() {
                return Ok(false);
            }
        } else if state.store != Some(store) || !self.existing_snapshot(store) {
            return Ok(false);
        }
        let used: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM inspection_reservations WHERE operation=?1 OR attempt=?2)",
            params![r.request.operation_id, r.attempt_id], |row| row.get(0),
        ).checked()?;
        if used {
            return Ok(false);
        }
        let latest = latest_for_file(
            tx,
            &self.binding.file_version_id,
            &self.profile.record,
            &state,
        )?;
        let eligible = match (r.request.intent.predecessor(), latest) {
            (None, None) => true,
            (Some(predecessor), Some(entry)) => {
                entry.value.phase == ReservationPhase::SnapshotPublicationClaimed
                    && &entry.value.reservation.attempt_id == predecessor
                    && entry.value.reservation.request.binding == self.binding
                    && entry.proof == self.legacy
            }
            _ => false,
        };
        if !eligible {
            return Ok(false);
        }
        insert_reservation(
            tx,
            &self.profile.record,
            state.count,
            r,
            self.legacy.clone(),
        )
    }

    fn advance(&self, r: &AdmissionReservation, old: ReservationPhase) -> Result<bool> {
        if r.request.binding != self.binding
            || !self.current_lock(r.lock)
            || r.passage_commitment.is_some()
        {
            return Ok(false);
        }
        let mut bound = self.profile.connect(true)?;
        let tx = bound
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .checked()?;
        let state = ledger_state(&tx, &self.profile.record)?;
        let Some(latest) = latest_for_file(
            &tx,
            &self.binding.file_version_id,
            &self.profile.record,
            &state,
        )?
        else {
            return Ok(false);
        };
        if latest.value.reservation != *r
            || latest.value.phase != old
            || latest.proof != self.legacy
        {
            return Ok(false);
        }
        let store = reservation_store(r);
        let phase = match old {
            ReservationPhase::Unpublished
                if (r.first_snapshot && self.empty_snapshot())
                    || (!r.first_snapshot && self.existing_snapshot(store)) =>
            {
                0
            }
            ReservationPhase::PublicationFenced if self.snapshot_witness_matches(store) => 1,
            _ => return Ok(false),
        };
        let changed = tx
            .execute(
                "UPDATE inspection_reservations SET phase=?1 WHERE operation=?2 AND phase=?3",
                params![phase + 1, r.request.operation_id, phase],
            )
            .checked()?;
        if changed != 1 || !self.current_lock(r.lock) {
            return Ok(false);
        }
        career_document_db::check_binding(&bound.witness, &bound.root, bound.leaf).checked()?;
        tx.commit().checked()?;
        self.profile.check_provision(&bound)?;
        Ok(self.current_lock(r.lock))
    }
}

#[cfg(test)]
impl AdmissionProvenance for NativeInspectionCustody {
    fn history(&self, binding: &SavedBinding) -> AdmissionHistory {
        if binding != &self.binding {
            return AdmissionHistory::Unavailable;
        }
        self.profile
            .read(|db, state| {
                let entry =
                    latest_for_file(db, &binding.file_version_id, &self.profile.record, state)?;
                Ok(match (entry, state.store) {
                    (Some(entry), _)
                        if &entry.value.reservation.request.binding == binding
                            && entry.proof == self.legacy =>
                    {
                        AdmissionHistory::Established
                    }
                    (None, _)
                        if self.legacy.is_some()
                            && self.fresh_order.upgrade().is_none_or(|guard| {
                                guard.0.recheck(self.profile.record.ledger.0).is_err()
                            }) =>
                    {
                        AdmissionHistory::Unavailable
                    }
                    (None, Some(store)) if self.existing_snapshot(store) => {
                        AdmissionHistory::VerifiedUnusedBinding
                    }
                    (None, None) if self.empty_snapshot() => AdmissionHistory::VerifiedUnusedStore,
                    _ => AdmissionHistory::Unavailable,
                })
            })
            .unwrap_or(AdmissionHistory::Unavailable)
    }

    fn custody(&self, binding: &SavedBinding, operation: Option<&str>) -> Option<AdmissionCustody> {
        if binding != &self.binding || operation.is_some_and(|id| !valid_id(id)) {
            return None;
        }
        self.profile
            .read(|db, state| {
                let operation = match operation {
                    Some(id) => read_entry(db, "operation=?1", id, &self.profile.record)?,
                    None => None,
                };
                let latest =
                    latest_for_file(db, &binding.file_version_id, &self.profile.record, state)?;
                if operation.as_ref().is_some_and(|entry| {
                    entry.value.reservation.passage_commitment.is_some()
                        || Some(reservation_store(&entry.value.reservation)) != state.store
                }) || latest.as_ref().is_some_and(|entry| {
                    entry.value.reservation.passage_commitment.is_some()
                        || &entry.value.reservation.request.binding != binding
                        || entry.proof != self.legacy
                }) {
                    return Err(CustodyUnavailable);
                }
                Ok(AdmissionCustody {
                    store: state.store,
                    operation: operation.map(|entry| entry.value),
                    latest_for_binding: latest.map(|entry| entry.value),
                })
            })
            .ok()
    }

    fn reserve(&self, reservation: &AdmissionReservation) -> ReservationResult {
        use ReservationResult::*;
        if reservation.request.binding != self.binding
            || reservation.passage_commitment.is_some()
            || !valid_reservation(reservation, &self.profile.record)
            || !proof_matches(&self.binding, self.legacy.as_ref(), &self.profile.record)
        {
            return Refused;
        }
        // Recorded legacy evidence can resume an established inspection. Only a
        // live ordering guard can authorize its first durable provider record.
        let order = if self.legacy.is_some() && reservation.request.intent.predecessor().is_none() {
            let Some(order) = self.fresh_order.upgrade() else {
                return Refused;
            };
            if order.0.recheck(self.profile.record.ledger.0).is_err() {
                return Refused;
            }
            Some(order)
        } else {
            None
        };
        #[cfg(target_os = "linux")]
        if let (Some(guard), Some(proof)) = (order.as_deref(), self.legacy.as_ref()) {
            let Some(original) = self.original.upgrade() else {
                return Refused;
            };
            let result = original.reserve(self.profile.root(), proof, |intact| {
                self.commit_reservation(reservation, Some(guard), intact)
            });
            #[cfg(test)]
            crate::campaign_materials::draft_order::tests::pause_at(
                self.profile.root(),
                "before-original-publication",
            );
            return result;
        }
        self.commit_reservation(reservation, order.as_deref(), &|| true)
    }

    fn fence_publication(&self, reservation: &AdmissionReservation) -> bool {
        self.advance(reservation, ReservationPhase::Unpublished) == Ok(true)
    }

    fn claim_snapshot_publication(&self, reservation: &AdmissionReservation) -> bool {
        self.advance(reservation, ReservationPhase::PublicationFenced) == Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verified(file: &str, lineage: SavedLineage) -> VerifiedSavedVersion {
        let bytes = b"synthetic custody bytes";
        let review = ReviewKey {
            operation_id: "review".into(),
            review_digest: "a".repeat(64),
        };
        let binding = SavedBinding {
            opportunity: Opportunity {
                goal_id: "goal".into(),
                context: OpportunityContext::Panta {
                    panta_context_id: "context".into(),
                },
                assessment_id: "assessment".into(),
                vacancy_id: "vacancy".into(),
                posting_index: Some(0),
                selection_revision: "b".repeat(64),
                observation: OfficialObservation {
                    authority: "synthetic".into(),
                    tenant: "example".into(),
                    posting_id: "posting".into(),
                    verification_id: "publication".into(),
                    response_sha256: "c".repeat(64),
                    content_sha256: "d".repeat(64),
                    text_sha256: "e".repeat(64),
                },
            },
            review: review.clone(),
            generated_origin: review,
            file_version_id: file.into(),
            filename: "CV variant.docx".into(),
            format: FileFormat::Docx,
            interpretation: FileInterpretation::Document,
            byte_length: bytes.len() as u64,
            content_digest: sha256(bytes),
            lineage,
        };
        VerifiedSavedVersion::from_custody(binding, bytes, bytes).unwrap()
    }

    fn draft(file: &str) -> VerifiedSavedVersion {
        let review = ReviewKey {
            operation_id: "review".into(),
            review_digest: "a".repeat(64),
        };
        verified(
            file,
            SavedLineage::Draft {
                claim_id: "claim".into(),
                draft_id: "draft".into(),
                root: review.clone(),
                revision_id: "root-revision".into(),
                parent_revision_id: None,
                exported_review: review,
            },
        )
    }

    fn lock(root: &Path) -> (InspectionFileLock, AdmissionLockWitness) {
        let file = new_private_file(&root.join(INSPECTION_LOCK_FILE)).unwrap();
        let mut file = InspectionFileLock::acquire(file, false).unwrap();
        let nonce = Uuid::new_v4();
        file.initialize(nonce.as_bytes()).unwrap();
        let file_id = StoreFile::bind(root, INSPECTION_LOCK_FILE, true)
            .unwrap()
            .witness()
            .unwrap();
        (
            file,
            AdmissionLockWitness {
                file: file_id,
                nonce,
            },
        )
    }

    fn reserve_for(
        saved: &VerifiedSavedVersion,
        id: &str,
        lock: AdmissionLockWitness,
        witness: Uuid,
    ) -> AdmissionReservation {
        AdmissionReservation {
            request: AdmissionRequest {
                operation_id: id.into(),
                binding: saved.binding().clone(),
                intent: AdmissionIntent::Start {},
            },
            attempt_id: format!("{id}-attempt"),
            requested_configuration: "f".repeat(64),
            store_witness: witness,
            first_snapshot: true,
            passage_commitment: None,
            lock,
        }
    }

    fn first_publication_ledger() -> (
        tempfile::TempDir,
        Connection,
        ProvisionRecord,
        AdmissionReservation,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("custody");
        let profile = InspectionProfile::provision_new(&root).unwrap().record;
        let (_held, lock) = lock(&root);
        let mut reservation = reserve_for(&draft("original"), "first-start", lock, Uuid::new_v4());
        reservation.passage_commitment = PassageCommitment::new(Uuid::new_v4(), 2, "f".repeat(64));
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(&format!("{PROFILE_SCHEMA};{RESERVATION_SCHEMA};"))
            .unwrap();
        db.execute(
            "INSERT INTO inspection_profile VALUES(1,?1,0,NULL)",
            [profile.generation.to_string()],
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        assert!(insert_reservation(&tx, &profile, 0, &reservation, None::<()>).unwrap());
        tx.commit().unwrap();
        (temp, db, profile, reservation)
    }

    fn publication_row(db: &Connection) -> (i64, String, String) {
        db.query_row(
            "SELECT phase,payload,digest FROM inspection_reservations WHERE ordinal=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn first_publication_phases_compare_the_exact_original_row_and_advance_once() {
        use super::bound_publication::advance;

        let (_temp, mut db, profile, original) = first_publication_ledger();
        let mut crossed = original.clone();
        crossed.request.binding.file_version_id = "same-bytes-other-version".into();
        let mut other_lock = original.clone();
        other_lock.lock.nonce = Uuid::new_v4();
        let mut stale_confirmation = original.clone();
        stale_confirmation.passage_commitment =
            PassageCommitment::new(Uuid::new_v4(), 2, "f".repeat(64));
        let mut other_attempt = original.clone();
        other_attempt.attempt_id = "another-attempt".into();
        let mut wrong_configuration = original.clone();
        wrong_configuration.requested_configuration = "a".repeat(64);
        let mut legacy = original.clone();
        legacy.passage_commitment = None;
        for (old, next) in [
            (
                ReservationPhase::Unpublished,
                ReservationPhase::PublicationFenced,
            ),
            (
                ReservationPhase::PublicationFenced,
                ReservationPhase::SnapshotPublicationClaimed,
            ),
        ] {
            let before = publication_row(&db);
            let tx = db.transaction().unwrap();
            for wrong in [
                &crossed,
                &other_lock,
                &stale_confirmation,
                &other_attempt,
                &wrong_configuration,
                &legacy,
            ] {
                assert!(advance(&tx, profile.generation, wrong, old).is_err());
                assert_eq!(publication_row(&tx), before);
            }
            assert!(advance(&tx, Uuid::new_v4(), &original, old).is_err());
            tx.execute(
                "UPDATE inspection_profile SET first_operation='other-start'",
                [],
            )
            .unwrap();
            assert!(advance(&tx, profile.generation, &original, old).is_err());
            tx.execute(
                "UPDATE inspection_profile SET first_operation=?1",
                [&original.request.operation_id],
            )
            .unwrap();
            tx.execute(
                "UPDATE inspection_reservations SET digest=?1 WHERE ordinal=1",
                ["b".repeat(64)],
            )
            .unwrap();
            assert!(advance(&tx, profile.generation, &original, old).is_err());
            tx.execute(
                "UPDATE inspection_reservations SET digest=?1 WHERE ordinal=1",
                [&before.2],
            )
            .unwrap();
            assert!(advance(&tx, profile.generation, &original, next).is_err());
            advance(&tx, profile.generation, &original, old).unwrap();
            assert!(advance(&tx, profile.generation, &original, old).is_err());
            tx.commit().unwrap();
            let after = publication_row(&db);
            assert_eq!(after, (before.0 + 1, before.1, before.2));
        }
    }

    #[test]
    fn first_publication_completion_is_separate_canonical_and_cannot_replace_the_claim() {
        use super::bound_publication::{
            Completion, advance, complete, read_completion, recorded_reservation,
        };

        let (_temp, mut db, profile, original) = first_publication_ledger();
        let proof = Completion {
            witness: 11u64,
            snapshot: 12u64,
            reservation_digest: sha256(&serde_json::to_vec(&original).unwrap()),
            snapshot_digest: "d".repeat(64),
        };
        let tx = db.transaction().unwrap();
        assert!(complete(&tx, profile.generation, &original, &proof).is_err());
        advance(
            &tx,
            profile.generation,
            &original,
            ReservationPhase::Unpublished,
        )
        .unwrap();
        assert!(complete(&tx, profile.generation, &original, &proof).is_err());
        advance(
            &tx,
            profile.generation,
            &original,
            ReservationPhase::PublicationFenced,
        )
        .unwrap();
        assert!(
            read_completion::<u64>(&tx, profile.generation, &original)
                .unwrap()
                .is_none()
        );
        let claimed = publication_row(&tx);
        let operation = &original.request.operation_id;
        assert!(recorded_reservation(&tx, operation).is_err());
        let crossed = Completion {
            reservation_digest: "a".repeat(64),
            ..proof.clone()
        };
        let malformed = Completion {
            snapshot_digest: "not-a-digest".into(),
            ..proof.clone()
        };
        let repeated = Completion {
            snapshot: proof.witness,
            ..proof.clone()
        };
        for wrong in [&crossed, &malformed, &repeated] {
            assert!(complete(&tx, profile.generation, &original, wrong).is_err());
            assert_eq!(publication_row(&tx), claimed);
        }
        complete(&tx, profile.generation, &original, &proof).unwrap();
        let completed = publication_row(&tx);
        assert!(complete(&tx, profile.generation, &original, &proof).is_err());
        assert_eq!(publication_row(&tx), completed);
        tx.commit().unwrap();

        assert_eq!(completed.0, claimed.0);
        assert_eq!(completed.2, sha256(completed.1.as_bytes()));
        let mut expected: serde_json::Value = serde_json::from_str(&claimed.1).unwrap();
        assert!(expected.get("publicationCompletion").is_none());
        expected["publicationCompletion"] = serde_json::to_value(&proof).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&completed.1).unwrap(),
            expected
        );
        assert_eq!(
            read_completion(&db, profile.generation, &original).unwrap(),
            Some(proof)
        );
        assert_eq!(recorded_reservation(&db, operation).unwrap(), original);
        assert!(recorded_reservation(&db, "another-operation").is_err());
        assert!(
            read_entry(
                &db,
                "ordinal=1 AND operation=?1",
                &original.request.operation_id,
                &profile
            )
            .is_err()
        );
        #[cfg(target_os = "linux")]
        {
            let profile = ProvisionRecord {
                version: passages::VERSION,
                ..profile.clone()
            };
            assert!(
                read_stored_entry::<()>(
                    &db,
                    "ordinal=1 AND operation=?1",
                    &original.request.operation_id,
                    &profile
                )
                .is_err()
            );
        }
        for corrupt in [
            format!(
                "{},\"publicationCompletion\":null}}",
                claimed.1.strip_suffix('}').unwrap()
            ),
            completed.1.replace(&"d".repeat(64), "bad"),
            completed.1.replace(
                &sha256(&serde_json::to_vec(&original).unwrap()),
                &"a".repeat(64),
            ),
        ] {
            db.execute(
                "UPDATE inspection_reservations SET payload=?1,digest=?2",
                params![corrupt, sha256(corrupt.as_bytes())],
            )
            .unwrap();
            assert!(read_completion::<u64>(&db, profile.generation, &original).is_err());
        }
    }

    #[test]
    fn cold_claim_keeps_the_exact_completed_reservation_without_a_new_attempt() {
        use super::bound_publication::{Completion, advance, complete, recorded_reservation};

        let (_temp, mut db, profile, original) = first_publication_ledger();
        let proof = Completion {
            witness: 11u64,
            snapshot: 12u64,
            reservation_digest: sha256(&serde_json::to_vec(&original).unwrap()),
            snapshot_digest: "d".repeat(64),
        };
        let tx = db.transaction().unwrap();
        advance(
            &tx,
            profile.generation,
            &original,
            ReservationPhase::Unpublished,
        )
        .unwrap();
        advance(
            &tx,
            profile.generation,
            &original,
            ReservationPhase::PublicationFenced,
        )
        .unwrap();
        complete(&tx, profile.generation, &original, &proof).unwrap();
        tx.commit().unwrap();
        let (phase, completed, digest) = publication_row(&db);
        let id = Uuid::new_v4();
        let claimed = format!(
            r#"{},"launchClaim":{{"id":"{id}","completionDigest":"{digest}","configuration":"{}","witness":13}}}}"#,
            completed.strip_suffix('}').unwrap(),
            original.requested_configuration,
        );
        let install = |payload: &str| {
            assert_eq!(
                db.execute(
                    "UPDATE inspection_reservations SET payload=?1,digest=?2 WHERE ordinal=1",
                    params![payload, sha256(payload.as_bytes())],
                )
                .unwrap(),
                1
            );
        };
        install(&claimed);
        let operation = &original.request.operation_id;
        assert_eq!(recorded_reservation(&db, operation).unwrap(), original);
        assert_eq!(
            publication_row(&db),
            (phase, claimed.clone(), sha256(claimed.as_bytes()))
        );
        assert!(recorded_reservation(&db, "another-operation").is_err());
        for malformed in [
            claimed.replace(&digest, &"a".repeat(64)),
            claimed.replace(&original.requested_configuration, &"e".repeat(64)),
            claimed.replace(r#""witness":13"#, r#""witness":11"#),
            claimed.replace(&id.to_string(), &Uuid::nil().to_string()),
        ] {
            install(&malformed);
            assert!(recorded_reservation(&db, operation).is_err());
        }
    }

    #[test]
    fn word_launch_cas_consumes_only_the_original_completed_phase_two_payload() {
        use super::bound_publication::{
            Completion, advance, claim_launch, complete, completion_digest, launch_claim,
            read_publication,
        };

        let (_temp, mut db, profile, reservation) = first_publication_ledger();
        let generation = profile.generation;
        let completion = Completion {
            witness: 21u64,
            snapshot: 22u64,
            reservation_digest: sha256(&serde_json::to_vec(&reservation).unwrap()),
            snapshot_digest: "d".repeat(64),
        };
        let tx = db.transaction().unwrap();
        advance(&tx, generation, &reservation, ReservationPhase::Unpublished).unwrap();
        advance(
            &tx,
            generation,
            &reservation,
            ReservationPhase::PublicationFenced,
        )
        .unwrap();
        let claim =
            launch_claim(generation, &reservation, &completion, (Uuid::new_v4(), 23)).unwrap();
        assert!(claim_launch(&tx, generation, &reservation, &completion, &claim).is_err());
        complete(&tx, generation, &reservation, &completion).unwrap();
        tx.commit().unwrap();
        let prior = publication_row(&db);
        assert_eq!(
            completion_digest(generation, &reservation, &completion).unwrap(),
            prior.2
        );

        let tx = db.transaction().unwrap();
        assert!(claim_launch(&tx, Uuid::new_v4(), &reservation, &completion, &claim).is_err());
        assert_eq!(publication_row(&tx), prior);
        claim_launch(&tx, generation, &reservation, &completion, &claim).unwrap();
        tx.rollback().unwrap();
        assert_eq!(publication_row(&db), prior);

        let tx = db.transaction().unwrap();
        claim_launch(&tx, generation, &reservation, &completion, &claim).unwrap();
        let current = publication_row(&tx);
        assert!(claim_launch(&tx, generation, &reservation, &completion, &claim).is_err());
        assert_eq!(publication_row(&tx), current);
        tx.commit().unwrap();
        let recorded = read_publication::<u64>(&db, generation, &reservation)
            .unwrap()
            .unwrap();
        assert_eq!(recorded.completion, completion);
        assert_eq!(recorded.claim, Some(claim));
        assert_eq!(current.0, prior.0);
    }

    #[test]
    fn cold_verified_result_retains_the_exact_original_claim() {
        use super::bound_publication::{
            Completion, advance, claim_launch, complete, launch_claim, recorded_reservation,
        };

        let (_temp, mut db, profile, reservation) = first_publication_ledger();
        let generation = profile.generation;
        let completion = Completion {
            witness: 21u64,
            snapshot: 22u64,
            reservation_digest: sha256(&serde_json::to_vec(&reservation).unwrap()),
            snapshot_digest: "d".repeat(64),
        };
        let tx = db.transaction().unwrap();
        advance(&tx, generation, &reservation, ReservationPhase::Unpublished).unwrap();
        advance(
            &tx,
            generation,
            &reservation,
            ReservationPhase::PublicationFenced,
        )
        .unwrap();
        complete(&tx, generation, &reservation, &completion).unwrap();
        let claim =
            launch_claim(generation, &reservation, &completion, (Uuid::new_v4(), 23)).unwrap();
        claim_launch(&tx, generation, &reservation, &completion, &claim).unwrap();
        tx.commit().unwrap();
        let (phase, predecessor, _) = publication_row(&db);
        let digest = "f".repeat(64);
        let raw = format!(
            r#"{},"verifiedResult":{{"witness":24,"digest":"{digest}"}}}}"#,
            predecessor.strip_suffix('}').unwrap()
        );
        let set = |payload: &str| {
            assert_eq!(
                db.execute(
                    "UPDATE inspection_reservations SET payload=?1,digest=?2",
                    params![payload, sha256(payload.as_bytes())]
                )
                .unwrap(),
                1
            );
        };
        set(&raw);
        let operation = &reservation.request.operation_id;
        assert_eq!(recorded_reservation(&db, operation).unwrap(), reservation);
        assert_eq!(
            publication_row(&db),
            (phase, raw.clone(), sha256(raw.as_bytes()))
        );
        for invalid in [
            raw.replace(r#""witness":24"#, r#""witness":23"#),
            raw.replace(&digest, "short"),
        ] {
            set(&invalid);
            assert!(recorded_reservation(&db, operation).is_err());
        }
    }

    #[test]
    fn exact_result_cas_refuses_other_writers_and_recovers_only_a_committed_successor() {
        use super::bound_publication::{
            Completion, VerifiedResult, advance, claim_digest, claim_launch, complete,
            launch_claim, publish_result, read_publication,
        };

        let (temp, _, profile, reservation) = first_publication_ledger();
        let path = temp.path().join("result-cas.sqlite3");
        let mut first = Connection::open(&path).unwrap();
        let mut second = Connection::open(&path).unwrap();
        second.busy_timeout(std::time::Duration::ZERO).unwrap();
        first
            .execute_batch(&format!("{PROFILE_SCHEMA};{RESERVATION_SCHEMA};"))
            .unwrap();
        let generation = profile.generation;
        first
            .execute(
                "INSERT INTO inspection_profile VALUES(1,?1,0,NULL)",
                [generation.to_string()],
            )
            .unwrap();
        let completion = Completion {
            witness: 21u64,
            snapshot: 22u64,
            reservation_digest: sha256(&serde_json::to_vec(&reservation).unwrap()),
            snapshot_digest: "d".repeat(64),
        };
        let claim =
            launch_claim(generation, &reservation, &completion, (Uuid::new_v4(), 23)).unwrap();
        let result = VerifiedResult {
            witness: 24u64,
            digest: "a".repeat(64),
        };
        let tx = first.transaction().unwrap();
        assert!(insert_reservation(&tx, &profile, 0, &reservation, None::<()>).unwrap());
        advance(&tx, generation, &reservation, ReservationPhase::Unpublished).unwrap();
        advance(
            &tx,
            generation,
            &reservation,
            ReservationPhase::PublicationFenced,
        )
        .unwrap();
        complete(&tx, generation, &reservation, &completion).unwrap();
        assert!(
            publish_result(&tx, generation, &reservation, &completion, &claim, &result).is_err()
        );
        claim_launch(&tx, generation, &reservation, &completion, &claim).unwrap();
        tx.commit().unwrap();
        let predecessor = publication_row(&first);
        assert_eq!(
            claim_digest(generation, &reservation, &completion, &claim).unwrap(),
            predecessor.2
        );

        let tx = first
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        assert!(
            second
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .is_err()
        );
        let crossed =
            launch_claim(generation, &reservation, &completion, (Uuid::new_v4(), 25)).unwrap();
        assert!(
            publish_result(
                &tx,
                generation,
                &reservation,
                &completion,
                &crossed,
                &result
            )
            .is_err()
        );
        assert!(
            publish_result(
                &tx,
                Uuid::new_v4(),
                &reservation,
                &completion,
                &claim,
                &result
            )
            .is_err()
        );
        assert!(
            publish_result(
                &tx,
                generation,
                &reservation,
                &completion,
                &claim,
                &VerifiedResult {
                    witness: claim.witness,
                    ..result.clone()
                }
            )
            .is_err()
        );
        assert_eq!(publication_row(&tx), predecessor);
        publish_result(&tx, generation, &reservation, &completion, &claim, &result).unwrap();
        tx.rollback().unwrap();
        assert_eq!(publication_row(&second), predecessor);

        let tx = second
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        publish_result(&tx, generation, &reservation, &completion, &claim, &result).unwrap();
        tx.commit().unwrap();
        drop(second);
        let fresh =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let evidence = read_publication::<u64>(&fresh, generation, &reservation)
            .unwrap()
            .unwrap();
        assert_eq!(evidence.claim, Some(claim.clone()));
        assert_eq!(evidence.result, Some(result.clone()));
        assert_eq!(evidence.completion, completion);
        drop(fresh);
        let committed = publication_row(&first);
        let tx = first.transaction().unwrap();
        assert!(
            publish_result(&tx, generation, &reservation, &completion, &claim, &result).is_err()
        );
        assert_eq!(publication_row(&tx), committed);
        tx.rollback().unwrap();

        let (phase, payload, _) = committed;
        for malformed in [
            format!("{payload} "),
            payload.replace(&result.digest, "not-a-digest"),
        ] {
            first
                .execute(
                    "UPDATE inspection_reservations SET payload=?1,digest=?2",
                    params![malformed, sha256(malformed.as_bytes())],
                )
                .unwrap();
            assert!(read_publication::<u64>(&first, generation, &reservation).is_err());
            assert_eq!(publication_row(&first).0, phase);
        }
    }

    #[test]
    fn legacy_reservation_keeps_its_encoding_and_cannot_enter_the_bound_publication_path() {
        use super::bound_publication::advance;

        let (_temp, mut db, profile, mut original) = first_publication_ledger();
        original.passage_commitment = None;
        let tx = db.transaction().unwrap();
        tx.execute("DELETE FROM inspection_reservations", [])
            .unwrap();
        tx.execute(
            "UPDATE inspection_profile SET reservations=0,first_operation=NULL",
            [],
        )
        .unwrap();
        assert!(insert_reservation(&tx, &profile, 0, &original, None::<()>).unwrap());
        let before = publication_row(&tx);
        assert!(before.1.ends_with("\"legacy\":null}"));
        let read = read_stored_entry::<()>(
            &tx,
            "ordinal=1 AND operation=?1",
            &original.request.operation_id,
            &profile,
        )
        .unwrap()
        .unwrap();
        assert_eq!(read.value.reservation, original);
        assert_eq!(read.value.phase, ReservationPhase::Unpublished);
        assert!(
            advance(
                &tx,
                profile.generation,
                &original,
                ReservationPhase::Unpublished
            )
            .is_err()
        );
        assert_eq!(publication_row(&tx), before);
    }

    #[test]
    fn missing_replaced_and_interrupted_ledgers_cannot_reprovision_an_existing_profile() {
        let temp = tempfile::tempdir().unwrap();
        let unprovisioned = temp.path().join("existing");
        fs::create_dir(&unprovisioned).unwrap();
        assert!(InspectionProfile::provision_new(&unprovisioned).is_err());
        assert!(InspectionProfile::open_provisioned(&unprovisioned, Uuid::new_v4()).is_err());
        assert!(fs::read_dir(&unprovisioned).unwrap().next().is_none());
        let interrupted = temp.path().join("interrupted");
        fs::create_dir(&interrupted).unwrap();
        new_private_file(&interrupted.join(PROVISION))
            .unwrap()
            .sync_all()
            .unwrap();
        assert!(InspectionProfile::open_provisioned(&interrupted, Uuid::new_v4()).is_err());
        assert!(InspectionProfile::provision_new(&interrupted).is_err());
        assert!(!interrupted.join(LEAF).exists());
        let root = temp.path().join("provisioned");
        let profile = InspectionProfile::provision_new(&root).unwrap();
        let saved = draft("original");
        let provider = profile.supplier(&saved, None);
        let (_lock, witness) = lock(&root);
        let reservation = reserve_for(&saved, "first-start", witness, Uuid::new_v4());
        assert_eq!(
            provider.history(saved.binding()),
            AdmissionHistory::VerifiedUnusedStore
        );
        assert!(InspectionProfile::open_provisioned(&root, Uuid::new_v4()).is_err());
        let old = temp.path().join("retained-ledger");
        fs::rename(root.join(LEAF), &old).unwrap();
        assert_eq!(
            provider.history(saved.binding()),
            AdmissionHistory::Unavailable
        );
        assert!(provider.custody(saved.binding(), None).is_none());
        assert_eq!(provider.reserve(&reservation), ReservationResult::Refused);
        assert!(!root.join(LEAF).exists());
        fs::copy(&old, root.join(LEAF)).unwrap();
        assert!(InspectionProfile::open_provisioned(&root, profile.generation()).is_err());
        assert_eq!(provider.reserve(&reservation), ReservationResult::Refused);
        assert!(!provider.fence_publication(&reservation));
    }

    #[test]
    fn reservations_own_profile_wide_identity_and_advance_each_fence_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("provisioned");
        let profile = InspectionProfile::provision_new(&root).unwrap();
        let saved = draft("first-file");
        let provider = profile.supplier(&saved, None);
        let (_lock, lock) = lock(&root);
        let witness = Uuid::new_v4();
        let original = reserve_for(&saved, "first-start", lock, witness);
        let mut changed = original.clone();
        changed.lock.nonce = Uuid::new_v4();
        assert_eq!(provider.reserve(&changed), ReservationResult::Refused);
        changed = original.clone();
        changed.lock.file.1.1 ^= 1;
        assert_eq!(provider.reserve(&changed), ReservationResult::Refused);
        assert_eq!(
            provider.history(saved.binding()),
            AdmissionHistory::VerifiedUnusedStore
        );
        assert_eq!(provider.reserve(&original), ReservationResult::Confirmed);
        assert_eq!(provider.reserve(&original), ReservationResult::Refused);
        assert_eq!(
            provider.history(saved.binding()),
            AdmissionHistory::Established
        );
        let reopened = InspectionProfile::open_provisioned(&root, profile.generation())
            .unwrap()
            .supplier(&saved, None);
        let admitted = reopened
            .custody(saved.binding(), Some("first-start"))
            .unwrap();
        assert_eq!(admitted.operation.as_ref().unwrap().reservation, original);
        assert_eq!(
            admitted.operation.unwrap().phase,
            ReservationPhase::Unpublished
        );
        assert!(!provider.claim_snapshot_publication(&original));
        assert!(provider.fence_publication(&original));
        assert!(!reopened.fence_publication(&original));
        assert!(!reopened.claim_snapshot_publication(&original));
        new_private_file(&root.join(INSPECTION_SNAPSHOT_WITNESS_FILE))
            .unwrap()
            .write_all(witness.as_bytes())
            .unwrap();
        assert!(reopened.claim_snapshot_publication(&original));
        assert!(!provider.claim_snapshot_publication(&original));
        let extra = draft("second-file");
        let other = profile.supplier(&extra, None);
        assert_eq!(
            other.history(extra.binding()),
            AdmissionHistory::Unavailable
        );
        new_private_file(&root.join(INSPECTION_SNAPSHOT_FILE)).unwrap();
        assert_eq!(
            other.history(extra.binding()),
            AdmissionHistory::VerifiedUnusedBinding
        );
        let mut collision = reserve_for(&extra, "first-start", lock, witness);
        collision.first_snapshot = false;
        assert_eq!(other.reserve(&collision), ReservationResult::Refused);
        let mut retry = reserve_for(&saved, "retry", lock, witness);
        retry.first_snapshot = false;
        retry.request.intent = AdmissionIntent::Retry {
            expected_predecessor: "older".into(),
        };
        assert_eq!(reopened.reserve(&retry), ReservationResult::Refused);
        retry.request.intent = AdmissionIntent::Retry {
            expected_predecessor: original.attempt_id,
        };
        assert_eq!(reopened.reserve(&retry), ReservationResult::Confirmed);
        assert_eq!(provider.reserve(&retry), ReservationResult::Refused);
        assert_eq!(
            provider
                .custody(saved.binding(), None)
                .unwrap()
                .latest_for_binding
                .unwrap()
                .reservation,
            retry
        );
    }

    #[test]
    fn verified_bytes_alone_cannot_create_legacy_admission_proof() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("provisioned");
        let profile = InspectionProfile::provision_new(&root).unwrap();
        let saved = verified(
            "old-file",
            SavedLineage::Legacy {
                proof: LegacyProof::SavedUnderV1,
            },
        );
        let provider = profile.supplier(&saved, None);
        let (_lock, witness) = lock(&root);
        let request = reserve_for(&saved, "start", witness, Uuid::new_v4());
        assert!(profile.for_recorded_v1_save(&saved).is_err());
        let before = fs::read(root.join(LEAF)).unwrap();
        assert_eq!(provider.reserve(&request), ReservationResult::Refused);
        assert_eq!(fs::read(root.join(LEAF)).unwrap(), before);
        assert!(
            provider
                .custody(saved.binding(), Some("start"))
                .unwrap()
                .operation
                .is_none()
        );
    }
}

#[cfg(any(test, target_os = "linux"))]
#[path = "native_custody/bound_publication.rs"]
mod bound_publication;

#[cfg(all(test, target_os = "linux"))]
#[path = "native_custody/ordinary_tests.rs"]
mod ordinary_tests;

#[cfg(target_os = "linux")]
#[path = "native_custody/ordinary.rs"]
mod ordinary;
#[cfg(target_os = "linux")]
pub(crate) use ordinary::{
    ChildWitnesses, LaunchConfiguration, SettledInspection, append_required_passages,
    claim_recorded_child, create_reserved_child, publish_bound_first_child, read_required_passages,
    read_settled_child, reserve_bound_first_child,
};
#[cfg(all(
    any(test, feature = "cv-inspection-workspace"),
    target_os = "linux",
    target_arch = "aarch64"
))]
pub(crate) use ordinary::{PagePublication, WorkerPublication, publish_recorded_pages_child};
#[cfg(all(
    target_os = "linux",
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
pub(crate) use ordinary::{RecordedReservation, read_recorded_page_child};
#[cfg(all(test, target_os = "linux"))]
pub(crate) use ordinary::{read_first_child, reserve_first_child};

#[cfg(target_os = "linux")]
#[path = "native_custody/passages.rs"]
mod passages;
#[cfg(target_os = "linux")]
pub(crate) use passages::{PassageAppend, PassageClaim, PassageConfirmation, PassagePositions};
