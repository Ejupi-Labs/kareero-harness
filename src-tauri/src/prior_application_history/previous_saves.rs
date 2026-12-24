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
    Exact(&'a Uuid),
}

#[derive(PartialEq, Eq)]
pub(super) struct OwnedOriginalReport {
    pub(super) request: ReportRequest,
    pub(super) invocation: Uuid,
    pub(super) save_number: i64,
    pub(super) outcome: String,
}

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
        if !self.scope_matches
            || non_nil(&self.enrollment)? != held.applicant.enrollment_generation
            || !(1..=9_007_199_254_740_991).contains(&self.save_number)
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
            save_number: self.save_number,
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
        let previous = previous_for(rows, &selection, held, posting)?;
        if previous.is_empty() {
            return Err(PrivateStoreUnavailable);
        }
        Ok(previous)
    })?;
    check_owner(held, custody)?;
    Ok(originals)
}

/// Recover every original for the exact posting in one settled read snapshot.
fn previous_for(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<Vec<PreviousReportSave>, PrivateStoreUnavailable> {
    let operations = schema::bounded_recorded_population(
        rows,
        selection.goal,
        &selection.occurrence,
        MAX_PREVIOUS_SAVES,
    )?;
    if !schema::has_admissions(rows)? {
        return if operations == 0 {
            Ok(Vec::new())
        } else {
            Err(PrivateStoreUnavailable)
        };
    }
    let mut previous = Vec::new();
    let mut after = Vec::new();
    while let Some(admission) =
        StoredAdmission::read(rows, selection, AdmissionLookup::After(&after))?
    {
        if previous.len() == MAX_PREVIOUS_SAVES {
            return Err(PrivateStoreUnavailable);
        }
        let original = admission.recover(rows, selection, held, posting)?;
        after.clear();
        after.extend_from_slice(original.request_id.as_bytes());
        previous.push(original);
    }
    // Every returned admission joined its own unique, same-scope recorded
    // operation. Equal counts in this snapshot also prove the reverse.
    if previous.len() != operations {
        return Err(PrivateStoreUnavailable);
    }
    previous.sort_by_key(|original| original.save_number);
    Ok(previous)
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum PersonalHistoryKind {
    Available,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum NewReport {
    Offered,
}

/// The ordinary personal section is independent of the attempt sources. Its
/// report rows and original receipts came from the same authorized snapshot.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersonalReportProjection {
    #[serde(skip)]
    pub(super) scope: HistoryEntryScope,
    kind: PersonalHistoryKind,
    posting: PostingReference,
    reports: Vec<ReportSummary>,
    originals: Vec<PreviousReportSave>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new_report: Option<NewReport>,
}

/// A one-use cue for the original public shortlist row. It carries no report
/// identifier or authority to act on an application.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersonalReportReturnSummary {
    pub(crate) goal_id: Uuid,
    pub(crate) campaign_id: Uuid,
    pub(crate) assessment_id: Uuid,
    pub(crate) posting: PostingReference,
    pub(crate) active_count: u8,
    pub(crate) withdrawn_count: u8,
    pub(crate) latest: Option<LatestPersonalReport>,
    pub(crate) unsettled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LatestPersonalReport {
    pub(crate) reported_channel: ReportedChannel,
    pub(crate) application_date: Option<String>,
}

impl PersonalReportProjection {
    pub(crate) fn new_report_offered(&self) -> bool {
        self.new_report.is_some()
    }

    pub(crate) fn withhold_new_report(&mut self) {
        self.new_report = None;
    }

    fn into_return_summary(
        self,
        form_settled: bool,
        changes_settled: bool,
    ) -> Result<PersonalReportReturnSummary, PrivateStoreUnavailable> {
        if self.originals.len() > MAX_PREVIOUS_SAVES
            || self
                .originals
                .windows(2)
                .any(|pair| pair[0].save_number >= pair[1].save_number)
        {
            return Err(PrivateStoreUnavailable);
        }
        let count = self.reports.len();
        let mut current: std::collections::BTreeMap<_, _> = self
            .reports
            .into_iter()
            .map(|report| (report.report_id, report))
            .collect();
        if current.len() != count {
            return Err(PrivateStoreUnavailable);
        }
        let mut active_count = 0;
        let mut withdrawn_count = 0;
        let mut latest = None;
        let mut unsettled = !form_settled || !changes_settled;
        for original in self.originals.into_iter().rev() {
            match (original.state, original.receipt) {
                (
                    PreviousSaveState::CommittedOriginal,
                    Some(ReportResult::CommittedOriginal { report, .. }),
                ) => {
                    let report = current
                        .remove(&report.report_id)
                        .ok_or(PrivateStoreUnavailable)?;
                    if report.withdrawn {
                        withdrawn_count += 1;
                    } else {
                        active_count += 1;
                        if latest.is_none() {
                            latest = Some(LatestPersonalReport {
                                reported_channel: report.channel,
                                application_date: report.application_date,
                            });
                        }
                    }
                }
                (PreviousSaveState::Unconfirmed | PreviousSaveState::ProvedAbsent, None) => {
                    unsettled = true
                }
                _ => return Err(PrivateStoreUnavailable),
            }
        }
        if !current.is_empty() {
            return Err(PrivateStoreUnavailable);
        }
        let selection = self.scope.selection;
        Ok(PersonalReportReturnSummary {
            goal_id: selection.goal,
            campaign_id: selection.campaign,
            assessment_id: selection.assessment,
            posting: self.posting,
            active_count,
            withdrawn_count,
            latest,
            unsettled,
        })
    }

    pub(super) fn committed_request(&self, request: &ReportRequest) -> bool {
        self.originals.iter().any(|original| {
            original.request_id == request.request_id
                && original.reported_channel == request.reported_channel
                && original.application_date == request.application_date
                && matches!(original.state, PreviousSaveState::CommittedOriginal)
        })
    }
}

pub(crate) fn read_personal_reports(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<PersonalReportProjection, PrivateStoreUnavailable> {
    read_personal_projection(pair, custody, held, posting, None).map(|(projection, _)| projection)
}

pub(crate) fn read_personal_report_return(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    form: &OriginalReportForm,
    changes: &ReportChangeForm,
) -> Result<PersonalReportReturnSummary, PrivateStoreUnavailable> {
    let (projection, changes_settled) =
        read_personal_projection(pair, custody, held, posting, Some(changes))?;
    let form_settled = form.settled(held, posting, &projection)?;
    check_owner(held, custody)?;
    projection.into_return_summary(form_settled, changes_settled)
}

fn read_personal_projection(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    changes: Option<&ReportChangeForm>,
) -> Result<(PersonalReportProjection, bool), PrivateStoreUnavailable> {
    let scope = HistoryEntryScope::current(held, posting)?;
    let selection = &scope.selection;
    check_owner(held, custody)?;
    let (reports, originals, offered, changes_settled) = if let Some(pair) = pair {
        let physical = physical_scope(&pair, custody)?;
        read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
            schema::validate(rows, selection.applicant, &physical)?;
            let (reports, originals) = personal_for(rows, selection, held, posting)?;
            let offered = originals.len() < MAX_PREVIOUS_SAVES
                && schema::operation_append_available(rows)?
                && originals_settled(&originals);
            let settled = changes.map_or(Ok(true), |changes| {
                changes.settled_in_snapshot(Some((rows, &physical)), custody, held, posting)
            })?;
            Ok((reports, originals, offered, settled))
        })?
    } else {
        // A provider may supply None only under its independent unused witness.
        // File-name absence is an additional check, never original proof.
        confirm_absent(custody)?;
        check_owner(held, custody)?;
        let settled = changes.map_or(Ok(true), |changes| {
            changes.settled_in_snapshot(None, custody, held, posting)
        })?;
        confirm_absent(custody)?;
        (Vec::new(), Vec::new(), true, settled)
    };
    check_owner(held, custody)?;
    Ok((
        PersonalReportProjection {
            scope,
            kind: PersonalHistoryKind::Available,
            posting: posting.reference(held.goal),
            reports,
            originals,
            new_report: offered.then_some(NewReport::Offered),
        },
        changes_settled,
    ))
}

fn personal_for(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<(Vec<ReportSummary>, Vec<PreviousReportSave>), PrivateStoreUnavailable> {
    let originals = previous_for(rows, selection, held, posting)?;
    let (reports, continuation) = page_for(rows, selection, None)?;
    // Every personal report must join one original retained receipt, and every
    // committed original must have its current report in this page.
    let committed: Vec<_> = originals
        .iter()
        .filter_map(|original| match &original.receipt {
            Some(ReportResult::CommittedOriginal { report, .. }) => Some(report.report_id),
            _ => None,
        })
        .collect();
    if continuation.is_some()
        || reports.len() != committed.len()
        || reports
            .iter()
            .any(|report| !committed.contains(&report.report_id))
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok((reports, originals))
}

fn originals_settled(originals: &[PreviousReportSave]) -> bool {
    originals
        .iter()
        .all(|original| matches!(original.state, PreviousSaveState::CommittedOriginal))
}

pub(super) fn editing_ready(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<bool, PrivateStoreUnavailable> {
    let (_, originals) = personal_for(rows, selection, held, posting)?;
    Ok(originals_settled(&originals))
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

#[cfg(test)]
mod return_tests;
