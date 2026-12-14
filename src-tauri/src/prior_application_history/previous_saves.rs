//! Recover distinct native Save admissions for the current enrolled posting.
use super::*;
use crate::saved_goal_entries::Unavailable;

pub(super) const MAX_PREVIOUS_SAVES: usize = 20;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviousReportSave {
    request_id: Uuid,
    save_number: i64,
    reported_channel: ReportedChannel,
    application_date: Option<String>,
    state: PreviousSaveState,
    receipt: Option<ReportResult>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum PreviousSaveState {
    Unconfirmed,
    ProvedAbsent,
    CommittedOriginal,
}

struct StoredAdmission {
    request: Vec<u8>,
    invocation: Vec<u8>,
    frozen_intent: Vec<u8>,
    scope_matches: bool,
    outcome: String,
    save_number: i64,
    enrollment: Vec<u8>,
    selection: Vec<u8>,
    window: Vec<u8>,
    parent: Vec<u8>,
    child: Vec<u8>,
    channel: String,
    application_date: Option<String>,
}

enum AdmissionLookup<'a> {
    After(&'a [u8]),
    #[cfg(test)]
    Exact(&'a Uuid),
}

pub(super) struct OwnedOriginalReport {
    pub(super) request: ReportRequest,
    pub(super) invocation: Uuid,
    #[cfg(test)]
    pub(super) outcome: String,
}

#[cfg(test)]
pub(super) fn find_owned_original(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    request: Uuid,
) -> Result<Option<OwnedOriginalReport>, PrivateStoreUnavailable> {
    if !schema::has_admissions(rows)? {
        return Ok(None);
    }
    StoredAdmission::read(rows, selection, AdmissionLookup::Exact(&request))?
        .map(|admission| admission.original(selection, held))
        .transpose()
}

impl StoredAdmission {
    fn read(
        rows: &PreparedRows<'_>,
        selection: &ReportSelection,
        lookup: AdmissionLookup<'_>,
    ) -> Result<Option<Self>, PrivateStoreUnavailable> {
        // The range and exact lookup use the same validated scope and row shape.
        let (comparison, request) = match lookup {
            AdmissionLookup::After(after) => (">", after),
            #[cfg(test)]
            AdmissionLookup::Exact(id) => ("=", id.as_bytes().as_slice()),
        };
        let sql = format!(
            "SELECT o.request,o.invocation,o.frozen_intent,o.outcome,a.save_number,a.enrollment,
                    a.selection,a.window,a.parent,a.child,a.channel,a.application_date,
                    o.goal=a.goal AND o.occurrence=a.occurrence AND o.action='recorded'
             FROM report_admissions a LEFT JOIN report_operations o ON o.request=a.request
             WHERE a.goal=?1 AND a.occurrence=?2 AND a.request{comparison}?3
             ORDER BY a.request LIMIT 1"
        );
        Ok(rows
            .query_row(
                &sql,
                params![selection.goal.as_bytes(), selection.occurrence, request],
                |r| {
                    Ok(Self {
                        request: r.get(0)?,
                        invocation: r.get(1)?,
                        frozen_intent: r.get(2)?,
                        outcome: r.get(3)?,
                        save_number: r.get(4)?,
                        enrollment: r.get(5)?,
                        selection: r.get(6)?,
                        window: r.get(7)?,
                        parent: r.get(8)?,
                        child: r.get(9)?,
                        channel: r.get(10)?,
                        application_date: r.get(11)?,
                        scope_matches: r.get(12)?,
                    })
                },
            )
            .optional()?)
    }

    fn original(
        &self,
        current: &ReportSelection,
        held: &HeldSavedGoal<'_>,
    ) -> Result<OwnedOriginalReport, PrivateStoreUnavailable> {
        fn non_nil(bytes: &[u8]) -> Result<Uuid, PrivateStoreUnavailable> {
            Uuid::from_slice(bytes)
                .ok()
                .filter(|id| !id.is_nil())
                .ok_or(PrivateStoreUnavailable)
        }
        let request_id = non_nil(&self.request)?;
        if !self.scope_matches || non_nil(&self.enrollment)? != held.applicant.enrollment_generation
        {
            return Err(PrivateStoreUnavailable);
        }
        // Historical admission generations are provenance. The returning child
        // independently holds today's selected applicant, goal and posting.
        for generation in [
            &self.invocation,
            &self.selection,
            &self.window,
            &self.parent,
            &self.child,
        ] {
            non_nil(generation)?;
        }
        let channel = ReportedChannel::parse(&self.channel)?;
        let date = self.application_date.as_deref();
        validate_application_date(date)?;
        let expected =
            current.frozen_intent(request_id, "recorded", None, Some((&channel, date)))?;
        if expected != self.frozen_intent {
            return Err(PrivateStoreUnavailable);
        }

        Ok(OwnedOriginalReport {
            request: ReportRequest {
                request_id,
                reported_channel: channel,
                application_date: self.application_date.clone(),
            },
            invocation: non_nil(&self.invocation)?,
            #[cfg(test)]
            outcome: self.outcome.clone(),
        })
    }

    fn recover(
        self,
        rows: &PreparedRows<'_>,
        current: &ReportSelection,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<PreviousReportSave, PrivateStoreUnavailable> {
        let original = self.original(current, held)?;
        let request_id = original.request.request_id;
        let (state, receipt) = match self.outcome.as_str() {
            "unconfirmed" => {
                let unused = rows.query_row(
                    "SELECT NOT EXISTS(SELECT 1 FROM applicant_reports WHERE original_request=?1)
                        AND NOT EXISTS(SELECT 1 FROM report_revisions WHERE request=?1)",
                    [request_id.as_bytes()],
                    |r| r.get::<_, bool>(0),
                )?;
                if !unused {
                    return Err(PrivateStoreUnavailable);
                }
                (PreviousSaveState::Unconfirmed, None)
            }
            "fenced_absent"
                if admission::unspent_report_fence(rows, request_id, original.invocation)?
                    .is_some() =>
            {
                (PreviousSaveState::ProvedAbsent, None)
            }
            "committed_original" => (
                PreviousSaveState::CommittedOriginal,
                Some(admission::committed_original_receipt(
                    rows, current, held, posting, request_id,
                )?),
            ),
            _ => return Err(PrivateStoreUnavailable),
        };
        Ok(PreviousReportSave {
            request_id,
            save_number: self.save_number,
            reported_channel: original.request.reported_channel,
            application_date: original.request.application_date,
            state,
            receipt,
        })
    }
}

/// Return all addressable admissions for this posting within the bounded read.
/// Missing original custody, an unproved admission or a larger population holds
/// the return. This read only addresses Check and grants neither Save nor retry.
pub(crate) fn read_previous_report_saves(
    pair: PreparedPair<'_>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<Vec<PreviousReportSave>, PrivateStoreUnavailable> {
    let selection = ReportSelection::from_entry(held, posting)?;
    let physical = physical_scope(&pair, custody)?;
    check_owner(held, custody)?;
    let originals = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        schema::validate_layout(rows, selection.applicant, &physical)?;
        if !schema::has_admissions(rows)? {
            return Err(PrivateStoreUnavailable);
        }
        let operations = schema::bounded_recorded_population(
            rows,
            selection.goal,
            &selection.occurrence,
            MAX_PREVIOUS_SAVES,
        )?;
        let mut previous = Vec::new();
        let mut after = Vec::new();
        while let Some(admission) =
            StoredAdmission::read(rows, &selection, AdmissionLookup::After(&after))?
        {
            if previous.len() == MAX_PREVIOUS_SAVES {
                return Err(PrivateStoreUnavailable);
            }
            let original = admission.recover(rows, &selection, held, posting)?;
            after.clear();
            after.extend_from_slice(original.request_id.as_bytes());
            previous.push(original);
        }
        // Every returned admission joined its own unique, same-scope recorded
        // operation. Equal counts in this snapshot also prove the reverse.
        if previous.is_empty() || previous.len() != operations {
            return Err(PrivateStoreUnavailable);
        }
        Ok(previous)
    })?;
    check_owner(held, custody)?;
    Ok(originals)
}

/// Keep the provider's original pair and the current child joined until the
/// complete reply has been serialized. A positively empty directory cannot
/// identify an original operation.
pub(crate) fn publish_previous_report_saves(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    source: &dyn ReportHistorySource,
) -> Result<String, Unavailable> {
    let mut reply = None;
    source.with_existing_report_store(
        held,
        posting,
        Box::new(|pair, custody, current| {
            current()?;
            let original = pair.ok_or(Unavailable)?;
            let previous = read_previous_report_saves(original, custody, held, posting)?;
            let serialized = serde_json::to_string(&previous).map_err(|_| Unavailable)?;
            current()?;
            check_owner(held, custody)?;
            reply = Some(serialized);
            Ok(())
        }),
    )?;
    held.check_current()?;
    reply.ok_or(Unavailable)
}
