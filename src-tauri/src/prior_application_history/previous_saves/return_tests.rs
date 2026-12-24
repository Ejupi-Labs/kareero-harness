use super::*;
use serde_json::{Value, json};

const GOAL: Uuid = Uuid::from_u128(1);
const CAMPAIGN: Uuid = Uuid::from_u128(2);
const ASSESSMENT: Uuid = Uuid::from_u128(3);

fn posting() -> PostingReference {
    PostingReference {
        goal_title: "Synthetic bakery goal".into(),
        title: "Synthetic bakery job".into(),
        organization: None,
        source_url: "https://example.test/jobs/original".into(),
    }
}

fn report(
    id: u128,
    channel: ReportedChannel,
    date: Option<&str>,
    withdrawn: bool,
) -> ReportSummary {
    ReportSummary {
        report_id: Uuid::from_u128(id),
        origin: ReportOrigin::ApplicantReported,
        revision: 1,
        saved_at: 20,
        changed_at: 20,
        channel,
        application_date: date.map(str::to_owned),
        withdrawn,
    }
}

fn committed(save_number: i64, report: &ReportSummary) -> PreviousReportSave {
    let request_id = Uuid::new_v4();
    PreviousReportSave {
        request_id,
        save_number,
        reported_channel: report.channel,
        application_date: report.application_date.clone(),
        state: PreviousSaveState::CommittedOriginal,
        receipt: Some(ReportResult::CommittedOriginal {
            request_id,
            posting: posting(),
            report: report.clone(),
        }),
    }
}

fn unresolved(save_number: i64, state: PreviousSaveState) -> PreviousReportSave {
    PreviousReportSave {
        request_id: Uuid::new_v4(),
        save_number,
        reported_channel: ReportedChannel::Unknown,
        application_date: None,
        state,
        receipt: None,
    }
}

fn projection(
    originals: Vec<PreviousReportSave>,
    reports: Vec<ReportSummary>,
) -> PersonalReportProjection {
    let applicant = ApplicantSelection {
        applicant_id: Uuid::new_v4(),
        enrollment_generation: Uuid::new_v4(),
        selection_generation: Uuid::new_v4(),
    };
    PersonalReportProjection {
        scope: HistoryEntryScope {
            profile: (1, 2),
            selection: ReportSelection {
                applicant: applicant.applicant_id,
                goal: GOAL,
                campaign: CAMPAIGN,
                assessment: ASSESSMENT,
                occurrence: [1; 32],
                authority: "synthetic".into(),
                tenant: "synthetic".into(),
                posting_id: "original".into(),
            },
            applicant,
            window: Uuid::new_v4(),
            child: Uuid::new_v4(),
        },
        kind: PersonalHistoryKind::Available,
        posting: posting(),
        reports,
        originals,
        new_report: None,
    }
}

fn wire(projection: PersonalReportProjection, form_settled: bool, changes_settled: bool) -> Value {
    serde_json::to_value(
        projection
            .into_return_summary(form_settled, changes_settled)
            .unwrap(),
    )
    .unwrap()
}

fn summary(active: u8, withdrawn: u8, latest: Value, unsettled: bool) -> Value {
    json!({
        "goalId": GOAL, "campaignId": CAMPAIGN, "assessmentId": ASSESSMENT,
        "posting": { "goalTitle": "Synthetic bakery goal", "title": "Synthetic bakery job",
                     "organization": null, "sourceUrl": "https://example.test/jobs/original" },
        "activeCount": active, "withdrawnCount": withdrawn, "latest": latest,
        "unsettled": unsettled
    })
}

#[test]
fn return_uses_the_current_fields_of_the_latest_active_save_number_not_report_or_date_order() {
    let older = report(
        30,
        ReportedChannel::EmployerWebsite,
        Some("2026-03-02"),
        false,
    );
    let same_details = report(
        40,
        ReportedChannel::EmployerWebsite,
        Some("2026-03-02"),
        false,
    );
    let frozen = report(21, ReportedChannel::Email, Some("2026-02-01"), false);
    let last = report(10, ReportedChannel::Email, Some("2026-04-04"), false);
    let originals = vec![
        committed(1, &older),
        committed(2, &same_details),
        committed(3, &frozen),
        committed(4, &last),
    ];
    let changed = ReportSummary {
        channel: ReportedChannel::Unknown,
        application_date: None,
        revision: 2,
        changed_at: 30,
        ..frozen
    };
    let withdrawn = ReportSummary {
        withdrawn: true,
        revision: 2,
        changed_at: 45,
        ..last
    };
    assert_eq!(
        wire(
            projection(originals, vec![withdrawn, changed, older, same_details]),
            true,
            true
        ),
        summary(
            3,
            1,
            json!({"reportedChannel":"unknown", "applicationDate":null}),
            false
        ),
    );
}

#[test]
fn return_distinguishes_empty_all_withdrawn_and_unsettled_originals_or_forms() {
    assert_eq!(
        wire(projection(vec![], vec![]), true, true),
        summary(0, 0, Value::Null, false)
    );
    let initial = report(1, ReportedChannel::Other, None, false);
    let withdrawn = ReportSummary {
        withdrawn: true,
        revision: 2,
        changed_at: 42,
        ..initial.clone()
    };
    assert_eq!(
        wire(
            projection(vec![committed(1, &initial)], vec![withdrawn.clone()]),
            true,
            true
        ),
        summary(0, 1, Value::Null, false)
    );
    for state in [
        PreviousSaveState::Unconfirmed,
        PreviousSaveState::ProvedAbsent,
    ] {
        assert_eq!(
            wire(
                projection(
                    vec![committed(1, &initial), unresolved(2, state)],
                    vec![withdrawn.clone()]
                ),
                true,
                true
            ),
            summary(0, 1, Value::Null, true)
        );
    }
    for (form, change) in [(false, true), (true, false)] {
        assert_eq!(
            wire(
                projection(vec![committed(1, &initial)], vec![initial.clone()]),
                form,
                change
            ),
            summary(
                1,
                0,
                json!({"reportedChannel":"other", "applicationDate":null}),
                true
            )
        );
    }
}

#[test]
fn a_full_return_without_capacity_is_settled_and_requires_the_complete_join() {
    let reports: Vec<_> = (1..=20)
        .map(|id| report(id, ReportedChannel::Email, Some("2024-02-29"), false))
        .collect();
    let originals = || {
        reports
            .iter()
            .enumerate()
            .map(|(index, report)| committed(index as i64 + 1, report))
            .collect()
    };
    assert_eq!(
        wire(projection(originals(), reports.clone()), true, true),
        summary(
            20,
            0,
            json!({"reportedChannel":"email", "applicationDate":"2024-02-29"}),
            false
        )
    );
    assert!(
        projection(originals(), reports[..19].to_vec())
            .into_return_summary(true, true)
            .is_err()
    );
    let mut duplicates = originals();
    duplicates[1].save_number = 1;
    assert!(
        projection(duplicates, reports.clone())
            .into_return_summary(true, true)
            .is_err()
    );
    let mut too_many = originals();
    let extra = report(21, ReportedChannel::Other, None, false);
    too_many.push(committed(21, &extra));
    assert!(
        projection(too_many, reports)
            .into_return_summary(true, true)
            .is_err()
    );
}
