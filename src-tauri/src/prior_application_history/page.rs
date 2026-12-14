//! Native report rows and the Goal Agent owner's original attempt evidence for one
//! selected History child. An unavailable original cannot supply an empty facet.
use super::continuation::OriginalReportPair;
use super::*;
use crate::saved_goal_entries::Unavailable;
use std::sync::Arc;

/// The provider lends its original read-only pair, or its positively empty
/// writing directory, through the callback and checks custody again before return.
/// The final argument positively rejoins the names to the same independently
/// held directory, main and PERSIST journal (or verifies continued absence).
/// It remains callable after SQLite closes and cannot reenter the store.
pub(crate) type UseReportStore<'a> = Box<
    dyn FnOnce(
            Option<PreparedPair<'_>>,
            &dyn ReportWritingNamespace,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable>
        + 'a,
>;
pub(crate) trait ReportHistorySource: Send + Sync {
    fn with_existing_report_store(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        use_source: UseReportStore<'_>,
    ) -> Result<(), Unavailable>;
}
pub(crate) struct ReportHistoryReader(pub(crate) Arc<dyn ReportHistorySource>);

/// The Goal Agent owner supplies only approved public cues. It separately joins
/// the real review, attempt and receipt to the native selected occurrence.
#[derive(Serialize)]
pub(crate) struct OriginalAttemptSummary {
    pub(crate) reference: String,
    pub(crate) preview: String,
    pub(crate) outcome: String,
    pub(crate) receipt: Option<String>,
}

// This is the output contract of the independent attempt owner. The installed
// reader accepts neither a synthetic match nor an inferred empty result.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the controlled attempt owner supplies evidence until the installed source is qualified"
    )
)]
pub(crate) enum OriginalAttemptRows {
    Matched(Vec<OriginalAttemptSummary>),
    ProvedEmpty,
}

pub(crate) struct SelectedOriginalAttempts {
    scope: HistoryEntryScope,
    rows: OriginalAttemptRows,
}

#[cfg(test)]
impl SelectedOriginalAttempts {
    /// Called only by the attempt owner after reading its recognized original
    /// for the supplied child. It reports uncertainty by returning Unavailable.
    pub(crate) fn from_original(
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        rows: OriginalAttemptRows,
    ) -> Result<Self, Unavailable> {
        if let OriginalAttemptRows::Matched(items) = &rows {
            // Refuse the whole page when an owner cannot supply its bounded projection.
            // No partial result may turn an undisclosed original into a proved absence.
            const MAX_PUBLIC_ATTEMPT_BYTES: usize = 64 * 1024;
            if items.is_empty() || items.len() > PAGE_SIZE {
                return Err(Unavailable);
            }
            let mut size = 0usize;
            for row in items {
                if row.reference.is_empty()
                    || row.preview.is_empty()
                    || row.outcome.is_empty()
                    || row.receipt.as_deref() == Some("")
                {
                    return Err(Unavailable);
                }
                for field in [
                    Some(row.reference.as_str()),
                    Some(row.preview.as_str()),
                    Some(row.outcome.as_str()),
                    row.receipt.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    size = size.checked_add(field.len()).ok_or(Unavailable)?;
                }
            }
            if size > MAX_PUBLIC_ATTEMPT_BYTES {
                return Err(Unavailable);
            }
        }
        Ok(Self {
            scope: HistoryEntryScope::current(held, posting)?,
            rows,
        })
    }
}

/// Keep the independently held Goal Agent source alive until publication. Its
/// check must still refer to the same original, including when proving absence.
/// Recheck after the callback before returning. Reuse the already-held applicant
/// and navigation guards rather than reacquiring those outer locks.
pub(crate) type UseOriginalAttempts<'a> = Box<
    dyn FnOnce(
            SelectedOriginalAttempts,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable>
        + 'a,
>;
pub(crate) trait OriginalAttemptHistorySource: Send + Sync {
    fn with_original_attempts(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        publish: UseOriginalAttempts<'_>,
    ) -> Result<(), Unavailable>;
}
pub(crate) struct OriginalAttemptHistoryReader(pub(crate) Arc<dyn OriginalAttemptHistorySource>);

#[derive(Serialize)]
struct ApplicationHistoryPage {
    posting: PostingReference,
    reports: Vec<ReportSummary>,
    continuation: Option<String>,
    attempts: Vec<OriginalAttemptSummary>,
}

/// Prepare the actual IPC JSON body before releasing either original source.
/// A later failure from either enclosing owner suppresses the complete reply.
pub(crate) fn read_application_history_page(
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    pages: &HistoryContinuations,
    after: Option<&str>,
    reports: &dyn ReportHistorySource,
    attempts: &dyn OriginalAttemptHistorySource,
) -> Result<String, Unavailable> {
    let original = HistoryEntryScope::current(held, posting)?;
    let mut published = None;
    reports.with_existing_report_store(
        held,
        posting,
        Box::new(|pair, custody, report_original| {
            check_owner(held, custody)?;
            report_original()?;
            let physical = pair
                .as_ref()
                .map(|p| OriginalReportPair::hold(p, custody))
                .transpose()?;
            let boundary = after
                .map(|token| pages.resolve(token, &original, physical.as_ref()))
                .transpose()?;
            attempts.with_original_attempts(
                held,
                posting,
                Box::new(|observed, attempt_original| {
                    let current = || {
                        report_original()?;
                        attempt_original()?;
                        check_owner(held, custody)?;
                        if HistoryEntryScope::current(held, posting)? != observed.scope {
                            return Err(Unavailable);
                        }
                        Ok(())
                    };
                    if original != observed.scope {
                        return Err(Unavailable);
                    }
                    current()?;
                    let rows = read_existing(pair, custody, held, posting, boundary)?;
                    current()?;
                    let continuation = match rows.continuation {
                        Some(row) => {
                            Some(pages.issue(row, original, physical.ok_or(Unavailable)?)?)
                        }
                        None => None,
                    };
                    let selected = match observed.rows {
                        OriginalAttemptRows::Matched(rows) => rows,
                        OriginalAttemptRows::ProvedEmpty => Vec::new(),
                    };
                    let body = serde_json::to_string(&ApplicationHistoryPage {
                        posting: rows.posting,
                        reports: rows.reports,
                        continuation,
                        attempts: selected,
                    })
                    .map_err(|_| Unavailable)?;
                    current()?;
                    published = Some(body);
                    Ok(())
                }),
            )?;
            report_original()?;
            check_owner(held, custody)?;
            Ok(())
        }),
    )?;
    held.check_current()?;
    published.ok_or(Unavailable)
}
