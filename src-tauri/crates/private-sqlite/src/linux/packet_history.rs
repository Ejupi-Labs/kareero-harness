//! Read a single saved Campaign packet inside an existing History read.
//! Keep the contact-free lookup and qualified close separate from a writer.
use super::*;
use std::cell::Cell;

const LEAF: &str = "campaign-document-packets.sqlite3";
const RECORD_LIMIT: i64 = 256 * 1024;

unsafe extern "C" {
    fn kareero_sqlite_packet_reader_register(
        profile: *const c_char,
        name: *const c_char,
        original_profile: c_int,
        original_main: c_int,
        scope: *mut *mut c_void,
    ) -> c_int;
    fn kareero_sqlite_packet_reader_active(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
    fn kareero_sqlite_packet_reader_finished(scope: *mut c_void) -> c_int;
}

/// Borrow the same profile and metadata-only main through the entire call.
/// The caller has already entered History and excluded other packet owners.
pub struct CampaignPacketRead<'a> {
    pub profile: &'a Path,
    pub directory: BorrowedFd<'a>,
    pub main: BorrowedFd<'a>,
    pub operation: uuid::Uuid,
    pub application_id: i64,
    pub schema: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PacketReadPhase {
    Reading,
    BeforeClose,
    AfterClose,
}

/// The packet owner verifies the original operation, binding and selection
/// before publishing. No connection or general SQL escapes the reader.
pub struct CampaignPacketRecord {
    pub goal: String,
    pub review_digest: String,
    pub record: String,
}

impl CampaignPacketRead<'_> {
    fn register(&self, name: &str) -> Result<Registration, PrivateStoreUnavailable> {
        let path = CString::new(self.profile.as_os_str().as_bytes())
            .map_err(|_| PrivateStoreUnavailable)?;
        let name = CString::new(name).map_err(|_| PrivateStoreUnavailable)?;
        let mut raw = null_mut();
        // Both metadata handles remain borrowed until after SQLite close.
        // On success the private registration owns its copies and name.
        let rc = unsafe {
            kareero_sqlite_packet_reader_register(
                path.as_ptr(),
                name.as_ptr(),
                self.directory.as_raw_fd(),
                self.main.as_raw_fd(),
                &mut raw,
            )
        };
        if rc != ffi::SQLITE_OK {
            return Err(PrivateStoreUnavailable);
        }
        Ok(Registration(
            NonNull::new(raw).ok_or(PrivateStoreUnavailable)?,
        ))
    }

    fn lookup(&self, db: &Connection) -> Result<CampaignPacketRecord, PrivateStoreUnavailable> {
        let number = |key| db.pragma_query_value(None, key, |row| row.get::<_, i64>(0));
        if number("application_id")? != self.application_id
            || number("user_version")? != 1
            || !db.query_row(
                "SELECT count(*)=1 AND max(type='table' AND name='packet_selections' AND sql=?1)
                               FROM sqlite_schema WHERE sql IS NOT NULL",
                [self.schema],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(db.query_row(
            "SELECT goal,review_digest,record FROM packet_selections
             WHERE operation=?1 AND state='saved' AND length(CAST(goal AS BLOB))=36
             AND length(CAST(review_digest AS BLOB))=64 AND length(CAST(record AS BLOB)) BETWEEN 1 AND ?2",
            rusqlite::params![self.operation.to_string(), RECORD_LIMIT],
            |row| Ok(CampaignPacketRecord{goal:row.get(0)?,review_digest:row.get(1)?,record:row.get(2)?}),
        )?)
    }
}

/// A result stays provisional until the original packet and its caller
/// have both survived release. Keep all checks non-reentrant.
pub fn read_original_campaign_packet<T>(
    source: CampaignPacketRead<'_>,
    current: impl Fn(PacketReadPhase) -> bool,
    read: impl FnOnce(
        CampaignPacketRecord,
        &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    if !current(PacketReadPhase::Reading) || source.operation.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
    let registration = source.register(&name)?;
    let db = open_mail_leaf(&source.profile.join(LEAF), &name)?;
    let mut lock = MailReadLock::acquire(&db, &registration)?;
    // Leave the read transaction open until the connection itself closes.
    db.execute_batch("BEGIN DEFERRED")?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if mode != "delete" {
        return Err(PrivateStoreUnavailable);
    }
    let packet = source.lookup(&db)?;
    let disputed = Cell::new(false);
    let verify = || {
        // The connection and its registration outlive this closure. The VFS
        // checks the actual pager main, snapshot and descriptor lock together.
        if disputed.get()
            || !current(PacketReadPhase::Reading)
            || unsafe { kareero_sqlite_packet_reader_active(db.handle(), registration.0.as_ptr()) }
                != ffi::SQLITE_OK
        {
            disputed.set(true);
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    };
    verify()?;
    let value = read(packet, &verify)?;
    verify()?;
    if !current(PacketReadPhase::BeforeClose) {
        return Err(PrivateStoreUnavailable);
    }
    verify()?;
    lock.release()?;
    drop(lock);
    db.close().map_err(|_| PrivateStoreUnavailable)?;
    // Do not access any SQLite file pointer after the successful close.
    if !current(PacketReadPhase::AfterClose)
        || unsafe { kareero_sqlite_packet_reader_finished(registration.0.as_ptr()) }
            != ffi::SQLITE_OK
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(value)
}
