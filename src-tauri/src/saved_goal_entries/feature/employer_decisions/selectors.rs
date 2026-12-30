//! Short-lived native views of one held saved-goal entry.
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::{
        DecisionShelf, DecisionWithEmployer, EmployerLabel, HistoryPage, HistoryStamp, PagePart,
        ShelfPosition,
    },
    employer_exclusion::native_decisions::{
        Account, DecisionScopeChoice, FrozenRequest, RemainingCoverage, ShelfCursor,
        StoreAvailability, prepared,
    },
    saved_goal_entries::{SavedEmployerReview, Unavailable},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

mod wire;
pub(super) use wire::{Employer, Outcome, OwnerLabel, Scope, project_outcome};
use wire::{ReadyExclusion, ReadyReinstatement, ShelfPage};

#[cfg(test)]
use crate::applicant_enrollment_bootstrap::linux::anchor::exclusion_store::transaction::OriginalPage;
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Unavailable>;
const LIFETIME: Duration = Duration::from_secs(5 * 60);
const MAX_PAGE_ROWS: usize = 32;
const MAX_SHELF_ROWS: usize = MAX_PAGE_ROWS * 8;
const MAX_SHELF_ORIGINALS: usize = MAX_PAGE_ROWS * 8;
const MAX_PAGE_CONTINUATIONS: usize = 8;
const MAX_REVIEW_ORIGINALS: usize = 16;
const MAX_REQUEST_BYTES: usize = 4096;

macro_rules! selector_keys {
    ($($key:ident),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
        #[serde(transparent)]
        pub(super) struct $key(Uuid);
    )+};
}

selector_keys!(
    ExclusionReviewKey,
    ReinstatementReviewKey,
    DecisionRowKey,
    NoteRowKey,
    OriginalKey,
    ShelfPageKey,
);

#[cfg(feature = "protected-employer-discovery")]
selector_keys!(ApplicationHistoryKey);

struct Lease<K, T> {
    key: K,
    expires: Instant,
    value: T,
}

impl<K: PartialEq, T> Lease<K, T> {
    fn accepts(&self, key: K, now: Instant) -> bool {
        self.key == key && now < self.expires
    }
}

struct Review<K, T> {
    lease: Lease<K, T>,
    original: OriginalKey,
    employer: EmployerLabel,
}

enum ReviewOriginal {
    Available,
    Claimed {
        exclusion: Option<ExclusionReviewKey>,
        bytes: Arc<[u8]>,
    },
    Retained(Vec<u8>),
}

struct PageCursors {
    decisions: Option<ShelfCursor>,
    originals: Option<usize>,
    stamp: HistoryStamp,
}

/// One native confirmation. Its private bytes may bind just its own Check
/// selector under the held owner. The transaction still proves durability.
pub(super) struct Confirmation {
    original: OriginalKey,
    account: Account,
    expires: Instant,
    bytes: Arc<[u8]>,
    exclusion: Option<ExclusionReviewKey>,
    pub employer: EmployerLabel,
}

impl Confirmation {
    pub(super) fn current(&self, bytes: &[u8], now: Instant) -> bool {
        now < self.expires && self.bytes.as_ref() == bytes
    }

    pub(super) fn exclusion_review(&self) -> Option<ExclusionReviewKey> {
        self.exclusion
    }
}

struct ReviewedEmployer {
    review: SavedEmployerReview,
    coverage: prepared::ReviewCoverage,
}

pub(super) struct ExclusionClaim {
    pub coverage: prepared::ReviewCoverage,
    pub confirmation: Confirmation,
    pub review: SavedEmployerReview,
}

pub(super) struct ReinstatementClaim {
    pub confirmation: Confirmation,
    pub row: Arc<DecisionWithEmployer>,
}

/// Navigation retires this entire store. The original owner is authoritative
/// separately and passes only current native data to these in-memory views.
#[derive(Default)]
pub(super) struct Views {
    account: Option<Account>,
    exclusion: Option<Review<ExclusionReviewKey, ReviewedEmployer>>,
    reinstatement: Option<Review<ReinstatementReviewKey, Arc<DecisionWithEmployer>>>,
    review_originals: VecDeque<Lease<OriginalKey, ReviewOriginal>>,
    shelf_originals: VecDeque<Lease<OriginalKey, Vec<u8>>>,
    decisions: VecDeque<Lease<DecisionRowKey, Arc<DecisionWithEmployer>>>,
    notes: VecDeque<Lease<NoteRowKey, Arc<DecisionWithEmployer>>>,
    #[cfg(feature = "protected-employer-discovery")]
    applications: VecDeque<Lease<ApplicationHistoryKey, Arc<DecisionWithEmployer>>>,
    pages: VecDeque<Lease<ShelfPageKey, PageCursors>>,
}

fn same_owner(expected: Account, actual: Account) -> bool {
    (expected.availability == StoreAvailability::Fresh
        || actual.availability == StoreAvailability::Established)
        && (Account {
            availability: actual.availability,
            ..expected
        }) == actual
}

fn current_review<K: Copy + PartialEq, T>(
    review: &Option<Review<K, T>>,
    key: K,
    now: Instant,
) -> Result<&Review<K, T>> {
    review
        .as_ref()
        .filter(|review| review.lease.accepts(key, now))
        .ok_or(Unavailable)
}

fn keep_bounded<K, T>(
    items: &mut VecDeque<Lease<K, T>>,
    pending: Vec<Lease<K, T>>,
    limit: usize,
    now: Instant,
) {
    items.retain(|item| item.expires > now);
    items.extend(pending);
    let excess = items.len().saturating_sub(limit);
    drop(items.drain(..excess));
}

impl Views {
    fn current(&self, account: Account) -> Result<()> {
        self.account
            .filter(|expected| same_owner(*expected, account))
            .map(|_| ())
            .ok_or(Unavailable)
    }

    fn bind(&mut self, account: Account) -> Result<()> {
        if self.account.is_some() {
            self.current(account)?;
        } else if [
            account.applicant,
            account.workspace,
            account.lineage,
            account.enrollment,
            account.selection,
            account.entry,
            account.goal,
        ]
        .iter()
        .any(Uuid::is_nil)
        {
            return Err(Unavailable);
        }
        self.account = Some(account);
        Ok(())
    }

    fn reserve_original(&mut self, account: Account, now: Instant) -> Result<OriginalKey> {
        self.bind(account)?;
        self.review_originals.retain(|item| item.expires > now);
        if self.review_originals.len() >= MAX_REVIEW_ORIGINALS {
            return Err(Unavailable);
        }
        let key = OriginalKey(Uuid::new_v4());
        self.review_originals.push_back(Lease {
            key,
            expires: now + LIFETIME,
            value: ReviewOriginal::Available,
        });
        Ok(key)
    }

    fn claim_confirmation(
        &mut self,
        account: Account,
        key: OriginalKey,
        employer: EmployerLabel,
        bytes: &[u8],
        now: Instant,
        exclusion: Option<ExclusionReviewKey>,
    ) -> Result<Confirmation> {
        self.current(account)?;
        let slot = self
            .review_originals
            .iter_mut()
            .find(|slot| slot.accepts(key, now))
            .ok_or(Unavailable)?;
        if !matches!(slot.value, ReviewOriginal::Available)
            || bytes.is_empty()
            || bytes.len() > MAX_REQUEST_BYTES
        {
            return Err(Unavailable);
        }
        let bytes = Arc::from(bytes);
        slot.value = ReviewOriginal::Claimed {
            exclusion,
            bytes: Arc::clone(&bytes),
        };
        Ok(Confirmation {
            original: key,
            account,
            expires: slot.expires,
            bytes,
            exclusion,
            employer,
        })
    }

    pub(super) fn retain_original(
        &mut self,
        account: Account,
        confirmation: &Confirmation,
        bytes: &[u8],
        now: Instant,
    ) -> bool {
        if self.current(account).is_err()
            || !same_owner(confirmation.account, account)
            || !confirmation.current(bytes, now)
        {
            return false;
        }
        let Some(slot) = self
            .review_originals
            .iter_mut()
            .find(|slot| slot.accepts(confirmation.original, now))
        else {
            return false;
        };
        match &slot.value {
            ReviewOriginal::Retained(original) => original.as_slice() == bytes,
            ReviewOriginal::Claimed { bytes: claimed, .. }
                if Arc::ptr_eq(claimed, &confirmation.bytes) =>
            {
                slot.value = ReviewOriginal::Retained(bytes.to_vec());
                true
            }
            _ => false,
        }
    }

    /// Retire the exact exclusion claim only before its retention callback
    /// accepted the original. Other reviews and all retained Checks stay live.
    pub(super) fn refuse_unretained_exclusion(
        &mut self,
        account: Account,
        review: ExclusionReviewKey,
        confirmation: &Confirmation,
        bytes: &[u8],
        now: Instant,
    ) -> bool {
        if self.current(account).is_err()
            || !same_owner(confirmation.account, account)
            || confirmation.exclusion_review() != Some(review)
            || !confirmation.current(bytes, now)
        {
            return false;
        }
        let Some(position) = self.review_originals.iter().position(|slot| {
            slot.accepts(confirmation.original, now)
                && slot.expires == confirmation.expires
                && matches!(
                    &slot.value,
                    ReviewOriginal::Claimed { exclusion: Some(key), bytes }
                        if *key == review && Arc::ptr_eq(bytes, &confirmation.bytes)
                )
        }) else {
            return false;
        };
        self.review_originals.remove(position).is_some()
    }

    pub(super) fn original(
        &self,
        account: Account,
        key: OriginalKey,
        now: Instant,
    ) -> Result<&[u8]> {
        self.current(account)?;
        if let Some(slot) = self
            .review_originals
            .iter()
            .find(|slot| slot.accepts(key, now))
        {
            return match &slot.value {
                ReviewOriginal::Retained(bytes) => Ok(bytes),
                _ => Err(Unavailable),
            };
        }
        self.shelf_originals
            .iter()
            .find(|slot| slot.accepts(key, now))
            .map(|slot| slot.value.as_slice())
            .ok_or(Unavailable)
    }

    fn remove_original(&mut self, key: OriginalKey) {
        self.review_originals.retain(|slot| slot.key != key);
        self.shelf_originals.retain(|slot| slot.key != key);
    }

    pub(super) fn retire_original(
        &mut self,
        account: Account,
        key: OriginalKey,
        now: Instant,
    ) -> Result<()> {
        self.current(account)?;
        if !self
            .review_originals
            .iter()
            .any(|slot| slot.accepts(key, now))
            && !self
                .shelf_originals
                .iter()
                .any(|slot| slot.accepts(key, now))
        {
            return Err(Unavailable);
        }
        if self
            .exclusion
            .as_ref()
            .is_some_and(|review| review.original == key)
        {
            self.exclusion = None;
        }
        if self
            .reinstatement
            .as_ref()
            .is_some_and(|review| review.original == key)
        {
            self.reinstatement = None;
        }
        self.remove_original(key);
        Ok(())
    }

    pub(super) fn issue_exclusion(
        &mut self,
        account: Account,
        owner: OwnerLabel,
        employer: EmployerLabel,
        review: SavedEmployerReview,
        coverage: prepared::ReviewCoverage,
        now: Instant,
    ) -> Result<ReadyExclusion> {
        if review.evidence().goal != account.goal || review.evidence().name != employer.company_name
        {
            return Err(Unavailable);
        }
        let original = self.reserve_original(account, now)?;
        let active = coverage.active();
        let key = ExclusionReviewKey(Uuid::new_v4());
        let shown = Employer::from_label(&employer, &review.evidence().cue);
        let pending = Review {
            lease: Lease {
                key,
                expires: now + LIFETIME,
                value: ReviewedEmployer { review, coverage },
            },
            original,
            employer,
        };
        if let Some(earlier) = self.exclusion.replace(pending) {
            self.remove_original(earlier.original);
        }
        Ok(ReadyExclusion::new(owner, shown, key, original, active))
    }

    pub(super) fn exclusion(
        &self,
        account: Account,
        key: ExclusionReviewKey,
        scope: DecisionScopeChoice,
        now: Instant,
    ) -> Result<&SavedEmployerReview> {
        self.current(account)?;
        let held = &current_review(&self.exclusion, key, now)?.lease.value;
        held.coverage
            .allows(scope)
            .then_some(&held.review)
            .ok_or(Unavailable)
    }

    pub(super) fn claim_exclusion(
        &mut self,
        account: Account,
        key: ExclusionReviewKey,
        scope: DecisionScopeChoice,
        request: &FrozenRequest,
        now: Instant,
    ) -> Result<ExclusionClaim> {
        let evidence = self.exclusion(account, key, scope, now)?.evidence();
        let facts =
            prepared::inspect_original(request.as_bytes(), account).map_err(|_| Unavailable)?;
        if facts.closing
            || facts.scope != scope
            || facts.company != evidence.company
            || facts.cue != evidence.cue
        {
            return Err(Unavailable);
        }
        let held = current_review(&self.exclusion, key, now)?;
        let confirmation = self.claim_confirmation(
            account,
            held.original,
            held.employer.clone(),
            request.as_bytes(),
            now,
            Some(key),
        )?;
        let ReviewedEmployer { review, coverage } =
            self.exclusion.take().ok_or(Unavailable)?.lease.value;
        Ok(ExclusionClaim {
            confirmation,
            coverage,
            review,
        })
    }

    pub(super) fn retire_exclusion(
        &mut self,
        account: Account,
        key: ExclusionReviewKey,
        now: Instant,
    ) -> Result<()> {
        self.current(account)?;
        let original = current_review(&self.exclusion, key, now)?.original;
        self.retire_original(account, original, now)
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(super) fn earlier_application(
        &self,
        account: Account,
        key: ApplicationHistoryKey,
        now: Instant,
    ) -> Result<Arc<DecisionWithEmployer>> {
        self.current(account)?;
        self.applications
            .iter()
            .find(|row| row.accepts(key, now))
            .map(|row| Arc::clone(&row.value))
            .ok_or(Unavailable)
    }

    #[cfg(feature = "protected-employer-discovery")]
    pub(super) fn retire_applications(&mut self) {
        self.applications.clear();
    }

    pub(super) fn note_row(
        &self,
        account: Account,
        key: NoteRowKey,
        now: Instant,
    ) -> Result<Arc<DecisionWithEmployer>> {
        self.current(account)?;
        self.notes
            .iter()
            .find(|row| row.accepts(key, now))
            .map(|row| Arc::clone(&row.value))
            .ok_or(Unavailable)
    }

    pub(super) fn decision(
        &self,
        account: Account,
        key: DecisionRowKey,
        now: Instant,
    ) -> Result<&DecisionWithEmployer> {
        self.current(account)?;
        self.decisions
            .iter()
            .find(|row| row.accepts(key, now))
            .map(|row| row.value.as_ref())
            .ok_or(Unavailable)
    }

    pub(super) fn issue_reinstatement(
        &mut self,
        account: Account,
        owner: OwnerLabel,
        key: DecisionRowKey,
        now: Instant,
    ) -> Result<ReadyReinstatement> {
        self.current(account)?;
        let row = self
            .decisions
            .iter()
            .find(|row| row.accepts(key, now))
            .map(|row| Arc::clone(&row.value))
            .ok_or(Unavailable)?;
        let coverage = row.decision.coverage;
        let remaining = match row.decision.scope {
            DecisionScopeChoice::ThisGoal if coverage.this_goal => RemainingCoverage {
                this_goal: false,
                ..coverage
            },
            DecisionScopeChoice::AllGoals if coverage.all_goals => RemainingCoverage {
                all_goals: false,
                ..coverage
            },
            _ => return Err(Unavailable),
        };
        if !row.decision.active || row.decision.closure_request().is_some() {
            return Err(Unavailable);
        }
        let shown = wire::Decision::from_row(&row.decision, &row.employer)?;
        let original = self.reserve_original(account, now)?;
        let key = ReinstatementReviewKey(Uuid::new_v4());
        let pending = Review {
            employer: row.employer.clone(),
            lease: Lease {
                key,
                expires: now + LIFETIME,
                value: row,
            },
            original,
        };
        if let Some(earlier) = self.reinstatement.replace(pending) {
            self.remove_original(earlier.original);
        }
        Ok(ReadyReinstatement::new(
            owner, shown, remaining, key, original,
        ))
    }

    pub(super) fn reinstatement(
        &self,
        account: Account,
        key: ReinstatementReviewKey,
        now: Instant,
    ) -> Result<&DecisionWithEmployer> {
        self.current(account)?;
        Ok(current_review(&self.reinstatement, key, now)?
            .lease
            .value
            .as_ref())
    }

    pub(super) fn claim_reinstatement(
        &mut self,
        account: Account,
        key: ReinstatementReviewKey,
        request: &FrozenRequest,
        now: Instant,
    ) -> Result<ReinstatementClaim> {
        let row = self.reinstatement(account, key, now)?;
        let opening = prepared::inspect_original(row.decision.original_request(), account)
            .map_err(|_| Unavailable)?;
        let facts =
            prepared::inspect_original(request.as_bytes(), account).map_err(|_| Unavailable)?;
        if !facts.closing
            || facts.scope != row.decision.scope
            || facts.company != opening.company
            || facts.cue != row.decision.cue
        {
            return Err(Unavailable);
        }
        let held = current_review(&self.reinstatement, key, now)?;
        let confirmation = self.claim_confirmation(
            account,
            held.original,
            held.employer.clone(),
            request.as_bytes(),
            now,
            None,
        )?;
        let row = self.reinstatement.take().ok_or(Unavailable)?.lease.value;
        Ok(ReinstatementClaim { confirmation, row })
    }

    pub(super) fn retire_reinstatement(
        &mut self,
        account: Account,
        key: ReinstatementReviewKey,
        now: Instant,
    ) -> Result<()> {
        self.current(account)?;
        let original = current_review(&self.reinstatement, key, now)?.original;
        self.retire_original(account, original, now)
    }

    pub(super) fn shelf_position(
        &self,
        account: Account,
        after: Option<ShelfPageKey>,
        now: Instant,
    ) -> Result<ShelfPosition<'_>> {
        if self.account.is_some() {
            self.current(account)?;
        }
        let Some(after) = after else {
            return Ok(ShelfPosition::first());
        };
        let page = self
            .pages
            .iter()
            .find(|page| page.accepts(after, now))
            .ok_or(Unavailable)?;
        Ok(ShelfPosition {
            previous: Some(page.value.stamp),
            decisions: page
                .value
                .decisions
                .as_ref()
                .map_or(PagePart::End, PagePart::Continue),
            originals: page
                .value
                .originals
                .map_or(PagePart::End, PagePart::Continue),
        })
    }

    pub(super) fn publish_shelf(
        &mut self,
        account: Account,
        owner: OwnerLabel,
        page: HistoryPage,
        now: Instant,
    ) -> Result<ShelfPage> {
        self.bind(account)?;
        let HistoryPage {
            decisions,
            originals,
            stamp,
        } = page;
        let unresolved = decisions.is_none();
        let decisions = decisions.unwrap_or_else(|| DecisionShelf {
            rows: vec![],
            next: None,
        });
        if decisions.rows.len() > MAX_PAGE_ROWS || originals.originals.len() > MAX_PAGE_ROWS {
            return Err(Unavailable);
        }
        let expires = now + LIFETIME;
        let mut row_handles = Vec::new();
        let mut note_handles = Vec::new();
        #[cfg(feature = "protected-employer-discovery")]
        let mut application_handles = Vec::new();
        let mut original_handles = Vec::new();
        let mut rows = Vec::with_capacity(decisions.rows.len());
        let mut displayed_originals = Vec::with_capacity(originals.originals.len());
        for row in decisions.rows {
            let shown = wire::Decision::from_row(&row.decision, &row.employer)?;
            let coverage = row.decision.coverage;
            let key = row.decision.active.then(|| DecisionRowKey(Uuid::new_v4()));
            let note = NoteRowKey(Uuid::new_v4());
            let retained = Arc::new(row);
            if let Some(key) = key {
                row_handles.push(Lease {
                    key,
                    expires,
                    value: Arc::clone(&retained),
                });
            }
            #[cfg(feature = "protected-employer-discovery")]
            let history = {
                let key = ApplicationHistoryKey(Uuid::new_v4());
                application_handles.push(Lease {
                    key,
                    expires,
                    value: Arc::clone(&retained),
                });
                key
            };
            note_handles.push(Lease {
                key: note,
                expires,
                value: retained,
            });
            rows.push(wire::ExclusionRow::new(
                shown,
                coverage,
                key,
                note,
                #[cfg(feature = "protected-employer-discovery")]
                history,
            ));
        }
        for original in originals.originals {
            let facts =
                prepared::inspect_original(&original.request, account).map_err(|_| Unavailable)?;
            if (facts.company, facts.closing, facts.scope, &facts.cue)
                != (
                    original.facts.company,
                    original.facts.closing,
                    original.facts.scope,
                    &original.facts.cue,
                )
            {
                return Err(Unavailable);
            }
            let key = OriginalKey(Uuid::new_v4());
            displayed_originals.push(wire::OriginalOperation::new(
                Employer::from_label(&original.employer, &facts.cue),
                facts.scope,
                facts.closing,
                key,
            ));
            original_handles.push(Lease {
                key,
                expires,
                value: original.request,
            });
        }
        if unresolved {
            self.decisions.clear();
            self.notes.clear();
            #[cfg(feature = "protected-employer-discovery")]
            self.retire_applications();
            self.pages.clear();
            self.reinstatement = None;
        }
        keep_bounded(&mut self.decisions, row_handles, MAX_SHELF_ROWS, now);
        keep_bounded(&mut self.notes, note_handles, MAX_SHELF_ROWS, now);
        #[cfg(feature = "protected-employer-discovery")]
        keep_bounded(
            &mut self.applications,
            application_handles,
            MAX_SHELF_ROWS,
            now,
        );
        keep_bounded(
            &mut self.shelf_originals,
            original_handles,
            MAX_SHELF_ORIGINALS,
            now,
        );
        let next = if decisions.next.is_some() || originals.next.is_some() {
            let key = ShelfPageKey(Uuid::new_v4());
            keep_bounded(
                &mut self.pages,
                vec![Lease {
                    key,
                    expires,
                    value: PageCursors {
                        stamp,
                        decisions: decisions.next,
                        originals: originals.next,
                    },
                }],
                MAX_PAGE_CONTINUATIONS,
                now,
            );
            Some(key)
        } else {
            None
        };
        Ok(ShelfPage::new(
            owner,
            (!unresolved).then_some(rows),
            displayed_originals,
            next,
        ))
    }
}
