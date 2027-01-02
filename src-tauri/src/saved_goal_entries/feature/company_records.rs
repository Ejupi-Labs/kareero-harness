//! Opaque company choices exist only inside one current Direct goal entry.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    company_consent::ReviewedObservation,
    company_shelf::{
        CompanyAnswer, CompanyListing, CompanyRead,
        follow::{self, CompanyObservation, FollowOutcome, FollowReceipt, SavedCompany},
    },
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Weak};

mod application_history;
mod commands;
mod official_page;
mod open_application;
mod priorities;
pub(crate) use application_history::*;
pub(crate) use commands::*;
#[cfg(test)]
use commands::{Confirm, Lookup, ReviewHandle, decode};
use commands::{EvidenceKey, HistoryPage, Selected};
pub(crate) use official_page::SavedEmployerReview;
use official_page::{DetailWitness, SourceDetail, SourceSelection};
pub(crate) use official_page::{SourceDecision, WebsiteDecision};
pub(crate) use open_application::*;
pub(crate) use priorities::*;
#[cfg(test)]
mod employer_tests;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct CompanyRecords {
    handles: BTreeMap<Uuid, StoredRow>,
    source: SourceSelection<Box<SourceDetail>>,
}

struct StoredRow {
    child: Uuid,
    saved: SavedCompany,
    // At most one bounded page position per visible company.
    cursor: Option<(Uuid, CompanyObservation)>,
}

#[derive(Debug, Eq, PartialEq, Serialize)]
pub(crate) struct CompanySummary {
    company: Uuid,
    #[serde(flatten)]
    label: CompanyLabel,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Decision {
    Saved { company: CompanySummary },
    AlreadyFollowed { company: CompanySummary },
    Unconfirmed,
    NotSaved { retry: Option<Uuid> },
}

#[derive(Serialize)]
pub(crate) struct EarlierObservations {
    history: Vec<CompanySourcePreview>,
    more: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CompanyEvidence {
    company: CompanySummary,
    evidence: Uuid,
    reason: String,
    original: CompanySourcePreview,
    current: CompanySourcePreview,
    check_status: &'static str,
    #[serde(flatten)]
    earlier: EarlierObservations,
}

fn preview(label: &CompanyLabel, observed: &ReviewedObservation) -> CompanySourcePreview {
    CompanySourcePreview {
        name: label.name.clone(),
        official_domain: label.official_domain.clone(),
        qualifier: label.qualifier.clone(),
        publisher: observed.publisher.clone(),
        source_url: observed.source_url.clone(),
        final_url: observed.final_url.clone(),
        observed_at: observed.observed_at,
        publisher_date: observed.publisher_date.clone(),
        excerpt: observed.excerpt.clone(),
        channel: observed
            .channel
            .as_ref()
            .map(|value| CompanyChannelPreview {
                destination: value.destination.clone(),
                scope: value.scope.clone(),
                instructions: value.instructions.clone(),
                excerpt: value.excerpt.clone(),
            }),
    }
}

impl StoredRow {
    fn summary(&self, company: Uuid) -> CompanySummary {
        CompanySummary {
            company,
            label: self.saved.label().clone(),
        }
    }

    fn earlier(&mut self, values: Vec<CompanyObservation>) -> EarlierObservations {
        let history = values
            .iter()
            .map(|v| preview(self.saved.label(), v.observation()))
            .collect();
        self.cursor = if values.len() == 20 {
            values
                .into_iter()
                .next_back()
                .map(|last| (Uuid::new_v4(), last))
        } else {
            None
        };
        EarlierObservations {
            history,
            more: self.cursor.as_ref().map(|(key, _)| *key),
        }
    }
}

impl CompanyRecords {
    fn remember(
        &mut self,
        child: Uuid,
        saved: SavedCompany,
    ) -> Result<CompanySummary, Unavailable> {
        if let Some((id, row)) = self
            .handles
            .iter()
            .find(|(_, row)| row.child == child && row.saved == saved)
        {
            return Ok(row.summary(*id));
        }
        // Never evict a still-visible row to make room for a different one.
        if self.handles.len() >= 200 {
            return Err(Unavailable);
        }
        let id = Uuid::new_v4();
        if self.handles.contains_key(&id) {
            return Err(Unavailable);
        }
        let row = StoredRow {
            child,
            saved,
            cursor: None,
        };
        let summary = row.summary(id);
        self.handles.insert(id, row);
        Ok(summary)
    }

    fn list(
        &mut self,
        child: Uuid,
        listing: CompanyListing,
    ) -> Result<FollowedCompanyShelf, Unavailable> {
        // A newly published shelf supersedes authority for any departed detail.
        self.source = SourceSelection::Idle;
        let companies = match listing {
            CompanyListing::Unavailable => {
                self.handles.clear();
                return Ok(FollowedCompanyShelf::Unavailable);
            }
            CompanyListing::FirstReview => {
                self.handles.clear();
                return Ok(FollowedCompanyShelf::FirstReview);
            }
            CompanyListing::Empty => {
                self.handles.clear();
                return Ok(FollowedCompanyShelf::Empty);
            }
            CompanyListing::Available { companies } => companies,
        };
        self.handles
            .retain(|_, row| row.child == child && companies.contains(&row.saved));
        let companies = companies
            .into_iter()
            .map(|saved| self.remember(child, saved))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(FollowedCompanyShelf::Available { companies })
    }

    fn selected(&mut self, child: Uuid, token: Uuid) -> Result<&mut StoredRow, Unavailable> {
        self.handles
            .get_mut(&token)
            .filter(|row| row.child == child)
            .ok_or(Unavailable)
    }
}

fn publish_current_company<T>(
    prior: &Continuity,
    current: &Continuity,
    publish: impl FnOnce() -> Result<T, Unavailable>,
) -> Result<T, Unavailable> {
    let active = || {
        prior.as_ref().is_some_and(|owner| owner.current())
            && current.as_ref().is_some_and(|owner| owner.current())
    };
    if !active() {
        return Err(Unavailable);
    }
    let value = publish()?;
    active().then_some(value).ok_or(Unavailable)
}

impl Entries {
    fn with_company_records<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        action: impl FnOnce(&mut CompanyRecords) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_company_visit(caller, child, |visit| action(&mut visit.records))
    }
    fn with_company_visit<T>(
        &self,
        caller: &Caller,
        child: Uuid,
        action: impl FnOnce(&mut CompanyVisit) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_locked_entry(caller, child, |entry| {
            if !Self::is_direct_company_child(entry) || entry.applicant.is_none() {
                return Err(Unavailable);
            }
            let mut visit = entry.company_visit.lock().map_err(|_| Unavailable)?;
            action(&mut visit)
        })
    }

    pub(super) fn publish_shelf(
        &self,
        caller: &Caller,
        child: Uuid,
        prior: &Continuity,
        current: &Continuity,
        release: crate::applicant_enrollment_bootstrap::linux::company_shelf::ReleasedCompanyRead,
    ) -> Result<FollowedCompanyShelf, Unavailable> {
        self.with_company_records(caller, child, |records| {
            publish_current_company(prior, current, || records.list(child, release.finish()))
        })
    }

    fn answer_company_query<T, R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        caller: &Caller,
        child: Uuid,
        query: CompanyRead<'_>,
        publish: impl FnOnce(&mut CompanyVisit, CompanyAnswer, DetailWitness) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        let issuer = self.company_issuer(window, caller, child)?;
        let (first, prior) = self.with_company_shelf_for(
            caller,
            child,
            issuer.as_ref(),
            |root, goal, check, continuity| Ok((query.read(root, goal, check), continuity.clone())),
        )?;
        let first = first?;
        if Caller::from_window(window)? != *caller || !remained_current(&prior) {
            return Err(Unavailable);
        }
        let issuer = self.company_issuer(window, caller, child)?;
        let (released, current) = self.with_company_shelf_for(
            caller,
            child,
            issuer.as_ref(),
            |root, goal, check, continuity| {
                if !remained_current(&prior) {
                    return Err(Unavailable);
                }
                Ok((query.release(first, root, goal, check), continuity.clone()))
            },
        )?;
        let released = released?;
        if Caller::from_window(window)? != *caller {
            return Err(Unavailable);
        }
        self.with_company_visit(caller, child, |visit| {
            publish_current_company(&prior, &current, || {
                let (answer, files) = released.finish()?;
                publish(
                    visit,
                    answer,
                    DetailWitness {
                        prior: prior.clone(),
                        fresh: current.clone(),
                        files,
                    },
                )
            })
        })
    }

    fn read_current_company<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        key: EvidenceKey,
    ) -> Result<CompanyEvidence, Unavailable> {
        let caller = Caller::from_window(window)?;
        let EvidenceKey {
            entry,
            company,
            evidence,
        } = key;
        let saved = self.with_company_records(&caller, entry, |rows| {
            Ok(rows.selected(entry, company)?.saved.clone())
        })?;
        self.answer_company_query(
            window,
            &caller,
            entry,
            CompanyRead::Detail(&saved),
            |visit, answer, witness| {
                let records = &mut visit.records;
                let row = records
                    .handles
                    .get_mut(&company)
                    .filter(|row| row.child == entry && row.saved == saved)
                    .ok_or(Unavailable)?;
                let CompanyAnswer::Detail(detail) = answer else {
                    return Err(Unavailable);
                };
                let detail = *detail;
                use follow::CompanyCheckStatus as Status;
                // Check the read generation under this same visit lock before
                // advancing a cursor, even for two reads of the same company.
                records.source.finish(
                    key,
                    Box::new(SourceDetail {
                        expected: detail.expected,
                        draft: open_application::Session::default(),
                        personal_history: application_history::Session::default(),
                        priorities: priorities::Session::default(),
                        review: Weak::new(),
                        witness,
                    }),
                    || CompanyEvidence {
                        company: row.summary(company),
                        evidence,
                        reason: detail.reason,
                        original: preview(saved.label(), &detail.original),
                        current: preview(saved.label(), &detail.current),
                        check_status: match detail.check_status {
                            Status::Confirmed => "confirmed",
                            Status::Unchanged => "unchanged",
                            Status::Changed => "changed",
                            Status::Unavailable => "unavailable",
                            Status::WrongPublisher => "wrong_publisher",
                        },
                        earlier: row.earlier(detail.history),
                    },
                )
            },
        )
    }

    fn read_earlier_company_pages<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        input: HistoryPage,
    ) -> Result<EarlierObservations, Unavailable> {
        let caller = Caller::from_window(window)?;
        let HistoryPage {
            entry,
            company,
            after,
        } = input;
        let (saved, cursor) = self.with_company_records(&caller, entry, |rows| {
            let row = rows.selected(entry, company)?;
            let (_, cursor) = row
                .cursor
                .as_ref()
                .filter(|(token, _)| *token == after)
                .ok_or(Unavailable)?;
            Ok((row.saved.clone(), cursor.clone()))
        })?;
        self.answer_company_query(
            window,
            &caller,
            entry,
            CompanyRead::History(&saved, &cursor),
            |visit, answer, _| {
                let row = visit.records.selected(entry, company)?;
                if row.saved != saved
                    || !row
                        .cursor
                        .as_ref()
                        .is_some_and(|(key, observed)| *key == after && *observed == cursor)
                {
                    return Err(Unavailable);
                }
                let CompanyAnswer::History(history) = answer else {
                    return Err(Unavailable);
                };
                Ok(row.earlier(history))
            },
        )
    }

    fn verify_saved_company<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        input: Selected,
    ) -> Result<Decision, Unavailable> {
        let caller = Caller::from_window(window)?;
        let Selected { entry, company } = input;
        let saved = self.with_company_records(&caller, entry, |rows| {
            Ok(rows.selected(entry, company)?.saved.clone())
        })?;
        self.answer_company_query(
            window,
            &caller,
            entry,
            CompanyRead::Original(&saved),
            |visit, answer, _| {
                let row = visit.records.selected(entry, company)?;
                let CompanyAnswer::Original(current) = answer else {
                    return Err(Unavailable);
                };
                if row.saved != saved || *current != saved {
                    return Err(Unavailable);
                }
                Ok(Decision::Saved {
                    company: row.summary(company),
                })
            },
        )
    }

    fn publish_company_decision<R: tauri::Runtime>(
        &self,
        window: &WebviewWindow<R>,
        entry: Uuid,
        review: Uuid,
        receipt: FollowReceipt,
    ) -> Result<Decision, Unavailable> {
        let caller = Caller::from_window(window)?;
        self.answer_company_query(
            window,
            &caller,
            entry,
            CompanyRead::Result(&receipt),
            |visit, answer, _| {
                let CompanyAnswer::Original(saved) = answer else {
                    return Err(Unavailable);
                };
                if !visit.recognizes(review, receipt) {
                    return Err(Unavailable);
                }
                let company = visit.records.remember(entry, *saved)?;
                Ok(match receipt.outcome {
                    FollowOutcome::Saved => Decision::Saved { company },
                    FollowOutcome::AlreadyFollowed => Decision::AlreadyFollowed { company },
                })
            },
        )
    }
}
