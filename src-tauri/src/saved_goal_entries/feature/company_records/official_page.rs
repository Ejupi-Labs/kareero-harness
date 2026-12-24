//! One live official-page action under the exact saved Direct detail.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::{
    EvidenceWatch, follow::SourceEvidence,
};
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::with_original_source_writer,
    company_shelf::follow::{CompanyCheckStatus, SourceCheckCut, SourceCheckResponse},
};
use provider_connections::company_source::{self, CompanyObservation, ReadError};
use std::{
    cell::Cell,
    future::{Future, poll_fn},
    task::Poll,
};

#[derive(Default)]
pub(super) enum SourceSelection<T> {
    #[default]
    Idle,
    Reading(EvidenceKey),
    Ready(EvidenceKey, T),
    Checking(EvidenceKey),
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

    pub(super) fn claim(&mut self, key: EvidenceKey) -> Result<T, Unavailable> {
        if !matches!(self, Self::Ready(active, _) if *active == key) {
            return Err(Unavailable);
        }
        match std::mem::replace(self, Self::Checking(key)) {
            Self::Ready(_, value) => Ok(value),
            _ => Err(Unavailable),
        }
    }

    pub(super) fn checking(&self, key: EvidenceKey) -> bool {
        matches!(self, Self::Checking(active) if *active == key)
    }

    pub(super) fn retire(&mut self, key: EvidenceKey) {
        if matches!(self, Self::Reading(active) | Self::Ready(active, _) | Self::Checking(active) if *active == key)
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
    fn owners_current(&self) -> bool {
        self.prior.as_ref().is_some_and(|owner| owner.current())
            && self.fresh.as_ref().is_some_and(|owner| owner.current())
    }

    fn current(&self) -> bool {
        self.owners_current() && self.files.current()
    }
}

pub(super) struct SourceDetail {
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
        self.with_company_records(caller, entry, |records| {
            records.selected(entry, company)?;
            Ok(records.source.begin(entry, company))
        })
    }

    pub(super) fn retire_official_page(
        &self,
        caller: &Caller,
        key: EvidenceKey,
    ) -> Result<(), Unavailable> {
        self.with_company_records(caller, key.entry, |records| {
            records.source.retire(key);
            Ok(())
        })
    }
}

pub(super) struct PendingPageCheck {
    caller: Caller,
    key: EvidenceKey,
    detail: Box<SourceDetail>,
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
        result: Result<CompanyObservation, ReadError>,
    ) -> Result<SourceCheckResponse, Unavailable> {
        let Ok(value) = result else {
            return Ok(SourceCheckResponse::Unavailable);
        };
        if value.source_url != self.source_url() {
            return Err(Unavailable);
        }
        let label = self.detail.expected.saved().label();
        let other = value.source_proof.name != label.name
            || value.source_proof.official_domain != label.official_domain
            || value.publisher != self.detail.expected.current().publisher;
        let Ok(reviewed) = ReviewedObservation::from_source(value) else {
            return Ok(SourceCheckResponse::Unavailable);
        };
        // Losing corroboration alone does not establish a different publisher.
        Ok(if other {
            SourceCheckResponse::WrongPublisher
        } else if reviewed.source_proof != self.detail.expected.current().source_proof {
            SourceCheckResponse::Unavailable
        } else {
            SourceCheckResponse::Page(reviewed)
        })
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
        transport: impl Future<Output = Result<CompanyObservation, ReadError>>,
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
        let pending =
            tauri::async_runtime::spawn_blocking(move || entries.begin_official_check(&start, key))
                .await
                .map_err(|_| Unavailable)??;
        let reply = self
            .observe_official_page(&pending, company_source::read(pending.source_url()))
            .await?;
        let entries = Arc::clone(self);
        let current = (*window).clone();
        tauri::async_runtime::spawn_blocking(move || {
            entries.finish_official_check(&current, pending, reply)
        })
        .await
        .map_err(|_| Unavailable)?
    }
}
