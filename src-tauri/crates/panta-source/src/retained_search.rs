//! Read-only retained-search previews and opt-in admission against the original provider budget.
use crate::{
    AccessError, AttemptKind, ReviewedBrief, SwissLocation,
    budget::{self, Budget, Rows},
};
#[cfg(target_os = "linux")]
use crate::{
    ReadOperation,
    budget::ProtectedBudget,
    budget_file::linux::{self, HistoryLayout, ReviewRoot},
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::sync::Arc;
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
    #[cfg(any(test, target_os = "linux"))]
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
#[derive(Clone)]
pub struct ChargedSearchStart {
    pub consent: Uuid,
    pub goal: Uuid,
    pub collection: Uuid,
    pub brief_id: Uuid,
    #[cfg(target_os = "linux")]
    charge: retained_settlement::FirstCharge,
    #[cfg(target_os = "linux")]
    history: Arc<ProtectedBudget>,
    #[cfg(target_os = "linux")]
    entry: Option<RetainedEntryStamp>,
    #[cfg(target_os = "linux")]
    dispatch_claim: Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for ChargedSearchStart {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("ChargedSearchStart")
            .field("consent", &self.consent)
            .field("goal", &self.goal)
            .field("collection", &self.collection)
            .field("brief_id", &self.brief_id)
            .finish()
    }
}

struct PendingStart {
    preview: ReviewedSearchStart,
    #[cfg(target_os = "linux")]
    operation: ReadOperation,
    #[cfg(target_os = "linux")]
    root: Arc<ReviewRoot>,
    #[cfg(target_os = "linux")]
    layout: HistoryLayout,
    #[cfg(target_os = "linux")]
    entry: Option<RetainedEntryStamp>,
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

#[cfg(any(test, target_os = "linux"))]
pub(crate) struct RetainedAdmission {
    pub(crate) collection: Uuid,
    goal: Uuid,
    brief: ReviewedBrief,
}

fn exceeds_capacity(
    db: &Rows<'_>,
    goal: Uuid,
    goal_offset: i64,
    profile_offset: i64,
) -> Result<bool, AccessError> {
    let query = if db.has_removal_index() {
        "SELECT EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                       WHERE goal=?1 AND removed=0 LIMIT 1 OFFSET ?2)
             OR EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                       WHERE removed=0 LIMIT 1 OFFSET ?3)"
    } else {
        "SELECT EXISTS(SELECT 1 FROM retained_collections WHERE goal=?1 LIMIT 1 OFFSET ?2)
             OR EXISTS(SELECT 1 FROM retained_collections LIMIT 1 OFFSET ?3)"
    };
    Ok(db.query_row(
        query,
        params![goal.to_string(), goal_offset, profile_offset],
        |row| row.get(0),
    )?)
}

fn check_capacity(db: &Rows<'_>, goal: Uuid) -> Result<(), AccessError> {
    if exceeds_capacity(
        db,
        goal,
        MAX_GOAL_COLLECTIONS - 1,
        MAX_PROFILE_COLLECTIONS - 1,
    )? {
        return Err(AccessError::CollectionCapacity);
    }
    Ok(())
}
#[cfg(any(test, target_os = "linux"))]
impl RetainedAdmission {
    pub(crate) fn admit(
        &self,
        db: &Rows<'_>,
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

fn shelf(db: &Rows<'_>, goal: Uuid) -> Result<Vec<RetainedSearchHeader>, AccessError> {
    if exceeds_capacity(db, goal, MAX_GOAL_COLLECTIONS, MAX_PROFILE_COLLECTIONS)? {
        return Err(UNAVAILABLE);
    }
    // Left joins preserve visible damage; a missing parent or an invalid charge must not
    // be misreported as an empty shelf. Check sizes before extracting any stored blob.
    let (source, live) = if db.has_removal_index() {
        (
            "retained_collections c INDEXED BY active_collections_by_goal",
            " AND c.removed=0",
        )
    } else {
        ("retained_collections c", "")
    };
    let query = format!(
        "SELECT CASE WHEN length(CAST(c.collection AS BLOB))=36 THEN c.collection END,
        CASE WHEN length(CAST(c.brief AS BLOB))=36 THEN c.brief END,c.created,length(c.header),
        CASE WHEN length(c.header) BETWEEN 1 AND 4096 THEN c.header END,
        CASE WHEN length(CAST(a.consent AS BLOB))=36 THEN a.consent END,
        CASE WHEN length(CAST(a.brief AS BLOB))=36 THEN a.brief END,
        CASE WHEN length(a.operation)=32 THEN a.operation END,a.started,c.provider='Panta',
        CASE WHEN length(x.origin)=32 THEN x.origin END
        FROM {source} LEFT JOIN collection_attempts x ON x.collection=c.collection AND x.ordinal=1
        LEFT JOIN attempts a ON a.consent=x.consent WHERE c.goal=?1{live}
        ORDER BY c.created,c.collection LIMIT 1 OFFSET ?2"
    );
    let mut results = Vec::new();
    for offset in 0..MAX_GOAL_COLLECTIONS {
        let header = db
            .query_row(&query, params![goal.to_string(), offset], |row| {
                Ok(read_header(row, goal))
            })
            .optional()?
            .transpose()?;
        let Some(header) = header else {
            break;
        };
        results.push(header);
    }
    Ok(results)
}

fn read_header(row: &rusqlite::Row<'_>, goal: Uuid) -> Result<RetainedSearchHeader, AccessError> {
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
    Ok(RetainedSearchHeader {
        collection,
        goal,
        brief_id,
        start_consent,
        created,
        brief,
    })
}

/// The native owner supplies its app-owned profile and current goal. The guard supplied at
/// charge must keep that scope valid until this synchronous reservation returns.
pub struct RetainedSearches {
    profile: PathBuf,
    pending: Option<PendingStart>,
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
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.preview.goal != goal)
        {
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
        #[cfg(target_os = "linux")]
        if let Some(budget) = protected_reader(&self.profile)? {
            return budget.read(|rows| project(shelf(rows, goal)?));
        }
        let result = budget::snapshot(&self.profile, |db, version| {
            let rows = if version == 1 {
                Vec::new()
            } else {
                shelf(&Rows::Ordinary(db), goal)?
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
        let operation = crate::ReadOperation::first(brief.clone());
        let (brief_id, url) = operation.reviewed_identity();
        let key = operation_key(&brief);
        #[cfg(target_os = "linux")]
        let (root, layout) = ReviewRoot::pin_protected_review(&self.profile)?;
        #[cfg(target_os = "linux")]
        let root = Arc::new(root);
        #[cfg(target_os = "linux")]
        let protected = if layout == HistoryLayout::Protected {
            Some(ProtectedBudget::open(
                &self.profile,
                Arc::clone(&root),
                false,
            )?)
        } else {
            None
        };
        let legacy = || {
            let origin = budget::ReadOrigin::capture(&self.profile)?;
            origin.snapshot(&self.profile, |db, v| {
                Budget::check_admission(db, brief_id, &key, AttemptKind::Initial, now)?;
                if v == 2 {
                    check_capacity(&Rows::Ordinary(db), goal)?;
                }
                Ok(())
            })?;
            Ok::<_, AccessError>((origin.profile, origin.ledger))
        };
        #[cfg(not(target_os = "linux"))]
        let (root_identity, ledger_binding) = legacy()?;
        #[cfg(target_os = "linux")]
        let (root_identity, ledger_binding) = if let Some(protected) = protected {
            protected.check_start(brief_id, &key, now, |rows| check_capacity(rows, goal))?;
            (
                crate::budget_file::profile_identity(&self.profile)?,
                Some(protected.binding()),
            )
        } else if layout == HistoryLayout::Missing {
            root.verify(&self.profile)?;
            (crate::budget_file::profile_identity(&self.profile)?, None)
        } else {
            legacy()?
        };
        let review = ReviewedSearchStart {
            consent: Uuid::new_v4(),
            collection: Uuid::new_v4(),
            goal,
            brief_id,
            root_identity,
            ledger_binding,
            url: url.clone(),
            brief,
        };
        self.pending = Some(PendingStart {
            preview: review.clone(),
            #[cfg(target_os = "linux")]
            operation,
            #[cfg(target_os = "linux")]
            entry: None,
            #[cfg(target_os = "linux")]
            root,
            #[cfg(target_os = "linux")]
            layout,
        });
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
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.preview.consent == consent)
        {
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
        if self
            .pending
            .as_ref()
            .is_none_or(|p| p.preview.consent != consent)
        {
            return Err(AccessError::NoCurrentReview);
        }
        let pending = self.pending.take().ok_or(AccessError::NoCurrentReview)?;
        let p = pending.preview;
        let _scope = current_scope(p.goal)?;
        if now < 0 {
            return Err(UNAVAILABLE);
        }
        if crate::budget_file::profile_identity(&self.profile)? != p.root_identity {
            return Err(UNAVAILABLE);
        }
        #[cfg(not(target_os = "linux"))]
        {
            if crate::budget_file::binding(&self.profile)? != p.ledger_binding {
                return Err(UNAVAILABLE);
            }
            crate::budget_file::require_guarded_journal_writer()?;
            Err(UNAVAILABLE)
        }
        #[cfg(target_os = "linux")]
        {
            let (brief_id, url) = pending.operation.reviewed_identity();
            if brief_id != p.brief_id || url != &p.url {
                return Err(UNAVAILABLE);
            }
            let key = Sha256::digest(url.as_str().as_bytes()).into();
            let retained = RetainedAdmission {
                collection: p.collection,
                goal: p.goal,
                brief: p.brief,
            };
            let (history, fresh) = match pending.layout {
                HistoryLayout::Missing if p.ledger_binding.is_none() => {
                    (ProtectedBudget::create(&self.profile, pending.root)?, true)
                }
                HistoryLayout::Protected => {
                    let current = ProtectedBudget::open(&self.profile, pending.root, true)?;
                    if Some(current.binding()) != p.ledger_binding {
                        return Err(UNAVAILABLE);
                    }
                    (current, false)
                }
                _ => return Err(UNAVAILABLE),
            };
            history.reserve_retained(fresh, consent, brief_id, &key, now, &retained)?;
            Ok(ChargedSearchStart {
                consent,
                collection: p.collection,
                brief_id,
                goal: p.goal,
                charge: retained_settlement::FirstCharge {
                    consent,
                    collection: p.collection,
                    brief_id,
                    goal: p.goal,
                    started: now,
                    operation: pending.operation,
                    brief: retained.brief,
                },
                history: Arc::new(history),
                entry: pending.entry,
                dispatch_claim: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            })
        }
    }
}

#[cfg(target_os = "linux")]
fn protected_reader(profile: &Path) -> Result<Option<ProtectedBudget>, AccessError> {
    if linux::layout(profile)? != HistoryLayout::Protected {
        return Ok(None);
    }
    let (root, layout) = ReviewRoot::pin_protected_review(profile)?;
    if layout != HistoryLayout::Protected {
        return Err(UNAVAILABLE);
    }
    ProtectedBudget::open(profile, Arc::new(root), false).map(Some)
}

enum ShelfStore {
    Legacy(budget::PinnedShelf),
    #[cfg(target_os = "linux")]
    Protected(ProtectedBudget),
}

/// A process-local witness to the provider store observed for a particular saved goal.
pub struct RetainedShelfOrigin {
    goal: Uuid,
    original: ShelfStore,
}

/// Local history classification. It confers no search or removal authority.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RetainedEligibility {
    Fresh,
    Protected,
    Ordinary,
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
        #[cfg(target_os = "linux")]
        if let Some(budget) = protected_reader(&self.searches.profile)? {
            return Ok(RetainedShelfOrigin {
                goal: self.goal,
                original: ShelfStore::Protected(budget),
            });
        }
        Ok(RetainedShelfOrigin {
            goal: self.goal,
            original: ShelfStore::Legacy(budget::PinnedShelf::capture(&self.searches.profile)?),
        })
    }

    pub fn verify_shelf_origin(&self, origin: &RetainedShelfOrigin) -> Result<(), AccessError> {
        if self.goal != origin.goal {
            return Err(AccessError::NoCurrentReview);
        }
        match &origin.original {
            ShelfStore::Legacy(legacy) => legacy.verify(&self.searches.profile),
            #[cfg(target_os = "linux")]
            ShelfStore::Protected(protected) => protected.verify_profile(&self.searches.profile),
        }
    }

    /// Rejoin the original history under the host's current saved-goal authority.
    #[cfg(target_os = "linux")]
    pub fn retained_eligibility(
        &self,
        origin: &RetainedShelfOrigin,
    ) -> Result<RetainedEligibility, AccessError> {
        self.verify_shelf_origin(origin)?;
        let profile = &self.searches.profile;
        match &origin.original {
            ShelfStore::Protected(protected) => {
                protected.validate_for_retention()?;
                protected.verify_profile(profile)?;
                Ok(RetainedEligibility::Protected)
            }
            ShelfStore::Legacy(legacy) => {
                let layout = linux::layout(profile)?;
                legacy.snapshot(profile, |snapshot| match (layout, snapshot) {
                    (HistoryLayout::Missing, None) => Ok(RetainedEligibility::Fresh),
                    (HistoryLayout::Ordinary, Some((_, 1 | 2))) => {
                        Ok(RetainedEligibility::Ordinary)
                    }
                    _ => Err(UNAVAILABLE),
                })
            }
        }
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
        match &origin.original {
            ShelfStore::Legacy(legacy) => legacy.snapshot(&self.searches.profile, |snapshot| {
                let rows = match snapshot {
                    Some((db, 2)) => shelf(&Rows::Ordinary(db), self.goal)?,
                    Some((_, 1)) | None => Vec::new(),
                    _ => return Err(UNAVAILABLE),
                };
                project(rows)
            }),
            #[cfg(target_os = "linux")]
            ShelfStore::Protected(protected) => {
                protected.verify_profile(&self.searches.profile)?;
                protected.read(|rows| project(shelf(rows, self.goal)?))
            }
        }
    }

    pub fn review_start(
        &mut self,
        brief: ReviewedBrief,
        retain: bool,
        now: i64,
    ) -> Result<Option<ReviewedSearchStart>, AccessError> {
        self.searches.review_start(self.goal, brief, retain, now)
    }
    /// Associate a new reviewed opt-in with a host-owned native entry.
    #[cfg(target_os = "linux")]
    pub fn review_start_for_entry(
        &mut self,
        brief: ReviewedBrief,
        retain: bool,
        now: i64,
        entry: &RetainedEntryStamp,
    ) -> Result<Option<ReviewedSearchStart>, AccessError> {
        let review = self.review_start(brief, retain, now)?;
        if let Some(pending) = &mut self.searches.pending {
            pending.entry = Some(entry.clone());
        }
        Ok(review)
    }

    /// The caller holds its native entry guard across this reservation.
    #[cfg(target_os = "linux")]
    pub fn reserve_start_for_entry(
        &mut self,
        consent: Uuid,
        now: i64,
        entry: &RetainedEntryStamp,
    ) -> Result<ChargedSearchStart, AccessError> {
        let pending = self
            .searches
            .pending
            .as_ref()
            .ok_or(AccessError::NoCurrentReview)?;
        if pending.preview.consent != consent {
            return Err(AccessError::NoCurrentReview);
        }
        if pending.preview.goal != self.goal
            || pending
                .entry
                .as_ref()
                .is_none_or(|reviewed| !reviewed.same(entry))
        {
            self.searches.dismiss(consent);
            return Err(AccessError::NoCurrentReview);
        }
        self.searches.reserve_start(consent, now, |goal| {
            if goal == self.goal {
                Ok(())
            } else {
                Err(AccessError::NoCurrentReview)
            }
        })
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
        #[cfg(target_os = "linux")]
        if self
            .searches
            .pending
            .as_ref()
            .is_some_and(|pending| pending.preview.consent == consent && pending.entry.is_some())
        {
            self.searches.dismiss(consent);
            return Err(AccessError::NoCurrentReview);
        }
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
    searches.pending = Some(PendingStart {
        preview: review.clone(),
    });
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

#[cfg(test)]
#[path = "retained_outcome_tests.rs"]
mod retained_outcome_tests;

#[cfg(test)]
#[path = "retained_progression.rs"]
mod retained_progression;

#[cfg(any(test, target_os = "linux"))]
#[path = "retained_outcome.rs"]
mod retained_outcome;

#[cfg(target_os = "linux")]
#[path = "retained_settlement.rs"]
pub(crate) mod retained_settlement;
#[cfg(target_os = "linux")]
use retained_settlement::FirstSettlement;
#[cfg(target_os = "linux")]
pub use retained_settlement::{
    RetainedFirstFailure, RetainedFirstOutcome, RetainedFirstResult, RetainedFirstWitness,
    RetainedForgetReview, RetainedForgetStatus, RetainedNextCandidate,
};

#[cfg(target_os = "linux")]
#[path = "retained_dispatch.rs"]
mod retained_dispatch;
#[cfg(target_os = "linux")]
pub use retained_dispatch::{
    FirstSend, HandoffDecision, RetainedDispatchStatus, RetainedEntryStamp, RetainedFirstWait,
};

#[cfg(all(test, target_os = "linux"))]
#[path = "retained_dispatch_tests.rs"]
pub(crate) mod retained_dispatch_tests;

#[cfg(all(test, target_os = "linux"))]
#[path = "retained_removed_dispatch_tests.rs"]
mod retained_removed_dispatch_tests;
