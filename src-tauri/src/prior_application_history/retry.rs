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

#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum ReportRetryPreparation {
    Report(ReportResult),
    Offer(ReportRetryOffer),
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ReportRetryOffer {
    RetryOffered {
        posting: PostingReference,
        request: ReportRequest,
        save_number: i64,
        consent_id: Uuid,
    },
}

#[derive(Clone, PartialEq, Eq)]
struct FencedOriginal {
    request: ReportRequest,
    save_number: i64,
    earlier_invocation: Uuid,
    fence: Uuid,
}

enum Resolution {
    Pending(previous_saves::OwnedOriginalReport),
    Fenced(FencedOriginal),
    Committed(ReportResult),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConsentUse {
    Offered,
    Writing,
    Spent,
}

pub(super) struct RetryConsent {
    id: Uuid,
    scope: HistoryEntryScope,
    parent: Uuid,
    store: [u8; 32],
    original: FencedOriginal,
    usage: ConsentUse,
}

struct RetryOwner<'a, 'hold, C> {
    custody: &'a C,
    settlement: &'a ReportSettlementLease<'hold>,
    scope: HistoryEntryScope,
    store: [u8; 32],
}

impl<'a, 'hold, C: ReportWritingNamespace> RetryOwner<'a, 'hold, C> {
    fn open(
        custody: &'a C,
        settlement: &'a ReportSettlementLease<'hold>,
        write: &PreparedPair<'_>,
        read: &PreparedPair<'_>,
    ) -> Result<Self, PrivateStoreUnavailable> {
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
            return Err(PrivateStoreUnavailable);
        }
        let owner = Self {
            custody,
            settlement,
            scope: HistoryEntryScope::current(held, settlement.posting)?,
            store: physical_scope(write, custody)?,
        };
        owner.current()?;
        if physical_scope(read, custody)? != owner.store {
            return Err(PrivateStoreUnavailable);
        }
        Ok(owner)
    }

    fn current(&self) -> Result<(), PrivateStoreUnavailable> {
        if !(self.settlement.current)(PreparedPairUse::OriginalObjects) {
            return Err(PrivateStoreUnavailable);
        }
        check_owner(self.settlement.original, self.custody)
    }

    fn exact(
        &self,
        rows: &PreparedRows<'_>,
        request: &ReportRequest,
        save_number: i64,
    ) -> Result<previous_saves::OwnedOriginalReport, PrivateStoreUnavailable> {
        let selection = &self.scope.selection;
        schema::validate(rows, selection.applicant, &self.store)?;
        schema::bounded_recorded_population(
            rows,
            selection.goal,
            &selection.occurrence,
            previous_saves::MAX_PREVIOUS_SAVES,
        )?;
        let original = previous_saves::find_owned_original(
            rows,
            selection,
            self.settlement.original,
            request.request_id,
        )?
        .ok_or(PrivateStoreUnavailable)?;
        if original.request != *request || original.save_number != save_number {
            return Err(PrivateStoreUnavailable);
        }
        Ok(original)
    }

    fn read(
        &self,
        pair: &PreparedPair<'_>,
        request: &ReportRequest,
        save_number: i64,
    ) -> Result<Resolution, PrivateStoreUnavailable> {
        self.current()?;
        let joined = ReportCommitCustody {
            store: self.custody,
            settlement: self.settlement,
        };
        let observed = read_prepared_pair(lend_report_pair(pair), &joined, |rows| {
            let original = self.exact(rows, request, save_number)?;
            match original.outcome.as_str() {
                "unconfirmed" => {
                    let absent: bool = rows.query_row(
                        "SELECT NOT EXISTS(SELECT 1 FROM applicant_reports WHERE original_request=?1)
                           AND NOT EXISTS(SELECT 1 FROM report_revisions WHERE request=?1)",
                        [request.request_id.as_bytes()],
                        |row| row.get(0),
                    )?;
                    if !absent {
                        return Err(PrivateStoreUnavailable);
                    }
                    Ok(Resolution::Pending(original))
                }
                "fenced_absent" => Ok(Resolution::Fenced(read_fence(rows, original)?)),
                "committed_original" => Ok(Resolution::Committed(committed_original_receipt(
                    rows,
                    &self.scope.selection,
                    self.settlement.original,
                    self.settlement.posting,
                    request.request_id,
                )?)),
                _ => Err(PrivateStoreUnavailable),
            }
        })?;
        self.current()?;
        Ok(observed)
    }

    fn retire(
        &self,
        rows: &PreparedRows<'_>,
        observed: &previous_saves::OwnedOriginalReport,
    ) -> Result<(), PrivateStoreUnavailable> {
        self.current()?;
        let latest = self.exact(rows, &observed.request, observed.save_number)?;
        if latest != *observed {
            // The original or another deliberate resolution got the writer first.
            // Only the closed reread may disclose what won.
            return Ok(());
        }
        schema::enable_invocation_fences(rows)?;
        let fence = Uuid::new_v4();
        let selection = &self.scope.selection;
        let request = observed.request.request_id.as_bytes();
        let invocation = observed.invocation.as_bytes();
        let changed = rows.execute(
            "UPDATE report_operations SET outcome='fenced_absent',fence=?1
             WHERE request=?2 AND invocation=?3 AND outcome='unconfirmed' AND fence IS NULL
               AND action='recorded' AND goal=?4 AND occurrence=?5 AND frozen_intent=?6
               AND report IS NULL AND revision IS NULL
               AND NOT EXISTS(SELECT 1 FROM report_invocation_fences WHERE request=?2)
               AND NOT EXISTS(SELECT 1 FROM applicant_reports WHERE original_request=?2)
               AND NOT EXISTS(SELECT 1 FROM report_revisions WHERE request=?2)",
            params![
                fence.as_bytes(),
                request,
                invocation,
                selection.goal.as_bytes(),
                selection.occurrence,
                observed.request.intent(selection)?
            ],
        )?;
        if changed != 1 {
            return Err(PrivateStoreUnavailable);
        }
        rows.execute(
            "INSERT INTO report_invocation_fences(request,original_invocation,fence) VALUES(?1,?2,?3)",
            params![request, invocation, fence.as_bytes()],
        )?;
        self.current()
    }
}

fn read_fence(
    rows: &PreparedRows<'_>,
    original: previous_saves::OwnedOriginalReport,
) -> Result<FencedOriginal, PrivateStoreUnavailable> {
    let fence = unspent_report_fence(rows, original.request.request_id, original.invocation)?
        .ok_or(PrivateStoreUnavailable)?;
    Ok(FencedOriginal {
        request: original.request,
        save_number: original.save_number,
        earlier_invocation: original.invocation,
        fence,
    })
}

impl OriginalReportForm {
    fn consent_to_retry(
        &self,
        owner: &RetryOwner<'_, '_, impl ReportWritingNamespace>,
        original: FencedOriginal,
    ) -> Result<Uuid, PrivateStoreUnavailable> {
        let mut offers = self.retries.lock().map_err(|_| PrivateStoreUnavailable)?;
        let request = original.request.request_id;
        let parent = owner.settlement.original.parent_generation;
        if let Some(prior) = offers.get(&request) {
            if prior.scope != owner.scope
                || prior.parent != parent
                || prior.store != owner.store
                || prior.original != original
                || prior.usage == ConsentUse::Writing
            {
                return Err(PrivateStoreUnavailable);
            }
            if prior.usage == ConsentUse::Offered {
                return Ok(prior.id);
            }
        } else if offers.len() >= previous_saves::MAX_PREVIOUS_SAVES {
            return Err(PrivateStoreUnavailable);
        }
        let id = Uuid::new_v4();
        offers.insert(
            request,
            RetryConsent {
                id,
                scope: owner.scope.clone(),
                parent,
                store: owner.store,
                original,
                usage: ConsentUse::Offered,
            },
        );
        Ok(id)
    }
}

/// A deliberate resolution can fence only the previously admitted, exact Save.
pub(crate) fn prepare_report_retry(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    form: &OriginalReportForm,
    write_pair: PreparedPair<'_>,
    read_pair: PreparedPair<'_>,
    request: &ReportRequest,
    save_number: i64,
) -> ReportRetryPreparation {
    let unavailable = || ReportRetryPreparation::Report(ReportResult::Unavailable);
    let Ok(owner) = RetryOwner::open(custody, settlement, &write_pair, &read_pair) else {
        return unavailable();
    };
    let observed = match owner.read(&read_pair, request, save_number) {
        Ok(Resolution::Pending(original)) => {
            let joined = ReportCommitCustody {
                store: custody,
                settlement,
            };
            let _completion =
                write_prepared_pair(write_pair, &joined, |rows| owner.retire(rows, &original));
            owner.read(&read_pair, request, save_number)
        }
        other => other,
    };
    match observed {
        Ok(Resolution::Committed(receipt)) => ReportRetryPreparation::Report(receipt),
        Ok(Resolution::Fenced(original)) => {
            let Ok(consent_id) = form.consent_to_retry(&owner, original) else {
                return unavailable();
            };
            if owner.current().is_err() {
                return unavailable();
            }
            ReportRetryPreparation::Offer(ReportRetryOffer::RetryOffered {
                posting: settlement.posting.reference(settlement.original.goal),
                request: request.clone(),
                save_number,
                consent_id,
            })
        }
        Ok(Resolution::Pending(_)) => ReportRetryPreparation::Report(ReportResult::Unconfirmed),
        Err(_) => unavailable(),
    }
}

pub(crate) struct RetryInput<'a> {
    pub(crate) request: &'a ReportRequest,
    pub(crate) save_number: i64,
    pub(crate) consent_id: Uuid,
}

/// Spend a one-time consent and record its one original report.
#[expect(
    clippy::too_many_arguments,
    reason = "The held owner and form, the exact read and write pairs, and the complete deliberate retry input cross this boundary"
)]
pub(crate) fn retry_report(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    form: &OriginalReportForm,
    write_pair: PreparedPair<'_>,
    read_pair: PreparedPair<'_>,
    request: &ReportRequest,
    save_number: i64,
    consent_id: Uuid,
) -> ReportResult {
    retry_report_at_insert(
        custody,
        settlement,
        form,
        write_pair,
        read_pair,
        RetryInput {
            request,
            save_number,
            consent_id,
        },
        || Ok(()),
    )
}

fn retry_report_at_insert(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    form: &OriginalReportForm,
    write_pair: PreparedPair<'_>,
    read_pair: PreparedPair<'_>,
    input: RetryInput<'_>,
    before_insert: impl FnOnce() -> Result<(), PrivateStoreUnavailable>,
) -> ReportResult {
    let RetryInput {
        request,
        save_number,
        consent_id,
    } = input;
    let Ok(owner) = RetryOwner::open(custody, settlement, &write_pair, &read_pair) else {
        return ReportResult::Unavailable;
    };
    let held = settlement.original;
    let original = {
        let Ok(mut offers) = form.retries.lock() else {
            return ReportResult::Unavailable;
        };
        let Some(offer) = offers.get_mut(&request.request_id) else {
            return ReportResult::Unavailable;
        };
        if offer.id != consent_id
            || offer.scope != owner.scope
            || offer.parent != held.parent_generation
            || offer.store != owner.store
            || offer.original.request != *request
            || offer.original.save_number != save_number
        {
            return ReportResult::Unavailable;
        }
        if offer.usage == ConsentUse::Offered {
            offer.usage = ConsentUse::Writing;
            Some(offer.original.clone())
        } else {
            None
        }
    };
    if let Some(original) = original {
        if matches!(owner.read(&read_pair, request, save_number), Ok(Resolution::Fenced(fence)) if fence == original)
        {
            let retained = RetainedReportSave {
                admitted: NewReportSave {
                    request: request.clone(),
                    scope: owner.scope.clone(),
                    store: owner.store,
                    invocation: Uuid::new_v4(),
                },
                is_retry: true,
            };
            let joined = ReportCommitCustody {
                store: custody,
                settlement,
            };
            let _completion = write_prepared_pair(write_pair, &joined, |rows| {
                owner.current()?;
                if read_fence(rows, owner.exact(rows, request, save_number)?)? != original {
                    return Err(PrivateStoreUnavailable);
                }
                spend_fence(rows, held, &original, &retained.admitted)?;
                before_insert()?;
                retained.record_in(rows, custody, settlement)
            });
        }
        let Ok(mut offers) = form.retries.lock() else {
            return ReportResult::Unavailable;
        };
        let Some(offer) = offers.get_mut(&request.request_id) else {
            return ReportResult::Unavailable;
        };
        if offer.id != consent_id || offer.usage != ConsentUse::Writing {
            return ReportResult::Unavailable;
        }
        offer.usage = ConsentUse::Spent;
    }
    match owner.read(&read_pair, request, save_number) {
        Ok(Resolution::Committed(receipt)) => receipt,
        Ok(Resolution::Fenced(_)) => ReportResult::ProvedAbsent,
        Ok(Resolution::Pending(_)) => ReportResult::Unconfirmed,
        Err(_) => ReportResult::Unavailable,
    }
}

fn spend_fence(
    rows: &PreparedRows<'_>,
    held: &HeldSavedGoal<'_>,
    original: &FencedOriginal,
    next: &NewReportSave,
) -> Result<(), PrivateStoreUnavailable> {
    let request_id = next.request.request_id.as_bytes();
    let retry = next.invocation.as_bytes();
    let spent = rows.execute(
        "UPDATE report_invocation_fences SET retry_invocation=?1,enrollment=?2,selection=?3,
            window=?4,parent=?5,child=?6
         WHERE request=?7 AND original_invocation=?8 AND fence=?9 AND retry_invocation IS NULL",
        params![
            retry,
            held.applicant.enrollment_generation.as_bytes(),
            held.applicant.selection_generation.as_bytes(),
            held.window_instance.as_bytes(),
            held.parent_generation.as_bytes(),
            held.child_generation.as_bytes(),
            request_id,
            original.earlier_invocation.as_bytes(),
            original.fence.as_bytes(),
        ],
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
            next.request.intent(&next.scope.selection)?,
            next.scope.selection.goal.as_bytes(),
            next.scope.selection.occurrence,
        ],
    )?;
    if spent != 1 || changed != 1 {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn rollback_retry_before_insert(
    custody: &impl ReportWritingNamespace,
    settlement: &ReportSettlementLease<'_>,
    form: &OriginalReportForm,
    write_pair: PreparedPair<'_>,
    read_pair: PreparedPair<'_>,
    input: RetryInput<'_>,
) -> ReportResult {
    retry_report_at_insert(
        custody,
        settlement,
        form,
        write_pair,
        read_pair,
        input,
        || Err(PrivateStoreUnavailable),
    )
}
