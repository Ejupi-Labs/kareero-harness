//! One live official-page action under the exact saved Direct detail.
use super::super::company_follow::{OfficialSourceRead, read_selected_page};
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::{
    EvidenceWatch, follow::SourceEvidence,
};
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::with_original_source_writer,
    company_shelf::follow::{CompanyCheckStatus, SourceCheckCut, SourceCheckResponse},
};
use provider_connections::company_source::{self, ReadError};
use std::{
    cell::Cell,
    future::{Future, poll_fn},
    sync::Weak,
    task::Poll,
};

#[derive(Default)]
pub(super) enum SourceSelection<T> {
    #[default]
    Idle,
    Reading(EvidenceKey),
    Ready(EvidenceKey, T),
    Checking(EvidenceKey),
    Opening(EvidenceKey),
}

impl<T> SourceSelection<T> {
    pub(super) fn begin(&mut self, entry: Uuid, company: Uuid) -> EvidenceKey {
        let key = EvidenceKey {
            entry,
            company,
            evidence: Uuid::new_v4(),
        };
        *self = Self::Reading(key);
        key
    }

    pub(super) fn finish<R>(
        &mut self,
        key: EvidenceKey,
        value: T,
        publish: impl FnOnce() -> R,
    ) -> Result<R, Unavailable> {
        if !matches!(self, Self::Reading(active) if *active == key) {
            return Err(Unavailable);
        }
        *self = Self::Ready(key, value);
        Ok(publish())
    }

    fn key(&self) -> Option<EvidenceKey> {
        match self {
            Self::Idle => None,
            Self::Reading(key) | Self::Ready(key, _) | Self::Checking(key) | Self::Opening(key) => {
                Some(*key)
            }
        }
    }

    fn ready(&self, key: EvidenceKey) -> Result<&T, Unavailable> {
        match self {
            Self::Ready(active, value) if *active == key => Ok(value),
            _ => Err(Unavailable),
        }
    }

    pub(super) fn claim(&mut self, key: EvidenceKey) -> Result<T, Unavailable> {
        if !matches!(self, Self::Ready(active, _) if *active == key) {
            return Err(Unavailable);
        }
        match std::mem::replace(self, Self::Checking(key)) {
            Self::Ready(_, value) => Ok(value),
            _ => Err(Unavailable),
        }
    }

    fn claim_open(&mut self, key: EvidenceKey) -> Result<T, Unavailable> {
        if !matches!(self, Self::Ready(active, _) if *active == key) {
            return Err(Unavailable);
        }
        match std::mem::replace(self, Self::Opening(key)) {
            Self::Ready(_, value) => Ok(value),
            _ => Err(Unavailable),
        }
    }

    fn opening(&self, key: EvidenceKey) -> bool {
        matches!(self, Self::Opening(active) if *active == key)
    }

    fn finish_open(&mut self, key: EvidenceKey, value: T) {
        if self.opening(key) {
            *self = Self::Ready(key, value);
        }
    }

    pub(super) fn checking(&self, key: EvidenceKey) -> bool {
        matches!(self, Self::Checking(active) if *active == key)
    }

    pub(super) fn retire(&mut self, key: EvidenceKey) {
        if matches!(self, Self::Reading(active) | Self::Ready(active, _) | Self::Checking(active) | Self::Opening(active) if *active == key)
        {
            *self = Self::Idle;
        }
    }
}

pub(super) struct DetailWitness {
    pub(super) prior: Continuity,
    pub(super) fresh: Continuity,
    pub(super) files: EvidenceWatch,
}

impl DetailWitness {
    pub(super) fn owners_current(&self) -> bool {
        self.prior.as_ref().is_some_and(|owner| owner.current())
            && self.fresh.as_ref().is_some_and(|owner| owner.current())
    }

    pub(super) fn current(&self) -> bool {
        self.owners_current() && self.files.current()
    }
}

pub(super) struct SourceDetail {
    pub(super) draft: super::open_application::Session,
    pub(super) personal_history: super::application_history::Session,
    pub(super) priorities: super::priorities::Session,
    /// The review which the note editors or the open application of this
    /// detail hold. The detail itself keeps none alive.
    pub(super) review: Weak<SavedEmployerReview>,
    pub(super) expected: SourceEvidence,
    pub(super) witness: DetailWitness,
}

impl Entries {
    pub(super) fn select_company_detail(
        &self,
        caller: &Caller,
        input: Selected,
    ) -> Result<EvidenceKey, Unavailable> {
        let Selected { entry, company } = input;
        self.with_company_visit(caller, entry, |visit| {
            visit.records.selected(entry, company)?;
            let key = visit.records.source.begin(entry, company);
            visit.release_note_editors();
            Ok(key)
        })
    }

    pub(super) fn retire_official_page(
        &self,
        caller: &Caller,
        key: EvidenceKey,
    ) -> Result<(), Unavailable> {
        self.with_company_visit(caller, key.entry, |visit| {
            visit.records.source.retire(key);
            visit.release_note_editors();
            Ok(())
        })
    }
}

/// A native review of the exact displayed detail. The evidence projection is
/// inert and callers must repeat admission before using it for an effect.
pub(crate) struct SavedEmployerReview {
    caller: Caller,
    key: EvidenceKey,
    shown: SourceEvidence,
    evidence: follow::VerifiedEmployerEvidence,
    witness: DetailWitness,
}

impl SavedEmployerReview {
    /// A change which the review has seen stays seen.
    pub(super) fn ended(&self) -> bool {
        !self.witness.current()
    }

    pub(crate) fn evidence(&self) -> &follow::VerifiedEmployerEvidence {
        &self.evidence
    }

    pub(in crate::saved_goal_entries::feature) fn official_domain(&self) -> &str {
        &self.shown.saved().label().official_domain
    }

    pub(in crate::saved_goal_entries::feature) fn require_live(
        &self,
        visit: &CompanyVisit,
        caller: &Caller,
        entry: Uuid,
        goal: Uuid,
    ) -> Result<(), Unavailable> {
        if &self.caller != caller
            || self.key.entry != entry
            || self.evidence.goal != goal
            || !self.witness.current()
            || visit.records.shown_employer(self.key)?.expected != self.shown
        {
            return Err(Unavailable);
        }
        Ok(())
    }
}

impl CompanyRecords {
    fn shown_employer(&self, key: EvidenceKey) -> Result<&SourceDetail, Unavailable> {
        let detail = self.source.ready(key)?;
        let row = self.handles.get(&key.company).ok_or(Unavailable)?;
        if row.child != key.entry
            || &row.saved != detail.expected.saved()
            || !detail.witness.current()
        {
            return Err(Unavailable);
        }
        Ok(detail)
    }

    fn held_review(&self, entry: Uuid, evidence: Uuid) -> Option<Arc<SavedEmployerReview>> {
        match &self.source {
            SourceSelection::Ready(key, detail)
                if key.entry == entry && key.evidence == evidence =>
            {
                detail.review.upgrade().filter(|review| !review.ended())
            }
            _ => None,
        }
    }

    fn keep_review(&mut self, review: &Arc<SavedEmployerReview>) {
        if let SourceSelection::Ready(key, detail) = &mut self.source
            && *key == review.key
        {
            detail.review = Arc::downgrade(review);
        }
    }
}

impl Entries {
    pub(in crate::saved_goal_entries::feature) fn selected_employer<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        entry: Uuid,
        evidence: Uuid,
    ) -> Result<SavedEmployerReview, Unavailable> {
        let caller = Caller::from_window(window)?;
        let company = self.with_company_records(&caller, entry, |records| {
            let SourceSelection::Ready(key, _) = &records.source else {
                return Err(Unavailable);
            };
            (key.entry == entry && key.evidence == evidence)
                .then_some(key.company)
                .ok_or(Unavailable)
        })?;
        self.review_saved_employer(window, entry, company, evidence)
    }

    /// The one review of the shown detail, for its note editors and its open
    /// application. What can no longer be used is released before the company
    /// is read again, and a live review is not taken a second time.
    pub(in crate::saved_goal_entries::feature) fn shared_review<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        entry: Uuid,
        evidence: Uuid,
    ) -> Result<Arc<SavedEmployerReview>, Unavailable> {
        let caller = Caller::from_window(window)?;
        let held = self.with_company_visit(&caller, entry, |visit| {
            visit.release_ended_reviews();
            Ok(visit.records.held_review(entry, evidence))
        })?;
        if let Some(review) = held.filter(|review| review.caller == caller) {
            return Ok(review);
        }
        let review = Arc::new(self.selected_employer(window, entry, evidence)?);
        self.with_company_records(&caller, entry, |records| {
            records.keep_review(&review);
            Ok(())
        })?;
        Ok(review)
    }

    pub(crate) fn review_saved_employer<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        entry: Uuid,
        company: Uuid,
        evidence: Uuid,
    ) -> Result<SavedEmployerReview, Unavailable> {
        let caller = Caller::from_window(window)?;
        let key = EvidenceKey {
            entry,
            company,
            evidence,
        };
        let shown = self.with_company_records(&caller, entry, |records| {
            Ok(records.shown_employer(key)?.expected.clone())
        })?;
        self.answer_company_query(
            window,
            &caller,
            entry,
            CompanyRead::Employer(shown.saved()),
            |visit, answer, witness| {
                let CompanyAnswer::Employer(actual) = answer else {
                    return Err(Unavailable);
                };
                let (current, evidence) = *actual;
                if current != shown
                    || visit.records.shown_employer(key)?.expected != shown
                    || !witness.current()
                {
                    return Err(Unavailable);
                }
                Ok(SavedEmployerReview {
                    caller: caller.clone(),
                    key,
                    shown: current,
                    evidence,
                    witness,
                })
            },
        )
    }
}

impl CompanyVisit {
    /// Release every ended review and every editor whose time ran out.
    fn release_ended_reviews(&self) {
        self.release_note_editors();
        if let SourceSelection::Ready(_, detail) = &self.records.source {
            detail.draft.release_ended_review();
        }
    }

    /// A company note editor holds a review with file watchers, of which the
    /// system allows each person only a few. It is usable only while the detail
    /// it reviewed is shown, so it is not kept longer.
    fn release_note_editors(&self) {
        let shown = self.records.source.key();
        self.employer_decisions
            .release_note_editors(|review| shown == Some(review.key) && !review.ended());
    }

    /// The caller already holds original applicant, navigation, goal and
    /// company read custody. Reuse those rows and this visit; do not reopen
    /// the original owner or either pager while admitting an exclusion.
    pub(crate) fn require_saved_employer_at_admission(
        &self,
        review: &SavedEmployerReview,
        caller: &Caller,
        entry: Uuid,
        goal: Uuid,
        rows: &private_sqlite::PreparedRows<'_>,
        ready: &crate::applicant_enrollment_bootstrap::linux::company_lifecycle::ReadyShelf,
    ) -> Result<(), Unavailable> {
        review.require_live(self, caller, entry, goal)?;
        let (current, evidence) =
            follow::read_verified_employer(rows, ready, goal, review.shown.saved())?;
        if current != review.shown || evidence != review.evidence {
            return Err(Unavailable);
        }
        review.require_live(self, caller, entry, goal)
    }
}

pub(super) struct PendingWebsiteOpen {
    caller: Caller,
    key: EvidenceKey,
    detail: Box<SourceDetail>,
}

enum WebsiteAdmission {
    Stale,
    Withheld,
    Address(String),
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub(crate) struct WebsiteDecision {
    status: &'static str,
}

impl WebsiteDecision {
    pub(super) const HANDED_OFF: Self = Self {
        status: "handed_off",
    };
    pub(super) const BROWSER_ERROR: Self = Self {
        status: "browser_error",
    };
    pub(super) const STALE: Self = Self { status: "stale" };
    pub(super) const UNCONFIRMED: Self = Self {
        status: "unconfirmed",
    };
}

impl Entries {
    pub(super) fn begin_website_open(
        &self,
        caller: &Caller,
        key: EvidenceKey,
    ) -> Result<PendingWebsiteOpen, Unavailable> {
        self.with_company_records(caller, key.entry, |records| {
            let saved = records.selected(key.entry, key.company)?.saved.clone();
            let detail = records.source.claim_open(key)?;
            if saved != *detail.expected.saved() || !detail.witness.current() {
                records.source.retire(key);
                return Err(Unavailable);
            }
            Ok(PendingWebsiteOpen {
                caller: caller.clone(),
                key,
                detail,
            })
        })
    }

    pub(super) fn finish_website_open<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        pending: PendingWebsiteOpen,
        sink: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<WebsiteDecision, Unavailable> {
        let PendingWebsiteOpen {
            caller,
            key,
            detail,
        } = pending;
        if Caller::from_window(window)? != caller {
            return Err(Unavailable);
        }
        let admitted = self.answer_company_query(
            window,
            &caller,
            key.entry,
            CompanyRead::Detail(detail.expected.saved()),
            |visit, answer, witness| {
                let CompanyAnswer::Detail(actual) = answer else {
                    return Err(Unavailable);
                };
                if !visit.records.source.opening(key)
                    || visit.records.selected(key.entry, key.company)?.saved
                        != *detail.expected.saved()
                    || actual.expected != detail.expected
                    || !detail.witness.current()
                    || !witness.current()
                {
                    return Ok(WebsiteAdmission::Stale);
                }
                let address = &actual.expected.current().source_url;
                if actual.expected.status() == CompanyCheckStatus::WrongPublisher
                    || !company_source::is_public_company_page(address)
                {
                    return Ok(WebsiteAdmission::Withheld);
                }
                Ok(WebsiteAdmission::Address(address.clone()))
            },
        );
        let address = match admitted {
            Ok(WebsiteAdmission::Address(address)) => address,
            Ok(WebsiteAdmission::Withheld) => {
                return self.with_company_records(&caller, key.entry, |records| {
                    records.source.finish_open(key, detail);
                    Ok(WebsiteDecision::STALE)
                });
            }
            result => {
                self.retire_official_page(&caller, key)?;
                return result.map(|_| WebsiteDecision::STALE);
            }
        };
        // The fresh reads and live selection admitted this exact address.
        // Leave navigation available while the default browser receives it.
        let result = if sink(&address).is_ok() {
            WebsiteDecision::HANDED_OFF
        } else {
            WebsiteDecision::BROWSER_ERROR
        };
        self.with_company_records(&caller, key.entry, |records| {
            if !records.source.opening(key) {
                return Ok(WebsiteDecision::STALE);
            }
            records.source.finish_open(key, detail);
            Ok(result)
        })
    }

    /// Open the page in a turn of the company page, which ends before the
    /// browser gets the address: a text browser answers only when it is closed.
    pub(super) fn open_official_page_in_turn<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        key: EvidenceKey,
        turn: super::super::super::company_turn::Turn,
        sink: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<WebsiteDecision, Unavailable> {
        self.open_official_page_with(window, key, move |address| {
            drop(turn);
            sink(address)
        })
    }

    pub(super) fn open_official_page_with<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        key: EvidenceKey,
        sink: impl FnOnce(&str) -> std::io::Result<()>,
    ) -> Result<WebsiteDecision, Unavailable> {
        let caller = Caller::from_window(window)?;
        match self.begin_website_open(&caller, key) {
            Ok(pending) => self.finish_website_open(window, pending, sink),
            Err(_) => {
                self.current_company_child(&caller, key.entry)?;
                Ok(WebsiteDecision::STALE)
            }
        }
    }
}

pub(super) struct PendingPageCheck {
    caller: Caller,
    key: EvidenceKey,
    detail: Box<SourceDetail>,
}

#[derive(serde::Deserialize)]
struct SourceRegistration {
    jurisdiction: Option<String>,
    organization_identifier: Option<String>,
}

fn conflicting_registrations(retained: &str, observed: &str) -> bool {
    let (Ok(retained), Ok(observed)) = (
        serde_json::from_str::<SourceRegistration>(retained),
        serde_json::from_str::<SourceRegistration>(observed),
    ) else {
        return false;
    };
    let (Some(earlier), Some(current)) = (
        retained.organization_identifier.as_deref(),
        observed.organization_identifier.as_deref(),
    ) else {
        return false;
    };
    // A structured Organization's fallback @id is a same-site URL. A
    // different page identifier or an ID in a different registry cannot
    // establish a different registered organization.
    fn registered(value: &str) -> Option<(&str, &str)> {
        let (registry, identifier) = value.split_once(": ")?;
        (!value.starts_with("https://")
            && !registry.trim().is_empty()
            && !identifier.trim().is_empty())
        .then_some((registry, identifier))
    }
    let (Some((before, left)), Some((after, right))) = (registered(earlier), registered(current))
    else {
        return false;
    };
    retained.jurisdiction == observed.jurisdiction && before == after && left != right
}

#[test]
fn different_unqualified_labels_are_not_a_registered_publisher_conflict() {
    let identity = |value: &str| {
        serde_json::json!({
            "jurisdiction": "Synthetic jurisdiction",
            "organization_identifier": value,
        })
        .to_string()
    };
    for (old, new) in [
        ("Old department", "New department"),
        (": Local unit", ": Another unit"),
        ("Register: First unit", "Other register: Another unit"),
        ("Register: ", "Register: Another unit"),
    ] {
        assert!(!conflicting_registrations(&identity(old), &identity(new)));
    }
}

impl PendingPageCheck {
    pub(super) fn source_url(&self) -> &str {
        &self.detail.expected.current().source_url
    }

    fn goal(&self) -> Uuid {
        self.detail
            .expected
            .saved()
            .original_receipt()
            .receipt()
            .goal
    }

    fn response(
        &self,
        result: Result<OfficialSourceRead, ReadError>,
    ) -> Result<SourceCheckResponse, Unavailable> {
        let Ok((value, job)) = result else {
            return Ok(SourceCheckResponse::Unavailable);
        };
        if value.source_url != self.source_url() {
            return Err(Unavailable);
        }
        let label = self.detail.expected.saved().label();
        let other = value.source_proof.name != label.name
            || value.source_proof.official_domain != label.official_domain
            || value.publisher != self.detail.expected.current().publisher;
        let Ok(reviewed) = ReviewedObservation::from_source_with_opening(value, job) else {
            return Ok(SourceCheckResponse::Unavailable);
        };
        let retained = &self.detail.expected.current().source_proof;
        // Classify only after validating the complete new observation. Losing
        // or changing incidental corroboration is not a publisher mismatch.
        Ok(
            if other || conflicting_registrations(retained, &reviewed.source_proof) {
                SourceCheckResponse::WrongPublisher
            } else if &reviewed.source_proof != retained {
                SourceCheckResponse::Unavailable
            } else {
                SourceCheckResponse::Page(reviewed)
            },
        )
    }
}

#[derive(Serialize)]
pub(crate) struct SourceDecision {
    status: &'static str,
}

impl SourceDecision {
    pub(super) fn unconfirmed() -> Self {
        Self {
            status: "unconfirmed",
        }
    }
}

impl Entries {
    pub(super) fn begin_official_check<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        key: EvidenceKey,
    ) -> Result<PendingPageCheck, Unavailable> {
        let caller = Caller::from_window(window)?;
        let detail = self.with_company_records(&caller, key.entry, |records| {
            let item = records.source.claim(key)?;
            if records.selected(key.entry, key.company)?.saved != *item.expected.saved()
                || !item.witness.current()
            {
                return Err(Unavailable);
            }
            Ok(item)
        })?;
        // Never start a request for a page based only on a renderer token.
        // Re-open this exact association under fresh applicant and goal custody.
        self.answer_company_query(
            window,
            &caller,
            key.entry,
            CompanyRead::Detail(detail.expected.saved()),
            |visit, answer, _| {
                let CompanyAnswer::Detail(actual) = answer else {
                    return Err(Unavailable);
                };
                if !visit.records.source.checking(key)
                    || actual.expected != detail.expected
                    || !detail.witness.current()
                {
                    return Err(Unavailable);
                }
                Ok(())
            },
        )?;
        Ok(PendingPageCheck {
            caller,
            key,
            detail,
        })
    }

    pub(super) async fn observe_official_page(
        &self,
        pending: &PendingPageCheck,
        transport: impl Future<Output = Result<OfficialSourceRead, ReadError>>,
    ) -> Result<SourceCheckResponse, Unavailable> {
        let mut transport = std::pin::pin!(transport);
        let key = pending.key;
        let observed = poll_fn(|context| {
            let checked = self.with_locked_entry(&pending.caller, key.entry, |entry| {
                if !Self::is_direct_company_child(entry)
                    || entry.applicant.is_none()
                    || entry.goal.id != pending.goal()
                    || !pending.detail.witness.current()
                    || !entry
                        .company_visit
                        .lock()
                        .map_err(|_| Unavailable)?
                        .records
                        .source
                        .checking(key)
                {
                    return Err(Unavailable);
                }
                // Drop all navigation guards on Pending, including during DNS.
                Ok(transport.as_mut().poll(context))
            });
            match checked {
                Ok(Poll::Pending) => Poll::Pending,
                Ok(Poll::Ready(reply)) => Poll::Ready(Ok(reply)),
                Err(error) => Poll::Ready(Err(error)),
            }
        })
        .await?;
        pending.response(observed)
    }

    fn write_official_check(
        &self,
        config: &std::path::Path,
        pending: &PendingPageCheck,
        page: SourceCheckResponse,
    ) -> Result<SourceEvidence, Unavailable> {
        let key = pending.key;
        let detail = &pending.detail;
        let caller = &pending.caller;
        let goal = pending.goal();
        with_original_source_writer(config, &caller.profile, |writer| {
            self.with_locked_entry(caller, key.entry, |entry| {
                let selected = writer.selection();
                if !Self::is_direct_company_child(entry)
                    || entry.applicant != Some(selected)
                    || entry.goal.id != goal
                    || !detail.witness.current()
                {
                    return Err(Unavailable);
                }
                entry
                    .goal
                    .matches_profile(writer.original_profile().map_err(|_| Unavailable)?)?;
                let original = entry.goal.observe_continuity()?;
                entry.goal.read_with_held_witness(
                    || original.current(),
                    |read, check, held| {
                        if read != entry.opened {
                            return Err(Unavailable);
                        }
                        check()?;
                        {
                            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
                            if !visit.records.source.checking(key)
                                || visit.records.selected(key.entry, key.company)?.saved
                                    != *detail.expected.saved()
                            {
                                return Err(Unavailable);
                            }
                        }
                        let current = |owner: &ApplicantSelection, selected_goal| {
                            *owner == selected
                                && selected_goal == goal
                                && original.current()
                                && held().is_ok()
                                && detail.witness.owners_current()
                        };
                        // This callback runs with the original owner, goal and navigation held.
                        // A different writer since display vetoes even an identical disposition.
                        // The actual EXCLUSIVE pager admission is the last pre-effect check.
                        let admitted = Cell::new(false);
                        let before_effect = |cut| {
                            if admitted.get() || !detail.witness.current() {
                                return false;
                            }
                            if cut == SourceCheckCut::BeginOwnChanges {
                                admitted.set(true);
                            }
                            true
                        };
                        let saved = writer
                            .check_company_source(
                                goal,
                                detail.expected.saved(),
                                &detail.expected,
                                page,
                                &current,
                                &before_effect,
                            )
                            .map_err(|_| Unavailable)?;
                        check()?;
                        if !admitted.get() || !detail.witness.owners_current() {
                            return Err(Unavailable);
                        }
                        Ok(saved)
                    },
                )
            })
            .map_err(|_| crate::applicant_enrollment_bootstrap::linux::Unconfirmed)
        })
        .map_err(|_| Unavailable)
    }

    pub(super) fn finish_official_check<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        pending: PendingPageCheck,
        page: SourceCheckResponse,
    ) -> Result<SourceDecision, Unavailable> {
        if Caller::from_window(window)? != pending.caller {
            return Err(Unavailable);
        }
        let key = pending.key;
        let config = window.path().app_config_dir().map_err(|_| Unavailable)?;
        let committed = self.write_official_check(&config, &pending, page)?;
        // This is a new, independently authorized read after every write handle closed.
        // A later matching status does not establish our particular observation.
        self.answer_company_query(
            window,
            &pending.caller,
            key.entry,
            CompanyRead::Detail(committed.saved()),
            |visit, answer, _| {
                let CompanyAnswer::Detail(actual) = answer else {
                    return Err(Unavailable);
                };
                if !visit.records.source.checking(key)
                    || !pending.detail.witness.owners_current()
                    || actual.expected != committed
                {
                    return Err(Unavailable);
                }
                visit.records.source.retire(key);
                let status = match committed.status() {
                    CompanyCheckStatus::Confirmed => return Err(Unavailable),
                    CompanyCheckStatus::Unchanged => "unchanged",
                    CompanyCheckStatus::Changed => "changed",
                    CompanyCheckStatus::Unavailable => "unavailable",
                    CompanyCheckStatus::WrongPublisher => "wrong_publisher",
                };
                Ok(SourceDecision { status })
            },
        )
    }

    pub(super) async fn check_official_source<R: tauri::Runtime>(
        self: &Arc<Self>,
        window: &WebviewWindow<R>,
        key: EvidenceKey,
    ) -> Result<SourceDecision, Unavailable> {
        let entries = Arc::clone(self);
        let start = (*window).clone();
        let turn = self.company_turn().await?;
        let pending = tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            entries.begin_official_check(&start, key)
        })
        .await
        .map_err(|_| Unavailable)??;
        let reply = self
            .observe_official_page(&pending, read_selected_page(pending.source_url()))
            .await?;
        let entries = Arc::clone(self);
        let current = (*window).clone();
        // The request to the website held no turn.
        let turn = self.company_turn().await?;
        tauri::async_runtime::spawn_blocking(move || {
            let _turn = turn;
            entries.finish_official_check(&current, pending, reply)
        })
        .await
        .map_err(|_| Unavailable)?
    }
}
