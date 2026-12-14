//! Only the report writer can retire an earlier invocation. A passive return
//! observes that decision and cannot change the operation or consent to a retry.
use super::*;

pub(in crate::prior_application_history) fn unspent_report_fence(
    rows: &PreparedRows<'_>,
    request: Uuid,
    original_invocation: Uuid,
) -> Result<Option<Uuid>, PrivateStoreUnavailable> {
    if !schema::has_invocation_fences(rows)? {
        return Ok(None);
    }
    let bytes = rows
        .query_row(
            "SELECT f.fence FROM report_invocation_fences f
         JOIN report_operations o ON o.request=f.request AND o.invocation=f.original_invocation
         WHERE f.request=?1 AND f.original_invocation=?2 AND f.retry_invocation IS NULL
           AND o.action='recorded' AND o.outcome='fenced_absent' AND o.fence=f.fence
           AND o.report IS NULL AND o.revision IS NULL
           AND NOT EXISTS(SELECT 1 FROM applicant_reports WHERE original_request=f.request)
           AND NOT EXISTS(SELECT 1 FROM report_revisions WHERE request=f.request)",
            params![request.as_bytes(), original_invocation.as_bytes()],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()?;
    bytes
        .map(|value| {
            Uuid::from_slice(&value)
                .ok()
                .filter(|id| !id.is_nil())
                .ok_or(PrivateStoreUnavailable)
        })
        .transpose()
}

#[cfg(test)]
fn current_writer(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    write: &PreparedPair<'_>,
    read: &PreparedPair<'_>,
) -> Result<(HistoryEntryScope, [u8; 32]), PrivateStoreUnavailable> {
    if !(settlement.current)(PreparedPairUse::OriginalObjects) {
        return Err(PrivateStoreUnavailable);
    }
    check_owner(settlement.original, custody)?;
    let scope = HistoryEntryScope::current(settlement.original, settlement.posting)?;
    let store = physical_scope(write, custody)?;
    if physical_scope(read, custody)? != store {
        return Err(PrivateStoreUnavailable);
    }
    Ok((scope, store))
}

/// Explicit owner settlement of one previously admitted operation. The original
/// writer and this decision serialize at the same prepared-pair write transaction.
#[cfg(test)]
pub(crate) fn settle_unconfirmed_report(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    write_pair: PreparedPair<'_>,
    read_pair: PreparedPair<'_>,
    request_id: Uuid,
) -> ReportResult {
    let Ok((scope, store)) = current_writer(custody, settlement, &write_pair, &read_pair) else {
        return ReportResult::Unavailable;
    };
    let held = settlement.original;
    let selection = &scope.selection;
    // Observe the owned original on the settled pair before acquiring the
    // writer. A missing admission cannot start a write or initialize a store.
    let before = read_prepared_pair(lend_report_pair(&read_pair), custody, |rows| {
        schema::validate(rows, selection.applicant, &store)?;
        previous_saves::find_owned_original(rows, selection, held, request_id)
    });
    let observed = match before {
        Ok(Some(original)) if original.outcome == "unconfirmed" => original,
        _ => {
            if !(settlement.current)(PreparedPairUse::OriginalObjects) {
                return ReportResult::Unavailable;
            }
            return recover_recorded_original(
                read_pair,
                custody,
                held,
                settlement.posting,
                request_id,
            );
        }
    };
    if current_writer(custody, settlement, &write_pair, &read_pair).is_err() {
        return ReportResult::Unavailable;
    }
    let joined = ReportCommitCustody {
        store: custody,
        settlement,
    };
    let _completion = write_prepared_pair(write_pair, &joined, |rows| {
        check_owner(held, custody)?;
        schema::validate(rows, selection.applicant, &store)?;
        let original = previous_saves::find_owned_original(rows, selection, held, request_id)?
            .ok_or(PrivateStoreUnavailable)?;
        if original.outcome != "unconfirmed"
            || original.invocation != observed.invocation
            || original.request != observed.request
        {
            return Ok(());
        }
        let request = request_id.as_bytes();
        schema::enable_invocation_fences(rows)?;
        let retired: bool = rows.query_row(
            "SELECT EXISTS(SELECT 1 FROM report_invocation_fences WHERE request=?1)",
            [request],
            |r| r.get(0),
        )?;
        if retired {
            // A retry already consumed the first fence. This settlement has no
            // authority to retire that new invocation or offer another retry.
            return Ok(());
        }
        let fence = Uuid::new_v4();
        let invocation = original.invocation.as_bytes();
        let intent = original.request.intent(selection)?;
        let changed = rows.execute(
            "UPDATE report_operations SET outcome='fenced_absent',fence=?1
             WHERE request=?2 AND invocation=?3 AND outcome='unconfirmed' AND fence IS NULL
               AND action='recorded' AND goal=?4 AND occurrence=?5 AND frozen_intent=?6
               AND report IS NULL AND revision IS NULL
               AND NOT EXISTS(SELECT 1 FROM applicant_reports WHERE original_request=?2)
               AND NOT EXISTS(SELECT 1 FROM report_revisions WHERE request=?2)",
            params![
                fence.as_bytes(),
                request,
                invocation,
                selection.goal.as_bytes(),
                selection.occurrence,
                intent
            ],
        )?;
        if changed != 1 {
            return Err(PrivateStoreUnavailable);
        }
        rows.execute(
            "INSERT INTO report_invocation_fences(request,original_invocation,fence) VALUES(?1,?2,?3)",
            params![request, invocation, fence.as_bytes()],
        )?;
        check_owner(held, custody)
    });
    if !(settlement.current)(PreparedPairUse::OriginalObjects) {
        return ReportResult::Unavailable;
    }
    recover_recorded_original(read_pair, custody, held, settlement.posting, request_id)
}

#[derive(Clone, PartialEq, Eq)]
#[cfg(test)]
struct FencedOriginal {
    request: ReportRequest,
    earlier_invocation: Uuid,
    fence: Uuid,
}

#[cfg(test)]
fn fenced_original(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    request: Uuid,
) -> Result<FencedOriginal, PrivateStoreUnavailable> {
    let original = previous_saves::find_owned_original(rows, selection, held, request)?
        .ok_or(PrivateStoreUnavailable)?;
    let fence =
        unspent_report_fence(rows, request, original.invocation)?.ok_or(PrivateStoreUnavailable)?;
    Ok(FencedOriginal {
        request: original.request,
        earlier_invocation: original.invocation,
        fence,
    })
}

#[cfg(test)]
pub(super) struct RetryConsent {
    id: Uuid,
    scope: HistoryEntryScope,
    store: [u8; 32],
    original: FencedOriginal,
    consumed: bool,
}

#[cfg(test)]
impl OriginalReportForm {
    /// Prepare a separate action on this current native form. A read of the
    /// previous-Saves list or an original Check never creates this permission.
    pub(crate) fn offer_fenced_retry(
        &self,
        custody: &impl ReportWritingNamespace,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        pair: PreparedPair<'_>,
        request_id: Uuid,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        let scope = HistoryEntryScope::current(held, posting)?;
        let store = physical_scope(&pair, custody)?;
        check_owner(held, custody)?;
        let original = read_prepared_pair(pair, custody, |rows| {
            schema::validate(rows, scope.selection.applicant, &store)?;
            fenced_original(rows, &scope.selection, held, request_id)
        })?;
        check_owner(held, custody)?;
        let mut offers = self.retries.lock().map_err(|_| PrivateStoreUnavailable)?;
        if let Some(prior) = offers.get(&request_id) {
            if prior.scope == scope
                && prior.store == store
                && prior.original == original
                && !prior.consumed
            {
                return Ok(prior.id);
            }
            return Err(PrivateStoreUnavailable);
        }
        if offers.len() >= previous_saves::MAX_PREVIOUS_SAVES {
            return Err(PrivateStoreUnavailable);
        }
        let id = Uuid::new_v4();
        offers.insert(
            request_id,
            RetryConsent {
                id,
                scope,
                store,
                original,
                consumed: false,
            },
        );
        Ok(id)
    }

    /// The deliberate action supplies this form's offered consent and the
    /// unchanged original fields. Consume the fence durably before any report
    /// insert; a duplicate consent can only check the same original result.
    pub(crate) fn retry_fenced_report(
        &self,
        custody: &impl ReportWritingNamespace,
        settlement: &ReportSettlementLease<'_>,
        write_pair: PreparedPair<'_>,
        read_pair: PreparedPair<'_>,
        consent_id: Uuid,
        request: &ReportRequest,
    ) -> ReportResult {
        let Ok((scope, store)) = current_writer(custody, settlement, &write_pair, &read_pair)
        else {
            return ReportResult::Unavailable;
        };
        let held = settlement.original;
        let original = {
            let Ok(mut offers) = self.retries.lock() else {
                return ReportResult::Unavailable;
            };
            let Some(offer) = offers.get_mut(&request.request_id) else {
                return ReportResult::Unavailable;
            };
            if offer.id != consent_id
                || offer.scope != scope
                || offer.store != store
                || offer.original.request != *request
            {
                return ReportResult::Unavailable;
            }
            if offer.consumed {
                None
            } else {
                offer.consumed = true;
                Some(offer.original.clone())
            }
        };
        let Some(original) = original else {
            return read_recorded_original(read_pair, custody, held, settlement.posting, request);
        };

        let next = NewReportSave {
            request: request.clone(),
            scope,
            store,
            invocation: Uuid::new_v4(),
        };
        let joined = ReportCommitCustody {
            store: custody,
            settlement,
        };
        let admission = write_prepared_pair(lend_report_pair(&write_pair), &joined, |rows| {
            check_owner(held, custody)?;
            schema::validate(rows, next.scope.selection.applicant, &store)?;
            let observed = fenced_original(rows, &next.scope.selection, held, request.request_id)?;
            if observed != original {
                return Err(PrivateStoreUnavailable);
            }
            let request_id = request.request_id.as_bytes();
            let retry = next.invocation.as_bytes();
            let spent = rows.execute(
                "UPDATE report_invocation_fences SET retry_invocation=?1,enrollment=?2,selection=?3,
                    window=?4,parent=?5,child=?6
                 WHERE request=?7 AND original_invocation=?8 AND fence=?9 AND retry_invocation IS NULL",
                params![retry, held.applicant.enrollment_generation.as_bytes(), held.applicant.selection_generation.as_bytes(),
                    held.window_instance.as_bytes(), held.parent_generation.as_bytes(), held.child_generation.as_bytes(),
                    request_id, original.earlier_invocation.as_bytes(), original.fence.as_bytes()],
            )?;
            let changed = rows.execute(
                "UPDATE report_operations SET invocation=?1,outcome='unconfirmed',fence=NULL
                 WHERE request=?2 AND invocation=?3 AND fence=?4 AND outcome='fenced_absent'
                   AND action='recorded' AND frozen_intent=?5 AND goal=?6 AND occurrence=?7",
                params![
                    retry,
                    request_id,
                    original.earlier_invocation.as_bytes(),
                    original.fence.as_bytes(),
                    request.intent(&next.scope.selection)?,
                    next.scope.selection.goal.as_bytes(),
                    next.scope.selection.occurrence
                ],
            )?;
            if spent != 1 || changed != 1 {
                return Err(PrivateStoreUnavailable);
            }
            check_owner(held, custody)
        });
        if matches!(admission, PreparedPairResult::CommittedCandidate(())) {
            return RetainedReportSave {
                admitted: next,
                is_retry: true,
            }
            .record(custody, settlement, write_pair, read_pair);
        }
        if !(settlement.current)(PreparedPairUse::OriginalObjects) {
            return ReportResult::Unavailable;
        }
        read_recorded_original(read_pair, custody, held, settlement.posting, request)
    }
}
