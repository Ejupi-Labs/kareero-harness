//! Deliberate row actions on a released first page. The operations retained here
//! identify rows, never their descriptions, links or application content.
use super::row_recovery::{Binding, Recovery, Target};
use super::{Caller, Entries, Entry, Unavailable, eligible};
use crate::{
    pending_source_store::{self, Existing},
    saved_goal_entries::Route,
    vacancies::{Lead, UnresolvedLead, VacancyError, stamp},
    vacancy_store::{VacancyStore, retained_destination::RetainedProfile},
};
use panta_source::{
    AccessError, RetainedFirstOutcome, RetainedFirstResult, RetainedSearchHeader, SearchPage,
};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RetainedRowKind {
    SaveMatch,
    KeepSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RetainedRowReference {
    // Native custody only. Do not expose filesystem identifiers in the view.
    original_profile: (u64, u64),
    pub(crate) kind: RetainedRowKind,
    pub(crate) goal: Uuid,
    pub(crate) collection: Uuid,
    pub(crate) consent: Uuid,
    pub(crate) listing: String,
    pub(crate) operation: Uuid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RetainedRowStatus {
    Saved,
    SourceKept,
    SourceAlreadyKept,
    SourceRemoved,
    SourceLimit,
    Missing,
    Uncertain,
}

// Only a listing's complete native observation may cross into a destination.
// There is no ordinary Recent read and no independent source-opening request.
struct Row {
    kind: RetainedRowKind,
    lead: Lead,
    reasons: Vec<String>,
}

fn observed_page(result: &RetainedFirstResult) -> Option<&SearchPage> {
    match result {
        RetainedFirstResult::Settled {
            outcome: RetainedFirstOutcome::Page { page, .. },
            ..
        } => Some(page),
        _ => None,
    }
}

fn original_rows(page: &SearchPage) -> Vec<Row> {
    if page.leads.len().saturating_add(page.unresolved_leads.len()) > 5 {
        return Vec::new();
    }
    let matches = page.leads.iter().map(|lead| Row {
        kind: RetainedRowKind::SaveMatch,
        lead: Lead::from(lead),
        reasons: Vec::new(),
    });
    let pending = page.unresolved_leads.iter().map(|value| {
        let row = UnresolvedLead::from(value);
        Row {
            kind: RetainedRowKind::KeepSource,
            lead: row.lead,
            reasons: row.reasons.into_iter().map(str::to_owned).collect(),
        }
    });
    let rows: Vec<_> = matches.chain(pending).collect();
    let mut identities = std::collections::HashSet::new();
    let mut repeated = std::collections::HashSet::new();
    for row in &rows {
        if !identities.insert(row.lead.listing_id.clone()) {
            repeated.insert(row.lead.listing_id.clone());
        }
    }
    rows.into_iter()
        .filter(|row| {
            !repeated.contains(&row.lead.listing_id)
                && row.lead.pending_links_valid()
                && (row.kind == RetainedRowKind::SaveMatch || !row.reasons.is_empty())
        })
        .collect()
}

impl RetainedRowReference {
    pub(crate) fn for_page(
        entry: &Entry,
        header: &RetainedSearchHeader,
        result: &RetainedFirstResult,
    ) -> Result<Vec<Self>, AccessError> {
        let Some(page) = observed_page(result) else {
            return Ok(Vec::new());
        };
        let original_profile = entry
            .goal
            .profile_identity()
            .map_err(|_| AccessError::NoCurrentReview)?;
        Ok(original_rows(page)
            .into_iter()
            .map(|row| Self {
                original_profile,
                kind: row.kind,
                goal: header.goal,
                collection: header.collection,
                consent: header.start_consent,
                listing: row.lead.listing_id,
                operation: Uuid::new_v4(),
            })
            .collect())
    }

    fn read_id(&self) -> String {
        format!("panta-retained-first:{}:{}", self.collection, self.consent)
    }

    fn check(&self, root: &Path) -> Result<RetainedRowStatus, VacancyError> {
        let goal = self.goal.to_string();
        match self.kind {
            RetainedRowKind::SaveMatch => {
                let present = VacancyStore::new(root).check_retained_match(
                    self.original_profile,
                    &goal,
                    &self.listing,
                )?;
                Ok(if present {
                    RetainedRowStatus::Saved
                } else {
                    RetainedRowStatus::Missing
                })
            }
            RetainedRowKind::KeepSource => Ok(
                match pending_source_store::check_retained_source(
                    RetainedProfile {
                        root,
                        original: self.original_profile,
                    },
                    &goal,
                    &self.read_id(),
                    &self.listing,
                    &self.operation.to_string(),
                )? {
                    Existing::Active(_) => RetainedRowStatus::SourceKept,
                    Existing::Missing => RetainedRowStatus::Missing,
                    Existing::Removed => RetainedRowStatus::SourceRemoved,
                    Existing::Rejected => RetainedRowStatus::SourceAlreadyKept,
                },
            ),
        }
    }

    fn recovery_binding(&self) -> Binding {
        let goal = self.goal.to_string();
        let target = match self.kind {
            RetainedRowKind::SaveMatch => Target::Match(VacancyStore::id(&goal, &self.listing)),
            RetainedRowKind::KeepSource => {
                let (row, tuple) = pending_source_store::recovery_source_ids(
                    &goal,
                    &self.read_id(),
                    &self.listing,
                    &self.operation.to_string(),
                );
                Target::Source {
                    collection: self.collection,
                    consent: self.consent,
                    row,
                    tuple,
                }
            }
        };
        Binding {
            profile: self.original_profile,
            goal: self.goal,
            operation: self.operation,
            target,
        }
    }

    fn keep(
        &self,
        root: &Path,
        page: &SearchPage,
        row: Row,
        #[cfg(test)] after_commit: impl FnOnce(),
    ) -> Result<RetainedRowStatus, VacancyError> {
        let goal = self.goal.to_string();
        match row.kind {
            RetainedRowKind::SaveMatch => {
                VacancyStore::new(root).save_retained_match_with_commit(
                    self.original_profile,
                    &goal,
                    &row.lead,
                    page.received_at,
                    #[cfg(test)]
                    after_commit,
                )?;
                Ok(RetainedRowStatus::Saved)
            }
            RetainedRowKind::KeepSource => {
                match pending_source_store::keep_retained_source_with_commit(
                    RetainedProfile {
                        root,
                        original: self.original_profile,
                    },
                    &goal,
                    &self.read_id(),
                    &self.operation.to_string(),
                    (row.lead, row.reasons, stamp(page.received_at)?),
                    #[cfg(test)]
                    after_commit,
                ) {
                    Ok(()) => Ok(RetainedRowStatus::SourceKept),
                    Err(error) => match error.code {
                        "source_already_kept" => Ok(RetainedRowStatus::SourceAlreadyKept),
                        "source_removed" => Ok(RetainedRowStatus::SourceRemoved),
                        "source_limit" => Ok(RetainedRowStatus::SourceLimit),
                        _ => Err(error),
                    },
                }
            }
        }
    }
}

#[cfg(test)]
struct WriteBarriers<B, P, C> {
    before_destination: B,
    after_publication: P,
    after_commit: C,
    lose_reply: bool,
}

impl Entries {
    pub(crate) fn retained_row_reference(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        operation: Uuid,
        kind: RetainedRowKind,
    ) -> Result<RetainedRowReference, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        eligible(&state, caller, handle)?;
        let shown = state
            .retained
            .visit
            .as_mut()
            .ok_or(Unavailable)?
            .displayed(display)?;
        shown
            .actions
            .iter()
            .find(|row| row.operation == operation && row.kind == kind)
            .cloned()
            .ok_or(Unavailable)
    }

    pub(crate) fn keep_retained_row(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: &RetainedRowReference,
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.keep_while_displayed(
            caller,
            handle,
            display,
            reference,
            #[cfg(test)]
            WriteBarriers {
                before_destination: || (),
                after_publication: || (),
                after_commit: || (),
                lose_reply: false,
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn keep_retained_row_with_fixture_barrier(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: &RetainedRowReference,
        before_destination: impl FnOnce(),
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.keep_while_displayed(
            caller,
            handle,
            display,
            reference,
            WriteBarriers {
                before_destination,
                after_publication: || (),
                after_commit: || (),
                lose_reply: false,
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn keep_retained_row_losing_fixture_reply(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: &RetainedRowReference,
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.keep_while_displayed(
            caller,
            handle,
            display,
            reference,
            WriteBarriers {
                before_destination: || (),
                after_publication: || (),
                after_commit: || (),
                lose_reply: true,
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn keep_retained_row_with_recovery_barriers(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: &RetainedRowReference,
        after_publication: impl FnOnce(),
        after_destination_commit: impl FnOnce(),
    ) -> Result<RetainedRowStatus, Unavailable> {
        self.keep_while_displayed(
            caller,
            handle,
            display,
            reference,
            WriteBarriers {
                before_destination: || (),
                after_publication,
                after_commit: after_destination_commit,
                lose_reply: false,
            },
        )
    }

    fn keep_while_displayed(
        &self,
        caller: &Caller,
        handle: Uuid,
        display: Uuid,
        reference: &RetainedRowReference,
        #[cfg(test)] barriers: WriteBarriers<impl FnOnce(), impl FnOnce(), impl FnOnce()>,
    ) -> Result<RetainedRowStatus, Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        let visit = state.retained.visit.as_mut().ok_or(Unavailable)?;
        if entry.goal.profile_identity()? != reference.original_profile
            || entry.goal.id != reference.goal
            || visit.selection != (reference.collection, reference.consent)
        {
            return Err(Unavailable);
        }
        let shown = visit.displayed(display)?;
        if shown.removal.is_some() {
            return Err(Unavailable);
        }
        let index = shown
            .actions
            .iter()
            .position(|row| row == reference)
            .ok_or(Unavailable)?;
        // Consume once before starting any possible destination effect. A caller
        // still holding the reference may check the destination after reopening.
        let selected = shown.actions.remove(index);
        let mut started = false;
        let result = entry.with_checked_original_retained(
            || true,
            |active, check_goal| {
                let outcome = active.with_original_first_selection(
                    &shown.origin,
                    selected.collection,
                    selected.consent,
                    |header, result, witness| {
                        if witness != shown.witness
                            || header.goal != selected.goal
                            || header.collection != selected.collection
                            || header.start_consent != selected.consent
                        {
                            return Err(AccessError::NoCurrentReview);
                        }
                        let page = observed_page(&result).ok_or(AccessError::NoCurrentReview)?;
                        let row = original_rows(page)
                            .into_iter()
                            .find(|row| {
                                row.kind == selected.kind && row.lead.listing_id == selected.listing
                            })
                            .ok_or(AccessError::NoCurrentReview)?;
                        // Keep this shared provider read through commit and exact
                        // readback. A competing Forget needs the exclusive guard.
                        active.verify_shelf_origin(&shown.origin)?;
                        #[cfg(test)]
                        (barriers.before_destination)();
                        check_goal()?;
                        let recovery = Recovery::open(entry.goal.profile_descriptor(), true)
                            .map_err(|_| AccessError::LocalStateUnavailable)?
                            .ok_or(AccessError::LocalStateUnavailable)?;
                        let binding = selected.recovery_binding();
                        recovery
                            .publish(&binding)
                            .map_err(|_| AccessError::LocalStateUnavailable)?;
                        #[cfg(test)]
                        (barriers.after_publication)();
                        active.verify_shelf_origin(&shown.origin)?;
                        check_goal()?;
                        recovery
                            .verify(&binding)
                            .map_err(|_| AccessError::LocalStateUnavailable)?;
                        started = true;
                        let effect = selected
                            .keep(
                                &caller.profile,
                                page,
                                row,
                                #[cfg(test)]
                                barriers.after_commit,
                            )
                            .map_err(|_| AccessError::LocalStateUnavailable)?;
                        recovery
                            .verify(&binding)
                            .map_err(|_| AccessError::LocalStateUnavailable)?;
                        check_goal()?;
                        Ok(effect)
                    },
                )?;
                active.verify_shelf_origin(&shown.origin)?;
                #[cfg(test)]
                if barriers.lose_reply {
                    // Both real transactions and the original read have completed.
                    // Discard only the acknowledgment, never the independent effect.
                    return Err(AccessError::LocalStateUnavailable);
                }
                Ok(outcome)
            },
        );
        match result {
            Err(_) if started => Ok(RetainedRowStatus::Uncertain),
            other => other,
        }
    }

    pub(crate) fn check_retained_row(
        &self,
        caller: &Caller,
        handle: Uuid,
        reference: &RetainedRowReference,
    ) -> Result<RetainedRowStatus, Unavailable> {
        let state = self.0.lock().map_err(|_| Unavailable)?;
        let entry = eligible(&state, caller, handle)?;
        if entry.goal.profile_identity()? != reference.original_profile
            || reference.goal != entry.goal.id
            || reference.operation.get_version_num() != 4
            || reference.collection.is_nil()
            || reference.consent.is_nil()
            || reference.listing.trim().is_empty()
            || reference.listing.len() > 500
            || reference.listing.chars().any(char::is_control)
        {
            return Err(Unavailable);
        }
        // Deliberately independent of the retained entry and provider history.
        // Match presence makes no claim about which save established it.
        check_in_goal(&entry, reference)
    }
}

fn check_in_goal(
    entry: &Entry,
    reference: &RetainedRowReference,
) -> Result<RetainedRowStatus, Unavailable> {
    entry.goal.read_with_file_check(
        || true,
        |goal, check_file| {
            if goal != entry.opened {
                return Err(Unavailable);
            }
            if matches!(entry.route, Route::AgentSearch { .. }) {
                crate::goal_agent::original_person_session(&entry.caller.profile, &goal.id)
                    .map_err(|_| Unavailable)?;
            }
            check_file()?;
            let outcome = reference
                .check(&entry.caller.profile)
                .unwrap_or(RetainedRowStatus::Uncertain);
            check_file()?;
            Ok(outcome)
        },
    )
}
