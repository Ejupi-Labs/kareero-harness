use super::{
    Failure, Result,
    broker::{Access, Authority, Claim, Operation, PasswordRule},
    types::id,
};
use crate::store_file::{StoreFile, directory_exists};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions, TryLockError, symlink_metadata},
    io::ErrorKind,
    path::Path,
    time::Duration,
};

const FILE: &str = "portal-authority.sqlite3";
const APPLICATION_ID: i64 = 0x4b504155;
const GRANTS: &str = "CREATE TABLE grants (binding TEXT PRIMARY KEY, scope TEXT NOT NULL, authority TEXT NOT NULL, revision INTEGER NOT NULL, attempt TEXT NOT NULL, operation TEXT NOT NULL, access INTEGER NOT NULL CHECK(access IN (1, 2)), expires INTEGER NOT NULL, claimed INTEGER NOT NULL CHECK(claimed IN (0, 1)), UNIQUE(scope, authority, revision, attempt, operation)) STRICT";
const REVOKED: &str = "CREATE TABLE revoked (scope TEXT NOT NULL, authority TEXT NOT NULL, revision INTEGER NOT NULL, PRIMARY KEY(scope, authority, revision)) STRICT";

pub enum OwnerScope<'a> {
    Goal(&'a str),
    Campaign(&'a str),
}

impl OwnerScope<'_> {
    fn key(&self) -> Result<String> {
        let (kind, reference) = match self {
            Self::Goal(reference) => ("goal", reference),
            Self::Campaign(reference) => ("campaign", reference),
        };
        id(reference)?;
        Ok(format!("{kind}:{reference}"))
    }
}

/// Native-only authority over individual reviewed portal operations.
pub struct AuthorityLedger<'a> {
    profile: &'a Path,
    scope: OwnerScope<'a>,
}

impl<'a> AuthorityLedger<'a> {
    pub fn new(profile: &'a Path, scope: OwnerScope<'a>) -> Self {
        Self { profile, scope }
    }

    fn open(&self, create: bool) -> Result<Option<(Connection, StoreFile)>> {
        if !directory_exists(self.profile).map_err(|_| Failure::Unavailable)? {
            return if create {
                Err(Failure::Unavailable)
            } else {
                Ok(None)
            };
        }
        let path = self.profile.join(FILE);
        match symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                for suffix in ["-wal", "-shm", "-journal"] {
                    if !matches!(
                        symlink_metadata(self.profile.join(format!("{FILE}{suffix}"))),
                        Err(error) if error.kind() == ErrorKind::NotFound
                    ) {
                        return Err(Failure::Unavailable);
                    }
                }
                if !create {
                    return Ok(None);
                }
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                if let Err(error) = options.open(&path)
                    && error.kind() != ErrorKind::AlreadyExists
                {
                    return Err(Failure::Unavailable);
                }
            }
            _ => return Err(Failure::Unavailable),
        }

        let file = StoreFile::bind(self.profile, FILE, true).map_err(|_| Failure::Unavailable)?;
        #[cfg(not(unix))]
        file.rollback_header(create)
            .map_err(|_| Failure::Unavailable)?;
        let mut conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        #[cfg(unix)]
        file.rollback_header(&conn, create)
            .map_err(|_| Failure::Unavailable)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.execute_batch("PRAGMA synchronous=EXTRA;PRAGMA trusted_schema=OFF;")?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let header: (i64, i64) = tx.query_row(
            "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let actual = tx
            .prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT GLOB 'sqlite_*' ORDER BY sql")?
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        match header {
            (0, 0) if create && actual.is_empty() => {
                tx.execute(GRANTS, [])?;
                tx.execute(REVOKED, [])?;
                tx.pragma_update(None, "application_id", APPLICATION_ID)?;
                tx.pragma_update(None, "user_version", 1)?;
            }
            (APPLICATION_ID, 1) if actual == [GRANTS, REVOKED] => {}
            _ => return Err(Failure::Unavailable),
        }
        file.recheck().map_err(|_| Failure::Unavailable)?;
        tx.commit()?;
        Ok(Some((conn, file)))
    }

    fn fence(&self, authority: &str) -> Result<File> {
        id(authority)?;
        if !directory_exists(self.profile).map_err(|_| Failure::Unavailable)? {
            return Err(Failure::Unavailable);
        }
        let name = format!("portal-authority-{authority}.lock");
        let path = self.profile.join(&name);
        let mut create = OpenOptions::new();
        create.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            create.mode(0o600);
        }
        if let Err(error) = create.open(&path)
            && error.kind() != ErrorKind::AlreadyExists
        {
            return Err(Failure::Unavailable);
        }
        let witness =
            StoreFile::bind(self.profile, &name, true).map_err(|_| Failure::Unavailable)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| Failure::Unavailable)?;
        if !witness
            .matches_handle(&file)
            .map_err(|_| Failure::Unavailable)?
        {
            return Err(Failure::Unavailable);
        }
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(Failure::Conflict),
            Err(_) => Err(Failure::Unavailable),
        }
    }

    /// The caller must have validated a native review for this precise request.
    /// This operation exposes no desktop command and provides no secret access.
    pub fn record_reviewed_claim(
        &self,
        request: Claim<'_>,
        access: Access,
        expires_at: i64,
    ) -> Result<()> {
        let scope = self.scope.key()?;
        let (key, operation) = binding(&scope, &request)?;
        validate_access(request.operation, access)?;
        if expires_at <= now_ms() || request.dispatch.is_some_and(|d| d.deadline > expires_at) {
            return Err(Failure::AuthorityExpired);
        }

        let (mut conn, file) = self.open(true)?.ok_or(Failure::Unavailable)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_not_revoked(&tx, &scope, &request)?;
        tx.execute(
            "INSERT OR IGNORE INTO grants VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0)",
            params![
                key,
                scope,
                request.authority_ref,
                request.intent.revision,
                request.intent.attempt_ref,
                operation,
                access_code(access),
                expires_at
            ],
        )?;
        let saved: Option<(i64, i64)> = tx
            .query_row(
                "SELECT access,expires FROM grants WHERE binding=?1",
                [&key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        if saved != Some((access_code(access), expires_at)) {
            return Err(Failure::Conflict);
        }
        file.recheck().map_err(|_| Failure::Unavailable)?;
        tx.commit()?;
        Ok(())
    }

    /// Close admission for this generation. An already claimed callback can settle.
    pub fn revoke(&self, authority: &str, revision: u32) -> Result<()> {
        id(authority)?;
        if revision == 0 {
            return Err(Failure::InvalidInput);
        }
        let scope = self.scope.key()?;
        let (mut conn, file) = self.open(true)?.ok_or(Failure::Unavailable)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO revoked VALUES (?1,?2,?3)",
            params![scope, authority, revision],
        )?;
        file.recheck().map_err(|_| Failure::Unavailable)?;
        tx.commit()?;
        Ok(())
    }
}

impl Authority for AuthorityLedger<'_> {
    fn with_claim<T>(
        &self,
        request: Claim<'_>,
        run: impl FnOnce(Access) -> Result<T>,
    ) -> Result<T> {
        let scope = self.scope.key()?;
        let (key, _) = binding(&scope, &request)?;
        let (mut conn, file) = self.open(false)?.ok_or(Failure::AuthorityRequired)?;
        let _fence = self.fence(request.authority_ref)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        check_not_revoked(&tx, &scope, &request)?;
        let (access, expiry, claimed): (i64, i64, bool) = tx
            .query_row(
                "SELECT access,expires,claimed FROM grants WHERE binding=?1",
                [&key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?
            .ok_or(Failure::AuthorityRequired)?;
        let access = match access {
            1 => Access::Person,
            2 => Access::Delegated,
            _ => return Err(Failure::Unavailable),
        };
        validate_access(request.operation, access)?;
        let now = now_ms();
        if now >= expiry || request.dispatch.is_some_and(|d| now >= d.deadline) {
            return Err(Failure::AuthorityExpired);
        }
        if claimed {
            return Err(Failure::BudgetExhausted);
        }
        if tx.execute(
            "UPDATE grants SET claimed=1 WHERE binding=?1 AND claimed=0",
            [&key],
        )? != 1
        {
            return Err(Failure::Conflict);
        }
        file.recheck().map_err(|_| Failure::Unavailable)?;
        tx.commit()?;
        drop(conn);

        let now = now_ms();
        if now >= expiry || request.dispatch.is_some_and(|d| now >= d.deadline) {
            return Err(Failure::AuthorityExpired);
        }
        run(access)
    }
}

fn check_not_revoked(conn: &Connection, scope: &str, request: &Claim<'_>) -> Result<()> {
    let revoked: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM revoked WHERE scope=?1 AND authority=?2 AND revision=?3)",
        params![scope, request.authority_ref, request.intent.revision],
        |row| row.get(0),
    )?;
    if revoked {
        return Err(Failure::Revoked);
    }
    Ok(())
}

fn access_code(access: Access) -> i64 {
    match access {
        Access::Person => 1,
        Access::Delegated => 2,
    }
}

fn validate_access(operation: Operation, access: Access) -> Result<()> {
    if access == Access::Person
        && matches!(
            operation,
            Operation::GenerateStageAndRetain
                | Operation::FillRegistration
                | Operation::ActivateRegistration
        )
    {
        return Err(Failure::AuthorityRequired);
    }
    Ok(())
}

fn binding(scope: &str, request: &Claim<'_>) -> Result<(String, &'static str)> {
    id(request.authority_ref)?;
    id(&request.intent.authority_ref)?;
    id(&request.intent.attempt_ref)?;
    if request.intent.revision == 0 {
        return Err(Failure::ScopeMismatch);
    }
    let purpose = request.intent.purpose;
    use super::broker::Purpose;
    let (operation, shape) = match request.operation {
        Operation::GenerateStageAndRetain => (
            "generate_stage_and_retain",
            purpose == Purpose::Registration
                && request.credential.is_none()
                && request.session.is_some()
                && request.dispatch.is_none()
                && request.password_rule == Some(PasswordRule::DefaultStrong),
        ),
        Operation::FillSignIn => ("fill_sign_in", purpose == Purpose::SignIn),
        Operation::FillRegistration => ("fill_registration", purpose == Purpose::Registration),
        Operation::ActivateRegistration => {
            ("activate_registration", purpose == Purpose::Registration)
        }
        Operation::ReconcileRegistration => (
            "reconcile_registration",
            purpose == Purpose::Registration
                && request.credential.is_none()
                && request.session.is_none()
                && request.dispatch.is_none()
                && request.password_rule.is_none(),
        ),
    };
    if !shape
        || (request.operation != Operation::ReconcileRegistration
            && request.authority_ref != request.intent.authority_ref)
    {
        return Err(Failure::ScopeMismatch);
    }
    if matches!(
        request.operation,
        Operation::FillSignIn | Operation::FillRegistration | Operation::ActivateRegistration
    ) {
        let (Some(credential), Some(session), Some(dispatch)) =
            (request.credential, request.session, request.dispatch)
        else {
            return Err(Failure::ScopeMismatch);
        };
        id(&credential.credential_ref)?;
        if credential.credential_revision == 0
            || dispatch.form.session != *session
            || dispatch.form.purpose != purpose
            || dispatch.form.identity != request.intent.identity
            || request.password_rule.is_some()
        {
            return Err(Failure::ScopeMismatch);
        }
    }
    let bytes = serde_json::to_vec(&(
        "portal-authority-binding-v1",
        scope,
        request.intent,
        request.authority_ref,
        operation,
        request.credential,
        request.session,
        request.dispatch,
        request.password_rule == Some(PasswordRule::DefaultStrong),
    ))
    .map_err(|_| Failure::InvalidInput)?;
    Ok((format!("{:x}", Sha256::digest(bytes)), operation))
}

fn now_ms() -> i64 {
    i64::try_from(time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        lock_release::wait_for_lock_release,
        portal_credentials::{
            Identity, Realm,
            broker::{CredentialVersion, Dispatch, FormWitness, Intent, Purpose, Session},
        },
    };
    use uuid::Uuid;

    fn id_string() -> String {
        Uuid::new_v4().to_string()
    }

    fn fixture() -> (Intent, CredentialVersion, Dispatch) {
        let identity = Identity {
            origin: "https://careers.example.com".into(),
            realm: Realm::Single,
            account: "synthetic-account".into(),
        };
        let dispatch = Dispatch {
            action_id: id_string(),
            seq: 4,
            deadline: now_ms() + 20_000,
            form: FormWitness {
                session: Session {
                    session_id: id_string(),
                    grant_revision: 3,
                },
                identity: identity.clone(),
                purpose: Purpose::SignIn,
                page_ref: id_string(),
                witness_ref: id_string(),
                form_digest: "a".repeat(64),
                destination: "https://careers.example.com/login".into(),
                top_level: true,
            },
        };
        let intent = Intent {
            attempt_ref: id_string(),
            authority_ref: id_string(),
            revision: 3,
            purpose: Purpose::SignIn,
            identity,
        };
        let credential = CredentialVersion {
            credential_ref: id_string(),
            credential_revision: 2,
        };
        (intent, credential, dispatch)
    }

    fn sign_in<'a>(
        intent: &'a Intent,
        credential: &'a CredentialVersion,
        dispatch: &'a Dispatch,
    ) -> Claim<'a> {
        Claim {
            intent,
            authority_ref: &intent.authority_ref,
            operation: Operation::FillSignIn,
            credential: Some(credential),
            session: Some(&dispatch.form.session),
            dispatch: Some(dispatch),
            password_rule: None,
        }
    }

    #[test]
    fn exact_claim_is_recorded_before_effect_and_cannot_replay_after_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let goal = id_string();
        let db = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
        let (intent, credential, dispatch) = fixture();
        let request = || sign_in(&intent, &credential, &dispatch);
        // A claim on recorded authority takes this fence and drops it on return.
        let fence = dir
            .path()
            .join(format!("portal-authority-{}.lock", intent.authority_ref));
        let expiry = dispatch.deadline;
        assert_eq!(
            db.with_claim(request(), |_| panic!("unreviewed effect")),
            Err::<(), _>(Failure::AuthorityRequired)
        );
        db.record_reviewed_claim(request(), Access::Person, expiry)
            .unwrap();
        let mut changed = dispatch.clone();
        changed.form.witness_ref = id_string();
        let result = db.with_claim(sign_in(&intent, &credential, &changed), |_| -> Result<()> {
            panic!("different witness must not dispatch")
        });
        assert_eq!(result, Err(Failure::AuthorityRequired));
        assert_eq!(
            db.record_reviewed_claim(
                sign_in(&intent, &credential, &changed),
                Access::Person,
                expiry
            ),
            Err(Failure::Conflict)
        );
        let other_goal = id_string();
        let other = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&other_goal));
        wait_for_lock_release(&fence);
        assert_eq!(
            other.with_claim(request(), |_| panic!("different goal")),
            Err::<(), _>(Failure::AuthorityRequired)
        );
        wait_for_lock_release(&fence);
        let result = db.with_claim(request(), |access| {
            assert_eq!(access, Access::Person);
            let reopen = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
            assert_eq!(
                reopen.with_claim(request(), |_| panic!("concurrent effect")),
                Err::<(), _>(Failure::Conflict)
            );
            Err::<(), _>(Failure::Uncertain)
        });
        assert_eq!(result, Err(Failure::Uncertain));

        let reopen = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
        reopen
            .record_reviewed_claim(request(), Access::Person, expiry)
            .unwrap();
        wait_for_lock_release(&fence);
        assert_eq!(
            reopen.with_claim(request(), |_| panic!("replayed effect")),
            Err::<(), _>(Failure::BudgetExhausted)
        );
    }

    #[test]
    fn revocation_blocks_fresh_claims_and_cannot_be_cleared_by_review_replay() {
        let dir = tempfile::tempdir().unwrap();
        let goal = id_string();
        let db = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
        let (intent, credential, dispatch) = fixture();
        let request = || sign_in(&intent, &credential, &dispatch);
        db.record_reviewed_claim(request(), Access::Person, dispatch.deadline)
            .unwrap();
        db.revoke(&intent.authority_ref, intent.revision).unwrap();
        let reopen = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
        assert_eq!(
            reopen.with_claim(request(), |_| panic!("revoked effect")),
            Err::<(), _>(Failure::Revoked)
        );
        assert_eq!(
            reopen.record_reviewed_claim(request(), Access::Person, dispatch.deadline),
            Err(Failure::Revoked)
        );
    }

    #[test]
    fn expired_review_and_different_operation_do_not_enter_a_callback() {
        let dir = tempfile::tempdir().unwrap();
        let goal = id_string();
        let db = AuthorityLedger::new(dir.path(), OwnerScope::Goal(&goal));
        let (intent, credential, dispatch) = fixture();
        assert_eq!(
            db.record_reviewed_claim(
                sign_in(&intent, &credential, &dispatch),
                Access::Person,
                now_ms() - 1
            ),
            Err(Failure::AuthorityExpired),
        );
        let mut request = sign_in(&intent, &credential, &dispatch);
        request.operation = Operation::ActivateRegistration;
        assert_eq!(
            db.with_claim(request, |_| panic!("different operation")),
            Err::<(), _>(Failure::ScopeMismatch)
        );
    }
}
