//! Lend one existing official vacancy through a Campaign History read.
use super::*;
use std::cell::Cell;

const LEAF: &str = "goal-vacancies.sqlite3";
const RECORD_LIMIT: i64 = 256 * 1024;

unsafe extern "C" {
    fn kareero_sqlite_vacancy_reader_register(
        profile: *const c_char,
        name: *const c_char,
        original_profile: c_int,
        original_main: c_int,
        scope: *mut *mut c_void,
    ) -> c_int;
    fn kareero_sqlite_vacancy_reader_active(db: *mut ffi::sqlite3, scope: *mut c_void) -> c_int;
    fn kareero_sqlite_vacancy_reader_finished(scope: *mut c_void) -> c_int;
}

/// Values compared with the stored catalog. These strings are never executed.
pub struct CampaignVacancySchema {
    pub application_id: i64,
    pub table: &'static str,
    pub index: &'static str,
    pub assessments: &'static str,
    pub browser: &'static str,
}

/// The application has already selected the goal and verified the official
/// observation. Both metadata handles stay borrowed through the close check.
pub struct CampaignVacancyRead<'a> {
    pub profile: &'a Path,
    pub directory: BorrowedFd<'a>,
    pub main: BorrowedFd<'a>,
    pub goal: uuid::Uuid,
    pub listing: &'a str,
    pub vacancy: &'a str,
    pub schema: CampaignVacancySchema,
}

pub struct CampaignVacancyRecord {
    pub checked_ns: i64,
    pub record: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum VacancyReadPhase {
    Reading,
    BeforeClose,
    AfterClose,
}

impl CampaignVacancyRead<'_> {
    fn register(&self, name: &str) -> Result<Registration, PrivateStoreUnavailable> {
        let path = CString::new(self.profile.as_os_str().as_bytes())
            .map_err(|_| PrivateStoreUnavailable)?;
        let name = CString::new(name).map_err(|_| PrivateStoreUnavailable)?;
        let mut raw = null_mut();
        // A successful registration owns its copies of the handles and name.
        let rc = unsafe {
            kareero_sqlite_vacancy_reader_register(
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

    fn lookup(&self, db: &Connection) -> Result<CampaignVacancyRecord, PrivateStoreUnavailable> {
        let schema = &self.schema;
        let header = |name| db.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
        let version = header("user_version")?;
        if !(1..=3).contains(&version)
            || header("application_id")? != schema.application_id
            || !db.query_row(
                "SELECT count(*)=?1+1
                    AND count(*) FILTER (WHERE type='table' AND name='vacancies' AND sql=?2)=1
                    AND count(*) FILTER (WHERE type='index' AND name='goal_vacancies_by_check' AND sql=?3)=1
                    AND count(*) FILTER (WHERE type='table' AND name='vacancy_assessments' AND sql=?4)=(?1>=2)
                    AND count(*) FILTER (WHERE type='table' AND name='browser_assessments' AND sql=?5)=(?1=3)
                 FROM sqlite_schema WHERE sql IS NOT NULL",
                rusqlite::params![version, schema.table, schema.index, schema.assessments, schema.browser],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(PrivateStoreUnavailable);
        }
        Ok(db.query_row(
            "SELECT checked_ns,record FROM vacancies
             WHERE provider='official_campaign' AND goal_id=?1 AND listing_id=?2 AND vacancy_id=?3
             AND length(CAST(record AS BLOB)) BETWEEN 1 AND ?4",
            rusqlite::params![
                self.goal.to_string(),
                self.listing,
                self.vacancy,
                RECORD_LIMIT
            ],
            |row| {
                Ok(CampaignVacancyRecord {
                    checked_ns: row.get(0)?,
                    record: row.get(1)?,
                })
            },
        )?)
    }
}

/// Run the consumer under the original snapshot. A disputed callback or
/// unsuccessful close withholds the entire result, even if it is already built.
pub fn read_original_campaign_vacancy<T>(
    source: CampaignVacancyRead<'_>,
    current: impl Fn(VacancyReadPhase) -> bool,
    read: impl FnOnce(
        CampaignVacancyRecord,
        &dyn Fn() -> Result<(), PrivateStoreUnavailable>,
    ) -> Result<T, PrivateStoreUnavailable>,
) -> Result<T, PrivateStoreUnavailable> {
    let key = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if source.goal.is_nil()
        || !key(source.listing)
        || !key(source.vacancy)
        || !current(VacancyReadPhase::Reading)
    {
        return Err(PrivateStoreUnavailable);
    }
    let name = format!("kareero-private-{}", uuid::Uuid::new_v4().simple());
    let registration = source.register(&name)?;
    let db = open_mail_leaf(&source.profile.join(LEAF), &name)?;
    let mut lock = MailReadLock::acquire(&db, &registration)?;
    // Keep the transaction active up to the connection's own close.
    db.execute_batch("BEGIN DEFERRED")?;
    let mode: String = db.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    if mode != "delete" {
        return Err(PrivateStoreUnavailable);
    }
    let row = source.lookup(&db)?;
    let disputed = Cell::new(false);
    let verify = || {
        // The connection and its registration outlive every borrowed check.
        if disputed.get()
            || !current(VacancyReadPhase::Reading)
            || unsafe { kareero_sqlite_vacancy_reader_active(db.handle(), registration.0.as_ptr()) }
                != ffi::SQLITE_OK
        {
            disputed.set(true);
            return Err(PrivateStoreUnavailable);
        }
        Ok(())
    };
    verify()?;
    let result = read(row, &verify)?;
    verify()?;
    if !current(VacancyReadPhase::BeforeClose) {
        return Err(PrivateStoreUnavailable);
    }
    verify()?;
    lock.release()?;
    drop(lock);
    db.close().map_err(|_| PrivateStoreUnavailable)?;
    // Only the retained metadata and owner remain valid here.
    if !current(VacancyReadPhase::AfterClose)
        || unsafe { kareero_sqlite_vacancy_reader_finished(registration.0.as_ptr()) }
            != ffi::SQLITE_OK
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(result)
}
