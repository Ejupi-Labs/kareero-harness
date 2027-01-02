//! One deliberate first Save consumes a native operation. Rejoining an already
//! known request uses a read-only journal and cannot acquire write authority.
use super::*;
use crate::campaign::prior_application_history::PostingReference;
use std::collections::HashMap;
use std::sync::Mutex;

#[path = "retry.rs"]
mod retry;
pub(super) use retry::unspent_report_fence;
pub(crate) use retry::{ReportRetryPreparation, prepare_report_retry, retry_report};
#[cfg(test)]
pub(crate) use retry::{RetryInput, rollback_retry_before_insert};

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReportRequest {
    pub(super) request_id: Uuid,
    pub(super) reported_channel: ReportedChannel,
    pub(super) application_date: Option<String>,
}

impl ReportRequest {
    pub(crate) fn application_date(&self) -> Option<&str> {
        self.application_date.as_deref()
    }

    /// A passive Check validates the exact selected scope and supplied fields
    /// even when the owner proves that the report store has never been used.
    pub(crate) fn validate_for(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<(), PrivateStoreUnavailable> {
        self.intent(&ReportSelection::from_entry(held, posting)?)?;
        Ok(())
    }

    fn intent(&self, selection: &ReportSelection) -> Result<Vec<u8>, PrivateStoreUnavailable> {
        if self.request_id.is_nil() {
            return Err(PrivateStoreUnavailable);
        }
        validate_application_date(self.application_date.as_deref())?;
        selection.frozen_intent(
            self.request_id,
            "recorded",
            None,
            Some((&self.reported_channel, self.application_date.as_deref())),
        )
    }
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ReportResult {
    CommittedOriginal {
        request_id: Uuid,
        posting: PostingReference,
        report: ReportSummary,
    },
    Unconfirmed,
    ProvedAbsent,
    Unavailable,
}

struct PendingReport {
    id: Uuid,
    scope: HistoryEntryScope,
    prepared: Option<ReportRequest>,
    claimed: Option<(ReportRequest, [u8; 32])>,
}

/// Lives on the original native History child and disappears with that child.
#[derive(Default)]
pub(crate) struct OriginalReportForm {
    first_save: Mutex<Option<PendingReport>>,
    retries: Mutex<HashMap<Uuid, retry::RetryConsent>>,
}

pub(crate) enum ReportAdmission {
    First(Box<NewReportSave>),
    ReadOriginal,
}

impl OriginalReportForm {
    /// Opening a form borrows one opaque correlation ID. This method has no store handles.
    #[cfg(test)]
    pub(crate) fn offer(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        let mut state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        if let Some(offer) = state.as_ref() {
            if offer.scope != scope {
                return Err(PrivateStoreUnavailable);
            }
            return Ok(offer.id);
        }
        let id = Uuid::new_v4();
        *state = Some(PendingReport {
            id,
            scope,
            prepared: None,
            claimed: None,
        });
        Ok(id)
    }

    pub(crate) fn settled(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        projection: &PersonalReportProjection,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        if projection.scope != scope {
            return Err(PrivateStoreUnavailable);
        }
        let state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        let Some(offer) = state.as_ref() else {
            return Ok(true);
        };
        if offer.scope != scope {
            return Err(PrivateStoreUnavailable);
        }
        Ok(offer
            .prepared
            .as_ref()
            .is_none_or(|request| projection.committed_request(request)))
    }

    /// The native form may withhold a fresh operation even when the settled
    /// store contains no outstanding admissions. A claimed invocation can have
    /// reached its write boundary before durable retention became observable.
    pub(crate) fn limit_offer_to_current(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        projection: &mut PersonalReportProjection,
    ) -> Result<(), PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        if projection.scope != scope {
            return Err(PrivateStoreUnavailable);
        }
        let state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        if let Some(offer) = state.as_ref() {
            if offer.scope != scope {
                return Err(PrivateStoreUnavailable);
            }
            if let Some(request) = &offer.prepared
                && !projection.committed_request(request)
            {
                projection.withhold_new_report();
            }
        }
        Ok(())
    }

    /// The person's set up or finish replaced what an earlier save of this
    /// child could have reached, under the same writing lock. Its offer is
    /// dropped, so that a report can be recorded again in this visit.
    pub(crate) fn forget_offer(&self) -> Result<(), PrivateStoreUnavailable> {
        *self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)? = None;
        Ok(())
    }

    /// A separate deliberate action can rotate a settled form, after the
    /// owner's fresh report-only projection verified both custody and capacity.
    pub(crate) fn offer_fresh(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        projection: &PersonalReportProjection,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        if projection.scope != scope || !projection.new_report_offered() {
            return Err(PrivateStoreUnavailable);
        }
        let mut state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        if let Some(offer) = state.as_ref() {
            if offer.scope != scope {
                return Err(PrivateStoreUnavailable);
            }
            match &offer.prepared {
                None => return Ok(offer.id),
                Some(request) if projection.committed_request(request) => (),
                Some(_) => return Err(PrivateStoreUnavailable),
            }
        }
        let id = Uuid::new_v4();
        *state = Some(PendingReport {
            id,
            scope,
            prepared: None,
            claimed: None,
        });
        Ok(id)
    }

    /// Validate before the physical owner can prepare a first-use pair. Only a
    /// current, still-unclaimed offer may enter the writer. Any other request
    /// can at most be compared through the existing exact passive read.
    pub(crate) fn validate_save(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        request: &ReportRequest,
    ) -> Result<bool, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        request.intent(&scope.selection)?;
        let mut state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        let Some(offer) = state.as_mut() else {
            return Ok(false);
        };
        if offer.scope != scope {
            return Err(PrivateStoreUnavailable);
        }
        if offer.id != request.request_id {
            return Ok(false);
        }
        match &offer.prepared {
            None => {
                offer.prepared = Some(request.clone());
                Ok(true)
            }
            Some(original) if original == request => Ok(false),
            Some(_) => Err(PrivateStoreUnavailable),
        }
    }

    /// The deliberate Save reacquires current selection and original store custody.
    /// A duplicate only qualifies for passive readback with the same frozen fields.
    pub(crate) fn claim(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        custody: &impl ReportWritingNamespace,
        pair: &PreparedPair<'_>,
        request: &ReportRequest,
    ) -> Result<ReportAdmission, PrivateStoreUnavailable> {
        check_owner(held, custody)?;
        let scope = HistoryEntryScope::current(held, posting)?;
        request.intent(&scope.selection)?;
        let store = physical_scope(pair, custody)?;
        let mut state = self
            .first_save
            .lock()
            .map_err(|_| PrivateStoreUnavailable)?;
        let offer = state
            .as_mut()
            .filter(|offer| offer.id == request.request_id && offer.scope == scope)
            .ok_or(PrivateStoreUnavailable)?;
        if offer.prepared.as_ref() != Some(request) {
            return Err(PrivateStoreUnavailable);
        }
        if let Some((original, original_store)) = &offer.claimed {
            return if original == request && *original_store == store {
                Ok(ReportAdmission::ReadOriginal)
            } else {
                Err(PrivateStoreUnavailable)
            };
        }
        let admitted = NewReportSave {
            request: request.clone(),
            scope,
            store,
            invocation: Uuid::new_v4(),
        };
        offer.claimed = Some((request.clone(), store));
        Ok(ReportAdmission::First(Box::new(admitted)))
    }
}

/// The entry owner lends the current applicant, original goal and selected posting
/// guard through SQLite completion. Its cut check must use already held, non-reentrant
/// evidence. It may not reopen a registry, re-enter SQLite, or resolve another entry.
pub(crate) struct ReportSettlementLease<'a> {
    pub(super) original: &'a HeldSavedGoal<'a>,
    pub(super) posting: &'a OwnedPosting,
    /// The facts which the entry still holds at a pager cut, without the
    /// applicant route. The store verifies the route around this check.
    at_cut: &'a dyn Fn(PreparedPairUse) -> bool,
}

impl<'a> ReportSettlementLease<'a> {
    pub(crate) fn hold(
        held: &'a HeldSavedGoal<'a>,
        posting: &'a OwnedPosting,
        at_cut: &'a dyn Fn(PreparedPairUse) -> bool,
    ) -> Result<Self, PrivateStoreUnavailable> {
        if !at_cut(PreparedPairUse::OriginalObjects) {
            return Err(PrivateStoreUnavailable);
        }
        held.check_current().map_err(|_| PrivateStoreUnavailable)?;
        Ok(Self {
            original: held,
            posting,
            at_cut,
        })
    }

    /// Every fact of the entry, including the complete applicant route, for a
    /// decision which is made outside a file operation.
    pub(super) fn current(&self) -> bool {
        self.original.check_current().is_ok() && (self.at_cut)(PreparedPairUse::OriginalObjects)
    }
}

pub(super) struct ReportCommitCustody<'a, C> {
    pub(super) store: &'a C,
    pub(super) settlement: &'a ReportSettlementLease<'a>,
}
impl<C: ReportWritingNamespace> ReportCommitCustody<'_, C> {
    /// The settlement's own facts. The store verifies the route around them.
    fn settlement_current(&self, at: PreparedPairUse) -> bool {
        self.store.selection() == self.settlement.original.applicant && (self.settlement.at_cut)(at)
    }
}
impl<C: ReportWritingNamespace> PreparedPairCustody for ReportCommitCustody<'_, C> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.store
            .originals_current_with(at, &|| self.settlement_current(at))
    }

    fn admit_content_writes(&self) -> bool {
        self.store.admit_content_writes_with(&|| {
            self.settlement_current(PreparedPairUse::OriginalObjects)
        })
    }
}

/// Ask the guard of a report write about one settlement, as SQLite does, so
/// that a test can change one fact at a time.
#[cfg(test)]
pub(crate) fn ask_report_write(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
) -> bool {
    ReportCommitCustody {
        store: custody,
        settlement,
    }
    .originals_current(PreparedPairUse::OriginalObjects)
}

/// A request supplied to a passive exact read cannot construct a first Save.
pub(crate) struct NewReportSave {
    request: ReportRequest,
    scope: HistoryEntryScope,
    store: [u8; 32],
    invocation: Uuid,
}

/// The second transaction can only be reached by the original deliberate Save
/// after its admission transaction has durably completed.
pub(crate) struct RetainedReportSave {
    admitted: NewReportSave,
    is_retry: bool,
}

pub(crate) enum AdmissionFailure {
    Unavailable,
    Unconfirmed,
}

impl NewReportSave {
    fn matches(
        &self,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        pair: &PreparedPair<'_>,
    ) -> bool {
        settlement.current()
            && check_owner(settlement.original, custody).is_ok()
            && HistoryEntryScope::current(settlement.original, settlement.posting)
                .as_ref()
                .ok()
                == Some(&self.scope)
            && physical_scope(pair, custody).ok() == Some(self.store)
    }

    /// Retain the native invocation before a report or first revision can exist.
    /// Dropping the returned value leaves an addressable unconfirmed original.
    pub(crate) fn retain(
        self,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        pair: PreparedPair<'_>,
    ) -> Result<RetainedReportSave, AdmissionFailure> {
        if !self.matches(custody, settlement, &pair) {
            return Err(AdmissionFailure::Unavailable);
        }
        let selection = &self.scope.selection;
        let intent = self
            .request
            .intent(selection)
            .map_err(|_| AdmissionFailure::Unavailable)?;
        let held = settlement.original;
        if [
            held.applicant.enrollment_generation,
            held.applicant.selection_generation,
            held.window_instance,
            held.parent_generation,
            held.child_generation,
        ]
        .iter()
        .any(Uuid::is_nil)
        {
            return Err(AdmissionFailure::Unavailable);
        }
        let joined = ReportCommitCustody {
            store: custody,
            settlement,
        };
        let result = write_prepared_pair(pair, &joined, |rows| {
            check_owner(held, custody)?;
            schema::validate(rows, selection.applicant, &self.store)?;
            if !schema::new_recording_available(
                rows,
                selection.goal,
                &selection.occurrence,
                previous_saves::MAX_PREVIOUS_SAVES,
            )? {
                return Err(PrivateStoreUnavailable);
            }
            schema::enable_admissions(rows)?;
            let request = self.request.request_id.as_bytes();
            rows.execute(
                "INSERT INTO report_operations(request,invocation,action,goal,occurrence,frozen_intent,outcome)
                 VALUES(?1,?2,'recorded',?3,?4,?5,'unconfirmed')",
                params![request, self.invocation.as_bytes(), selection.goal.as_bytes(), selection.occurrence, intent],
            )?;
            rows.execute(
                "INSERT INTO report_admissions(request,enrollment,selection,window,parent,child,channel,application_date,goal,occurrence)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![request, held.applicant.enrollment_generation.as_bytes(),
                    held.applicant.selection_generation.as_bytes(), held.window_instance.as_bytes(),
                    held.parent_generation.as_bytes(), held.child_generation.as_bytes(),
                    self.request.reported_channel.stored(), self.request.application_date,
                    selection.goal.as_bytes(), selection.occurrence],
            )?;
            check_owner(held, custody)
        });
        match result {
            PreparedPairResult::CommittedCandidate(()) => Ok(RetainedReportSave {
                admitted: self,
                is_retry: false,
            }),
            PreparedPairResult::RolledBack => Err(AdmissionFailure::Unavailable),
            PreparedPairResult::CheckOriginal => Err(AdmissionFailure::Unconfirmed),
        }
    }

    /// One deliberate Save normally runs the admission and report transactions
    /// under the same current selection and original physical pair.
    pub(crate) fn record(
        self,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        write_pair: PreparedPair<'_>,
        read_pair: PreparedPair<'_>,
    ) -> ReportResult {
        if !self.matches(custody, settlement, &read_pair) {
            return ReportResult::Unavailable;
        }
        let request = self.request.clone();
        match self.retain(custody, settlement, lend_report_pair(&write_pair)) {
            Ok(retained) => retained.record(custody, settlement, write_pair, read_pair),
            Err(AdmissionFailure::Unconfirmed) => {
                if !settlement.current() {
                    return ReportResult::Unavailable;
                }
                read_admitted_original(
                    read_pair,
                    custody,
                    settlement.original,
                    settlement.posting,
                    &request,
                )
            }
            Err(AdmissionFailure::Unavailable) => ReportResult::Unavailable,
        }
    }
}

// Both transaction calls borrow the very same owner-held descriptors. Neither
// call needs a new path lookup, a new descriptor, or a separately admitted pair.
pub(super) fn lend_report_pair<'a>(pair: &PreparedPair<'a>) -> PreparedPair<'a> {
    PreparedPair {
        main: private_sqlite::PrivateStore {
            root_path: pair.main.root_path,
            root: pair.main.root,
            directory_name: pair.main.directory_name,
            directory: pair.main.directory,
            leaf_name: pair.main.leaf_name,
            leaf: pair.main.leaf,
        },
        journal: pair.journal,
    }
}

impl RetainedReportSave {
    pub(crate) fn record(
        self,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        write_pair: PreparedPair<'_>,
        read_pair: PreparedPair<'_>,
    ) -> ReportResult {
        if !self.admitted.matches(custody, settlement, &write_pair)
            || physical_scope(&read_pair, custody).ok() != Some(self.admitted.store)
        {
            return ReportResult::Unavailable;
        }
        let joined = ReportCommitCustody {
            store: custody,
            settlement,
        };
        let _completion = write_prepared_pair(write_pair, &joined, |rows| {
            self.record_in(rows, custody, settlement)
        });
        if !settlement.current() {
            return ReportResult::Unavailable;
        }
        read_admitted_original(
            read_pair,
            custody,
            settlement.original,
            settlement.posting,
            &self.admitted.request,
        )
    }

    /// The retry writer may spend its exact fence before entering this same
    /// transaction. The original invocation reaches only this insertion.
    fn record_in(
        &self,
        rows: &PreparedRows<'_>,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
    ) -> Result<(), PrivateStoreUnavailable> {
        let admitted = &self.admitted;
        let selection = &admitted.scope.selection;
        let held = settlement.original;
        let intent = admitted.request.intent(selection)?;
        check_owner(held, custody)?;
        schema::validate(rows, selection.applicant, &admitted.store)?;
        let report = Uuid::new_v4();
        let request = admitted.request.request_id.as_bytes();
        // The original pending invocation, report, first revision and receipt
        // settle together in this transaction under the same writer order.
        let generation_is_current = if self.is_retry {
            rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM report_invocation_fences WHERE request=?1
                 AND retry_invocation=?2 AND enrollment=?3 AND selection=?4 AND window=?5 AND parent=?6 AND child=?7)",
                params![request, admitted.invocation.as_bytes(), held.applicant.enrollment_generation.as_bytes(),
                    held.applicant.selection_generation.as_bytes(), held.window_instance.as_bytes(),
                    held.parent_generation.as_bytes(), held.child_generation.as_bytes()],
                |r| r.get::<_, bool>(0),
            )?
        } else {
            rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM report_admissions WHERE request=?1
                 AND enrollment=?2 AND selection=?3 AND window=?4 AND parent=?5 AND child=?6
                 AND channel=?7 AND application_date IS ?8 AND goal=?9 AND occurrence=?10)",
                params![
                    request,
                    held.applicant.enrollment_generation.as_bytes(),
                    held.applicant.selection_generation.as_bytes(),
                    held.window_instance.as_bytes(),
                    held.parent_generation.as_bytes(),
                    held.child_generation.as_bytes(),
                    admitted.request.reported_channel.stored(),
                    admitted.request.application_date,
                    selection.goal.as_bytes(),
                    selection.occurrence
                ],
                |r| r.get::<_, bool>(0),
            )?
        };
        if !generation_is_current {
            return Err(PrivateStoreUnavailable);
        }
        let claimed = rows.execute(
            "UPDATE report_operations SET outcome='committed_original',report=?1,revision=1
             WHERE request=?2 AND invocation=?3 AND outcome='unconfirmed' AND fence IS NULL
               AND action='recorded' AND goal=?4 AND occurrence=?5 AND frozen_intent=?6",
            params![
                report.as_bytes(),
                request,
                admitted.invocation.as_bytes(),
                selection.goal.as_bytes(),
                selection.occurrence,
                intent
            ],
        )?;
        if claimed != 1 {
            return Err(PrivateStoreUnavailable);
        }
        rows.execute(
            "INSERT INTO applicant_reports(report,original_request,origin,goal,campaign,assessment,occurrence,
                official_authority,official_tenant,official_posting) VALUES(?1,?2,'applicant_reported',?3,?4,?5,?6,?7,?8,?9)",
            params![report.as_bytes(), request, selection.goal.as_bytes(), selection.campaign.as_bytes(),
                selection.assessment.as_bytes(), selection.occurrence, selection.authority, selection.tenant, selection.posting_id],
        )?;
        rows.execute(
            "INSERT INTO report_revisions(report,revision,previous_revision,request,change,channel,application_date,recorded_at)
             VALUES(?1,1,NULL,?2,'recorded',?3,?4,?5)",
            params![report.as_bytes(), request, admitted.request.reported_channel.stored(),
                admitted.request.application_date, time::OffsetDateTime::now_utc().unix_timestamp()],
        )?;
        check_owner(held, custody)
    }
}

/// Historical controlled exact receipt lookup. Earlier recognized layouts
/// may have committed operation and revision evidence without an admission.
#[cfg(test)]
pub(crate) fn read_recorded_original(
    pair: PreparedPair<'_>,
    custody: &impl ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportRequest,
) -> ReportResult {
    check_original_report(
        pair,
        custody,
        held,
        posting,
        OriginalReportLookup::Submitted {
            request,
            require_admission: false,
        },
    )
}

/// The ordinary Save and Check require their own retained original admission.
/// A legacy address, partial row, or unrelated report cannot supply their receipt.
pub(crate) fn read_admitted_original(
    pair: PreparedPair<'_>,
    custody: &impl ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request: &ReportRequest,
) -> ReportResult {
    check_original_report(
        pair,
        custody,
        held,
        posting,
        OriginalReportLookup::Submitted {
            request,
            require_admission: true,
        },
    )
}

/// Recover the receipt for an exact request identified by the native return path.
/// Its channel and date come from the original first revision under the held selection.
#[cfg(test)]
pub(crate) fn recover_recorded_original(
    pair: PreparedPair<'_>,
    custody: &impl ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    original_request: Uuid,
) -> ReportResult {
    check_original_report(
        pair,
        custody,
        held,
        posting,
        OriginalReportLookup::Retained(original_request),
    )
}

enum OriginalReportLookup<'a> {
    Submitted {
        request: &'a ReportRequest,
        require_admission: bool,
    },
    #[cfg(test)]
    Retained(Uuid),
}

fn check_original_report(
    pair: PreparedPair<'_>,
    custody: &impl ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    lookup: OriginalReportLookup<'_>,
) -> ReportResult {
    let Ok(selection) = ReportSelection::from_entry(held, posting) else {
        return ReportResult::Unavailable;
    };
    let (request_id, submitted_intent, require_admission) = match lookup {
        OriginalReportLookup::Submitted {
            request,
            require_admission,
        } => match request.intent(&selection) {
            Ok(intent) => (request.request_id, Some(intent), require_admission),
            Err(_) => return ReportResult::Unavailable,
        },
        #[cfg(test)]
        OriginalReportLookup::Retained(id) if !id.is_nil() => (id, None, false),
        #[cfg(test)]
        OriginalReportLookup::Retained(_) => return ReportResult::Unavailable,
    };
    let Ok(store) = physical_scope(&pair, custody) else {
        return ReportResult::Unavailable;
    };
    if check_owner(held, custody).is_err() {
        return ReportResult::Unavailable;
    }
    let result = read_prepared_pair(pair, custody, |rows| {
        schema::validate(rows, selection.applicant, &store)?;
        let original = rows
            .query_row(
                "SELECT outcome, action='recorded' AND goal=?2 AND occurrence=?3,
                        ?4 IS NULL OR frozen_intent=?4
                 FROM report_operations WHERE request=?1",
                params![
                    request_id.as_bytes(),
                    selection.goal.as_bytes(),
                    selection.occurrence,
                    submitted_intent
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((outcome, selected_operation, submitted_fields_match)) = original else {
            return Ok(ReportResult::Unconfirmed);
        };
        if !selected_operation || !submitted_fields_match {
            return Ok(ReportResult::Unavailable);
        }
        // The operation and revision can be internally valid even when their
        // reverse admission link is missing. Require this independent join in
        // the same settled snapshot before releasing an ordinary disposition.
        let admitted = if require_admission {
            match previous_saves::find_owned_original(rows, &selection, held, request_id) {
                Ok(Some(original)) => Some(original),
                _ => return Ok(ReportResult::Unavailable),
            }
        } else {
            None
        };
        if outcome == "fenced_absent" {
            let original = match admitted {
                Some(original) => original,
                None => {
                    let Some(original) =
                        previous_saves::find_owned_original(rows, &selection, held, request_id)?
                    else {
                        return Ok(ReportResult::Unconfirmed);
                    };
                    original
                }
            };
            return Ok(
                if unspent_report_fence(rows, request_id, original.invocation)?.is_some() {
                    ReportResult::ProvedAbsent
                } else {
                    ReportResult::Unconfirmed
                },
            );
        }
        if outcome != "committed_original" {
            return Ok(ReportResult::Unconfirmed);
        }
        // A modern retained original must still join the same enrolled owner.
        // Legacy committed receipts remain exact-read addressable under their
        // recognized schema even when no historical admission was available.
        if !require_admission && schema::has_admissions(rows)? {
            let retained: bool = rows.query_row(
                "SELECT EXISTS(SELECT 1 FROM report_admissions WHERE request=?1 AND enrollment IS NOT NULL)",
                [request_id.as_bytes()],
                |r| r.get(0),
            )?;
            if retained
                && previous_saves::find_owned_original(rows, &selection, held, request_id)?
                    .is_none()
            {
                return Ok(ReportResult::Unavailable);
            }
        }
        committed_original_receipt(rows, &selection, held, posting, request_id)
    });
    if check_owner(held, custody).is_err() {
        return ReportResult::Unavailable;
    }
    result.unwrap_or(ReportResult::Unconfirmed)
}

pub(super) fn committed_original_receipt(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    request_id: Uuid,
) -> Result<ReportResult, PrivateStoreUnavailable> {
    let (bytes,exact,revision)=rows.query_row(
        "SELECT r.report,r.goal=?2 AND r.campaign=?3 AND r.assessment=?4 AND r.occurrence=?5
            AND r.official_authority=?6 AND r.official_tenant=?7 AND r.official_posting=?8,
            v.revision,v.request,v.recorded_at,v.change,v.channel,v.application_date,
            o.frozen_intent,o.action='recorded' AND o.outcome='committed_original'
                AND o.goal=r.goal AND o.occurrence=r.occurrence
         FROM applicant_reports r JOIN report_revisions v ON v.report=r.report AND v.revision=1 AND v.request=r.original_request
         JOIN report_operations o ON o.request=v.request AND o.report=r.report AND o.revision=v.revision
         WHERE r.original_request=?1",
        params![request_id.as_bytes(),selection.goal.as_bytes(),selection.campaign.as_bytes(),selection.assessment.as_bytes(),
            selection.occurrence,selection.authority,selection.tenant,selection.posting_id],
        |row| Ok((row.get::<_,Vec<u8>>(0)?, row.get::<_,bool>(1)?,StoredRevision::from_row(row,2)?)))?;
    let report_id = Uuid::from_slice(&bytes).map_err(|_| PrivateStoreUnavailable)?;
    if !exact || report_id.is_nil() {
        return Err(PrivateStoreUnavailable);
    }
    // Recreate the canonical intent from the held occurrence and the original stored
    // fields. Both forms of Check require it to match the committed operation's bytes.
    let channel = revision.validate(selection, report_id)?;
    Ok(ReportResult::CommittedOriginal {
        request_id,
        posting: posting.reference(held.goal),
        report: ReportSummary {
            report_id,
            origin: ReportOrigin::ApplicantReported,
            revision: 1,
            saved_at: revision.recorded_at,
            changed_at: revision.recorded_at,
            channel,
            application_date: revision.application_date,
            withdrawn: false,
        },
    })
}
