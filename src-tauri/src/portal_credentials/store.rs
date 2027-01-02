use super::broker::{Attempt, ClaimRecord, Phase, Purpose};
use super::inventory::PageRequest;
use super::types::*;
use crate::store_file::{StoreFile, directory_exists};
use ordinary_store::{
    first_save::{Found, OrdinaryStore},
    save_durably,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

const DATABASE: &str = "credentials.sqlite3";
const LEASE: &str = "credentials.lock";
/// How long the tries to take a busy lock go on.
const LEASE_WAIT: Duration = Duration::from_millis(500);
const STORE: OrdinaryStore<'static> = OrdinaryStore {
    folder: "portal-credentials",
    file_name: DATABASE,
    application_id: 0,
    versions: &[1, 2],
    owner_only: true,
};
/// The tables of format 1.
const CREDENTIAL_TABLES: &str = "CREATE TABLE credentials(
    id TEXT PRIMARY KEY, origin TEXT NOT NULL, realm TEXT NOT NULL,
    account TEXT NOT NULL, body TEXT NOT NULL, UNIQUE(origin, realm, account)
);
CREATE TABLE taken_mutations(id TEXT PRIMARY KEY);";
/// What format 2 adds.
const ATTEMPT_TABLES: &str = "CREATE TABLE credential_attempts(
    id TEXT PRIMARY KEY, purpose TEXT NOT NULL, authority_ref TEXT NOT NULL,
    origin TEXT NOT NULL, realm TEXT NOT NULL, account TEXT NOT NULL,
    holds_registration INTEGER NOT NULL, body TEXT NOT NULL
);
CREATE UNIQUE INDEX credential_registration_identity
    ON credential_attempts(origin, realm, account) WHERE holds_registration=1;
CREATE UNIQUE INDEX credential_sign_in_authority
    ON credential_attempts(authority_ref) WHERE purpose='sign_in';
CREATE TABLE credential_claims(
    action_id TEXT PRIMARY KEY, ready_ref TEXT UNIQUE, attempt_ref TEXT NOT NULL,
    operation TEXT NOT NULL, UNIQUE(attempt_ref, operation)
);";

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub identity: Identity,
    pub revision: u32,
    pub enabled: bool,
    pub policy: Policy,
    pub registration: RegistrationStatus,
    pub attempt_ref: Option<String>,
    pub slot: Option<String>,
    pub pending_slot: Option<String>,
    pub retired_slot: Option<String>,
    pub removed: bool,
}

impl Entry {
    pub fn public(&self, status: LocalStatus) -> Credential {
        Credential {
            credential_ref: self.id.clone(),
            credential_revision: self.revision,
            identity: self.identity.clone(),
            enabled: self.enabled && !self.removed && self.slot.is_some(),
            local_status: if self.retired_slot.is_some() {
                LocalStatus::CleanupPending
            } else {
                status
            },
            registration_status: if self.slot.is_some() {
                self.registration
            } else {
                RegistrationStatus::None
            },
            last_sign_in_status: "unchecked",
            policy: self.policy.clone(),
            write_pending: self.pending_slot.is_some(),
        }
    }

    pub fn advance(&mut self) -> Result<()> {
        self.revision = self.revision.checked_add(1).ok_or(Failure::Unavailable)?;
        Ok(())
    }

    fn decode(encoded: String) -> Result<Self> {
        let row: Self = serde_json::from_str(&encoded).map_err(|_| Failure::Unavailable)?;
        if id(&row.id).is_err()
            || row.identity.clone().canonical().as_ref() != Ok(&row.identity)
            || row.revision == 0
            || [
                &row.slot,
                &row.pending_slot,
                &row.retired_slot,
                &row.attempt_ref,
            ]
            .into_iter()
            .flatten()
            .any(|reference| id(reference).is_err())
            || (row.removed && (row.slot.is_some() || row.pending_slot.is_some() || row.enabled))
        {
            return Err(Failure::Unavailable);
        }
        Ok(row)
    }
}

/// End a save of the catalog which a stopped process left unfinished. A busy or
/// unknown file stays unchanged.
pub fn end_stopped_save(profile: &Path) {
    let _ = STORE.end_stopped_save(profile);
}

pub struct Store {
    database: Connection,
    version: u32,
    file: StoreFile,
    lease_file: Option<StoreFile>,
    _lease: Option<File>,
}

fn new_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(Failure::Unavailable),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Failure::Unavailable),
    }
}

fn acquire(root: &Path) -> Result<(File, StoreFile)> {
    let path = root.join(LEASE);
    let handle = match new_file(&path) {
        Ok(handle) => handle,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let bound = StoreFile::bind(root, LEASE, true).map_err(|_| Failure::Unavailable)?;
            let handle = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .map_err(|_| Failure::Unavailable)?;
            if !bound
                .matches_handle(&handle)
                .map_err(|_| Failure::Unavailable)?
            {
                return Err(Failure::Unavailable);
            }
            handle
        }
        Err(_) => return Err(Failure::Unavailable),
    };
    let bound = StoreFile::bind(root, LEASE, true).map_err(|_| Failure::Unavailable)?;
    if !bound
        .matches_handle(&handle)
        .map_err(|_| Failure::Unavailable)?
    {
        return Err(Failure::Unavailable);
    }
    // A child process which is starting holds a copy of the lock for a moment.
    let mut deadline = None;
    loop {
        match handle.try_lock() {
            Ok(()) => return Ok((handle, bound)),
            Err(fs::TryLockError::WouldBlock)
                if Instant::now()
                    < *deadline.get_or_insert_with(|| Instant::now() + LEASE_WAIT) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return Err(Failure::Unavailable),
        }
    }
}

impl Store {
    /// A reader finds no catalog where nothing was saved, also where the first
    /// save did not finish; a writer publishes or fills a new one first.
    pub fn open(profile: &Path, write: bool) -> Result<Option<Self>> {
        let root = profile.join("portal-credentials");
        if !profile.is_absolute() {
            return Err(Failure::Unavailable);
        }
        if !directory_exists(&root).map_err(|_| Failure::Unavailable)? {
            if !write {
                return Ok(None);
            }
            crate::data_folder::create(profile).map_err(|_| Failure::Unavailable)?;
            if !directory_exists(profile).map_err(|_| Failure::Unavailable)? {
                return Err(Failure::Unavailable);
            }
            #[cfg(not(unix))]
            let builder = fs::DirBuilder::new();
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            };
            match builder.create(&root) {
                Ok(()) => (),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        let (lease, lease_file) = if write {
            let (lease, binding) = acquire(&root)?;
            (Some(lease), Some(binding))
        } else {
            (None, None)
        };
        if write {
            STORE
                .create(profile, |db| {
                    db.execute_batch(CREDENTIAL_TABLES)?;
                    db.execute_batch(ATTEMPT_TABLES)
                })
                .map_err(|_| Failure::Unavailable)?;
        } else if STORE.look(profile) != Found::Store {
            return Ok(None);
        }
        let path = root.join(DATABASE);
        let file = StoreFile::bind(&root, DATABASE, true).map_err(|_| Failure::Unavailable)?;
        if exists(&root.join(format!("{DATABASE}-journal")))? {
            StoreFile::bind(&root, &format!("{DATABASE}-journal"), true)
                .map_err(|_| Failure::Unavailable)?;
        }
        let flags = OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | if write {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            } else {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            };
        #[cfg(windows)]
        file.rollback_header(false)
            .map_err(|_| Failure::Unavailable)?;
        let database = Connection::open_with_flags(&path, flags)?;
        #[cfg(unix)]
        file.rollback_header(&database, false)
            .map_err(|_| Failure::Unavailable)?;
        database.busy_timeout(Duration::from_secs(2))?;
        let journal: String =
            database.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        if !journal.eq_ignore_ascii_case("delete") {
            return Err(Failure::Unavailable);
        }

        if write {
            save_durably(&database, "main")?;
            database.execute_batch("PRAGMA secure_delete=ON;")?;
            let version: u32 =
                database.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if version == 1 {
                database.execute_batch(&format!(
                    "BEGIN IMMEDIATE;{ATTEMPT_TABLES}PRAGMA user_version=2;COMMIT;"
                ))?;
            }
        }
        let version: u32 = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if !matches!(version, 1 | 2) {
            return Err(Failure::Unavailable);
        }
        let store = Self {
            database,
            version,
            file,
            lease_file,
            _lease: lease,
        };
        store.recheck()?;
        Ok(Some(store))
    }

    fn recheck(&self) -> Result<()> {
        if let Some(binding) = &self.lease_file {
            binding.recheck().map_err(|_| Failure::Unavailable)?;
        }
        self.file.recheck().map_err(|_| Failure::Unavailable)
    }

    pub fn inventory(&self, page: &PageRequest) -> Result<Vec<Entry>> {
        self.recheck()?;
        self.database.create_scalar_function(
            "portal_contains",
            2,
            rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |args| {
                let value = args.get::<String>(0)?;
                let term = args.get::<String>(1)?;
                Ok(value.to_lowercase().contains(&term))
            },
        )?;
        let after = page.after.as_ref();
        let mut query = self.database.prepare(
            "SELECT body FROM credentials
             WHERE (?1='' OR portal_contains(origin,?1) OR portal_contains(realm,?1) OR portal_contains(account,?1))
               AND (?2 IS NULL OR (origin, realm, account) > (?2, ?3, ?4))
             ORDER BY origin, realm, account LIMIT ?5",
        )?;
        let rows = query
            .query_map(
                params![
                    page.search,
                    after.map(|identity| identity.origin.as_str()),
                    after.map(|identity| identity.realm.key()),
                    after.map(|identity| identity.account.as_str()),
                    page.size + 1
                ],
                |row| row.get(0),
            )?
            .map(|row| Entry::decode(row?))
            .collect::<Result<Vec<_>>>()?;
        self.recheck()?;
        Ok(rows)
    }

    pub fn by_id(&self, reference: &str) -> Result<Option<Entry>> {
        self.recheck()?;
        id(reference)?;
        let value: Option<String> = self
            .database
            .query_row(
                "SELECT body FROM credentials WHERE id=?1",
                [reference],
                |row| row.get(0),
            )
            .optional()?;
        let entry = value.map(Entry::decode).transpose()?;
        if entry.as_ref().is_some_and(|entry| entry.id != reference) {
            return Err(Failure::Unavailable);
        }
        Ok(entry)
    }

    pub fn contains(&self, identity: &Identity) -> Result<bool> {
        self.recheck()?;
        let result = self
            .database
            .query_row(
                "SELECT 1 FROM credentials WHERE origin=?1 AND realm=?2 AND account=?3",
                params![identity.origin, identity.realm.key(), identity.account],
                |_| Ok(()),
            )
            .optional()?;
        Ok(result.is_some())
    }

    pub fn fresh_mutation(&self, mutation: &str) -> Result<()> {
        id(mutation)?;
        if self
            .database
            .query_row(
                "SELECT 1 FROM taken_mutations WHERE id=?1",
                [mutation],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            return Err(Failure::Conflict);
        }
        Ok(())
    }

    pub fn take_prompt(&self, mutation: &str) -> Result<()> {
        self.recheck()?;
        self.database
            .execute("INSERT INTO taken_mutations(id) VALUES (?1)", [mutation])?;
        self.recheck()
    }

    pub fn save(&mut self, entry: &Entry, mutation: Option<&str>) -> Result<()> {
        self.recheck()?;
        let tx = self
            .database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(mutation) = mutation {
            tx.execute("INSERT INTO taken_mutations(id) VALUES (?1)", [mutation])?;
        }
        Self::write_entry(&tx, entry)?;
        tx.commit()?;
        self.recheck()
    }

    fn write_entry(tx: &rusqlite::Transaction<'_>, entry: &Entry) -> Result<()> {
        let body = serde_json::to_string(entry).map_err(|_| Failure::Unavailable)?;
        tx.execute(
            "INSERT INTO credentials (id, origin, realm, account, body) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET body=excluded.body",
            params![
                entry.id,
                entry.identity.origin,
                entry.identity.realm.key(),
                entry.identity.account,
                body
            ],
        )?;
        Ok(())
    }

    pub fn attempt(&self, reference: &str) -> Result<Option<Attempt>> {
        self.recheck()?;
        id(reference)?;
        if self.version == 1 {
            return Ok(None);
        }
        let body: Option<String> = self
            .database
            .query_row(
                "SELECT body FROM credential_attempts WHERE id=?1",
                [reference],
                |row| row.get(0),
            )
            .optional()?;
        self.recheck()?;
        body.map(|body| {
            let attempt: Attempt = serde_json::from_str(&body).map_err(|_| Failure::Unavailable)?;
            attempt.validate().map_err(|_| Failure::Unavailable)?;
            if attempt.intent.attempt_ref != reference {
                return Err(Failure::Unavailable);
            }
            Ok(attempt)
        })
        .transpose()
    }

    pub fn registration_held(&self, identity: &Identity) -> Result<bool> {
        self.recheck()?;
        Ok(self.database.query_row(
            "SELECT 1 FROM credential_attempts WHERE origin=?1 AND realm=?2 AND account=?3 AND holds_registration=1",
            params![identity.origin, identity.realm.key(), identity.account], |_| Ok(())
        ).optional()?.is_some())
    }

    pub fn sign_in_authority_used(&self, reference: &str) -> Result<bool> {
        self.recheck()?;
        Ok(self
            .database
            .query_row(
                "SELECT 1 FROM credential_attempts WHERE purpose='sign_in' AND authority_ref=?1",
                [reference],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    pub fn save_attempt(
        &mut self,
        attempt: &Attempt,
        entry: Option<&Entry>,
        claim: Option<ClaimRecord<'_>>,
    ) -> Result<()> {
        self.recheck()?;
        attempt.validate()?;
        let intent = &attempt.intent;
        let tx = self
            .database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(claim) = claim {
            let duplicate = tx.query_row(
                "SELECT 1 FROM credential_claims WHERE action_id=?1 OR ready_ref=?2 OR (attempt_ref=?3 AND operation=?4)",
                params![claim.action_id, claim.ready_ref, intent.attempt_ref, claim.operation], |_| Ok(())
            ).optional()?.is_some();
            if duplicate {
                return Err(Failure::Conflict);
            }
            tx.execute(
                "INSERT INTO credential_claims(action_id,ready_ref,attempt_ref,operation) VALUES (?1,?2,?3,?4)",
                params![claim.action_id, claim.ready_ref, intent.attempt_ref, claim.operation],
            )?;
        }
        Self::write_attempt(&tx, attempt)?;
        if let Some(entry) = entry {
            Self::write_entry(&tx, entry)?;
        }
        tx.commit()?;
        self.recheck()
    }

    fn write_attempt(tx: &rusqlite::Transaction<'_>, attempt: &Attempt) -> Result<()> {
        let intent = &attempt.intent;
        let body = serde_json::to_string(attempt).map_err(|_| Failure::Unavailable)?;
        let purpose = match intent.purpose {
            Purpose::SignIn => "sign_in",
            Purpose::Registration => "registration",
        };
        tx.execute(
            "INSERT INTO credential_attempts(id,purpose,authority_ref,origin,realm,account,holds_registration,body)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
             ON CONFLICT(id) DO UPDATE SET holds_registration=excluded.holds_registration, body=excluded.body",
            params![intent.attempt_ref, purpose, intent.authority_ref, intent.identity.origin,
                intent.identity.realm.key(), intent.identity.account, attempt.holds_registration(), body],
        )?;
        Ok(())
    }

    pub fn remove(&mut self, reference: &str) -> Result<()> {
        self.recheck()?;
        let entry = self.by_id(reference)?;
        let mut linked = match entry.as_ref().and_then(|row| row.attempt_ref.as_deref()) {
            Some(attempt_ref) => self.attempt(attempt_ref)?,
            None => None,
        };
        let tx = self
            .database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let (Some(entry), Some(attempt)) = (&entry, &mut linked)
            && attempt.credential.credential_ref == entry.id
            && attempt.intent.identity == entry.identity
            && attempt.phase == Phase::Proposed
        {
            // A proposed reservation has never obtained a browser write claim.
            attempt.phase = Phase::NotDispatched;
            Self::write_attempt(&tx, attempt)?;
        }
        tx.execute("DELETE FROM credentials WHERE id=?1", [reference])?;
        tx.commit()?;
        self.recheck()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod first_save;

    #[test]
    fn a_version_one_catalog_upgrades_without_rewriting_existing_credentials() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("portal-credentials");
        fs::create_dir(&root).unwrap();
        let leaf = root.join(DATABASE);
        new_file(&leaf).unwrap();
        let database = Connection::open(leaf).unwrap();
        database
            .execute_batch(
                "CREATE TABLE credentials(
                 id TEXT PRIMARY KEY, origin TEXT NOT NULL, realm TEXT NOT NULL,
                 account TEXT NOT NULL, body TEXT NOT NULL, UNIQUE(origin, realm, account)
             );
             CREATE TABLE taken_mutations(id TEXT PRIMARY KEY);
             PRAGMA user_version=1;",
            )
            .unwrap();
        let row = Entry {
            id: fresh(),
            identity: Identity {
                origin: "https://careers.example.test".into(),
                realm: Realm::Single,
                account: "Candidate".into(),
            },
            revision: 3,
            enabled: true,
            policy: Policy::uniform(Decision::Manual),
            registration: RegistrationStatus::None,
            attempt_ref: None,
            slot: Some(fresh()),
            pending_slot: None,
            retired_slot: None,
            removed: false,
        };
        let encoded = serde_json::to_string(&row).unwrap();
        database
            .execute(
                "INSERT INTO credentials VALUES (?1,?2,?3,?4,?5)",
                params![
                    row.id,
                    row.identity.origin,
                    row.identity.realm.key(),
                    row.identity.account,
                    encoded
                ],
            )
            .unwrap();
        drop(database);
        let original = Store::open(temp.path(), false).unwrap().unwrap();
        assert_eq!(original.version, 1);
        assert_eq!(original.by_id(&row.id).unwrap().unwrap().slot, row.slot);
        drop(original);
        let migrated = Store::open(temp.path(), true).unwrap().unwrap();
        assert_eq!(migrated.version, 2);
        let retained: String = migrated
            .database
            .query_row(
                "SELECT body FROM credentials WHERE id=?1",
                [&row.id],
                |entry| entry.get(0),
            )
            .unwrap();
        assert_eq!(retained, encoded);
        assert!(migrated.attempt(&fresh()).unwrap().is_none());
    }

    /// The umask belongs to a process, so the first save has one of its own.
    #[cfg(unix)]
    #[test]
    fn a_first_password_in_a_group_writable_session_gets_a_private_data_folder() {
        use std::os::unix::fs::PermissionsExt;
        const PROFILE: &str = "KAREERO_FIRST_PASSWORD_PROFILE";
        if let Some(profile) = std::env::var_os(PROFILE) {
            unsafe { libc::umask(0o002) };
            assert!(Store::open(Path::new(&profile), true).unwrap().is_some());
            return;
        }
        let parent = tempfile::tempdir().unwrap();
        let profile = parent.path().join("data");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "portal_credentials::store::tests::a_first_password_in_a_group_writable_session_gets_a_private_data_folder",
            ])
            .env(PROFILE, &profile)
            .status()
            .unwrap();
        assert!(status.success());
        let mode = fs::metadata(&profile).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}
