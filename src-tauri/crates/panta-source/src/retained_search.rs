//! Read-only retained-search previews and opt-in admission against the original provider budget.
use crate::{
    AccessError, AttemptKind, ReviewedBrief, SwissLocation,
    budget::{self, Budget},
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use url::Url;
use uuid::Uuid;

const MAX_GOAL_COLLECTIONS: i64 = 16;
const MAX_PROFILE_COLLECTIONS: i64 = 64;
const HEADER_BYTES: usize = 4 * 1024;
const ROW_BYTES: usize = 24 * 1024;
const PAGE_BYTES: usize = 64 * 1024;
const COLLECTION_BYTES: usize = 128 * 1024;
const UNAVAILABLE: AccessError = AccessError::LocalStateUnavailable;

pub(crate) const RETAINED_SCHEMA: &str = "
    ALTER TABLE attempts ADD COLUMN admission_version INTEGER CHECK(admission_version=2);
    UPDATE attempts SET admission_version=2;
    CREATE TRIGGER require_current_admission BEFORE INSERT ON attempts
        WHEN NEW.admission_version IS NULL BEGIN SELECT RAISE(ABORT,'unsupported admission'); END;
    CREATE TABLE retention_store (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        binding BLOB NOT NULL CHECK(length(binding)=32)
    ) STRICT;
    CREATE TABLE retained_collections (
        collection TEXT PRIMARY KEY NOT NULL CHECK(length(collection)=36),
        goal TEXT NOT NULL CHECK(length(goal)=36),
        brief TEXT NOT NULL UNIQUE CHECK(length(brief)=36),
        provider TEXT NOT NULL CHECK(provider='Panta'),
        header BLOB NOT NULL CHECK(length(header) BETWEEN 1 AND 4096),
        created INTEGER NOT NULL CHECK(created>=0)
    ) STRICT;
    CREATE INDEX collections_by_goal ON retained_collections(goal,created,collection);
    CREATE TABLE collection_attempts (
        collection TEXT NOT NULL REFERENCES retained_collections(collection),
        consent TEXT PRIMARY KEY NOT NULL REFERENCES attempts(consent),
        ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 4),
        origin BLOB NOT NULL CHECK(length(origin)=32),
        UNIQUE(collection,ordinal)
    ) STRICT;
";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    terms: String,
    canton: Option<String>,
    location: Option<SwissLocation>,
    internship_only: bool,
}
impl Header {
    fn from_brief(brief: &ReviewedBrief) -> Self {
        Self {
            terms: brief.terms.clone(),
            canton: brief.canton.clone(),
            location: brief.location,
            internship_only: brief.internship_only,
        }
    }
    fn brief(self) -> Result<ReviewedBrief, AccessError> {
        let brief = ReviewedBrief::new(
            &self.terms,
            self.canton.as_deref(),
            self.location,
            self.internship_only,
        )
        .map_err(|_| UNAVAILABLE)?;
        if brief.terms != self.terms {
            return Err(UNAVAILABLE);
        }
        Ok(brief)
    }
}

/// Sizes are SQLite blob lengths or checked producer lengths. Inspect all lengths before
/// copying any page or row. Canonical page bytes already include every attached row.
pub fn validate_collection_lengths(
    header: usize,
    pages: &[(usize, &[usize])],
) -> Result<(), AccessError> {
    if header == 0 || header > HEADER_BYTES || pages.len() > 2 {
        return Err(UNAVAILABLE);
    }
    let mut total = 0usize;
    for &(page, rows) in pages {
        if page == 0 || page > PAGE_BYTES || rows.len() > 5 {
            return Err(UNAVAILABLE);
        }
        let mut row_total = 0usize;
        for &row in rows {
            if row == 0 || row > ROW_BYTES {
                return Err(UNAVAILABLE);
            }
            row_total += row;
        }
        if row_total > page {
            return Err(UNAVAILABLE);
        }
        total += page;
    }
    if total > COLLECTION_BYTES {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct RetainedSearchHeader {
    pub collection: Uuid,
    pub goal: Uuid,
    pub brief_id: Uuid,
    pub start_consent: Uuid,
    pub created: i64,
    pub brief: ReviewedBrief,
}

#[derive(Clone, Debug)]
pub struct ReviewedSearchStart {
    pub consent: Uuid,
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief_id: Uuid,
    pub url: Url,
    pub brief: ReviewedBrief,
    root_identity: [u8; 16],
    ledger_binding: Option<[u8; 32]>,
}
#[derive(Clone, Debug)]
pub struct ChargedSearchStart {
    pub consent: Uuid,
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief_id: Uuid,
}

pub enum CollectionSelection {
    Next {
        collection: Uuid,
        original_read: Uuid,
    },
    Retry {
        collection: Uuid,
        original_read: Uuid,
    },
}

pub(crate) struct RetainedAdmission {
    pub(crate) collection: Uuid,
    goal: Uuid,
    brief: ReviewedBrief,
}

fn check_capacity(db: &Connection, goal: Uuid) -> Result<(), AccessError> {
    let full: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM retained_collections WHERE goal=?1 LIMIT 1 OFFSET ?2)
             OR EXISTS(SELECT 1 FROM retained_collections LIMIT 1 OFFSET ?3)",
        params![
            goal.to_string(),
            MAX_GOAL_COLLECTIONS - 1,
            MAX_PROFILE_COLLECTIONS - 1
        ],
        |r| r.get(0),
    )?;
    if full {
        return Err(AccessError::CollectionCapacity);
    }
    Ok(())
}
impl RetainedAdmission {
    pub(crate) fn admit(
        &self,
        db: &Connection,
        consent: Uuid,
        brief_id: Uuid,
        digest: &[u8; 32],
        now: i64,
    ) -> Result<[u8; 32], AccessError> {
        check_capacity(db, self.goal)?;
        if &operation_key(&self.brief) != digest {
            return Err(UNAVAILABLE);
        }
        let header =
            serde_json::to_vec(&Header::from_brief(&self.brief)).map_err(|_| UNAVAILABLE)?;
        validate_collection_lengths(header.len(), &[])?;
        db.execute("INSERT INTO retained_collections(collection,goal,brief,provider,header,created) VALUES (?1,?2,?3,'Panta',?4,?5)",
            params![self.collection.to_string(),self.goal.to_string(),brief_id.to_string(),header,now])?;
        Ok(start_origin(
            self.collection,
            self.goal,
            brief_id,
            consent,
            now,
            &header,
        ))
    }
}
// The request URL excludes the local workplace filter and goal. Bind their original
// reviewed values independently to the exact charged attempt at admission.
fn start_origin(
    collection: Uuid,
    goal: Uuid,
    brief: Uuid,
    consent: Uuid,
    now: i64,
    header: &[u8],
) -> [u8; 32] {
    Sha256::new()
        .chain_update(b"Panta retained start v1")
        .chain_update(collection.as_bytes())
        .chain_update(goal.as_bytes())
        .chain_update(brief.as_bytes())
        .chain_update(consent.as_bytes())
        .chain_update(now.to_be_bytes())
        .chain_update(header)
        .finalize()
        .into()
}
fn operation_key(brief: &ReviewedBrief) -> [u8; 32] {
    Sha256::digest(brief.first_page_url().as_str().as_bytes()).into()
}

fn uuid(text: &str) -> Result<Uuid, AccessError> {
    let id = Uuid::parse_str(text).map_err(|_| UNAVAILABLE)?;
    if id.to_string() != text {
        return Err(UNAVAILABLE);
    }
    Ok(id)
}

fn shelf(db: &Connection, goal: Uuid) -> Result<Vec<RetainedSearchHeader>, AccessError> {
    let overflow:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM retained_collections WHERE goal=?1 LIMIT 1 OFFSET 16) OR EXISTS(SELECT 1 FROM retained_collections LIMIT 1 OFFSET 64)",[goal.to_string()],|r|r.get(0))?;
    if overflow {
        return Err(UNAVAILABLE);
    }
    // Left joins preserve visible damage; a missing parent or an invalid charge must not
    // be misreported as an empty shelf. Check sizes before extracting any stored blob.
    let mut q=db.prepare("SELECT CASE WHEN length(CAST(c.collection AS BLOB))=36 THEN c.collection END,
        CASE WHEN length(CAST(c.brief AS BLOB))=36 THEN c.brief END,c.created,length(c.header),
        CASE WHEN length(c.header) BETWEEN 1 AND 4096 THEN c.header END,
        CASE WHEN length(CAST(a.consent AS BLOB))=36 THEN a.consent END,
        CASE WHEN length(CAST(a.brief AS BLOB))=36 THEN a.brief END,
        CASE WHEN length(a.operation)=32 THEN a.operation END,a.started,c.provider='Panta',
        CASE WHEN length(x.origin)=32 THEN x.origin END
        FROM retained_collections c LEFT JOIN collection_attempts x ON x.collection=c.collection AND x.ordinal=1
        LEFT JOIN attempts a ON a.consent=x.consent WHERE c.goal=?1 ORDER BY c.created,c.collection LIMIT 16")?;
    let mut rows = q.query([goal.to_string()])?;
    let mut results = Vec::new();
    while let Some(row) = rows.next()? {
        let header_len = usize::try_from(row.get::<_, i64>(3)?).map_err(|_| UNAVAILABLE)?;
        validate_collection_lengths(header_len, &[])?;
        let text = |i| -> Result<&str, AccessError> {
            let r = row.get_ref(i)?.as_str().map_err(|_| UNAVAILABLE)?;
            if r.len() != 36 {
                return Err(UNAVAILABLE);
            }
            Ok(r)
        };
        let collection = uuid(text(0)?)?;
        let brief_id = uuid(text(1)?)?;
        let start_consent = uuid(text(5)?)?;
        if uuid(text(6)?)? != brief_id {
            return Err(UNAVAILABLE);
        }
        let created: i64 = row.get(2)?;
        if created < 0 || row.get::<_, i64>(8)? != created || !row.get::<_, bool>(9)? {
            return Err(UNAVAILABLE);
        }
        let bytes = row.get_ref(4)?.as_blob().map_err(|_| UNAVAILABLE)?;
        if bytes.len() != header_len {
            return Err(UNAVAILABLE);
        }
        if row.get_ref(10)?.as_blob().ok()
            != Some(&start_origin(collection, goal, brief_id, start_consent, created, bytes)[..])
        {
            return Err(UNAVAILABLE);
        }
        let header: Header = serde_json::from_slice(bytes).map_err(|_| UNAVAILABLE)?;
        let brief = header.brief()?;
        if row.get_ref(7)?.as_blob().ok() != Some(&operation_key(&brief)[..]) {
            return Err(UNAVAILABLE);
        }
        results.push(RetainedSearchHeader {
            collection,
            goal,
            brief_id,
            start_consent,
            created,
            brief,
        });
    }
    Ok(results)
}

/// The native owner supplies its app-owned profile and current goal. The guard supplied at
/// charge must keep that scope valid until this synchronous reservation returns.
pub struct RetainedSearches {
    profile: PathBuf,
    pending: Option<ReviewedSearchStart>,
}
impl RetainedSearches {
    pub fn new(profile: &Path) -> Self {
        Self {
            profile: profile.to_owned(),
            pending: None,
        }
    }
    /// Keep the native host's current authorization guard alive across every database
    /// access. A rejected or changed goal retires the process-local consent.
    pub fn with_current_goal<G, T>(
        &mut self,
        goal: Uuid,
        authorize: impl FnOnce(&Path, Uuid) -> Result<G, AccessError>,
        action: impl FnOnce(&mut CurrentRetainedGoal<'_>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        if self.pending.as_ref().is_some_and(|p| p.goal != goal) {
            self.pending = None;
        }
        let _guard = match authorize(&self.profile, goal) {
            Ok(guard) => guard,
            Err(error) => {
                self.pending = None;
                return Err(error);
            }
        };
        action(&mut CurrentRetainedGoal {
            searches: self,
            goal,
        })
    }
    fn list(&self, goal: Uuid) -> Result<Vec<RetainedSearchHeader>, AccessError> {
        self.with_list(goal, Ok)
    }

    fn with_list<T>(
        &self,
        goal: Uuid,
        mut project: impl FnMut(Vec<RetainedSearchHeader>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        let result = budget::snapshot(&self.profile, |db, version| {
            let rows = if version == 1 {
                Vec::new()
            } else {
                shelf(db, goal)?
            };
            project(rows)
        })?;
        match result {
            Some(projection) => Ok(projection),
            None => project(Vec::new()),
        }
    }
    fn review_start(
        &mut self,
        goal: Uuid,
        brief: ReviewedBrief,
        retain: bool,
        now: i64,
    ) -> Result<Option<ReviewedSearchStart>, AccessError> {
        self.pending = None;
        if !retain {
            return Ok(None);
        }
        if now < 0 {
            return Err(AccessError::ClockChanged);
        }
        let origin = budget::ReadOrigin::capture(&self.profile)?;
        let operation = crate::ReadOperation::first(brief.clone());
        let (brief_id, url) = operation.reviewed_identity();
        let key = operation_key(&brief);
        origin.snapshot(&self.profile, |db, v| {
            Budget::check_admission(db, brief_id, &key, AttemptKind::Initial, now)?;
            if v == 2 {
                check_capacity(db, goal)?;
            }
            Ok(())
        })?;
        let review = ReviewedSearchStart {
            consent: Uuid::new_v4(),
            collection: Uuid::new_v4(),
            goal,
            brief_id,
            root_identity: origin.profile,
            ledger_binding: origin.ledger,
            url: url.clone(),
            brief,
        };
        self.pending = Some(review.clone());
        Ok(Some(review))
    }
    /// A charged start alone supplies neither a decoded next page nor a settled retained retry.
    /// The caller can distinguish a missing/unlinked selection from an unreadable budget.
    fn select_predecessor(
        &mut self,
        goal: Uuid,
        selection: CollectionSelection,
    ) -> Result<RetainedSearchHeader, AccessError> {
        self.pending = None;
        let (collection, read) = match selection {
            CollectionSelection::Next {
                collection,
                original_read,
            }
            | CollectionSelection::Retry {
                collection,
                original_read,
            } => (collection, original_read),
        };
        self.list(goal)?
            .into_iter()
            .find(|h| h.collection == collection && h.start_consent == read)
            .ok_or(AccessError::NoCurrentReview)
    }
    fn dismiss(&mut self, consent: Uuid) -> bool {
        if self.pending.as_ref().is_some_and(|p| p.consent == consent) {
            self.pending = None;
            true
        } else {
            false
        }
    }
    fn reserve_start<G>(
        &mut self,
        consent: Uuid,
        now: i64,
        current_scope: impl FnOnce(Uuid) -> Result<G, AccessError>,
    ) -> Result<ChargedSearchStart, AccessError> {
        if self.pending.as_ref().is_none_or(|p| p.consent != consent) {
            return Err(AccessError::NoCurrentReview);
        }
        let p = self.pending.take().ok_or(AccessError::NoCurrentReview)?;
        let _scope = current_scope(p.goal)?;
        crate::budget_file::require_guarded_journal_writer()?;
        if now < 0 {
            return Err(AccessError::ClockChanged);
        }
        if crate::budget_file::profile_identity(&self.profile)? != p.root_identity
            || p.ledger_binding.is_some()
                && crate::budget_file::binding(&self.profile)? != p.ledger_binding
        {
            return Err(UNAVAILABLE);
        }
        let retained = RetainedAdmission {
            collection: p.collection,
            goal: p.goal,
            brief: p.brief,
        };
        let key = operation_key(&retained.brief);
        let mut budget = Budget::open_for(&self.profile, true)?;
        if !budget.matches_review(p.root_identity, p.ledger_binding)? {
            return Err(UNAVAILABLE);
        }
        budget.reserve_with_collection(
            consent,
            p.brief_id,
            &key,
            AttemptKind::Initial,
            now,
            Some(&retained),
        )?;
        Ok(ChargedSearchStart {
            consent,
            collection: p.collection,
            brief_id: p.brief_id,
            goal: p.goal,
        })
    }
}

/// A process-local witness to the provider store observed for a particular saved goal.
pub struct RetainedShelfOrigin {
    goal: Uuid,
    original: budget::PinnedShelf,
}

/// Only available during the native host's protected current-goal call.
pub struct CurrentRetainedGoal<'a> {
    searches: &'a mut RetainedSearches,
    goal: Uuid,
}
impl CurrentRetainedGoal<'_> {
    pub fn list(&self) -> Result<Vec<RetainedSearchHeader>, AccessError> {
        self.searches.list(self.goal)
    }
    /// Compute the reply inside the original store snapshot, before its final custody checks.
    pub fn with_list<T>(
        &self,
        project: impl FnMut(Vec<RetainedSearchHeader>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        self.searches.with_list(self.goal, project)
    }

    pub fn pin_shelf(&self) -> Result<RetainedShelfOrigin, AccessError> {
        Ok(RetainedShelfOrigin {
            goal: self.goal,
            original: budget::PinnedShelf::capture(&self.searches.profile)?,
        })
    }

    pub fn verify_shelf_origin(&self, origin: &RetainedShelfOrigin) -> Result<(), AccessError> {
        if self.goal != origin.goal {
            return Err(AccessError::NoCurrentReview);
        }
        origin.original.verify(&self.searches.profile)
    }

    /// Keep a delayed reply bound to the same store as its initial computation.
    pub fn with_original_list<T>(
        &self,
        origin: &RetainedShelfOrigin,
        project: impl FnOnce(Vec<RetainedSearchHeader>) -> Result<T, AccessError>,
    ) -> Result<T, AccessError> {
        if self.goal != origin.goal {
            return Err(AccessError::NoCurrentReview);
        }
        origin
            .original
            .snapshot(&self.searches.profile, |snapshot| {
                let rows = match snapshot {
                    Some((db, 2)) => shelf(db, self.goal)?,
                    Some((_, 1)) | None => Vec::new(),
                    _ => return Err(AccessError::LocalStateUnavailable),
                };
                project(rows)
            })
    }

    pub fn review_start(
        &mut self,
        brief: ReviewedBrief,
        retain: bool,
        now: i64,
    ) -> Result<Option<ReviewedSearchStart>, AccessError> {
        self.searches.review_start(self.goal, brief, retain, now)
    }
    pub fn select_predecessor(
        &mut self,
        selection: CollectionSelection,
    ) -> Result<RetainedSearchHeader, AccessError> {
        self.searches.select_predecessor(self.goal, selection)
    }
    pub fn dismiss(&mut self, consent: Uuid) -> bool {
        self.searches.dismiss(consent)
    }
    pub fn reserve_start(
        &mut self,
        consent: Uuid,
        now: i64,
    ) -> Result<ChargedSearchStart, AccessError> {
        self.searches.reserve_start(consent, now, |goal| {
            if goal == self.goal {
                Ok(())
            } else {
                Err(AccessError::NoCurrentReview)
            }
        })
    }
}

#[cfg(test)]
#[test]
fn typed_projections_check_individual_lengths_cardinality_and_grouped_bytes_before_use() {
    let row = 24 * 1024;
    let page = 64 * 1024;
    assert!(
        validate_collection_lengths(
            4096,
            &[
                (page, &[row, row, 16 * 1024]),
                (page, &[row, row, 16 * 1024])
            ]
        )
        .is_ok()
    );
    assert!(validate_collection_lengths(4097, &[]).is_err());
    assert!(validate_collection_lengths(1, &[(page, &[row + 1])]).is_err());
    assert!(validate_collection_lengths(1, &[(page + 1, &[row])]).is_err());
    assert!(validate_collection_lengths(1, &[(page, &[row, row, row])]).is_err());
    assert!(validate_collection_lengths(1, &[(page, &[1; 5])]).is_ok());
    assert!(validate_collection_lengths(1, &[(page, &[1; 6])]).is_err());
    assert!(validate_collection_lengths(1, &[(page, &[]), (page, &[]), (1, &[])]).is_err());
}

#[cfg(all(test, target_os = "linux"))]
#[path = "retained_search_tests.rs"]
mod tests;

#[cfg(all(test, not(target_os = "linux")))]
#[test]
fn unqualified_retained_operations_leave_the_original_budget_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut searches = RetainedSearches::new(dir.path());
    let goal = Uuid::new_v4();
    #[cfg(not(windows))]
    {
        let brief = ReviewedBrief::new("software engineer", None, None, false).unwrap();
        assert!(matches!(
            searches.review_start(goal, brief, true, 1),
            Err(AccessError::LocalStateUnavailable)
        ));
        assert!(matches!(
            searches.list(goal),
            Err(AccessError::LocalStateUnavailable)
        ));
    }
    // A qualified passive preview does not qualify confirmation or permit first use.
    let brief = ReviewedBrief::new("software engineer", None, None, false).unwrap();
    let operation = crate::ReadOperation::first(brief.clone());
    let (brief_id, url) = operation.reviewed_identity();
    let review = ReviewedSearchStart {
        consent: Uuid::new_v4(),
        goal,
        collection: Uuid::new_v4(),
        brief_id,
        url: url.clone(),
        brief: brief.clone(),
        root_identity: crate::budget_file::profile_identity(dir.path()).unwrap(),
        ledger_binding: None,
    };
    searches.pending = Some(review.clone());
    let outcome = searches.with_current_goal(
        goal,
        |_, _| Ok(()),
        |current| current.reserve_start(review.consent, 1),
    );
    assert!(matches!(outcome, Err(AccessError::LocalStateUnavailable)));
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    let mut ordinary = Budget::open(dir.path()).unwrap();
    ordinary
        .reserve(
            Uuid::new_v4(),
            Uuid::new_v4(),
            &[1; 32],
            AttemptKind::Initial,
            1,
        )
        .unwrap();
    let path = crate::budget_file::path(dir.path());
    let original = std::fs::read(&path).unwrap();
    #[cfg(not(windows))]
    {
        let bound = budget::ReadOrigin {
            profile: crate::budget_file::profile_identity(dir.path()).unwrap(),
            ledger: crate::budget_file::binding(dir.path()).unwrap(),
        };
        let snapshot = bound.snapshot(dir.path(), |_, _| -> Result<(), AccessError> {
            panic!("an unqualified target opened the retained snapshot")
        });
        assert_eq!(snapshot, Err(AccessError::LocalStateUnavailable));
    }
    let retained = RetainedAdmission {
        collection: review.collection,
        goal,
        brief,
    };
    let outcome = ordinary.reserve_with_collection(
        review.consent,
        brief_id,
        &[2; 32],
        AttemptKind::Initial,
        2,
        Some(&retained),
    );
    assert_eq!(outcome, Err(AccessError::LocalStateUnavailable));
    assert_eq!(std::fs::read(path).unwrap(), original);
}
