//! The first save of an ordinary store: what is under its name, how it is
//! created or filled, and how a save which was stopped is ended.

use crate::{
    publication::{Placed, PublicationError, Stage},
    sqlite_header::{HeaderRead, read_header},
    stopped_save::{
        Journal, Refusal, Rule, absent, change_counter, end_by_rule, judge_steadily,
        left_by_this_store, read_journal,
    },
    store_file::Witness,
};
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

/// One ordinary store, as it describes itself.
#[derive(Debug, Clone, Copy)]
pub struct OrdinaryStore<'a> {
    /// The folder under the data folder, or "" for the data folder itself.
    pub folder: &'a str,
    pub file_name: &'a str,
    /// The store's own SQLite application id, or 0 for a store without one.
    pub application_id: i64,
    /// The format versions the store accepts. A new store gets the last one.
    pub versions: &'a [i64],
    /// Only its owner may read it; otherwise no one else may write it. Modes are
    /// not checked on Windows.
    pub owner_only: bool,
}

/// What is under a store's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// Neither the file nor a side file: nothing was saved.
    Nothing,
    /// A first save which did not finish. It holds nothing, so a reader answers
    /// as for [`Found::Nothing`], writes nothing and waits for nothing.
    ///
    /// One case is saved all the same: a first save which was half of a save
    /// over two files, stopped after their shared journal was removed and
    /// before this store's own was. Only ending the save shows its content, so
    /// a store which takes part in such a save is ended before it is read.
    UnfinishedFirstSave,
    /// Anything else. The store's own checks accept or refuse it.
    Store,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Created {
    /// This call saved the new store, with what the caller added.
    New,
    /// There was already something which is not an unfinished first save, and
    /// this call wrote nothing into it. The store's own checks open or refuse it.
    AlreadyThere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateError {
    /// Another connection is still saving the store. Ask again once it is done.
    Busy,
    /// This call cannot say that it saved the store. Look again before any
    /// claim about what is there.
    Failed,
}

impl From<rusqlite::Error> for CreateError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            _ => Self::Failed,
        }
    }
}

impl From<PublicationError> for CreateError {
    fn from(_: PublicationError) -> Self {
        Self::Failed
    }
}

impl OrdinaryStore<'_> {
    /// The folder which holds the store, under the data folder.
    pub fn directory(&self, root: &Path) -> PathBuf {
        if self.folder.is_empty() {
            root.to_owned()
        } else {
            root.join(self.folder)
        }
    }

    /// Say what is under the store's name. It writes nothing and takes no lock.
    pub fn look(&self, root: &Path) -> Found {
        let directory = self.directory(root);
        let file = directory.join(self.file_name);
        // The side files first: SQLite makes none before the store's own file.
        let no_side_file = ["-journal", "-wal", "-shm"]
            .iter()
            .all(|suffix| absent(&self.side_file(&directory, suffix)));
        if no_side_file && absent(&file) {
            Found::Nothing
        } else if self.unfinished(&directory) {
            Found::UnfinishedFirstSave
        } else {
            Found::Store
        }
    }

    /// Create the store, or fill the empty file which a stopped first save left.
    /// `tables` adds what a new store holds, inside one save which also writes
    /// the store's id and version. The store's folder must already exist.
    pub fn create(
        &self,
        root: &Path,
        tables: impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Created, CreateError> {
        Ok(match self.create_and_identify(root, tables)? {
            Some(_) => Created::New,
            None => Created::AlreadyThere,
        })
    }

    /// As [`OrdinaryStore::create`], and say which file this call saved, for a
    /// caller which may only go on with a store of its own. `None` is
    /// [`Created::AlreadyThere`].
    pub fn create_and_identify(
        &self,
        root: &Path,
        tables: impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Option<Witness>, CreateError> {
        let directory = self.directory(root);
        // Another process can take the name between a look and what follows it.
        for _ in 0..3 {
            match self.look(root) {
                Found::Store => return Ok(None),
                Found::UnfinishedFirstSave => return self.fill(&directory, &tables),
                Found::Nothing => match self.publish_new(&directory, &tables)? {
                    Placed::Published(file) => return Ok(Some(file)),
                    Placed::Taken => (),
                    // Take the name itself and fill it as an unfinished first save.
                    Placed::Unsupported => self.claim_name(&directory)?,
                },
            }
        }
        Err(CreateError::Failed)
    }

    /// End a save which a stopped process left behind, by this store's own rule.
    /// Nothing changes without a journal. What a refusal leaves unchanged is
    /// stated at [`crate::stopped_save::end_stopped_save`].
    pub fn end_stopped_save(&self, root: &Path) -> Result<(), Refusal> {
        end_by_rule(&self.directory(root), self.file_name, &self.rule())
    }

    fn rule(&self) -> Rule<'_> {
        Rule {
            application_id: self.application_id,
            versions: Some(self.versions),
            owner_only: self.owner_only,
        }
    }

    fn side_file(&self, directory: &Path, suffix: &str) -> PathBuf {
        directory.join(format!("{}{suffix}", self.file_name))
    }

    /// Whether what is there is provably a first save which holds nothing yet.
    fn unfinished(&self, directory: &Path) -> bool {
        // Another process can roll a leftover back between two reads, which shows
        // a state that was never there.
        judge_steadily(
            directory,
            self.file_name,
            |holds_nothing| *holds_nothing,
            || self.holds_nothing(directory),
        )
    }

    fn holds_nothing(&self, directory: &Path) -> bool {
        let rule = self.rule();
        if !["-wal", "-shm"]
            .iter()
            .all(|suffix| absent(&self.side_file(directory, suffix)))
        {
            return false;
        }
        let Some(witness) = rule.bind(directory, self.file_name) else {
            return false;
        };
        let path = directory.join(self.file_name);
        let Ok(length) = fs::symlink_metadata(&path).map(|found| found.len()) else {
            return false;
        };
        #[cfg(feature = "test-support")]
        crate::pause::looking();
        let journal_path = self.side_file(directory, "-journal");
        let journal = if absent(&journal_path) {
            None
        } else if rule
            .bind(directory, &format!("{}-journal", self.file_name))
            .is_some()
        {
            match read_journal(&journal_path) {
                Ok(journal) => Some(journal),
                Err(_) => return false,
            }
        } else {
            return false;
        };
        let holds_nothing = if length == 0 {
            !journal.is_some_and(|journal| journal == Journal::Unknown || journal.records_pages())
        } else {
            // The same proof as the recovery asks, page size included.
            journal == Some(Journal::FromEmpty)
                && self
                    .first_save_header(&path)
                    .is_some_and(|header| left_by_this_store(&journal_path, &header))
        };
        holds_nothing && witness.recheck().is_ok()
    }

    /// The header, if the file is this store's with no save after its first. It
    /// is read through SQLite's own file, before any SQL, so that nothing is
    /// rolled back and no lock of another connection of this process is dropped.
    fn first_save_header(&self, path: &Path) -> Option<[u8; 72]> {
        let Ok(db) = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ) else {
            return None;
        };
        let mut header = [0; 72];
        (matches!(
            read_header(&db, c"main", &mut header),
            Ok(HeaderRead::Present)
        ) && self.rule().header_is_own(&header)
            && change_counter(&header) == 1)
            .then_some(header)
    }

    fn open_to_write(&self, path: &Path) -> Result<Connection, CreateError> {
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_millis(500))?;
        // A first save keeps every page until it commits. One written earlier
        // would lie behind an empty first page, which no store can be told by.
        db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA cache_spill=OFF")?;
        crate::save_durably(&db, "main")?;
        Ok(db)
    }

    fn save_first(
        &self,
        transaction: rusqlite::Transaction,
        tables: &impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> Result<(), CreateError> {
        let version = self.versions.last().ok_or(CreateError::Failed)?;
        tables(&transaction)?;
        transaction.pragma_update(None, "application_id", self.application_id)?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()?;
        Ok(())
    }

    /// Build the whole store under a private temporary name, then give it its own
    /// name without replacing what may be there.
    fn publish_new(
        &self,
        directory: &Path,
        tables: &impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Placed, CreateError> {
        let store = self
            .file_name
            .strip_suffix(".sqlite3")
            .unwrap_or(self.file_name);
        let stage = Stage::new(directory, &format!(".{store}-init-"))?;
        let staged = directory.join(stage.leaf());
        let mut db = self.open_to_write(&staged)?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        self.save_first(transaction, tables)?;
        db.close().map_err(|_| CreateError::Failed)?;
        stage.verify(directory)?;
        let db = Connection::open_with_flags(
            &staged,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let check: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        db.close().map_err(|_| CreateError::Failed)?;
        if check != "ok" || self.first_save_header(&staged).is_none() {
            return Err(CreateError::Failed);
        }
        #[cfg(feature = "test-support")]
        crate::pause::reached(crate::pause::Stop::BeforePublication);
        let placed = stage.place(directory, self.file_name, None)?;
        #[cfg(feature = "test-support")]
        crate::pause::reached(crate::pause::Stop::Published);
        Ok(placed)
    }

    /// Create the empty file under its own name, for a file system which cannot
    /// rename without replacing. A stop from here on leaves an unfinished first
    /// save. No link is used: a stop before the second name was removed would
    /// leave a file with two, which stays refused.
    fn claim_name(&self, directory: &Path) -> Result<(), CreateError> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(directory.join(self.file_name)) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
            Err(_) => Err(CreateError::Failed),
        }
    }

    /// Fill an unfinished first save in place. Taking SQLite's writer lock rolls
    /// the file back to empty, and only an empty one is written.
    fn fill(
        &self,
        directory: &Path,
        tables: &impl Fn(&Connection) -> rusqlite::Result<()>,
    ) -> Result<Option<Witness>, CreateError> {
        let path = directory.join(self.file_name);
        let witness = self
            .rule()
            .bind(directory, self.file_name)
            .ok_or(CreateError::Failed)?;
        let mut db = self.open_to_write(&path)?;
        let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // No other writer can change the length while this save holds the lock.
        if fs::symlink_metadata(&path)
            .map_err(|_| CreateError::Failed)?
            .len()
            != 0
        {
            return Ok(None);
        }
        witness.recheck().map_err(|_| CreateError::Failed)?;
        self.save_first(transaction, tables)?;
        witness.witness().map(Some).map_err(|_| CreateError::Failed)
    }
}
