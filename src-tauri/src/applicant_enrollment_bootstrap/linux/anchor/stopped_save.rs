//! A save which stopped inside a database transaction leaves SQLite's journal
//! active, and the pinned stores never replay one. SQLite's own rollback ends
//! it under the same exclusive custody a save holds.
use super::*;
use private_sqlite::{PreparedPair, PreparedPairCustody, PreparedPairUse, restore_prepared_pair};
use std::os::unix::fs::FileExt;

const JOURNAL_HEADER_BYTES: usize = 28;
// SQLite writes this signature when it syncs the journal, before it changes any
// database page.
const JOURNAL_SIGNATURE_BYTES: usize = 8;
// The header names the size of the database before the transaction, in pages.
const ORIGINAL_SIZE_OFFSET: u64 = 16;

// The same test the pinned database layer applies before it admits a journal.
pub(super) fn journal_active(journal: &File) -> Result<bool, Unconfirmed> {
    if journal.metadata()?.len() == 0 {
        return Ok(false);
    }
    let mut header = [0; JOURNAL_HEADER_BYTES];
    journal.read_exact_at(&mut header, 0)?;
    Ok(header != [0; JOURNAL_HEADER_BYTES])
}

/// Whether the start or an explicit finish may end the transaction which
/// `journal` records. Two active journals are left alone, because their store's
/// record names them: SQLite would delete one beside an empty database, and
/// rolling back one which records no pages would cut the database to nothing.
pub(super) fn interrupted_transaction(
    database: &File,
    journal: &File,
) -> Result<bool, Unconfirmed> {
    if !journal_active(journal)? || database.metadata()?.len() == 0 {
        return Ok(false);
    }
    let mut pages = [0; 4];
    journal.read_exact_at(&mut pages, ORIGINAL_SIZE_OFFSET)?;
    Ok(pages != [0; 4])
}

/// A journal which was never synced has nothing to restore: clearing its header
/// ends it as a completed transaction does. The custody has already admitted
/// this change to both originals.
pub(super) fn end_stopped_transaction(
    journal: &File,
    writable: &File,
    pair: PreparedPair<'_>,
    custody: &impl PreparedPairCustody,
) -> Result<(), Unconfirmed> {
    let mut signature = [0; JOURNAL_SIGNATURE_BYTES];
    journal.read_exact_at(&mut signature, 0)?;
    if signature == [0; JOURNAL_SIGNATURE_BYTES] {
        writable.write_all_at(&[0; JOURNAL_HEADER_BYTES], 0)?;
        writable.sync_all()?;
        return custody
            .originals_current(PreparedPairUse::AfterClose)
            .then_some(())
            .ok_or(Unconfirmed);
    }
    restore_prepared_pair(pair, custody).map_err(|_| Unconfirmed)
}

/// What the start could do for each store. An error means that the result is not
/// confirmed: the store then holds either its earlier state or the finished
/// rollback, because custody is also checked after a change.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct StoreRecovery {
    pub(crate) follow_records: Result<(), Unconfirmed>,
    pub(crate) followed_companies: Result<(), Unconfirmed>,
    pub(crate) reports: Result<(), Unconfirmed>,
    pub(crate) exclusions: Result<(), Unconfirmed>,
    pub(crate) experiences: Result<(), Unconfirmed>,
}

/// Run once before the window opens, so no feature of this process holds these
/// stores. Another process which is saving keeps the account lock, and every
/// step is then refused. A step whose result is not confirmed does not stop the
/// next one.
pub(crate) fn restore_stopped_saves(config: &Path, profile: &Path) -> StoreRecovery {
    // The follow records come first: the other stores are reached through them.
    let follow_records = allocation::restore_stopped_follow_records(config, profile);
    let followed_companies =
        with_original_source_writer(config, profile, |writer| writer.restore_company_store());
    let [reports, exclusions, experiences] = report_store::restore_stopped(config, profile);
    StoreRecovery {
        follow_records,
        followed_companies,
        reports,
        exclusions,
        experiences,
    }
}
