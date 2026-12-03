use crate::{
    goal_drafts::{
        ConfirmDraft, DraftCode, DraftError, DraftReceipt, DraftStatus, ProposedGoal,
        SelectedDraft, fingerprint,
    },
    goal_store::{GoalStore, insert_new_goal, validate_schema},
    goals::{CreateGoalInput, ErrorCode, normalize_input, validate_id},
    store_file::{FileError, StoreFile, directory_exists},
};
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

const FILE: &str = "goal-drafts.sqlite3";
const APP_ID: i64 = 0x4b474446;
const TABLE: &str = "CREATE TABLE goal_drafts (request_id TEXT PRIMARY KEY NOT NULL, goal_id TEXT UNIQUE NOT NULL, original_digest BLOB NOT NULL CHECK(length(original_digest)=32), status TEXT NOT NULL CHECK(status IN ('pending','confirmed','declined')), title TEXT NOT NULL, aim TEXT) STRICT";
const INDEX: &str =
    "CREATE UNIQUE INDEX one_pending_goal_draft ON goal_drafts((1)) WHERE status='pending'";

impl From<FileError> for DraftError {
    fn from(_: FileError) -> Self {
        DraftCode::Unavailable.into()
    }
}
fn unavailable() -> DraftError {
    DraftCode::Unavailable.into()
}

// Keep the preflight connection SQLite-owned. Closing a regular Unix File can
// drop another transaction's process-wide locks on the same inode.
fn existing_header(path: &Path, file: &StoreFile) -> Result<(), DraftError> {
    if fs::symlink_metadata(path).map_err(|_| unavailable())?.len() < 100 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        file.rollback_header(&db, false)?;
    }
    #[cfg(not(unix))]
    {
        file.rollback_header(false)?;
    }
    Ok(())
}

pub struct GoalDraftStore {
    directory: PathBuf,
}
struct Stored {
    receipt: DraftReceipt,
    original: Vec<u8>,
}
#[derive(Clone, Copy)]
enum Schema {
    Main,
    Attached,
}
impl Schema {
    fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Attached => "drafts",
        }
    }
}

fn exists(directory: &Path, leaf: &str) -> Result<bool, DraftError> {
    if !directory_exists(directory)? {
        return Ok(false);
    }
    let path = directory.join(leaf);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                match fs::symlink_metadata(directory.join(format!("{leaf}{suffix}"))) {
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    _ => return Err(unavailable()),
                }
            }
            if !matches!(fs::symlink_metadata(path),Err(ref e) if e.kind()==ErrorKind::NotFound) {
                return Err(unavailable());
            }
            Ok(false)
        }
        _ => Err(unavailable()),
    }
}

fn initialize(directory: &Path) -> Result<(), DraftError> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory).map_err(|_| unavailable())?;
    if !directory_exists(directory)? {
        return Err(unavailable());
    }
    // Publish only a fully initialized file. A process interrupted here cannot leave
    // an empty file at the normal draft path or replace a competing first writer.
    let staging = tempfile::Builder::new()
        .prefix(".goal-draft-init-")
        .tempfile_in(directory)
        .map_err(|_| unavailable())?
        .into_temp_path();
    {
        let mut db = Connection::open_with_flags(
            &staging,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        durable(&db, "main")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(TABLE, [])?;
        tx.execute(INDEX, [])?;
        tx.pragma_update(None, "application_id", APP_ID)?;
        tx.pragma_update(None, "user_version", 1)?;
        tx.commit()?;
    }
    match staging.persist_noclobber(directory.join(FILE)) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(unavailable()),
    }
}

fn connection(
    directory: &Path,
    write: bool,
    create: bool,
) -> Result<Option<(Connection, StoreFile)>, DraftError> {
    if !exists(directory, FILE)? {
        if !create {
            return Ok(None);
        }
        initialize(directory)?;
    }
    let file = StoreFile::bind(directory, FILE, true)?;
    if fs::symlink_metadata(directory.join(FILE))
        .map_err(|_| unavailable())?
        .len()
        < 100
    {
        return Err(unavailable());
    }
    #[cfg(not(unix))]
    file.rollback_header(false)?;
    let recover = !write && has_recoverable_journal(directory, &file)?;
    let flags = if write || recover {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    };
    let db = Connection::open_with_flags(
        directory.join(FILE),
        flags | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    #[cfg(unix)]
    file.rollback_header(&db, false)?;
    if recover {
        require_draft_header(&db)?;
        file.recheck()?;
        // SQLite can physically undo an interrupted transaction. SQL issued by
        // this reader remains restricted to queries.
        db.execute_batch("PRAGMA query_only=ON")?;
    }
    db.busy_timeout(Duration::from_millis(500))?;
    if write {
        durable(&db, "main")?;
    }
    file.recheck()?;
    Ok(Some((db, file)))
}

fn require_draft_header(db: &Connection) -> Result<(), DraftError> {
    let mut header = [0; 100];
    if crate::sqlite_header::read_header(db, c"main", &mut header).map_err(|_| unavailable())?
        != crate::sqlite_header::HeaderRead::Present
        || &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || header[60..64] != 1_i32.to_be_bytes()
        || header[68..72] != (APP_ID as i32).to_be_bytes()
    {
        return Err(unavailable());
    }
    Ok(())
}

fn has_recoverable_journal(directory: &Path, file: &StoreFile) -> Result<bool, DraftError> {
    use std::io::Read;
    let name = "goal-drafts.sqlite3-journal";
    let path = directory.join(name);
    let meta = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        result => result.map_err(|_| unavailable())?,
    };
    let journal = StoreFile::bind(directory, name, true)?;
    if meta.len() <= 512 {
        return Ok(false);
    }
    let mut magic = [0; 8];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|_| unavailable())?;
    journal.recheck()?;
    if magic != [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7] {
        return Ok(false);
    }
    let db = Connection::open_with_flags(
        directory.join(FILE),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    #[cfg(unix)]
    file.rollback_header(&db, false)?;
    require_draft_header(&db)?;
    file.recheck()?;
    Ok(true)
}

fn durable(db: &Connection, schema: &str) -> Result<(), DraftError> {
    let mode: String = db.query_row(&format!("PRAGMA {schema}.journal_mode"), [], |r| r.get(0))?;
    if mode != "delete" {
        return Err(unavailable());
    }
    db.execute_batch(&format!("PRAGMA {schema}.synchronous=EXTRA"))?;
    let sync: i64 = db.query_row(&format!("PRAGMA {schema}.synchronous"), [], |r| r.get(0))?;
    if sync != 3 {
        return Err(unavailable());
    }
    Ok(())
}

fn validate(db: &Connection, schema: Schema) -> Result<(), DraftError> {
    let s = schema.name();
    let version: i64 = db.query_row(&format!("PRAGMA {s}.user_version"), [], |r| r.get(0))?;
    let app: i64 = db.query_row(&format!("PRAGMA {s}.application_id"), [], |r| r.get(0))?;
    let mode: String = db.query_row(&format!("PRAGMA {s}.journal_mode"), [], |r| r.get(0))?;
    let check: String = db.query_row(&format!("PRAGMA {s}.quick_check(1)"), [], |r| r.get(0))?;
    let mut query = db.prepare(&format!(
        "SELECT name,sql FROM {s}.sqlite_schema ORDER BY name LIMIT 5"
    ))?;
    let objects = query
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let expected = [
        ("goal_drafts".into(), Some(TABLE.into())),
        ("one_pending_goal_draft".into(), Some(INDEX.into())),
        ("sqlite_autoindex_goal_drafts_1".into(), None),
        ("sqlite_autoindex_goal_drafts_2".into(), None),
    ];
    if version != 1 || app != APP_ID || mode != "delete" || check != "ok" || objects != expected {
        return Err(unavailable());
    }
    Ok(())
}

fn query_draft(
    db: &Connection,
    schema: Schema,
    id: Option<&str>,
) -> Result<Option<Stored>, DraftError> {
    let filter = if id.is_some() {
        "request_id=?1"
    } else {
        "status='pending'"
    };
    let query_text = format!(
        "SELECT request_id,goal_id,original_digest,status,title,aim
         FROM {}.goal_drafts WHERE {filter} LIMIT 2",
        schema.name()
    );
    let mut query = db.prepare(&query_text)?;
    let mut rows = query.query(rusqlite::params_from_iter(id))?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let request_id: String = row.get(0)?;
    let goal_id: String = row.get(1)?;
    let original: Vec<u8> = row.get(2)?;
    let state: String = row.get(3)?;
    let title: String = row.get(4)?;
    let aim: Option<String> = row.get(5)?;
    let status = match state.as_str() {
        "pending" => DraftStatus::Pending,
        "confirmed" => DraftStatus::Confirmed,
        "declined" => DraftStatus::Declined,
        _ => return Err(unavailable()),
    };
    let checked = normalize_input(CreateGoalInput {
        id: goal_id.clone(),
        title: title.clone(),
        aim: aim.clone(),
    })
    .map_err(|_| unavailable())?;
    if validate_id(&request_id).is_err()
        || request_id == goal_id
        || original.len() != 32
        || title != checked.title
        || aim != checked.aim
        || (status != DraftStatus::Confirmed
            && fingerprint(&title, aim.as_deref()).as_slice() != original)
        || rows.next()?.is_some()
    {
        return Err(unavailable());
    }
    Ok(Some(Stored {
        receipt: DraftReceipt {
            version: 1,
            status,
            request_id,
            goal_id,
            title,
            aim,
        },
        original,
    }))
}

impl GoalDraftStore {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            directory: directory.as_ref().to_owned(),
        }
    }
    fn verified(&self, receipt: DraftReceipt) -> Result<DraftReceipt, DraftError> {
        if receipt.status == DraftStatus::Confirmed {
            let file = StoreFile::bind(&self.directory, "goals.sqlite3", true)?;
            existing_header(&self.directory.join("goals.sqlite3"), &file)?;
            let goal = GoalStore::new(&self.directory)
                .get_existing_goal(&receipt.goal_id)
                .map_err(|_| unavailable())?;
            if goal.title != receipt.title || goal.aim != receipt.aim {
                return Err(unavailable());
            }
            file.recheck()?;
        }
        Ok(receipt)
    }
    fn read(&self, id: Option<&str>) -> Result<Option<DraftReceipt>, DraftError> {
        let Some((mut db, file)) = connection(&self.directory, false, false)? else {
            return Ok(None);
        };
        let tx = db.transaction()?;
        validate(&tx, Schema::Main)?;
        let result = query_draft(&tx, Schema::Main, id)?;
        file.recheck()?;
        tx.rollback()?;
        result.map(|s| self.verified(s.receipt)).transpose()
    }
    pub fn pending(&self) -> Result<Option<DraftReceipt>, DraftError> {
        self.read(None)
    }
    pub fn lookup(&self, id: &str) -> Result<Option<DraftReceipt>, DraftError> {
        validate_id(id).map_err(|_| DraftCode::InvalidRequest)?;
        self.read(Some(id))
    }
    pub fn stage(&self, proposal: ProposedGoal) -> Result<DraftReceipt, DraftError> {
        let (mut db, file) = connection(&self.directory, true, true)?.ok_or_else(unavailable)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate(&tx, Schema::Main)?;
        let digest = fingerprint(&proposal.title, proposal.aim.as_deref());
        if let Some(prior) = query_draft(&tx, Schema::Main, Some(&proposal.request_id))? {
            if prior.original.as_slice() != digest {
                return Err(DraftCode::RequestConflict.into());
            }
            file.recheck()?;
            tx.rollback()?;
            return self.verified(prior.receipt);
        }
        if query_draft(&tx, Schema::Main, None)?.is_some() {
            return Err(DraftCode::DraftPending.into());
        }
        let mut goal_id = Uuid::new_v4().to_string();
        while goal_id == proposal.request_id {
            goal_id = Uuid::new_v4().to_string();
        }
        let receipt = DraftReceipt {
            version: 1,
            status: DraftStatus::Pending,
            request_id: proposal.request_id,
            goal_id,
            title: proposal.title,
            aim: proposal.aim,
        };
        tx.execute(
            "INSERT INTO main.goal_drafts VALUES(?1,?2,?3,'pending',?4,?5)",
            params![
                receipt.request_id,
                receipt.goal_id,
                digest.as_slice(),
                receipt.title,
                receipt.aim
            ],
        )?;
        file.recheck()?;
        tx.commit()?;
        Ok(receipt)
    }
    pub fn decline(&self, input: SelectedDraft) -> Result<DraftReceipt, DraftError> {
        input.validate()?;
        let (mut db, file) =
            connection(&self.directory, true, false)?.ok_or(DraftCode::RequestConflict)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate(&tx, Schema::Main)?;
        let mut result = query_draft(&tx, Schema::Main, Some(&input.request_id))?
            .ok_or(DraftCode::RequestConflict)?
            .receipt;
        if result.goal_id != input.goal_id || result.status == DraftStatus::Confirmed {
            return Err(DraftCode::RequestConflict.into());
        }
        tx.execute(
            "UPDATE main.goal_drafts SET status='declined' WHERE request_id=?1",
            [&input.request_id],
        )?;
        result.status = DraftStatus::Declined;
        file.recheck()?;
        tx.commit()?;
        Ok(result)
    }
    pub fn confirm(&self, input: ConfirmDraft) -> Result<DraftReceipt, DraftError> {
        self.confirm_at_commit(input, |_| false)
    }
    fn confirm_at_commit(
        &self,
        input: ConfirmDraft,
        interrupt: impl FnOnce(&Connection) -> bool,
    ) -> Result<DraftReceipt, DraftError> {
        let selection = SelectedDraft {
            request_id: input.request_id,
            goal_id: input.goal_id.clone(),
        };
        selection.validate()?;
        let reviewed = normalize_input(CreateGoalInput {
            id: input.goal_id,
            title: input.title,
            aim: input.aim,
        })
        .map_err(|e| DraftError {
            code: DraftCode::InvalidRequest,
            field: e.field,
        })?;
        let prior = self
            .lookup(&selection.request_id)?
            .ok_or(DraftCode::RequestConflict)?;
        if prior.goal_id != selection.goal_id {
            return Err(DraftCode::RequestConflict.into());
        }
        if prior.status != DraftStatus::Pending {
            return confirmed_match(prior, &reviewed);
        }
        let draft = StoreFile::bind(&self.directory, FILE, true)?;
        existing_header(&self.directory.join(FILE), &draft)?;
        let goals = GoalStore::new(&self.directory);
        if exists(&self.directory, "goals.sqlite3")? {
            let existing = StoreFile::bind(&self.directory, "goals.sqlite3", true)?;
            existing_header(&self.directory.join("goals.sqlite3"), &existing)?;
            match goals.get_existing_goal(&reviewed.id) {
                Ok(_) => (),
                Err(e) if e.code == ErrorCode::GoalNotFound => (),
                Err(_) => return Err(unavailable()),
            }
            existing.recheck()?;
        }
        let mut db = goals.connection().map_err(|_| unavailable())?;
        let goal = StoreFile::bind(&self.directory, "goals.sqlite3", true)?;
        #[cfg(unix)]
        goal.rollback_header(&db, false)?;
        #[cfg(not(unix))]
        goal.rollback_header(false)?;
        let draft_path = self.directory.join(FILE);
        let mut draft_uri = tauri::Url::from_file_path(&draft_path).map_err(|_| unavailable())?;
        draft_uri.set_query(Some("mode=rw"));
        db.execute("ATTACH DATABASE ?1 AS drafts", [draft_uri.as_str()])?;
        #[cfg(unix)]
        {
            let mut attached = [0; 100];
            let result = crate::sqlite_header::read_header(&db, c"drafts", &mut attached)
                .map_err(|_| unavailable())?;
            if result != crate::sqlite_header::HeaderRead::Present
                || &attached[..16] != b"SQLite format 3\0"
                || attached[18..20] != [1, 1]
                || attached[60..64] != 1_i32.to_be_bytes()
                || attached[68..72] != (APP_ID as i32).to_be_bytes()
            {
                return Err(unavailable());
            }
        }
        durable(&db, "main")?;
        durable(&db, "drafts")?;
        let paths = db
            .prepare("PRAGMA database_list")?
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (alias, expected) in [
            ("main", self.directory.join("goals.sqlite3")),
            ("drafts", draft_path),
        ] {
            let path = paths
                .iter()
                .find(|(name, _)| name == alias)
                .ok_or_else(unavailable)?;
            if fs::canonicalize(&path.1).map_err(|_| unavailable())?
                != fs::canonicalize(expected).map_err(|_| unavailable())?
            {
                return Err(unavailable());
            }
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate(&tx, Schema::Attached)?;
        let version: i64 = tx.query_row("PRAGMA main.user_version", [], |row| row.get(0))?;
        if version != 1 {
            return Err(unavailable());
        }
        validate_schema(&tx).map_err(|_| unavailable())?;
        let mut record = query_draft(&tx, Schema::Attached, Some(&selection.request_id))?
            .ok_or(DraftCode::RequestConflict)?
            .receipt;
        if record.goal_id != reviewed.id {
            return Err(DraftCode::RequestConflict.into());
        }
        if record.status != DraftStatus::Pending {
            tx.rollback()?;
            return confirmed_match(self.verified(record)?, &reviewed);
        }
        let collision: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM main.goals WHERE id=?1)",
            [&reviewed.id],
            |r| r.get(0),
        )?;
        if collision {
            return Err(DraftCode::RequestConflict.into());
        }
        insert_new_goal(&tx, &reviewed).map_err(|_| unavailable())?;
        let updated = tx.execute(
            "UPDATE drafts.goal_drafts SET status='confirmed',title=?1,aim=?2
             WHERE request_id=?3 AND goal_id=?4 AND status='pending'",
            params![
                reviewed.title,
                reviewed.aim,
                record.request_id,
                record.goal_id
            ],
        )?;
        if updated != 1 {
            return Err(unavailable());
        }
        if interrupt(&tx) {
            return Err(unavailable());
        }
        goal.recheck()?;
        draft.recheck()?;
        tx.commit()?;
        record.status = DraftStatus::Confirmed;
        record.title = reviewed.title;
        record.aim = reviewed.aim;
        Ok(record)
    }
}
fn confirmed_match(
    receipt: DraftReceipt,
    reviewed: &CreateGoalInput,
) -> Result<DraftReceipt, DraftError> {
    if receipt.status == DraftStatus::Confirmed
        && receipt.title == reviewed.title
        && receipt.aim == reviewed.aim
    {
        Ok(receipt)
    } else {
        Err(DraftCode::RequestConflict.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_foreign_store_and_unrecognized_recovery_pair_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE unrelated(note TEXT); PRAGMA user_version=1")
            .unwrap();
        drop(db);
        let journal = dir.path().join("goal-drafts.sqlite3-journal");
        let mut unrelated = vec![0; 1024];
        unrelated[..8].copy_from_slice(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]);
        fs::write(&journal, &unrelated).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for file in [&path, &journal] {
                fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
            }
        }
        let before = fs::read(&path).unwrap();
        assert_eq!(
            GoalDraftStore::new(dir.path()).pending().unwrap_err().code,
            DraftCode::Unavailable
        );
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(fs::read(journal).unwrap(), unrelated);
    }
    use std::{
        io::{Read, Write},
        process::{Command, Stdio},
    };

    #[test]
    #[ignore = "child of the owned two-store interruption test"]
    fn interrupted_confirmation_child() {
        let mut input = String::new();
        std::io::stdin()
            .take(256)
            .read_to_string(&mut input)
            .unwrap();
        let (token, request, goal): (Uuid, Uuid, Uuid) = serde_json::from_str(&input).unwrap();
        let dir = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(
            dir.parent().unwrap(),
            std::env::temp_dir().canonicalize().unwrap()
        );
        assert!(
            dir.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("attached-goal-confirmation-")
        );
        assert_eq!(
            fs::read_to_string(dir.join("fixture-owner")).unwrap(),
            token.to_string()
        );
        let store = GoalDraftStore::new(&dir);
        let _ = store.confirm_at_commit(
            ConfirmDraft {
                request_id: request.to_string(),
                goal_id: goal.to_string(),
                title: "Uncommitted edit".into(),
                aim: None,
            },
            |db| {
                db.cache_flush().unwrap();
                std::process::exit(86);
            },
        );
        panic!("child never reached the dirty attached transaction");
    }

    #[test]
    fn abrupt_process_exit_preserves_both_stores_and_the_original_request() {
        let dir = tempfile::Builder::new()
            .prefix("attached-goal-confirmation-")
            .tempdir()
            .unwrap();
        let root = dir.path();
        let request = Uuid::new_v4();
        let token = Uuid::new_v4();
        fs::write(root.join("fixture-owner"), token.to_string()).unwrap();
        let store = GoalDraftStore::new(root);
        let original = || ProposedGoal {
            request_id: request.to_string(),
            title: "Original proposal".into(),
            aim: None,
        };
        let pending = store.stage(original()).unwrap();
        let goals = GoalStore::new(root);
        assert!(goals.get_today().unwrap().recent_goal.is_none());
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "goal_draft_store::tests::interrupted_confirmation_child",
                "--ignored",
            ])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            serde_json::to_string(&(token, request, &pending.goal_id)).unwrap()
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            output.status.code(),
            Some(86),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for file in ["goals.sqlite3-journal", "goal-drafts.sqlite3-journal"] {
            let journal = fs::read(root.join(file)).unwrap();
            assert!(journal.len() > 512);
            assert_eq!(
                &journal[..8],
                &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
            );
        }
        // Normal Today and read-only request lookup each let SQLite settle its
        // owned hot journal. No CLI restaging or renewed confirmation is needed.
        assert!(
            GoalStore::new(root)
                .get_today()
                .unwrap()
                .recent_goal
                .is_none()
        );
        assert_eq!(
            store.lookup(&request.to_string()).unwrap(),
            Some(pending.clone())
        );
        assert_eq!(
            goals.get_existing_goal(&pending.goal_id).unwrap_err().code,
            ErrorCode::GoalNotFound
        );
        let confirmed = store
            .confirm(ConfirmDraft {
                request_id: request.to_string(),
                goal_id: pending.goal_id.clone(),
                title: "Reviewed after restart".into(),
                aim: Some("Edited locally".into()),
            })
            .unwrap();
        assert_eq!(confirmed.status, DraftStatus::Confirmed);
        assert_eq!(
            goals.get_existing_goal(&pending.goal_id).unwrap().title,
            confirmed.title
        );
    }
    #[test]
    fn both_sqlite_changes_roll_back_before_commit_and_retry_uses_the_same_identity() {
        let directory = tempfile::tempdir().unwrap();
        let store = GoalDraftStore::new(directory.path());
        let row = store
            .stage(ProposedGoal {
                request_id: Uuid::new_v4().to_string(),
                title: "Initial".into(),
                aim: None,
            })
            .unwrap();
        let reviewed = || ConfirmDraft {
            request_id: row.request_id.clone(),
            goal_id: row.goal_id.clone(),
            title: "Reviewed".into(),
            aim: Some("Final text".into()),
        };
        assert_eq!(
            store
                .confirm_at_commit(reviewed(), |_| true)
                .unwrap_err()
                .code,
            DraftCode::Unavailable
        );
        assert_eq!(store.lookup(&row.request_id).unwrap().unwrap(), row);
        let goals = GoalStore::new(directory.path());
        assert_eq!(
            goals.get_existing_goal(&row.goal_id).unwrap_err().code,
            ErrorCode::GoalNotFound
        );
        assert_eq!(
            store.confirm(reviewed()).unwrap().status,
            DraftStatus::Confirmed
        );
        assert_eq!(
            goals
                .get_existing_goal(&row.goal_id)
                .unwrap()
                .aim
                .as_deref(),
            Some("Final text")
        );
    }
}
