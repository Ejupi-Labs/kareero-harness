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

/// Keep both independent originals live while reading the report snapshot
/// and staging the requested wire projection.
fn stage_history_projection(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    after: Option<Uuid>,
    current: &dyn Fn() -> Result<(), Unavailable>,
    serialize: impl FnOnce(ReportPage) -> Result<String, Unavailable>,
) -> Result<String, Unavailable> {
    current()?;
    let rows = read_existing(pair, custody, held, posting, after)?;
    current()?;
    let body = serialize(rows)?;
    current()?;
    Ok(body)
}

fn finish_staged_history_read(
    read: impl FnOnce(&mut Option<String>) -> Result<(), Unavailable>,
    release: impl FnOnce() -> Result<(), Unavailable>,
) -> Result<String, Unavailable> {
    let mut staged = None;
    read(&mut staged)?;
    release()?;
    staged.ok_or(Unavailable)
}

#[cfg(target_os = "linux")]
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CampaignEmailPage {
    Uncertain {
        posting: PostingReference,
        reference: String,
        preview: String,
        receipt: (),
    },
    Accepted {
        posting: PostingReference,
        reference: String,
        preview: String,
    },
    ProvedEmpty {
        posting: PostingReference,
    },
}

#[cfg(target_os = "linux")]
fn check_campaign_email_cues(
    posting: &PostingReference,
    reference: &str,
    preview: &str,
) -> Result<(), Unavailable> {
    crate::goals::validate_id(reference).map_err(|_| Unavailable)?;
    if preview != posting.title
        || preview.trim().is_empty()
        || preview.chars().count() > 400
        || preview.chars().any(char::is_control)
    {
        return Err(Unavailable);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn original_campaign_email_body(
    posting: PostingReference,
    original: crate::goal_agent::campaign_history::OriginalCampaignMail,
) -> Result<String, Unavailable> {
    use crate::goal_agent::campaign_history::OriginalCampaignMail;
    let page = match original {
        OriginalCampaignMail::Uncertain { reference, preview } => {
            check_campaign_email_cues(&posting, &reference, &preview)?;
            CampaignEmailPage::Uncertain {
                posting,
                reference,
                preview,
                receipt: (),
            }
        }
        OriginalCampaignMail::Accepted { reference, preview } => {
            check_campaign_email_cues(&posting, &reference, &preview)?;
            CampaignEmailPage::Accepted {
                posting,
                reference,
                preview,
            }
        }
        OriginalCampaignMail::ProvedEmpty => CampaignEmailPage::ProvedEmpty { posting },
    };
    serde_json::to_string(&page).map_err(|_| Unavailable)
}

#[cfg(target_os = "linux")]
pub(crate) fn read_campaign_email_page(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<String, Unavailable> {
    let scope = HistoryEntryScope::current(held, posting)?;
    check_owner(held, custody)?;
    finish_staged_history_read(
        |staged| {
            crate::campaign_document_packet::original_history::with_saved_campaign_mail(
                held,
                posting,
                |mail, mail_current| {
                    let current = || {
                        mail_current()?;
                        check_owner(held, custody)?;
                        if HistoryEntryScope::current(held, posting)? != scope {
                            return Err(Unavailable);
                        }
                        Ok(())
                    };
                    *staged = Some(stage_history_projection(
                        pair,
                        custody,
                        held,
                        posting,
                        None,
                        &current,
                        |rows| original_campaign_email_body(rows.posting, mail),
                    )?);
                    Ok(())
                },
            )
        },
        || check_owner(held, custody).map_err(|_| Unavailable),
    )
}

#[cfg(target_os = "linux")]
#[derive(Serialize)]
struct CampaignRepliesPage {
    posting: PostingReference,
    reference: String,
    replies: Vec<crate::goal_agent::campaign_history::CampaignReply>,
}

#[cfg(target_os = "linux")]
pub(crate) fn read_campaign_replies_page(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> Result<String, Unavailable> {
    let scope = HistoryEntryScope::current(held, posting)?;
    check_owner(held, custody)?;
    finish_staged_history_read(
        |staged| {
            crate::campaign_document_packet::original_history::with_saved_campaign_replies(
                held,
                posting,
                |replies, mail_current| {
                    let current = || {
                        mail_current()?;
                        check_owner(held, custody)?;
                        if HistoryEntryScope::current(held, posting)? != scope {
                            return Err(Unavailable);
                        }
                        Ok(())
                    };
                    *staged = Some(stage_history_projection(
                        pair,
                        custody,
                        held,
                        posting,
                        None,
                        &current,
                        |rows| {
                            check_campaign_email_cues(
                                &rows.posting,
                                &replies.reference,
                                &replies.preview,
                            )?;
                            serde_json::to_string(&CampaignRepliesPage {
                                posting: rows.posting,
                                reference: replies.reference,
                                replies: replies.replies,
                            })
                            .map_err(|_| Unavailable)
                        },
                    )?);
                    Ok(())
                },
            )
        },
        || check_owner(held, custody).map_err(|_| Unavailable),
    )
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
    finish_staged_history_read(
        |published| {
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
                            let body = stage_history_projection(
                                pair,
                                custody,
                                held,
                                posting,
                                boundary,
                                &current,
                                |rows| {
                                    let continuation = match rows.continuation {
                                        Some(row) => Some(pages.issue(
                                            row,
                                            original,
                                            physical.ok_or(Unavailable)?,
                                        )?),
                                        None => None,
                                    };
                                    let selected = match observed.rows {
                                        OriginalAttemptRows::Matched(rows) => rows,
                                        OriginalAttemptRows::ProvedEmpty => Vec::new(),
                                    };
                                    serde_json::to_string(&ApplicationHistoryPage {
                                        posting: rows.posting,
                                        reports: rows.reports,
                                        continuation,
                                        attempts: selected,
                                    })
                                    .map_err(|_| Unavailable)
                                },
                            )?;
                            *published = Some(body);
                            Ok(())
                        }),
                    )?;
                    report_original()?;
                    check_owner(held, custody)?;
                    Ok(())
                }),
            )
        },
        || held.check_current(),
    )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn history_suppresses_staged_bytes_when_either_original_fails_release() {
        let response = || {
            original_campaign_email_body(
                PostingReference {
                    goal_title: "Engineering work".into(),
                    title: "Mechanical engineer".into(),
                    organization: None,
                    source_url: "https://boards.greenhouse.io/example/jobs/123".into(),
                },
                crate::goal_agent::campaign_history::OriginalCampaignMail::ProvedEmpty,
            )
        };
        let contents_staged = Cell::new(false);
        for (mail_closed, report_released) in [(false, true), (true, false), (true, true)] {
            contents_staged.set(false);
            let result = finish_staged_history_read(
                |staged| {
                    *staged = Some(response()?);
                    contents_staged.set(true);
                    mail_closed.then_some(()).ok_or(Unavailable)
                },
                || report_released.then_some(()).ok_or(Unavailable),
            );
            assert!(contents_staged.get());
            assert_eq!(result.is_ok(), mail_closed && report_released);
        }
    }
}
