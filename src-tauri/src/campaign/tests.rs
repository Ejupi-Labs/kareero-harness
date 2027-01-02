use super::*;
use provider_connections::discovery_diagnostics as diagnostics;
use std::cell::Cell;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
#[path = "employer_packet_fixture.rs"]
mod employer_packet_fixture;
mod lost_replies;
#[path = "network_journey.rs"]
mod network_journey;
mod use_after_expiry;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use employer_packet_fixture::review_employer_packets;

fn completed(leads: Vec<Lead>) -> DiscoveryResult {
    DiscoveryResult::Completed {
        leads,
        model: "fixture-model".into(),
        usage: Some(provider_connections::discovery::ObservedUsage {
            input_tokens: 7,
            output_tokens: 3,
            total_tokens: 10,
        }),
        diagnostic: ResponseDiagnostic {
            provider_status: diagnostics::ProviderStatus::Completed,
            envelope_state: Some(diagnostics::EnvelopeState::Consistent),
            model_relation: diagnostics::ModelRelation::Exact,
            counts: diagnostics::Counts {
                web_calls: 1,
                web_completed: 1,
                ..diagnostics::Counts::default()
            },
            ..ResponseDiagnostic::default()
        },
    }
}

fn review_input(goal: Uuid, campaign: Uuid, terms: &str, host: &str, at: i64) -> Review {
    Review {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        goal_id: goal,
        connection_id: Uuid::new_v4(),
        connection_generation: Uuid::new_v4(),
        query: terms.into(),
        allowed_domains: vec![host.into()],
        max_candidates: 2,
        interval_minutes: 15,
        max_runs: 2,
        expires_at: at + 3600,
        matching: None,
        source_policy: None,
        search_budget: None,
    }
}

fn accept(_: &Path, _: &Plan) -> Result<()> {
    Ok(())
}

/// Produce two real saved Campaign occurrences in the settled account's own
/// profile, supplying only the external discovery and posting observations.
#[cfg(target_os = "linux")]
pub(crate) fn save_personal_report_occurrences(
    root: &Path,
) -> (Uuid, [super::prior_application_history::ShortlistRow; 2]) {
    let (goal, rows, _) = prepare_report_occurrences(root, false);
    (goal, rows)
}

/// Give the selected posting a real reviewed pair and one pre-dispatch claim.
/// Its adopted same-title sibling must remain independently empty.
#[cfg(target_os = "linux")]
pub(crate) fn save_report_email_occurrences(
    root: &Path,
) -> (
    Uuid,
    [super::prior_application_history::ShortlistRow; 2],
    Uuid,
) {
    let (goal, rows, packet) = review_report_email_packet(root);
    let attempt =
        crate::goal_agent::tests::retain_campaign_email_claim(root, &goal.to_string(), packet);
    (goal, rows, attempt)
}

#[cfg(target_os = "linux")]
pub(crate) fn save_accepted_report_email_occurrences(
    root: &Path,
) -> (
    Uuid,
    [super::prior_application_history::ShortlistRow; 2],
    Uuid,
) {
    let (goal, rows, packet) = review_report_email_packet(root);
    let attempt =
        crate::goal_agent::tests::settle_synthetic_campaign_packet(root, &goal.to_string(), packet);
    (goal, rows, attempt)
}

#[cfg(target_os = "linux")]
fn review_report_email_packet(
    root: &Path,
) -> (
    Uuid,
    [super::prior_application_history::ShortlistRow; 2],
    crate::goal_agent::CampaignMailPacket,
) {
    let (goal, rows, selection) = prepare_report_occurrences(root, true);
    let reviews = crate::campaign_document_packet::Reviews::default();
    let first = &rows[0];
    let reviewed = reviews
        .review(
            root,
            first.campaign_id,
            first.assessment_id,
            &selection,
            &report_mail_members(root),
        )
        .unwrap();
    let receipt = reviews.save(root, &reviewed.operation).unwrap();
    let packet = crate::goal_agent::CampaignMailPacket {
        campaign_id: first.campaign_id,
        assessment_id: first.assessment_id,
        operation: receipt.operation,
    };
    (goal, rows, packet)
}

#[cfg(target_os = "linux")]
fn report_mail_members(root: &Path) -> [crate::campaign_document_packet::Member; 2] {
    use crate::campaign_document_packet::{Member, Role};
    use crate::career_documents::{DocumentStore, inspect};
    use std::io::Write;

    let library = DocumentStore::new(root);
    let import = |name: &str, bytes: Vec<u8>, role| {
        let document = inspect(name, bytes).unwrap();
        let saved = library
            .import(
                &document,
                &document.metadata().token,
                &document.metadata().content_digest,
                "document",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        Member {
            role,
            file_version_id: saved.file_version_id,
            filename: saved.filename,
            content_digest: saved.content_digest,
        }
    };
    let cv = import(
        "synthetic.pdf",
        b"%PDF-1.7\nSynthetic original for this vacancy".to_vec(),
        Role::Cv,
    );
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for part in ["[Content_Types].xml", "word/document.xml"] {
        writer
            .start_file(part, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"synthetic cover letter").unwrap();
    }
    let letter = import(
        "letter.docx",
        writer.finish().unwrap().into_inner(),
        Role::CoverLetter,
    );
    [cv, letter]
}

#[cfg(target_os = "linux")]
fn report_hours_matching() -> MatchingPlan {
    stored(&json!({
        "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
            "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"20 hours",
            "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
        "selectedFacts":[],"unknownEvidence":"skip","coverage":{
            "headings":["Requirements"],"obligationMarkers":["must"],
            "contextSentences":[],"noRequirementsSentences":["None"]
        }
    }).to_string()).unwrap()
}

#[cfg(target_os = "linux")]
fn prepare_report_occurrences(
    root: &Path,
    include_campaign_email: bool,
) -> (
    Uuid,
    [super::prior_application_history::ShortlistRow; 2],
    crate::vacancy_assessment::Selection,
) {
    use super::prior_application_history::ShortlistRow;
    use crate::{vacancy_assessment::Selection, vacancy_store::VacancyStore};
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

    const TITLE: &str = "Synthetic bakery posting";
    const EMPLOYER: &str = "Synthetic Bakery";
    const ORIGIN: &str = "https://boards.greenhouse.io/synthetic/jobs/";

    tauri::async_runtime::block_on(async {
        let at = now() - 30;
        let goal = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: Some("Part-time bakery work".into()),
            })
            .unwrap();
        let mut plan = review_input(
            goal,
            campaign,
            "part-time baking",
            "boards.greenhouse.io",
            at,
        );
        plan.source_policy = Some(SourcePolicy::OfficialBoardsV1);
        plan.matching = Some(report_hours_matching());
        authorize_plan(root, plan, at);
        let postings = [("42", Uuid::new_v4()), ("43", Uuid::new_v4())];
        let discovery = run_due(
            root,
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at + 1,
            accept,
            |_| async {
                completed(
                    postings
                        .into_iter()
                        .map(|(posting, _)| Lead {
                            source_url: format!("{ORIGIN}{posting}"),
                            title: TITLE.into(),
                        })
                        .collect(),
                )
            },
        )
        .await
        .unwrap();
        assert_eq!(discovery["status"], "completed");
        for (posting, assessment) in postings {
            let source_url = format!("{ORIGIN}{posting}");
            let input = stored(
                &json!({"version":1,"campaignId":campaign,
                    "operationId":discovery["operationId"],"sourceUrl":source_url,
                    "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"],
                })
                .to_string(),
            )
            .unwrap();
            let response_sha256 = format!("{:x}", Sha256::digest(source_url.as_bytes()));
            let verified = verify::execute(root, input, || at + 2, |_| async {
                verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation {
                    source_url,
                    api_url: format!("https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{posting}"),
                    tenant: "synthetic".into(), posting_id: posting.into(), title: TITLE.into(),
                    company_name: Some(EMPLOYER.into()), location: None,
                    content: if include_campaign_email && posting == "42" {
                        "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>".into()
                    } else {
                        "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>".into()
                    },
                    response_sha256, contact_hints: Vec::new(), reported_posting_url: None,
                })))
            }).await.unwrap();
            assert_eq!(verified["status"], "verified");
            let input = stored(&json!({"version":1,"requestId":assessment,"campaignId":campaign,
                "expectedRevision":1,"operationId":discovery["operationId"],"verificationId":verified["verificationId"],
            }).to_string()).unwrap();
            assert_eq!(
                matching::assess(root, input, at + 3).unwrap()["assessment"]["status"],
                "eligible"
            );
        }
        let shortlist =
            serde_json::to_value(matching::shortlist::list(root, goal, now()).unwrap()).unwrap();
        let eligible = shortlist["eligible"].as_array().unwrap();
        assert_eq!(eligible.len(), postings.len());
        let picker = |input: Value| {
            packet_picker::execute(root, stored(&input.to_string()).unwrap(), now()).unwrap()
        };
        let list = picker(json!({"version":1,"action":"list","goalId":goal,"before":null}));
        let candidates = list["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), postings.len());
        let mut selected = None;
        let rows = postings.map(|(posting, assessment)| {
            let identity =
                json!({"authority":"greenhouse","tenant":"synthetic","postingId":posting});
            let candidate = candidates
                .iter()
                .find(|row| row["officialIdentity"] == identity)
                .unwrap();
            assert_eq!(candidate["title"], TITLE);
            assert_eq!(candidate["organization"], EMPLOYER);
            assert_eq!(candidate["assessmentId"], json!(assessment));
            assert!(
                eligible
                    .iter()
                    .any(|entry| entry["assessmentId"] == candidate["assessmentId"]
                        && entry["title"] == TITLE)
            );
            let adopted = picker(
                json!({"version":1,"action":"adopt","goalId":goal,"campaignId":campaign,
                "assessmentId":assessment,"candidateDigest":candidate["candidateDigest"]}),
            );
            assert_eq!(adopted["status"], "adopted");
            let selection: Selection =
                serde_json::from_value(adopted["selection"].clone()).unwrap();
            let vacancy = VacancyStore::new(root)
                .get(&selection.goal_id, &selection.vacancy_id)
                .unwrap()
                .unwrap();
            assert_eq!(vacancy.lead.title, TITLE);
            assert_eq!(vacancy.lead.employer.as_deref(), Some(EMPLOYER));
            assert_eq!(vacancy.lead.job_url, Some(format!("{ORIGIN}{posting}")));
            let source = vacancy.official_source.unwrap();
            assert_eq!(source.posting_id, posting);
            assert_eq!(source.authority, "greenhouse");
            assert_eq!(source.tenant, "synthetic");
            assert_eq!(
                adopted["eligibility"]["observationRevision"]["verificationId"],
                json!(source.verification_id)
            );
            if posting == "42" {
                assert!(selected.replace(selection).is_none());
            }
            ShortlistRow {
                campaign_id: campaign,
                assessment_id: assessment,
            }
        });
        (goal, rows, selected.unwrap())
    })
}

#[test]
fn future_employer_consent_uses_only_the_official_cv_mailbox() {
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let at = now();
        let goal = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: None,
            })
            .unwrap();
        let mut plan = review_input(
            goal,
            campaign,
            "part-time baking",
            "boards.greenhouse.io",
            at,
        );
        let publications = [
            ("excluded-bakery", "51", "cv@first.example.invalid", ""),
            (
                "ambiguous-bakery",
                "52",
                "cv@first.example.invalid",
                "<p>To apply, email your CV to hire@second.example.invalid.</p>",
            ),
            ("outside-domain", "53", "cv@sub.first.example.invalid", ""),
            (
                "competing-form",
                "54",
                "cv@first.example.invalid",
                "<form><input name='salary'></form>",
            ),
            (
                "withdrawn-instruction",
                "55",
                "cv@first.example.invalid",
                "",
            ),
            ("requires-photo", "56", "cv@first.example.invalid", ""),
            (
                "hours-with-extra-request",
                "60",
                "cv@first.example.invalid",
                "",
            ),
            ("request-as-heading", "61", "cv@first.example.invalid", ""),
            ("first-new-bakery", "57", "cv@first.example.invalid", ""),
            ("second-new-bakery", "58", "hire@second.example.invalid", ""),
            ("outside-cap", "59", "cv@first.example.invalid", ""),
        ];
        plan.max_candidates = publications.len().try_into().unwrap();
        plan.matching = Some(stored(&json!({
            "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                "phrases":[
                    {"kind":"exact","text":"Weekly hours: 20 hours","value":"20 hours"},
                    {"kind":"exact","text":"Weekly hours: 18 to 22 hours","value":"18 to 22 hours"},
                    {"kind":"capture","prefix":"Weekly hours: ","suffix":" (include a recent portrait with your CV)"}
                ],"accepted":"20 hours",
                "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
            "selectedFacts":[],"unknownEvidence":"skip","coverage":{
                "headings":["Schedule","Requirements","Include a recent portrait with your CV"],"obligationMarkers":["must"],
                "contextSentences":["Include a recent photo with your CV."],"noRequirementsSentences":["None"]
            }
        }).to_string()).unwrap());
        authorize_plan(root, plan, at);
        change_control(root, campaign, 1, 0, "enable_background").unwrap();
        crate::goal_agent::gmail_mandate::worker_tests::exercise_future_employers(
            root, goal, campaign, at, || async {
                let discovered = run_due(root, RunDue { version: 1 }, worker::Mode::Background,
                    || at + 1, accept, |_| async {
                        completed(publications.into_iter().map(|(board, id, _, _)| Lead {
                            source_url: format!("https://boards.greenhouse.io/{board}/jobs/{id}"),
                            title: "Synthetic bakery vacancy".into(),
                        }).collect())
                    }).await.unwrap();
                let mut ids = Vec::new();
                for (board, posting, mailbox, extra) in publications {
                    let source_url = format!("https://boards.greenhouse.io/{board}/jobs/{posting}");
                    let input = stored(&json!({"version":1,"campaignId":campaign,
                        "operationId":discovered["operationId"],"sourceUrl":source_url,
                        "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"],
                    }).to_string()).unwrap();
                    let line = format!("To apply, email your CV to {mailbox}.");
                    let instruction = if board == "withdrawn-instruction" {
                        format!("<p><del>{line}</del></p>")
                    } else {
                        format!("<p>{line}</p>")
                    };
                    let context = if board == "requires-photo" { "<p>Include a recent photo with your CV.</p>" } else { "" };
                    let schedule = if board == "request-as-heading" {
                        "Include a recent portrait with your CV"
                    } else {
                        "Schedule"
                    };
                    let hours = match board {
                        "hours-with-extra-request" => "20 hours (include a recent portrait with your CV)",
                        "second-new-bakery" => "18 to 22 hours",
                        _ => "20 hours",
                    };
                    let verified = verify::execute(root, input, || at + 2, |_| async {
                        verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation {
                            source_url, api_url: format!("https://boards-api.greenhouse.io/v1/boards/{board}/jobs/{posting}"),
                            tenant: board.into(), posting_id: posting.into(), title: "Synthetic bakery vacancy".into(),
                            company_name: Some(format!("Synthetic {board}")), location: None,
                            content: format!("{context}<h2>{schedule}</h2><p>Weekly hours: {hours}</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2>{instruction}{extra}"),
                            response_sha256: "f".repeat(64), contact_hints: Vec::new(), reported_posting_url: None,
                        })))
                    }).await.unwrap();
                    let id = Uuid::new_v4();
                    let input = stored(&json!({"version":1,"requestId":id,"campaignId":campaign,
                        "expectedRevision":1,"operationId":discovered["operationId"],"verificationId":verified["verificationId"],
                    }).to_string()).unwrap();
                    assert_eq!(matching::assess(root, input, at + 3).unwrap()["assessment"]["status"], "eligible");
                    ids.push(id);
                }
                ids
            }
        ).await;
        // What the person reads follows the check which makes the worker wait.
        use crate::goal_agent::gmail_mandate::worker_tests::network_status;
        let shown = |status: &str, hold: Value| {
            let listed = network_status(root, goal);
            let open: Vec<_> = listed["mandates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["status"] != "revoked")
                .collect();
            assert_eq!(open.len(), 1);
            assert_eq!(open[0]["status"], status);
            assert_eq!(open[0]["holdReason"], hold);
        };
        shown("not_running", Value::Null);
        change_control(root, campaign, 1, 1, "disable_background").unwrap();
        shown("held", json!("background_off"));
        change_control(root, campaign, 1, 2, "enable_background").unwrap();
        change_control(root, campaign, 1, 3, "pause").unwrap();
        shown("held", json!("campaign_paused"));
        change_control(root, campaign, 1, 4, "revoke").unwrap();
        shown("held", json!("campaign_revoked"));
    });
}

#[test]
fn distinct_gmail_employers_share_one_search_and_take_fair_turns() {
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let at = now();
        let goal = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: None,
            })
            .unwrap();
        let mut plan = review_input(
            goal,
            campaign,
            "part-time baking",
            "boards.greenhouse.io",
            at,
        );
        plan.max_candidates = 3;
        plan.matching = Some(stored(&json!({
            "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"20 hours",
                "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
            "selectedFacts":[],"unknownEvidence":"skip","coverage":{
                "headings":["Requirements"],"obligationMarkers":["must"],
                "contextSentences":[],"noRequirementsSentences":["None"]
            }
        }).to_string()).unwrap());
        authorize_plan(root, plan, at);
        change_control(root, campaign, 1, 0, "enable_background").unwrap();
        let applicants = [
            ("new-bakery", "41", "jobs@new.example.invalid"),
            ("first-bakery", "42", "cv@first.example.invalid"),
            ("second-bakery", "43", "hire@second.example.invalid"),
        ];
        let operations = Cell::new(0);
        let unconfigured = Cell::new(Uuid::nil());
        crate::goal_agent::gmail_mandate::worker_tests::exercise_distinct_employers(
            root, goal, campaign, at, || async {
                let discovery = run_due(root, RunDue { version: 1 }, worker::Mode::Background,
                    || at + 1, accept, |_| async {
                        operations.set(operations.get() + 1);
                        completed(applicants.into_iter().map(|(board, posting, _)| Lead {
                            source_url: format!("https://boards.greenhouse.io/{board}/jobs/{posting}"),
                            title: format!("Synthetic role at {board}"),
                        }).collect())
                    }).await.unwrap();
                for (board, posting, mailbox) in applicants {
                    let source_url = format!("https://boards.greenhouse.io/{board}/jobs/{posting}");
                    let input = stored(&json!({"version":1,"campaignId":campaign,
                        "operationId":discovery["operationId"],"sourceUrl":source_url,
                        "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"],
                    }).to_string()).unwrap();
                    let verification = verify::execute(root, input, || at + 2, |_| async {
                        verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation {
                            source_url, api_url: format!("https://boards-api.greenhouse.io/v1/boards/{board}/jobs/{posting}"),
                            tenant: board.into(), posting_id: posting.into(), title: format!("Synthetic role at {board}"),
                            company_name: None, location: None,
                            content: format!("<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2><p>To apply, email your CV to {mailbox}.</p>"),
                            response_sha256: "a".repeat(64), contact_hints: Vec::new(), reported_posting_url: None,
                        })))
                    }).await.unwrap();
                    let assessment = Uuid::new_v4();
                    let input = stored(&json!({"version":1,"requestId":assessment,"campaignId":campaign,
                        "expectedRevision":1,"operationId":discovery["operationId"],"verificationId":verification["verificationId"],
                    }).to_string()).unwrap();
                    assert_eq!(matching::assess(root, input, at + 3).unwrap()["assessment"]["status"], "eligible");
                    if board == "new-bakery" { unconfigured.set(assessment); }
                }
                unconfigured.get()
            }
        ).await;
        assert_eq!(operations.get(), 1);
        let candidate = packet_picker::execute(
            root,
            packet_picker::Input::Get {
                version: 1,
                goal_id: goal,
                campaign_id: campaign,
                assessment_id: unconfigured.get(),
                draft_source: None,
            },
            at + 10,
        )
        .unwrap();
        assert_eq!(candidate["status"], "candidate");
        assert_eq!(candidate["officialIdentity"]["tenant"], "new-bakery");
    });
}

#[test]
fn delegated_gmail_worker_uses_one_review_and_never_resends_uncertain() {
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

    for wording in [
        None,
        Some((
            "Application instructions",
            "Please send us your CV to applications@example.invalid.",
        )),
        Some((
            "Come candidarsi",
            "Per candidarsi, inviare il curriculum a applications@example.invalid.",
        )),
    ] {
        tauri::async_runtime::block_on(async {
            let fixture = tempfile::tempdir().unwrap();
            let root = fixture.path();
            let at = now();
            let goal = Uuid::new_v4();
            let campaign_id = Uuid::new_v4();
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: goal.to_string(),
                    title: "Synthetic bakery goal".into(),
                    aim: None,
                })
                .unwrap();
            let mut plan = review_input(
                goal,
                campaign_id,
                "part-time baking",
                "boards.greenhouse.io",
                at - 30,
            );
            plan.max_candidates = 7;
            plan.matching = Some(stored(&json!({
            "criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"20 hours",
                "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],
            "selectedFacts":[],"unknownEvidence":"skip","coverage":{
                "headings":["Requirements"],"obligationMarkers":["must"],
                "contextSentences":["Include a cover letter."],"noRequirementsSentences":["None"]
            }
        }).to_string()).unwrap());
            authorize_plan(root, plan, at - 30);
            change_control(root, campaign_id, 1, 0, "enable_background").unwrap();
            let origin = "https://boards.greenhouse.io/synthetic/jobs/";
            let attempt = run_due(
                root,
                RunDue { version: 1 },
                worker::Mode::Background,
                || at - 20,
                accept,
                |_| async {
                    completed(
                        ["40", "41", "42", "43", "44", "45", "46"]
                            .into_iter()
                            .map(|posting| Lead {
                                source_url: format!("{origin}{posting}"),
                                title: "Synthetic bakery posting".into(),
                            })
                            .collect(),
                    )
                },
            )
            .await
            .unwrap();
            let operation = Uuid::parse_str(attempt["operationId"].as_str().unwrap()).unwrap();
            let (heading, instruction) = wording.unwrap_or((
                "How to apply",
                "To apply, email your CV to applications@example.invalid.",
            ));
            let retain = |posting: &'static str, observed: i64| async move {
                let source_url = format!("{origin}{posting}");
                let read=stored(&json!({"version":1,"campaignId":campaign_id,"operationId":operation,
                "sourceUrl":source_url,"allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]}).to_string()).unwrap();
                let text = if posting == "44" && wording.is_some() {
                    "To apply, email your CV to applications@example.invalid."
                } else {
                    instruction
                };
                let mut html = format!(
                    "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p><h2>{heading}</h2><p>{text}</p>"
                );
                if posting == "41" {
                    html.push_str("<p>Include a cover letter and answer the salary question.</p>");
                }
                if posting == "45" {
                    html.insert_str(0, "<p>Include a cover letter.</p>");
                }
                let verified=verify::execute(root,read,||observed,|_|async{
                verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation{
                    source_url,api_url:format!("https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{posting}"),
                    tenant:"synthetic".into(),posting_id:posting.into(),title:"Synthetic bakery posting".into(),
                    company_name:(posting == "43").then(|| "Synthetic Bakery".into()),location:None,content:html,response_sha256:"a".repeat(64),contact_hints:Vec::new(),reported_posting_url:None
                })))
            }).await.unwrap();
                let id = Uuid::new_v4();
                let assessment:matching::Assess=serde_json::from_value(json!({"version":1,"requestId":id,"campaignId":campaign_id,
                "expectedRevision":1,"operationId":operation,"verificationId":verified["verificationId"]})).unwrap();
                assert_eq!(
                    matching::assess(root, assessment, observed).unwrap()["assessment"]["status"],
                    "eligible"
                );
                id
            };
            let approved = gmail_candidates::class(root, goal, campaign_id, 1).unwrap();
            let example = if wording.is_some() {
                let sample = retain("40", at - 10).await;
                Some(gmail_candidates::example(root, &approved, sample, at).unwrap())
            } else {
                None
            };
            let candidate_example = example.clone();
            crate::goal_agent::gmail_mandate::worker_tests::exercise(
                root,
                goal,
                campaign_id,
                at,
                example.as_ref(),
                || async move {
                    for posting in ["41", "42", "43", "44", "45"] {
                        let id = retain(posting, at + 2).await;
                        let selected = gmail_candidates::InstructionPolicy {
                            tenant: "synthetic",
                            mailbox: "applications@example.invalid",
                            observed: candidate_example.as_ref(),
                        };
                        assert_eq!(
                            gmail_candidates::check(root, &approved, id, selected, at, at + 3)
                                .is_ok(),
                            matches!(posting, "42" | "43")
                                || (posting == "44" && wording.is_none())
                        );
                    }
                },
                || retain("46", at + 2003),
            )
            .await;
        });
    }
}

/// The records which only an adopted result has count against its own vacancy, and
/// what lies beside them does not stop it from being read.
fn damage_beside_an_adopted_result(
    root: &Path,
    class: &gmail_candidates::Class,
    assessment_id: Uuid,
    own_records: [&str; 3],
    at: i64,
) {
    let unreadable = || gmail_candidates::unreadable(root, class, assessment_id, true).unwrap();
    let change = |sql: &str, values: &[&str]| {
        let db = open(root, false).unwrap().unwrap();
        db.execute(sql, rusqlite::params_from_iter(values)).unwrap();
    };
    assert!(!unreadable());
    for id in own_records {
        let saved: String = open(root, false)
            .unwrap()
            .unwrap()
            .query_row("SELECT receipt FROM requests WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .unwrap();
        change(
            "UPDATE requests SET receipt=json_set(receipt,'$.version','unread') WHERE id=?1",
            &[id],
        );
        assert!(unreadable());
        change("UPDATE requests SET receipt=?2 WHERE id=?1", &[id, &saved]);
        assert!(!unreadable());
    }

    change(
        "INSERT INTO requests VALUES('unread','unread','not a record')",
        &[],
    );
    let mut db = open(root, false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    assert!(
        matching::eligible_source_to_send(root, &tx, class.campaign_id, assessment_id, at).is_ok()
    );
    drop(tx);
    assert!(matching::adopt_for_packet(root, class.campaign_id, assessment_id).is_ok());
    change("DELETE FROM requests WHERE id='unread'", &[]);
}

#[test]
fn retained_assessment_reaches_packet_only_after_distinct_adoption() {
    use crate::{
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult},
        vacancy_store::VacancyStore,
    };
    use provider_connections::greenhouse::{PostingObservation, VerifyOutcome};

    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let at = now();
        let goal_id = Uuid::new_v4();
        let other_goal = Uuid::new_v4();
        for id in [goal_id, other_goal] {
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: id.to_string(),
                    title: "Synthetic bakery goal".into(),
                    aim: None,
                })
                .unwrap();
        }
        let campaign_id = Uuid::new_v4();
        let url = "https://boards.greenhouse.io/synthetic/jobs/42";
        let mut search = review_input(
            goal_id,
            campaign_id,
            "bakery",
            "boards.greenhouse.io",
            at - 60,
        );
        search.expires_at = at - 1;
        search.max_runs = 1;
        authorize_plan(root, search, at - 60);
        let attempt = run_due(
            root,
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at - 60,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: url.into(),
                    title: "Synthetic bakery posting".into(),
                }])
            },
        )
        .await
        .unwrap();
        let operation_id = &attempt["operationId"];
        let saved = verify::execute(root, stored(&json!({
            "version": 1, "campaignId": campaign_id, "operationId": operation_id, "sourceUrl": url,
            "allowedHosts": ["boards.greenhouse.io", "boards-api.greenhouse.io"]
        }).to_string()).unwrap(), || at - 59, |_| async {
            verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation {
                source_url: url.into(),
                api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42".into(),
                tenant: "synthetic".into(), posting_id: "42".into(), title: "Synthetic bakery posting".into(),
                company_name: None, location: None,
                content: "<p>Weekly hours: 18 to 22 hours</p><h2>Requirements</h2><p>Required certificate: Food safety</p>".into(),
                response_sha256: "d".repeat(64), contact_hints: Vec::new(), reported_posting_url: None,
            })))
        }).await.unwrap();
        let verification_id = &saved["verificationId"];
        assert_eq!(saved["status"], "verified");
        async fn local(root: &Path, command: Command, input: Value) -> Result<Value> {
            execute_with_reader(
                root,
                command,
                input.to_string().as_bytes(),
                |_| async { panic!("unexpected discovery") },
                |_| async { panic!("unexpected source read") },
            )
            .await
        }
        let stored_source = || {
            let db = open(root, false).unwrap().unwrap();
            let campaign: (String, i64, i64, i64) = db
                .query_row(
                    "SELECT plan,revision,used,next_due FROM campaigns WHERE id=?1",
                    [campaign_id.to_string()],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .unwrap();
            let attempt: String = db
                .query_row(
                    "SELECT evidence FROM attempts WHERE id=?1",
                    [operation_id.as_str().unwrap()],
                    |row| row.get(0),
                )
                .unwrap();
            (campaign, attempt)
        };
        let before = stored_source();
        assert_eq!(before.0.2, 1);
        let original_assess = json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign_id,"expectedRevision":1,
            "operationId":operation_id,"verificationId":verification_id
        });
        assert_eq!(
            local(root, Command::Assess, original_assess.clone()).await,
            Err(Error::ReviewUnavailable)
        );
        let matching = json!({
            "criteria":[
                {"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer",
                    "phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"20 hours",
                    "values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}},
                {"key":"food_safety","label":"Food safety certificate","mode":"required","rule":{"kind":"employer",
                    "clauses":[{"force":"required","phrase":{"kind":"capture","prefix":"Required certificate: ","suffix":""}}],
                    "factPhrases":[{"kind":"capture","prefix":"Confirmed certificate: ","suffix":""}],
                    "factExhaustive":false,"values":{"kind":"choice","terms":["Food safety"]}}}
            ],
            "selectedFacts":[],"unknownEvidence":"ask","coverage":{
                "headings":["Requirements"],"obligationMarkers":["Required","must"],
                "contextSentences":[],"noRequirementsSentences":[]
            }
        });
        let review_id = Uuid::new_v4();
        let review_request = json!({"version":1,"requestId":review_id,"assessmentOnly":{
            "goalId":goal_id,"campaignId":campaign_id,"operationId":operation_id,
            "sourceRevision":1,"verificationId":verification_id,"matching":matching,"expiresAt":at+600
        }});
        let mut wrong_goal = review_request.clone();
        wrong_goal["assessmentOnly"]["goalId"] = json!(other_goal);
        assert_eq!(
            local(root, Command::Review, wrong_goal).await,
            Err(Error::ReviewUnavailable)
        );
        let reviewed = local(root, Command::Review, review_request.clone())
            .await
            .unwrap();
        assert_eq!(reviewed["scope"], "assessment_only");
        assert_eq!(
            local(root, Command::Review, review_request.clone())
                .await
                .unwrap(),
            reviewed
        );

        let assessment_id = Uuid::new_v4();
        let authorization = json!({"version":1,"requestId":assessment_id,"assessmentOnly":{
            "goalId":goal_id,"reviewId":review_id,"reviewDigest":reviewed["reviewDigest"]
        }});
        assert_eq!(
            matching::retained::authorize(
                root,
                stored(&authorization.to_string()).unwrap(),
                at + 600
            ),
            Err(Error::ReviewUnavailable)
        );
        let mut wrong_goal = authorization.clone();
        wrong_goal["assessmentOnly"]["goalId"] = json!(other_goal);
        assert_eq!(
            local(root, Command::Authorize, wrong_goal).await,
            Err(Error::ReviewUnavailable)
        );
        let assessed = local(root, Command::Authorize, authorization.clone())
            .await
            .unwrap();
        assert_eq!(assessed["assessmentOnlyReviewId"], review_id.to_string());
        assert_eq!(assessed["assessment"]["status"], "needs_review");
        assert_eq!(
            assessed["assessment"]["findings"][0]["finding"]["outcome"],
            "match"
        );
        assert_eq!(
            assessed["assessment"]["findings"][1]["finding"]["outcome"],
            "unknown"
        );
        assert_eq!(
            assessed["assessment"]["findings"][1]["citations"][0]["quote"],
            "Required certificate: Food safety"
        );
        assert_eq!(
            local(root, Command::Authorize, authorization.clone())
                .await
                .unwrap(),
            assessed
        );
        let mut second_assessment = authorization;
        second_assessment["requestId"] = json!(Uuid::new_v4());
        assert_eq!(
            local(root, Command::Authorize, second_assessment).await,
            Err(Error::RequestConflict)
        );
        let get = json!({"version":1,"campaignId":campaign_id,"assessmentId":assessment_id});
        assert_eq!(
            local(root, Command::Assessment, get.clone()).await.unwrap(),
            assessed
        );
        assert_eq!(
            local(root, Command::Eligibility, get).await,
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            local(root, Command::Assess, original_assess).await,
            Err(Error::ReviewUnavailable)
        );
        let adoption_review = |id, expires_at| {
            json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
                "goalId":goal_id,"campaignId":campaign_id,"assessmentId":id,"expiresAt":expires_at
            }})
        };
        assert_eq!(
            local(
                root,
                Command::Review,
                adoption_review(assessment_id, at + 1200)
            )
            .await,
            Err(Error::ReviewUnavailable)
        );

        let profile = ProfileFactStore::new(root);
        let confirmed = ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: "Confirmed certificate: Food safety".into(),
            source: "Synthetic bakery training".into(),
        };
        let ConfirmationResult::Committed { current_fact, .. } =
            profile.confirm(confirmed.clone()).unwrap()
        else {
            panic!("expected a confirmed fact");
        };
        let mut evaluated = review_request.clone();
        let evaluated_review_id = Uuid::new_v4();
        let eligible_id = Uuid::new_v4();
        evaluated["requestId"] = json!(evaluated_review_id);
        evaluated["assessmentOnly"]["matching"]["selectedFacts"] =
            json!([{"id":current_fact.id,"revision":current_fact.revision}]);
        let reviewed = local(root, Command::Review, evaluated).await.unwrap();
        let eligible_assessment = local(root, Command::Authorize, json!({
            "version":1,"requestId":eligible_id,"assessmentOnly":{
                "goalId":goal_id,"reviewId":evaluated_review_id,"reviewDigest":reviewed["reviewDigest"]
            }
        })).await.unwrap();
        assert_eq!(eligible_assessment["assessment"]["status"], "eligible");
        let eligible_get = json!({"version":1,"campaignId":campaign_id,"assessmentId":eligible_id});
        let lookup = |goal: Uuid, assessment: Uuid| {
            packet_picker::execute(
                root,
                stored(
                    &json!({"action":"get","version":1,"goalId":goal,
                "campaignId":campaign_id,"assessmentId":assessment})
                    .to_string(),
                )
                .unwrap(),
                at,
            )
        };
        let shortlist =
            || serde_json::to_value(matching::shortlist::list(root, goal_id, at).unwrap()).unwrap();
        let pending_shortlist = shortlist();
        assert_eq!(
            pending_shortlist["otherDecisions"][0]["assessmentId"],
            json!(eligible_id)
        );
        assert_eq!(
            pending_shortlist["otherDecisions"][0]["campaignId"],
            json!(campaign_id)
        );
        assert_eq!(
            pending_shortlist["otherDecisions"][0]["disposition"],
            "adoption_review"
        );
        let row = lookup(goal_id, eligible_id).unwrap();
        assert_eq!(row["status"], "adoption_required");
        assert_eq!(row["officialIdentity"]["postingId"], "42");
        assert!(row["candidateDigest"].is_null());
        assert_eq!(
            lookup(other_goal, eligible_id),
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            lookup(goal_id, assessment_id),
            Err(Error::ReviewUnavailable)
        );
        let pending = adoption_review(eligible_id, at + 1200);
        let mut wrong_goal = pending.clone();
        wrong_goal["adoptAssessmentOnly"]["goalId"] = json!(other_goal);
        assert_eq!(
            local(root, Command::Review, wrong_goal).await,
            Err(Error::ReviewUnavailable)
        );
        let reviewed = packet_picker::execute(
            root,
            stored(&json!({"action":"review_assessment_adoption","request":pending}).to_string())
                .unwrap(),
            at,
        )
        .unwrap();
        assert_eq!(reviewed["scope"], "adopt_assessment_only");
        assert_eq!(
            reviewed["evidence"]["binding"]["verificationId"],
            *verification_id
        );
        let vacancies = VacancyStore::new(root);
        assert!(vacancies.list(&goal_id.to_string()).unwrap().is_empty());
        for command in [Command::Eligibility, Command::AdoptVacancy] {
            assert_eq!(
                local(root, command, eligible_get.clone()).await,
                Err(Error::ReviewUnavailable)
            );
        }
        let approval = json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
            "goalId":goal_id,"reviewId":reviewed["reviewId"],"reviewDigest":reviewed["reviewDigest"]
        }});
        let mut wrong_digest = approval.clone();
        wrong_digest["adoptAssessmentOnly"]["reviewDigest"] = json!("0".repeat(64));
        assert_eq!(
            local(root, Command::Authorize, wrong_digest).await,
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            matching::retained::adoption::authorize(
                root,
                stored(&approval.to_string()).unwrap(),
                at + 1200
            ),
            Err(Error::ReviewUnavailable)
        );
        // The evaluation and discovery windows are both closed when adoption is approved.
        let adopted = packet_picker::execute(
            root,
            stored(
                &json!({"action":"authorize_assessment_adoption","request":approval}).to_string(),
            )
            .unwrap(),
            at + 601,
        )
        .unwrap();
        assert_eq!(
            shortlist()["eligible"][0]["assessmentId"],
            json!(eligible_id)
        );
        // An adopted result is sent under the same rule, so it can be checked.
        assert!(shortlist()["eligible"][0]["sourceCheck"]["sourceUrl"].is_string());
        assert!(pending_shortlist["otherDecisions"][0]["sourceCheck"].is_null());
        let approved_row = lookup(goal_id, eligible_id).unwrap();
        assert_eq!(approved_row["status"], "candidate");
        assert_eq!(approved_row["officialIdentity"], row["officialIdentity"]);
        assert_eq!(approved_row["candidateDigest"].as_str().unwrap().len(), 64);
        assert_eq!(adopted["status"], "adopted");
        assert_eq!(
            local(root, Command::Authorize, approval.clone())
                .await
                .unwrap(),
            adopted
        );
        let mut duplicate = approval;
        duplicate["requestId"] = json!(Uuid::new_v4());
        assert_eq!(
            local(root, Command::Authorize, duplicate).await,
            Err(Error::RequestConflict)
        );
        let reopened = local(root, Command::AdoptVacancy, eligible_get.clone())
            .await
            .unwrap();
        assert_eq!(reopened["selection"], adopted["selection"]);
        assert_eq!(reopened["vacancyId"], adopted["vacancyId"]);
        let from_packet_gate = with_eligible_vacancy(
            root,
            campaign_id,
            eligible_id,
            |eligibility, observation| {
                assert_eq!(json!(observation.verification_id), *verification_id);
                Ok(json!(eligibility))
            },
        )
        .unwrap();
        assert_eq!(from_packet_gate, adopted["eligibility"]);
        {
            // A saved job which cannot be read for a moment is a store failure for a
            // send, which waits, and one review more for the lists, which go on.
            let lock = Connection::open(root.join("goal-vacancies.sqlite3")).unwrap();
            lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
            let mut db = open(root, false).unwrap().unwrap();
            let tx = db.transaction().unwrap();
            assert_eq!(
                matching::eligible_source_to_send(root, &tx, campaign_id, eligible_id, at + 601)
                    .map(drop),
                Err(Error::StoreUnavailable)
            );
            assert_eq!(
                matching::eligible_source(root, &tx, campaign_id, eligible_id, at + 601).map(drop),
                Err(Error::ReviewUnavailable)
            );
            assert_eq!(
                matching::adopt_for_packet(root, campaign_id, eligible_id).map(drop),
                Err(Error::StoreUnavailable)
            );
        }
        damage_beside_an_adopted_result(
            root,
            &gmail_candidates::Class {
                goal_id,
                campaign_id,
                revision: 1,
                query: String::new(),
                expires_at: at + 3600,
                matching: stored(&review_request["assessmentOnly"]["matching"].to_string())
                    .unwrap(),
            },
            eligible_id,
            [
                adopted["adoptionId"].as_str().unwrap(),
                adopted["reviewId"].as_str().unwrap(),
                &evaluated_review_id.to_string(),
            ],
            at + 601,
        );
        let mutate = |value: &Value| {
            open(root, false)
                .unwrap()
                .unwrap()
                .execute(
                    "UPDATE requests SET receipt=?2 WHERE id=?1",
                    params![adopted["adoptionId"].as_str().unwrap(), value.to_string()],
                )
                .unwrap();
        };
        let mut bad_selection = adopted.clone();
        bad_selection["selection"]["revision"] = json!("0".repeat(64));
        mutate(&bad_selection);
        assert_eq!(
            local(root, Command::Eligibility, eligible_get.clone()).await,
            Err(Error::ReviewUnavailable)
        );
        mutate(&adopted);
        let new_review = local(
            root,
            Command::Review,
            adoption_review(eligible_id, at + 1400),
        )
        .await
        .unwrap();
        profile
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: Some(current_fact.id),
                expected_revision: Some(current_fact.revision),
                contribution: "Confirmed certificate: Other training".into(),
                ..confirmed
            })
            .unwrap();
        assert_eq!(lookup(goal_id, eligible_id), Err(Error::ReviewUnavailable));
        assert_eq!(
            shortlist()["otherDecisions"][0]["disposition"],
            "historical"
        );
        assert_eq!(
            local(root, Command::Authorize, json!({"version":1,"requestId":Uuid::new_v4(),"adoptAssessmentOnly":{
                "goalId":goal_id,"reviewId":new_review["reviewId"],"reviewDigest":new_review["reviewDigest"]
            }})).await,
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            local(root, Command::Eligibility, eligible_get.clone()).await,
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            local(root, Command::Assessment, eligible_get.clone())
                .await
                .unwrap(),
            eligible_assessment
        );
        assert_eq!(before, stored_source());
        open(root, false)
            .unwrap()
            .unwrap()
            .execute(
                "UPDATE campaigns SET revision=2 WHERE id=?1",
                [campaign_id.to_string()],
            )
            .unwrap();
        let mut stale_review = review_request;
        stale_review["requestId"] = json!(Uuid::new_v4());
        assert_eq!(
            local(root, Command::Review, stale_review).await,
            Err(Error::StaleRevision)
        );
        assert_eq!(
            local(root, Command::Eligibility, eligible_get).await,
            Err(Error::StaleRevision)
        );
        // Its criteria were never the plan's, so the renewal is what is named.
        assert_eq!(
            shortlist()["otherDecisions"][0]["holds"],
            json!([
                "The search plan was renewed after this result, so start a new campaign to assess the posting again."
            ])
        );
        assert_eq!(before.1, stored_source().1);
    });
}

#[test]
fn verified_vacancy_assessment_reopens_and_guards_the_document_handoff() {
    exercise_document_handoff(None, false);
}

#[test]
fn reviewed_campaign_gmail_accepts_once() {
    exercise_document_handoff(Some(false), false);
}

#[test]
fn reviewed_campaign_gmail_uncertainty_never_retries() {
    exercise_document_handoff(Some(true), false);
}

#[test]
fn a_reviewed_email_waits_for_a_recent_check_and_is_sent_once() {
    exercise_document_handoff(Some(false), true);
}

/// With `returning`, the posting was last read days ago and the permission to
/// search has ended before the person reviews the email.
fn exercise_document_handoff(mail_response_lost: Option<bool>, returning: bool) {
    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let cold_root = std::env::var_os("KAREERO_PACKET_PREP_ROOT");
        let root = cold_root
            .as_deref()
            .map(Path::new)
            .unwrap_or(fixture.path());
        let at = now();
        let goal = match std::env::var("KAREERO_PACKET_PREP_GOAL") {
            Ok(value) => Uuid::parse_str(&value).unwrap(),
            Err(_) => Uuid::new_v4(),
        };
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic bakery goal".into(),
                aim: None,
            })
            .unwrap();
        let campaign_id = Uuid::new_v4();
        let url = "https://boards.greenhouse.io/synthetic/jobs/42";
        let mut review = review_input(
            goal,
            campaign_id,
            "part-time bakery",
            "boards.greenhouse.io",
            at,
        );
        review.matching = Some(stored(&json!({
            "criteria":[{
              "key":"hours","label":"Weekly hours","mode":"required",
              "rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],
              "accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}
            }],
            "selectedFacts":[],"unknownEvidence":"ask","coverage":{
              "headings":["Requirements"],"obligationMarkers":["must"],
              "contextSentences":[],"noRequirementsSentences":["None"]
            },
            "semantic":{"connectionId":Uuid::new_v4(),"connectionGeneration":Uuid::new_v4(),
              "permission":"review","criteria":["hours"],"maxInterpretations":1}
        }).to_string()).unwrap());
        authorize_plan(root, review, at);
        let attempt = run_due(
            root,
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: url.into(),
                    title: "Synthetic bakery posting".into(),
                }])
            },
        )
        .await
        .unwrap();
        let operation_id = attempt["operationId"].as_str().unwrap();
        let verify_input = stored(
            &json!({
                "version":1,"campaignId":campaign_id,"operationId":operation_id,"sourceUrl":url,
                "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]
            })
            .to_string(),
        )
        .unwrap();
        let posting = || provider_connections::greenhouse::PostingObservation {
            source_url: url.into(),
            api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42".into(),
            tenant: "synthetic".into(),
            posting_id: "42".into(),
            title: "Synthetic bakery posting".into(),
            company_name: None,
            location: None,
            content: if mail_response_lost.is_some() {
                "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p><h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>".into()
            } else {
                "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>".into()
            },
            response_sha256: "f".repeat(64),
            contact_hints: Vec::new(),
            reported_posting_url: None,
        };
        let verification = verify::execute(
            root,
            verify_input,
            || at - if returning { 3 * 86_400 } else { 0 },
            |_| async {
                verify::RouteOutcome::Greenhouse(
                    provider_connections::greenhouse::VerifyOutcome::Verified(Box::new(posting())),
                )
            },
        )
        .await
        .unwrap();
        assert_eq!(verification["status"], "verified");
        let id = Uuid::new_v4();
        let request = json!({
            "version":1,"campaignId":campaign_id,"requestId":id,"expectedRevision":1,
            "operationId":operation_id,"verificationId":verification["verificationId"]
        });
        async fn local(root: &Path, name: &str, input: Value) -> Result<Value> {
            execute(
                root,
                Command::from_name(name).unwrap(),
                input.to_string().as_bytes(),
                |_| async { panic!("matching unexpectedly entered discovery") },
            )
            .await
        }
        let saved_request = json!({
            "version":1,"campaignId":campaign_id,"operationId":operation_id,
            "verificationId":verification["verificationId"]
        });
        let saved_posting = local(root, "posting", saved_request.clone()).await.unwrap();
        if mail_response_lost.is_some() {
            assert_eq!(
                saved_posting["applicationEmail"]["evidence"]["mailbox"],
                "hiring@example.invalid"
            );
            assert_eq!(saved_posting["applicationEmail"]["authorizesSend"], false);
        }
        assert_eq!(
            saved_posting["verificationId"],
            verification["verificationId"]
        );
        assert_eq!(saved_posting["sourceUrl"], url);
        let description = saved_posting["description"]["text"].as_str().unwrap();
        if mail_response_lost.is_some() {
            assert!(description.contains("[contact omitted]"));
            assert!(!description.contains("hiring@example.invalid"));
        } else {
            assert_eq!(description, "Weekly hours: 20 hours\nRequirements\nNone");
        }
        assert!(saved_posting["channels"].is_null());
        assert_eq!(saved_posting["historical"], false);
        let saved_input = || stored::<SavedPosting>(&saved_request.to_string()).unwrap();
        assert_eq!(
            verify::saved_posting(root, saved_input(), Some(goal)).unwrap(),
            saved_posting
        );
        assert_eq!(
            verify::saved_posting(root, saved_input(), Some(Uuid::new_v4())),
            Err(Error::ReviewUnavailable)
        );
        let mut foreign_receipt = saved_request.clone();
        foreign_receipt["verificationId"] = json!(Uuid::new_v4());
        assert_eq!(
            local(root, "posting", foreign_receipt).await,
            Err(Error::ReviewUnavailable)
        );
        let decision = local(root, "assess", request.clone()).await.unwrap();
        assert_eq!(decision["assessment"]["status"], "eligible");
        assert_eq!(
            local(root, "assess", request.clone()).await.unwrap(),
            decision
        );
        let get = json!({"version":1,"campaignId":campaign_id,"assessmentId":id});
        assert_eq!(
            local(root, "assessment", get.clone()).await.unwrap(),
            decision
        );
        assert_eq!(
            local(root, "eligibility", get.clone()).await.unwrap()["eligibility"]["goalId"],
            goal.to_string()
        );
        let other_goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: other_goal.to_string(),
                title: "Synthetic operations goal".into(),
                aim: None,
            })
            .unwrap();
        let mut second_assessment = request.clone();
        second_assessment["requestId"] = json!(Uuid::new_v4());
        assert_eq!(
            local(root, "assess", second_assessment).await.unwrap()["assessment"]["status"],
            "eligible"
        );
        let picker =
            |input: Value| packet_picker::execute(root, stored(&input.to_string()).unwrap(), at);
        let vacancy_store = crate::vacancy_store::VacancyStore::new(root);
        let list = |goal| json!({"version":1,"action":"list","goalId":goal,"before":null});
        let before = vacancy_store.list(&goal.to_string()).unwrap().len();
        let candidates = picker(list(goal)).unwrap();
        assert_eq!(candidates["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(picker(list(other_goal)).unwrap()["candidates"], json!([]));
        assert_eq!(vacancy_store.list(&goal.to_string()).unwrap().len(), before);
        let chosen = candidates["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|candidate| candidate["assessmentId"] == json!(id))
            .unwrap();
        assert_eq!(
            chosen["officialIdentity"],
            json!({"authority":"greenhouse","tenant":"synthetic","postingId":"42"})
        );
        let adoption = |goal_id, digest: &Value| {
            json!({"version":1,"action":"adopt",
            "goalId":goal_id,"campaignId":campaign_id,"assessmentId":id,"candidateDigest":digest})
        };
        assert_eq!(
            picker(adoption(other_goal, &chosen["candidateDigest"])),
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            picker(adoption(goal, &json!("0".repeat(64)))),
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(vacancy_store.list(&goal.to_string()).unwrap().len(), before);
        let adopted = picker(adoption(goal, &chosen["candidateDigest"])).unwrap();
        assert_eq!(
            adopted["eligibility"]["vacancySourceIdentity"],
            chosen["officialIdentity"]
        );
        assert_eq!(
            picker(adoption(goal, &chosen["candidateDigest"])).unwrap(),
            adopted
        );
        let vacancy_id = adopted["vacancyId"].as_str().unwrap();
        assert_eq!(adopted["selection"]["vacancyId"], vacancy_id);
        assert_eq!(adopted["selection"]["goalId"], goal.to_string());
        assert_eq!(
            adopted["eligibility"]["vacancySourceIdentity"]["tenant"],
            "synthetic"
        );
        assert_eq!(
            local(root, "adopt-vacancy", get.clone()).await.unwrap()["selection"],
            adopted["selection"]
        );
        let selection = stored(&adopted["selection"].to_string()).unwrap();
        let legacy_draft = crate::application_packet::PacketDraft {
            selection,
            base_version: 0,
            name: String::new(),
            contact: String::new(),
            narrative: String::new(),
            narrative_approved: false,
            facts: Vec::new(),
        };
        let denied = crate::application_packet::PacketReviews::default()
            .preview(root, legacy_draft)
            .err()
            .unwrap();
        assert_eq!(denied.code, "campaign_packet_required");
        // The campaign packet uses the native current eligibility and an
        // explicitly reviewed retained original, not the legacy packet gate.
        let original = b"%PDF-1.7\nSynthetic original for this vacancy";
        let document =
            crate::career_documents::inspect("synthetic.pdf", original.to_vec()).unwrap();
        let library = crate::career_documents::DocumentStore::new(root);
        let saved_document = library
            .import(
                &document,
                &document.metadata().token,
                &document.metadata().content_digest,
                "document",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let member = crate::campaign_document_packet::Member {
            role: crate::campaign_document_packet::Role::Cv,
            file_version_id: saved_document.file_version_id.clone(),
            filename: saved_document.filename.clone(),
            content_digest: saved_document.content_digest.clone(),
        };
        let selection = stored(&adopted["selection"].to_string()).unwrap();
        let reviews = crate::campaign_document_packet::Reviews::default();
        if let Some(lost) = mail_response_lost {
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for entry in ["[Content_Types].xml", "word/document.xml"] {
                writer
                    .start_file(entry, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(b"synthetic cover letter").unwrap();
            }
            let docx = writer.finish().unwrap().into_inner();
            let document = crate::career_documents::inspect("letter.docx", docx.clone()).unwrap();
            let saved = library
                .import(
                    &document,
                    &document.metadata().token,
                    &document.metadata().content_digest,
                    "document",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let letter = crate::campaign_document_packet::Member {
                role: crate::campaign_document_packet::Role::CoverLetter,
                file_version_id: saved.file_version_id.clone(),
                filename: saved.filename,
                content_digest: saved.content_digest,
            };
            let reviewed = reviews
                .review(root, campaign_id, id, &selection, &[member, letter])
                .unwrap();
            let receipt = reviews.save(root, &reviewed.operation).unwrap();
            if returning {
                let db = open(root, false).unwrap().unwrap();
                db.execute(
                    "UPDATE campaigns SET plan=json_set(plan,'$.expiresAt',?1)",
                    [at - 1],
                )
                .unwrap();
            }
            crate::goal_agent::tests::exercise_campaign_gmail(
                root,
                &goal.to_string(),
                crate::goal_agent::CampaignMailPacket {
                    campaign_id,
                    assessment_id: id,
                    operation: receipt.operation.clone(),
                },
                receipt.source(),
                &saved.file_version_id,
                [original.as_slice(), docx.as_slice()],
                (lost, returning.then_some(&posting as &dyn Fn() -> _)),
            )
            .await;
            return;
        }
        let reviewed = reviews
            .review(
                root,
                campaign_id,
                id,
                &selection,
                std::slice::from_ref(&member),
            )
            .unwrap();
        let next_original = crate::career_documents::inspect(
            "synthetic-v2.pdf",
            b"%PDF-1.7\nSynthetic revised original".to_vec(),
        )
        .unwrap();
        let next_document = library
            .import(
                &next_original,
                &next_original.metadata().token,
                &next_original.metadata().content_digest,
                "document",
                Some(&saved_document.file_version_id),
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let next_member = crate::campaign_document_packet::Member {
            role: crate::campaign_document_packet::Role::Cv,
            file_version_id: next_document.file_version_id.clone(),
            filename: next_document.filename.clone(),
            content_digest: next_document.content_digest.clone(),
        };
        let other_review = reviews
            .review(
                root,
                campaign_id,
                id,
                &selection,
                std::slice::from_ref(&next_member),
            )
            .unwrap();
        assert_ne!(
            reviewed.operation.packet_version_id,
            other_review.operation.packet_version_id
        );
        assert_eq!(
            reviewed.state,
            crate::campaign_document_packet::State::Reviewed
        );
        assert_eq!(
            crate::campaign_document_packet::check(root, &reviewed.operation).unwrap(),
            Some(reviewed.clone())
        );
        assert!(
            with_eligible_vacancy(root, campaign_id, id, |eligibility, observation| {
                crate::campaign_document_packet::verify_for_claim(
                    root,
                    campaign_id,
                    &other_review.operation,
                    eligibility,
                    observation,
                )
            })
            .is_err()
        );
        if cold_root.is_some() {
            // One explicit save, with its response discarded before exit.
            let _lost_response = reviews.save(root, &reviewed.operation).unwrap();
            let marker = json!({
                "saved": reviewed.operation.packet_version_id,
                "reviewed": other_review.operation.packet_version_id,
            });
            std::fs::write(root.join("synthetic-cold-probe.json"), marker.to_string()).unwrap();
            return;
        }
        let barrier = std::sync::Barrier::new(2);
        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                reviews.save(root, &reviewed.operation)
            });
            let second = scope.spawn(|| {
                barrier.wait();
                reviews.save(root, &reviewed.operation)
            });
            (first.join().unwrap(), second.join().unwrap())
        });
        let packet = first.unwrap();
        assert_eq!(second.unwrap(), packet);
        assert_eq!(packet.operation, reviewed.operation);
        assert_eq!(packet.state, crate::campaign_document_packet::State::Saved);
        assert_eq!(reviews.save(root, &reviewed.operation).unwrap(), packet);
        assert_eq!(
            crate::campaign_document_packet::check(root, &reviewed.operation).unwrap(),
            Some(packet.clone())
        );
        assert_eq!(
            crate::campaign_document_packet::Reviews::default()
                .save(root, &reviewed.operation)
                .unwrap(),
            packet
        );
        // A separate reader sees both versions while this fixture remains open.
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "campaign_document_packet::tests::cold_goal_discovery_child",
                "--nocapture",
            ])
            .env("KAREERO_PACKET_TEST_ROOT", root)
            .env("KAREERO_PACKET_TEST_GOAL", goal.to_string())
            .env(
                "KAREERO_PACKET_TEST_SAVED",
                reviewed.operation.packet_version_id.to_string(),
            )
            .env(
                "KAREERO_PACKET_TEST_REVIEWED",
                other_review.operation.packet_version_id.to_string(),
            )
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "cold child failed: {}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
        let reopened = crate::campaign_document_packet::Reviews::default();
        assert!(reopened.save(root, &other_review.operation).is_err());
        assert_eq!(
            reopened.present(root, &other_review.operation).unwrap(),
            other_review
        );
        assert_eq!(
            crate::campaign_document_packet::check(root, &other_review.operation)
                .unwrap()
                .unwrap()
                .state,
            crate::campaign_document_packet::State::Reviewed
        );
        let (_, verified_members) =
            with_eligible_vacancy(root, campaign_id, id, |eligibility, observation| {
                crate::campaign_document_packet::verify_for_claim(
                    root,
                    campaign_id,
                    &reviewed.operation,
                    eligibility,
                    observation,
                )
            })
            .unwrap();
        assert_eq!(verified_members.len(), 1);
        assert_eq!(verified_members[0].bytes.as_slice(), original.as_slice());
        assert!(
            with_eligible_vacancy(root, campaign_id, id, |eligibility, observation| {
                crate::campaign_document_packet::verify_for_claim(
                    root,
                    Uuid::new_v4(),
                    &reviewed.operation,
                    eligibility,
                    observation,
                )
            })
            .is_err()
        );
        let mut wrong_member = member.clone();
        wrong_member.content_digest = "0".repeat(64);
        assert!(
            reviews
                .review(root, campaign_id, id, &selection, &[wrong_member])
                .is_err()
        );
        assert!(
            reviews
                .review(
                    root,
                    campaign_id,
                    id,
                    &selection,
                    &[member.clone(), member.clone()]
                )
                .is_err()
        );
        let mut other_selection = selection.clone();
        other_selection.goal_id = Uuid::new_v4().to_string();
        assert!(
            reviews
                .review(
                    root,
                    campaign_id,
                    id,
                    &other_selection,
                    std::slice::from_ref(&member)
                )
                .is_err()
        );
        let mut changed_operation = reviewed.operation.clone();
        changed_operation.review_digest = "0".repeat(64);
        assert!(crate::campaign_document_packet::check(root, &changed_operation).is_err());
        let stale_review = reviews
            .review(
                root,
                campaign_id,
                id,
                &selection,
                std::slice::from_ref(&member),
            )
            .unwrap();
        let db = rusqlite::Connection::open(root.join("career-documents.sqlite3")).unwrap();
        db.execute(
            "UPDATE document_versions SET bytes=?1 WHERE version_id=?2",
            rusqlite::params![
                b"%PDF-1.7\nSynthetic changed content".as_slice(),
                saved_document.file_version_id
            ],
        )
        .unwrap();
        drop(db);
        assert!(reviews.save(root, &stale_review.operation).is_err());
        assert!(
            with_eligible_vacancy(root, campaign_id, id, |eligibility, observation| {
                crate::campaign_document_packet::verify_for_claim(
                    root,
                    campaign_id,
                    &reviewed.operation,
                    eligibility,
                    observation,
                )
            })
            .is_err()
        );
        assert_eq!(
            decision["assessment"]["findings"][0]["citations"][0]["quote"],
            "Weekly hours: 20 hours"
        );
        let semantic_id = Uuid::new_v4();
        let mut semantic_request = request.clone();
        semantic_request["requestId"] = json!(semantic_id);
        let interpret = || stored::<matching::Assess>(&semantic_request.to_string()).unwrap();
        let calls = Cell::new(0);
        let dispatch_count = &calls;
        let timed_out = matching::assess_semantic(
            root,
            interpret(),
            || at,
            |_| Ok(()),
            |_, data| async move {
                dispatch_count.set(dispatch_count.get() + 1);
                assert!(data["passages"].is_array());
                Err(provider_connections::Failure::Timeout)
            },
        )
        .await
        .unwrap();
        assert_eq!(timed_out["semanticState"], "uncertain");
        let replayed = matching::assess_semantic(
            root,
            interpret(),
            || at,
            |_| Ok(()),
            |_, _| std::future::ready(Err(provider_connections::Failure::Timeout)),
        )
        .await
        .unwrap();
        assert_eq!(timed_out, replayed);
        assert_eq!(calls.get(), 1);
        let get_semantic = json!({"version":1,"campaignId":campaign_id,"assessmentId":semantic_id});
        assert_eq!(
            local(root, "assessment", get_semantic.clone())
                .await
                .unwrap(),
            timed_out
        );
        assert_eq!(
            local(root, "eligibility", get_semantic).await,
            Err(Error::ReviewUnavailable)
        );
        let mut changed_request = request;
        changed_request["expectedRevision"] = json!(2);
        assert_eq!(
            local(root, "assess", changed_request).await,
            Err(Error::RequestConflict)
        );
        let db = open(root, false).unwrap().unwrap();
        db.execute(
            "UPDATE campaigns SET revision=2 WHERE id=?1",
            [campaign_id.to_string()],
        )
        .unwrap();
        // The same criteria keep the result; changed criteria do not.
        assert!(local(root, "eligibility", get.clone()).await.is_ok());
        db.execute(
            "UPDATE campaigns SET plan=json_set(plan,'$.matching.criteria[0].label','Hours') WHERE id=?1",
            [campaign_id.to_string()],
        )
        .unwrap();
        drop(db);
        assert_eq!(
            local(root, "eligibility", get.clone()).await,
            Err(Error::StaleRevision)
        );
        assert_eq!(
            local(root, "adopt-vacancy", get.clone()).await,
            Err(Error::StaleRevision)
        );
        assert_eq!(picker(list(goal)).unwrap()["candidates"], json!([]));
        assert_eq!(
            picker(adoption(goal, &chosen["candidateDigest"])),
            Err(Error::StaleRevision)
        );
        assert!(
            with_eligible_vacancy(root, campaign_id, id, |eligibility, observation| {
                crate::campaign_document_packet::verify_for_claim(
                    root,
                    campaign_id,
                    &reviewed.operation,
                    eligibility,
                    observation,
                )
            })
            .is_err()
        );
        assert_eq!(local(root, "assessment", get).await.unwrap(), decision);
        let historical = local(root, "posting", saved_request).await.unwrap();
        assert_eq!(historical["historical"], true);
        assert_eq!(historical["description"], saved_posting["description"]);
    });
}

#[test]
fn saved_packet_is_rediscovered_after_the_writer_process_exits() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let goal = Uuid::new_v4();
    let executable = std::env::current_exe().unwrap();
    let writer = std::process::Command::new(&executable)
        .args([
            "--exact",
            "campaign::tests::verified_vacancy_assessment_reopens_and_guards_the_document_handoff",
            "--nocapture",
        ])
        .env("KAREERO_PACKET_PREP_ROOT", root)
        .env("KAREERO_PACKET_PREP_GOAL", goal.to_string())
        .output()
        .unwrap();
    assert!(
        writer.status.success(),
        "writer failed: {}",
        String::from_utf8_lossy(&writer.stderr)
    );
    assert!(String::from_utf8_lossy(&writer.stdout).contains("1 passed"));
    let marker: Value =
        serde_json::from_slice(&std::fs::read(root.join("synthetic-cold-probe.json")).unwrap())
            .unwrap();
    let field = |key: &str| marker[key].as_str().unwrap();
    let reader = std::process::Command::new(&executable)
        .args([
            "--exact",
            "campaign_document_packet::tests::cold_goal_discovery_child",
            "--nocapture",
        ])
        .env("KAREERO_PACKET_TEST_ROOT", root)
        .env("KAREERO_PACKET_TEST_GOAL", goal.to_string())
        .env("KAREERO_PACKET_TEST_SAVED", field("saved"))
        .env("KAREERO_PACKET_TEST_REVIEWED", field("reviewed"))
        .env("KAREERO_PACKET_TEST_VERIFY", "yes")
        .output()
        .unwrap();
    assert!(
        reader.status.success(),
        "cold reader failed: {}",
        String::from_utf8_lossy(&reader.stderr)
    );
    assert!(String::from_utf8_lossy(&reader.stdout).contains("1 passed"));
    let db = rusqlite::Connection::open_with_flags(
        root.join("campaign-document-packets.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let (total, saved): (i64, i64) = db
        .query_row(
            "SELECT count(*),sum(state='saved') FROM packet_selections",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((total, saved), (2, 1));
}

#[test]
fn legacy_semantic_eligibility_reopens_for_history_but_cannot_adopt_or_claim() {
    use crate::{
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult},
        vacancy_assessment::matching::AssessmentBinding,
    };
    use provider_connections::{
        config::{ProviderConnection, ProviderRoute},
        greenhouse::{PostingObservation, VerifyOutcome},
    };

    tauri::async_runtime::block_on(async {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let at = now();
        let goal_id = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal_id.to_string(),
                title: "Synthetic operations goal".into(),
                aim: None,
            })
            .unwrap();
        let model = ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route: ProviderRoute::LocalServer {
                port: 43210,
                model: "synthetic-review".into(),
            },
        };
        ProviderStore::open(&root.join(CATALOG))
            .unwrap()
            .save(&model, None)
            .unwrap();
        let fact_line = "Confirmed operations experience: 5 years";
        let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: fact_line.into(),
                source: "Synthetic confirmed work history".into(),
            })
            .unwrap()
        else {
            panic!("fixture fact must be committed");
        };
        let source_url = "https://boards.greenhouse.io/synthetic/jobs/42";
        let requirement =
            "Come with a minimum of 4 years spent keeping production services running.";
        let bonus = "Linux exposure is a bonus.";

        for legacy in [true, false] {
            let campaign_id = Uuid::new_v4();
            // Neither the search nor the model may receive them.
            crate::contact_details::marker::save(root);
            let mut input = review_input(
                goal_id,
                campaign_id,
                "operations",
                "boards.greenhouse.io",
                at,
            );
            let mut plan = json!({
                "criteria":[{"key":"experience","label":"Operations experience","mode":"required",
                    "rule":{"kind":"employer","clauses":[{"force":"required","phrase":{
                        "kind":"capture","prefix":"We require at least ","suffix":" of operations experience."}}],
                        "factPhrases":[{"kind":"capture","prefix":"Confirmed operations experience: ","suffix":""}],
                        "factExhaustive":true,"values":{"kind":"number","unit":"years"}}}],
                "selectedFacts":[{"id":current_fact.id,"revision":current_fact.revision}],
                "unknownEvidence":"ask","coverage":{"headings":["Keeping service running"],"obligationMarkers":["minimum"],
                    "contextSentences":[],"noRequirementsSentences":["None"]},
                "semantic":{"connectionId":model.id,"connectionGeneration":model.generation,
                    "permission":"delegate","criteria":["experience"],"maxInterpretations":1}
            });
            if !legacy {
                plan["semantic"]["sourceRules"] = json!([{
                    "key":"experience","reading":"required","phrase":{"kind":"capture",
                    "prefix":"Come with a minimum of ","suffix":" spent keeping production services running."}
                }]);
            }
            input.matching = Some(stored(&plan.to_string()).unwrap());
            authorize_plan(root, input, at);
            let attempt = run_due(
                root,
                RunDue { version: 1 },
                worker::Mode::Manual,
                || at,
                accept,
                |discovery| {
                    crate::contact_details::marker::assert_absent(&format!("{discovery:?}"));
                    async {
                        completed(vec![Lead {
                            source_url: source_url.into(),
                            title: "Synthetic technical vacancy".into(),
                        }])
                    }
                },
            )
            .await
            .unwrap();
            let operation_id: Uuid = stored(&attempt["operationId"].to_string()).unwrap();
            let verification = verify::execute(root, stored(&json!({
                "version":1,"campaignId":campaign_id,"operationId":operation_id,"sourceUrl":source_url,
                "allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]
            }).to_string()).unwrap(), || at, |_| async {
                verify::RouteOutcome::Greenhouse(VerifyOutcome::Verified(Box::new(PostingObservation {
                    source_url: source_url.into(),
                    api_url: "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42".into(),
                    tenant: "synthetic".into(), posting_id: "42".into(),
                    title: "Synthetic technical vacancy".into(), company_name: None, location: None,
                        content: format!("<h2>Keeping service running</h2><p>{requirement}</p><h2>Working together</h2><p>{bonus}</p>"),
                    response_sha256: "d".repeat(64), contact_hints: Vec::new(), reported_posting_url: None,
                })))
            }).await.unwrap();
            let verification_id: Uuid =
                stored(&verification["verificationId"].to_string()).unwrap();
            let assessment_id = Uuid::new_v4();
            let assess = || {
                stored::<matching::Assess>(&json!({
                "version":1,"campaignId":campaign_id,"requestId":assessment_id,"expectedRevision":1,
                "operationId":operation_id,"verificationId":verification_id
            }).to_string()).unwrap()
            };
            let get = || {
                stored::<matching::Get>(
                    &json!({
                        "version":1,"campaignId":campaign_id,"assessmentId":assessment_id
                    })
                    .to_string(),
                )
                .unwrap()
            };

            if legacy {
                let mut old = matching::assess(root, assess(), at).unwrap();
                assert_eq!(old["assessment"]["status"], "needs_review");
                old["semanticState"] = json!("completed");
                old["assessment"]["status"] = json!("eligible");
                old["assessment"]["holds"] = json!([]);
                old["assessment"]["unresolvedCitations"] = json!([]);
                {
                    let mut db = open(root, false).unwrap().unwrap();
                    let tx = db.transaction().unwrap();
                    let observation = verify::load_for_matching(
                        &tx,
                        &AssessmentBinding {
                            campaign_id,
                            revision: 1,
                            goal_id,
                            operation_id,
                            verification_id,
                        },
                    )
                    .unwrap()
                    .unwrap();
                    let start = observation.text.find(bonus).unwrap();
                    let citation = json!({"kind":"source_text","verificationId":verification_id,
                        "textSha256":observation.text_sha256,"span":{"start":start,"end":start + bonus.len()},
                        "quote":bonus});
                    old["assessment"]["findings"][0]["reason"] = json!("semantic_interpretation");
                    old["assessment"]["findings"][0]["citations"] = json!([citation.clone()]);
                    let finding = &mut old["assessment"]["findings"][0]["finding"];
                    finding["origin"] =
                        json!("Attributed model interpretation of the official observation");
                    finding["outcome"] = json!("match");
                    finding["reason"] =
                        json!("The configured model proposed a supported interpretation.");
                    finding["followUp"] = Value::Null;
                    old["assessment"]["interpretation"] = json!({
                        "operationId":assessment_id,"connectionId":model.id,"connectionGeneration":model.generation,
                        "coverageComplete":true,"entries":[{"key":"experience","reading":"waived",
                        "outcome":"match","value":null,"reason":"The cited bonus supposedly waives experience.",
                        "citations":[citation]}],"unresolved":[]
                    });
                    tx.execute(
                        "UPDATE requests SET receipt=?2 WHERE id=?1",
                        params![assessment_id.to_string(), old.to_string()],
                    )
                    .unwrap();
                    tx.commit().unwrap();
                }
                assert_eq!(matching::get(root, get()).unwrap(), old);
                assert_eq!(
                    matching::handoff(root, get()),
                    Err(Error::ReviewUnavailable)
                );
                assert_eq!(matching::adopt(root, get()), Err(Error::ReviewUnavailable));
                assert_eq!(
                    with_eligible_vacancy(root, campaign_id, assessment_id, |_, _| -> Result<()> {
                        panic!("legacy receipt reached the claim consumer")
                    }),
                    Err(Error::ReviewUnavailable)
                );
                assert_eq!(matching::get(root, get()).unwrap(), old);
                continue;
            }

            let qualified = matching::assess_semantic(root, assess(), || at, |_| Ok(()), |_, data| async move {
                crate::contact_details::marker::assert_absent(&data.to_string());
                let passage = data["passages"].as_array().unwrap().iter().position(|row| row["text"] == requirement).unwrap();
                assert_eq!(data["facts"][0]["contribution"], fact_line);
                Ok(json!({"complete":true,"unresolved":[],"entries":[{
                    "key":"experience","reading":"required","outcome":"match","value":"4 years",
                    "reason":"The confirmed five years satisfy the advertised minimum.","posting":[passage],
                    "profile":[{"fact":0,"quote":fact_line}]
                }]}).to_string())
            }).await.unwrap();
            assert_eq!(qualified["assessment"]["status"], "eligible");
            assert_eq!(matching::get(root, get()).unwrap(), qualified);
            assert!(matching::handoff(root, get()).is_ok());
            assert!(matching::adopt(root, get()).is_ok());
            assert_eq!(
                with_eligible_vacancy(root, campaign_id, assessment_id, |eligibility, _| {
                    Ok(eligibility.interpretation_id)
                })
                .unwrap(),
                Some(assessment_id)
            );

            // What the packet page says about the job of this assessment.
            let selection: crate::vacancy_assessment::Selection =
                serde_json::from_value(matching::adopt(root, get()).unwrap()["selection"].clone())
                    .unwrap();
            let job = || {
                use crate::campaign_document_packet::{Member, Role, Scope, file_descriptions};
                let file = Member {
                    role: Role::Other,
                    file_version_id: Uuid::new_v4().to_string(),
                    filename: "synthetic.pdf".into(),
                    content_digest: "a".repeat(64),
                };
                file_descriptions::describe_choice(
                    root,
                    Scope::Campaign(campaign_id),
                    assessment_id,
                    &selection,
                    &[file],
                )
                .unwrap()
                .job
            };
            assert_eq!(
                job(),
                crate::campaign_document_packet::file_descriptions::Job::Current
            );
            // A stopped save: the answer leaves it, and a packet review ends it.
            let inspected = crate::career_documents::inspect(
                "synthetic.pdf",
                b"%PDF-1.7\nSynthetic file for this vacancy".to_vec(),
            )
            .unwrap();
            let file = crate::career_documents::DocumentStore::new(root)
                .import(
                    &inspected,
                    &inspected.metadata().token,
                    &inspected.metadata().content_digest,
                    "document",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let journal = root.join(CATALOG).with_extension("sqlite3-journal");
            crate::provider_connection_commands::tests::leave_a_stopped_connections_save(
                &root.join(CATALOG),
            );
            assert_eq!(
                job(),
                crate::campaign_document_packet::file_descriptions::Job::ModelUnavailable
            );
            assert!(journal.exists(), "asking ended a save");
            crate::campaign_document_packet::Reviews::default()
                .review(
                    root,
                    campaign_id,
                    assessment_id,
                    &selection,
                    &[crate::campaign_document_packet::Member {
                        role: crate::campaign_document_packet::Role::Other,
                        file_version_id: file.file_version_id.clone(),
                        filename: file.filename.clone(),
                        content_digest: file.content_digest.clone(),
                    }],
                )
                .unwrap();
            assert!(!journal.exists());
            assert_eq!(
                job(),
                crate::campaign_document_packet::file_descriptions::Job::Current
            );
            std::fs::remove_file(root.join(CATALOG)).unwrap();
            assert_eq!(
                job(),
                crate::campaign_document_packet::file_descriptions::Job::ModelUnavailable
            );
            assert!(
                !root.join(CATALOG).exists(),
                "asking made a list of connections"
            );
        }
    });
}

fn authorize_plan(root: &Path, input: Review, at: i64) -> Uuid {
    let campaign = input.campaign_id;
    let receipt = review(root, input, at, accept).unwrap();
    let input = Authorize {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        review_digest: receipt["reviewDigest"].as_str().unwrap().into(),
    };
    let receipt = authorize(root, input, at, accept).unwrap();
    assert_eq!(receipt["status"], "authorized");
    campaign
}

#[test]
fn each_due_occurrence_inherits_only_the_reviewed_official_source_policy() {
    for policy in [None, Some(SourcePolicy::OfficialBoardsV1)] {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(crate::goals::CreateGoalInput {
                id: goal.to_string(),
                title: "Warehouse shifts".into(),
                aim: None,
            })
            .unwrap();
        let campaign = Uuid::new_v4();
        let mut plan = review_input(goal, campaign, "inventory shifts", "jobs.lever.co", 10);
        plan.source_policy = policy;
        plan.allowed_domains.push("work.example".into());
        authorize_plan(root, plan, 10);
        for at in [10, 910] {
            let claim = claim(root, at, worker::Mode::Manual).unwrap().unwrap();
            let scope = advance::Occurrence {
                version: 1,
                campaign_id: campaign,
                expected_revision: 1,
                operation_id: claim.id,
            };
            finish(
                root,
                claim,
                completed(vec![
                    Lead {
                        title: "Other board".into(),
                        source_url: "https://work.example/jobs/4".into(),
                    },
                    Lead {
                        title: "Inventory operator".into(),
                        source_url:
                            "https://jobs.lever.co/example/324e1359-b6a7-42d3-8320-aa6d431b0e05"
                                .into(),
                    },
                ]),
            )
            .unwrap();
            let cold = advance::inspect(root, goal, scope, at + 1, false).unwrap();
            assert_eq!(cold["authorized"], policy.is_some());
            assert_eq!(cold["candidates"][0]["reason"], "unsupported_source");
            assert_eq!(cold["candidates"][1]["stage"], "pending_source");
            assert_eq!(
                advance::inspect(root, goal, scope, at + 1, false).unwrap(),
                cold
            );
            assert!(advance::background_step(root, at + 1).unwrap().is_none());
        }
        change_control(root, campaign, 1, 0, "enable_background").unwrap();
        assert_eq!(
            advance::background_step(root, 920).unwrap().is_some(),
            policy.is_some()
        );
        change_control(root, campaign, 1, 1, "pause").unwrap();
        assert!(advance::background_step(root, 921).unwrap().is_none());
    }
}

#[test]
fn legacy_review_bytes_and_digest_still_authorize_default_limits() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let input = review_input(Uuid::new_v4(), campaign, "fixture", "jobs.example.com", 10);
    let goal = input.goal_id;
    let connection = input.connection_id;
    let generation = input.connection_generation;
    let request = input.request_id;
    let legacy_plan = format!(
        r#"{{"goalId":"{goal}","connectionId":"{connection}","connectionGeneration":"{generation}","query":"fixture","allowedDomains":["jobs.example.com"],"maxCandidates":2,"intervalMinutes":15,"maxRuns":2,"expiresAt":3610}}"#
    );
    let wire = format!(r#"["review","{campaign}",0,{legacy_plan}]"#);
    let reviewed = format!("{:x}", Sha256::digest(wire.as_bytes()));
    let old_receipt = json!({"version":1,"status":"review","campaignId":campaign,
        "revision":0,"reviewDigest":reviewed,"plan":serde_json::from_str::<Value>(&legacy_plan).unwrap()});
    {
        let db = open(dir.path(), true).unwrap().unwrap();
        db.execute(
            "INSERT INTO reviews VALUES(?1,?2,0,?3)",
            params![reviewed, campaign.to_string(), legacy_plan],
        )
        .unwrap();
        db.execute(
            "INSERT INTO requests VALUES(?1,?2,?3)",
            params![request.to_string(), reviewed, old_receipt.to_string()],
        )
        .unwrap();
    }
    let replayed = review(dir.path(), input, 10, |_, _| {
        panic!("a replay must not rebind")
    })
    .unwrap();
    assert_eq!(replayed, old_receipt);
    authorize(
        dir.path(),
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: campaign,
            expected_revision: 0,
            review_digest: reviewed,
        },
        10,
        accept,
    )
    .unwrap();
    assert_eq!(
        claim(dir.path(), 10, worker::Mode::Manual)
            .unwrap()
            .unwrap()
            .plan
            .effective_search_budget(),
        SearchBudget::default()
    );
}

#[test]
fn explicit_request_limits_are_shown_and_bound_to_the_exact_review() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let original = review_input(Uuid::new_v4(), campaign, "fixture", "jobs.example.com", 10);
    let mut updated = review_input(
        original.goal_id,
        campaign,
        "fixture",
        "jobs.example.com",
        10,
    );
    updated.connection_id = original.connection_id;
    updated.connection_generation = original.connection_generation;
    let before = review(dir.path(), original, 10, accept).unwrap();
    assert_eq!(
        before["effectiveSearchBudget"],
        json!({"maxWebCalls":1,"maxOutputTokens":2048})
    );
    let budget = SearchBudget {
        max_web_calls: 3,
        max_output_tokens: 8192,
    };
    updated.search_budget = Some(budget);
    let after = review(dir.path(), updated, 10, accept).unwrap();
    assert_ne!(before["reviewDigest"], after["reviewDigest"]);
    assert_eq!(
        after["effectiveSearchBudget"],
        json!({"maxWebCalls":3,"maxOutputTokens":8192})
    );
    authorize(
        dir.path(),
        Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: campaign,
            expected_revision: 0,
            review_digest: after["reviewDigest"].as_str().unwrap().to_owned(),
        },
        10,
        accept,
    )
    .unwrap();
    assert_eq!(
        claim(dir.path(), 10, worker::Mode::Manual)
            .unwrap()
            .unwrap()
            .plan
            .effective_search_budget(),
        budget
    );
    assert_eq!(
        authorize(
            dir.path(),
            Authorize {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id: campaign,
                expected_revision: 0,
                review_digest: before["reviewDigest"].as_str().unwrap().to_owned(),
            },
            10,
            accept
        ),
        Err(Error::StaleRevision)
    );
}

#[test]
fn invalid_search_budget_is_refused_before_review_or_store_creation() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = review_input(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "fixture",
        "jobs.example.com",
        10,
    );
    input.search_budget = Some(SearchBudget {
        max_web_calls: 9,
        max_output_tokens: 2048,
    });
    assert_eq!(
        review(dir.path(), input, 10, |_, _| panic!(
            "invalid budget must not bind"
        )),
        Err(Error::InvalidRequest)
    );
    assert!(!dir.path().join(FILE).exists());
    assert!(serde_json::from_value::<SearchBudget>(json!({"maxWebCalls":2})).is_err());
}

#[test]
fn separate_goal_queries_use_the_same_claim_and_receipt_path() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let a = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "part-time bakery in a coastal market",
                "bakes.example.com",
                10,
            ),
            10,
        );
        let b = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "operations weekdays accessible by transit",
                "ops.example.org",
                11,
            ),
            11,
        );
        let posted = Cell::new(0);
        let first = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || 11,
            accept,
            |work| {
                assert_eq!(work.plan.query, "part-time bakery in a coastal market");
                assert_eq!(work.plan.allowed_domains, ["bakes.example.com"]);
                posted.set(posted.get() + 1);
                std::future::ready(completed(vec![Lead {
                    source_url: "https://bakes.example.com/postings/1".into(),
                    title: "Fixture posting".into(),
                }]))
            },
        )
        .await
        .unwrap();
        assert_eq!(first["campaignId"], a.to_string());
        assert_eq!(first["leads"].as_array().unwrap().len(), 1);
        assert_eq!(first["model"], "fixture-model");
        assert_eq!(first["usage"]["totalTokens"], 10);
        assert_eq!(first["discoveryDiagnostic"]["counts"]["webCompleted"], 1);
        let second = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || 11,
            accept,
            |work| {
                assert_eq!(work.plan.query, "operations weekdays accessible by transit");
                posted.set(posted.get() + 1);
                std::future::ready(completed(Vec::new()))
            },
        )
        .await
        .unwrap();
        assert_eq!(second["campaignId"], b.to_string());
        assert_eq!(second["status"], "completed");
        assert_eq!(second["leads"], json!([]));
        assert_eq!(posted.get(), 2);
        let snapshot = status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: Some(a),
                ..Status::default()
            },
            12,
        )
        .unwrap();
        assert_eq!(snapshot["campaigns"][0]["used"], 1);
        assert_eq!(
            snapshot["campaigns"][0]["attempts"][0]["operationId"],
            first["operationId"]
        );
    });
}

#[test]
fn a_durable_claim_prevents_another_dispatch_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "search term",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let work = claim(dir.path(), 10, worker::Mode::Manual)
        .unwrap()
        .unwrap();
    // The next occurrence is not due yet.
    assert!(
        claim(dir.path(), 609, worker::Mode::Manual)
            .unwrap()
            .is_none()
    );
    let snapshot = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        11,
    )
    .unwrap();
    assert_eq!(snapshot["campaigns"][0]["status"], "uncertain");
    assert_eq!(
        snapshot["campaigns"][0]["attempts"][0]["operationId"],
        work.id.to_string()
    );
    assert_eq!(snapshot["campaigns"][0]["used"], 1);
    assert_eq!(
        finish(dir.path(), work, DiscoveryResult::Uncertain).unwrap()["status"],
        "uncertain"
    );
    let next = claim(dir.path(), 2500, worker::Mode::Manual)
        .unwrap()
        .unwrap();
    assert_ne!(
        snapshot["campaigns"][0]["attempts"][0]["operationId"],
        next.id.to_string()
    );
}

#[test]
fn absent_status_creates_nothing_and_malformed_requests_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: None,
                ..Status::default()
            },
            10
        )
        .unwrap()["campaigns"],
        json!([])
    );
    assert!(!dir.path().join(FILE).exists());
    assert!(matches!(
        read::<RunDue>(&b"{\"version\":1,\"query\":\"changed\"}"[..]),
        Err(Error::InvalidRequest)
    ));
    assert!(matches!(
        read::<RunDue>(&b"{\"version\":1,\"version\":1}"[..]),
        Err(Error::InvalidRequest)
    ));
}

#[test]
fn stale_binding_and_foreign_leads_cannot_be_accepted() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let a = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "search term",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let refusal = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || 10,
            |_, _| Err(Error::ConnectionUnavailable),
            |_| async { panic!("discovery entered") },
        )
        .await
        .unwrap();
        assert_eq!(refusal["status"], "unavailable");
        let attempt = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || 910,
            accept,
            |_| async {
                completed(vec![Lead {
                    source_url: "https://foreign.example.org/posting".into(),
                    title: "Unbound".into(),
                }])
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["campaignId"], a.to_string());
        assert_eq!(attempt["status"], "invalid_response");
        assert_eq!(attempt["leadRejection"], "campaign_scope_or_limit");
        assert_eq!(
            attempt["discoveryDiagnostic"]["providerStatus"],
            "completed"
        );
        assert_eq!(attempt["leads"], json!([]));
        assert_eq!(attempt["leads"], json!([]));
    });
}

#[test]
fn request_identity_is_replayable_but_cannot_be_repurposed() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = Uuid::new_v4();
    let input = review_input(
        Uuid::new_v4(),
        campaign,
        "reviewed terms",
        "jobs.example.com",
        10,
    );
    let same = || Review {
        query: input.query.clone(),
        allowed_domains: input.allowed_domains.clone(),
        matching: input.matching.clone(),
        ..input
    };
    let shown = review(dir.path(), same(), 10, accept).unwrap();
    assert_eq!(
        review(dir.path(), same(), 5000, |_, _| panic!(
            "revalidated replay"
        ))
        .unwrap(),
        shown
    );
    let changed = Review {
        query: "changed".into(),
        ..same()
    };
    assert_eq!(
        review(dir.path(), changed, 10, accept),
        Err(Error::RequestConflict)
    );
    let stale = Authorize {
        version: 1,
        request_id: Uuid::new_v4(),
        campaign_id: campaign,
        expected_revision: 0,
        review_digest: "0".repeat(64),
    };
    assert_eq!(
        authorize(dir.path(), stale, 10, accept),
        Err(Error::ReviewUnavailable)
    );
}

#[test]
fn an_expiry_crossed_during_binding_blocks_dispatch() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let campaign = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "search term",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let at = Cell::new(10);
        let result = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at.get(),
            |_, _| {
                at.set(3610);
                Ok(())
            },
            |_| async { panic!("expired discovery entered") },
        )
        .await
        .unwrap();
        assert_eq!(result["campaignId"], campaign.to_string());
        assert_eq!(result["status"], "unavailable");
    });
}

#[test]
fn competing_workers_admit_one_claim_and_keep_its_budget() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "synthetic terms",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handles = (0..2)
        .map(|_| {
            let path = dir.path().to_owned();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                claim(&path, 10, worker::Mode::Manual).unwrap().is_some()
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        handles
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .filter(|claimed| *claimed)
            .count(),
        1
    );
    let status = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        11,
    )
    .unwrap();
    assert_eq!(status["campaigns"][0]["used"], 1);
    assert_eq!(
        status["campaigns"][0]["attempts"].as_array().unwrap().len(),
        1
    );
}

#[test]
fn command_path_binds_the_actual_goal_and_catalog_before_one_discovery() {
    use crate::goals::CreateGoalInput;
    use provider_connections::{
        config::{ProviderConnection, ProviderRoute},
        vault::SecretRef,
    };

    tauri::async_runtime::block_on(async {
        let session = tempfile::tempdir().unwrap();
        let root = session.path();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic goal".into(),
                aim: None,
            })
            .unwrap();
        let id = Uuid::new_v4();
        let generation = Uuid::new_v4();
        ProviderStore::open(&root.join(CATALOG))
            .unwrap()
            .save(
                &ProviderConnection {
                    id,
                    generation,
                    route: ProviderRoute::OpenAiApi {
                        model: "fixture-model".into(),
                        credential_ref: SecretRef::fresh().id(),
                    },
                },
                None,
            )
            .unwrap();
        let campaign = Uuid::new_v4();
        let mut input = json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":0,
            "goalId":goal,"connectionId":id,"connectionGeneration":Uuid::new_v4(),
            "query":"synthetic vacancies","allowedDomains":[],"maxCandidates":1,"intervalMinutes":10,
            "maxRuns":1,"expiresAt":now()+3600
        });
        let unused = |_| async { panic!("review or authorization dispatched") };
        assert_eq!(
            execute(
                root,
                Command::Review,
                wire(&input).unwrap().as_bytes(),
                unused
            )
            .await,
            Err(Error::ConnectionUnavailable)
        );
        input["connectionGeneration"] = json!(generation);
        let review = execute(
            root,
            Command::Review,
            wire(&input).unwrap().as_bytes(),
            unused,
        )
        .await
        .unwrap();
        let approval = json!({"version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,
            "expectedRevision":0,"reviewDigest":review["reviewDigest"]});
        let authorized = execute(
            root,
            Command::Authorize,
            wire(&approval).unwrap().as_bytes(),
            unused,
        )
        .await
        .unwrap();
        assert_eq!(authorized["revision"], 1);
        let result = execute(
            root,
            Command::RunDue,
            &b"{\"version\":1}"[..],
            |discovery| async move {
                assert_eq!(discovery.plan.goal_id, goal);
                assert_eq!(discovery.plan.connection_generation, generation);
                completed(vec![])
            },
        )
        .await
        .unwrap();
        assert_eq!(result["status"], "completed");
        let later = execute(
            root,
            Command::Status,
            &b"{\"version\":1,\"includeChoices\":true}"[..],
            unused,
        )
        .await
        .unwrap();
        assert_eq!(later["choices"]["goals"][0]["id"], goal.to_string());
        assert_eq!(
            later["choices"]["connections"][0]["generation"],
            generation.to_string()
        );
        assert!(
            later["choices"]["connections"][0]
                .get("credentialRef")
                .is_none()
        );
        assert_eq!(later["campaigns"][0]["status"], "budget_exhausted");
        assert_eq!(
            later["campaigns"][0]["attempts"][0]["operationId"],
            result["operationId"]
        );
    });
}

#[test]
fn incomplete_discovery_persists_observations_without_admitting_leads_or_retrying() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let at = now();
        let mut plan = review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "fixture",
            "jobs.example.com",
            at,
        );
        plan.max_runs = 1;
        let campaign = authorize_plan(dir.path(), plan, at);
        let attempt = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || at,
            accept,
            |_| {
                std::future::ready(DiscoveryResult::InvalidResponse {
                    diagnostic: ResponseDiagnostic {
                        reason: Some(diagnostics::InvalidReason::ProviderStatus),
                        provider_status: diagnostics::ProviderStatus::Incomplete,
                        incomplete_reason: diagnostics::IncompleteReason::MaxOutputTokens,
                        model_relation: diagnostics::ModelRelation::KnownAlias,
                        usage_state: diagnostics::UsageState::Valid,
                        usage: Some(diagnostics::Usage {
                            input_tokens: 42,
                            output_tokens: 2048,
                            total_tokens: 2090,
                        }),
                        counts: diagnostics::Counts {
                            web_calls: 1,
                            web_completed: 1,
                            web_action_search: 1,
                            citation: 1,
                            ..diagnostics::Counts::default()
                        },
                        ..ResponseDiagnostic::default()
                    },
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["status"], "invalid_response");
        assert_eq!(attempt["leads"], json!([]));
        assert!(attempt["model"].is_null());
        assert!(attempt["usage"].is_null());
        let evidence = &attempt["discoveryDiagnostic"];
        assert_eq!(evidence["reason"], "provider_status");
        assert_eq!(evidence["providerStatus"], "incomplete");
        assert_eq!(evidence["incompleteReason"], "max_output_tokens");
        assert_eq!(evidence["modelRelation"], "known_alias");
        assert_eq!(evidence["counts"]["webCompleted"], 1);
        assert_eq!(evidence["counts"]["webActionSearch"], 1);
        assert_eq!(evidence["counts"]["webActionOpenPage"], 0);
        assert_eq!(evidence["counts"]["webActionFindInPage"], 0);
        assert_eq!(evidence["usage"]["totalTokens"], 2090);

        let input = format!(r#"{{"version":1,"campaignId":"{campaign}"}}"#);
        let reopened = execute(dir.path(), Command::Status, input.as_bytes(), |_| async {
            panic!("a stored receipt must not dispatch")
        })
        .await
        .unwrap();
        let campaign = &reopened["campaigns"][0];
        assert_eq!(campaign["used"], 1);
        assert_eq!(campaign["status"], "budget_exhausted");
        let saved = &campaign["attempts"][0];
        for field in [
            "operationId",
            "status",
            "leads",
            "model",
            "usage",
            "rejection",
            "discoveryDiagnostic",
            "leadRejection",
        ] {
            assert_eq!(saved[field], attempt[field], "{field}");
        }
        assert!(
            claim(dir.path(), at + 900, worker::Mode::Manual)
                .unwrap()
                .is_none()
        );
    });
}

#[test]
fn legacy_invalid_response_keeps_its_original_outcome_without_inferred_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let campaign = authorize_plan(
        dir.path(),
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "fixture",
            "jobs.example.com",
            10,
        ),
        10,
    );
    let work = claim(dir.path(), 10, worker::Mode::Manual)
        .unwrap()
        .unwrap();
    let id = work.id;
    {
        let db = open(dir.path(), false).unwrap().unwrap();
        assert_eq!(
            db.execute(
                "UPDATE attempts SET status='invalid_response', evidence=?2 WHERE id=?1",
                params![
                    id.to_string(),
                    r#"{"leads":[],"model":null,"usage":null,"rejection":null,"postings":[]}"#
                ],
            )
            .unwrap(),
            1
        );
    }

    let view = status(
        dir.path(),
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        10,
    )
    .unwrap();
    assert_eq!(view["campaigns"][0]["used"], 1);
    let saved = &view["campaigns"][0]["attempts"][0];
    assert_eq!(saved["operationId"], id.to_string());
    assert_eq!(saved["status"], "invalid_response");
    assert_eq!(saved["leads"], json!([]));
    assert_eq!(saved.get("discoveryDiagnostic"), Some(&Value::Null));
    assert_eq!(saved.get("leadRejection"), Some(&Value::Null));
    assert!(
        claim(dir.path(), 10, worker::Mode::Manual)
            .unwrap()
            .is_none()
    );
}

#[test]
fn http_rejection_has_its_own_receipt_and_does_not_repeat_the_occurrence() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let campaign = authorize_plan(
            dir.path(),
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "fixture",
                "jobs.example.com",
                10,
            ),
            10,
        );
        let refused = run_due(
            dir.path(),
            RunDue { version: 1 },
            worker::Mode::Manual,
            || 10,
            accept,
            |_| {
                std::future::ready(DiscoveryResult::Rejected {
                    reason: RejectionReason::RateLimited,
                })
            },
        )
        .await
        .unwrap();
        assert_eq!(refused["status"], "rejected");
        assert_eq!(refused["rejection"], "rate_limited");
        let view = status(
            dir.path(),
            Status {
                version: 1,
                campaign_id: Some(campaign),
                ..Status::default()
            },
            10,
        )
        .unwrap();
        assert_eq!(view["campaigns"][0]["used"], 1);
        assert_eq!(view["campaigns"][0]["attempts"][0]["status"], "rejected");
        assert!(
            claim(dir.path(), 10, worker::Mode::Manual)
                .unwrap()
                .is_none()
        );
    });
}

fn change_control(
    root: &Path,
    campaign: Uuid,
    plan: i64,
    control: i64,
    action: &str,
) -> Result<Value> {
    let input = wire(
        &json!({"version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,
        "expectedRevision":plan,"expectedControlRevision":control,"action":action}),
    )
    .unwrap();
    worker::change(root, read(input.as_bytes()).unwrap(), 10)
}

#[test]
fn background_opt_in_migrates_old_receipts_and_pause_fences_both_entry_points() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = authorize_plan(
        root,
        review_input(
            Uuid::new_v4(),
            Uuid::new_v4(),
            "synthetic terms",
            "jobs.example.com",
            10,
        ),
        10,
    );
    assert!(claim(root, 10, worker::Mode::Background).unwrap().is_none());
    let initial = claim(root, 10, worker::Mode::Manual).unwrap().unwrap();
    let id = initial.id;
    finish(root, initial, completed(vec![])).unwrap();
    assert_eq!(
        worker::version(&open(root, false).unwrap().unwrap()).unwrap(),
        1
    );

    assert_eq!(
        change_control(root, campaign, 1, 0, "enable_background").unwrap()["control"]["backgroundEnabled"],
        true
    );
    assert_eq!(
        worker::version(&open(root, false).unwrap().unwrap()).unwrap(),
        2
    );
    assert_eq!(
        change_control(root, campaign, 1, 1, "pause").unwrap()["control"]["paused"],
        true
    );
    assert_eq!(
        change_control(root, campaign, 1, 1, "resume"),
        Err(Error::StaleRevision)
    );
    assert!(
        claim(root, 910, worker::Mode::Background)
            .unwrap()
            .is_none()
    );
    assert!(claim(root, 910, worker::Mode::Manual).unwrap().is_none());
    let snapshot = status(
        root,
        Status {
            version: 1,
            campaign_id: Some(campaign),
            ..Status::default()
        },
        910,
    )
    .unwrap();
    assert_eq!(snapshot["campaigns"][0]["control"]["paused"], true);
    assert_eq!(
        snapshot["campaigns"][0]["attempts"][0]["operationId"],
        id.to_string()
    );

    assert_eq!(
        change_control(root, campaign, 1, 2, "resume").unwrap()["control"]["paused"],
        false
    );
    let next = claim(root, 910, worker::Mode::Background).unwrap().unwrap();
    assert!(claim(root, 910, worker::Mode::Manual).unwrap().is_none());
    finish(root, next, completed(vec![])).unwrap();
    assert!(
        claim(root, 2000, worker::Mode::Background)
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_new_plan_revision_needs_new_background_authority() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let campaign = Uuid::new_v4();
    let goal = Uuid::new_v4();
    authorize_plan(
        root,
        review_input(goal, campaign, "initial", "jobs.example.com", 10),
        10,
    );
    change_control(root, campaign, 1, 0, "enable_background").unwrap();
    let changed = Review {
        expected_revision: 1,
        ..review_input(goal, campaign, "updated", "jobs.example.com", 11)
    };
    let digest = review(root, changed, 11, accept).unwrap()["reviewDigest"]
        .as_str()
        .unwrap()
        .to_owned();
    authorize(
        root,
        Authorize {
            version: 1,
            campaign_id: campaign,
            expected_revision: 1,
            request_id: Uuid::new_v4(),
            review_digest: digest,
        },
        11,
        accept,
    )
    .unwrap();
    assert!(claim(root, 11, worker::Mode::Background).unwrap().is_none());
    change_control(root, campaign, 2, 0, "enable_background").unwrap();
    assert!(claim(root, 11, worker::Mode::Background).unwrap().is_some());
}

#[test]
fn desktop_first_search_claims_only_the_reviewed_goal_and_reopens_the_result() {
    tauri::async_runtime::block_on(async {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let goals = GoalStore::new(root);
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        for (id, title) in [(first, "First goal"), (second, "Second goal")] {
            goals
                .create_goal(crate::goals::CreateGoalInput {
                    id: id.to_string(),
                    title: title.into(),
                    aim: None,
                })
                .unwrap();
        }
        let first_campaign = Uuid::new_v4();
        let second_campaign = Uuid::new_v4();
        let mut plan = review_input(first, first_campaign, "fixture", "example.com", 10);
        plan.search_budget = Some(SearchBudget {
            max_web_calls: 4,
            max_output_tokens: 2048,
        });
        let reviewed = review(root, plan, 10, accept).unwrap();
        assert_eq!(reviewed["plan"]["goalId"], first.to_string());
        assert_eq!(reviewed["effectiveSearchBudget"]["maxWebCalls"], 4);
        let approve = || Authorize {
            version: 1,
            request_id: Uuid::new_v4(),
            campaign_id: first_campaign,
            expected_revision: 0,
            review_digest: reviewed["reviewDigest"].as_str().unwrap().into(),
        };
        assert_eq!(
            authorize_in_goal(root, approve(), 10, Some(second), accept),
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            authorize_in_goal(root, approve(), 10, Some(first), accept).unwrap()["revision"],
            1
        );
        authorize_plan(
            root,
            review_input(second, second_campaign, "other fixture", "example.com", 10),
            10,
        );
        let request_id = Uuid::new_v4();
        let run = |campaign, request_id, expected_revision, expected_due| GoalRun {
            version: 1,
            request_id,
            campaign_id: campaign,
            expected_revision,
            expected_due,
        };
        let no_dispatch = |_| -> std::future::Ready<DiscoveryResult> {
            panic!("a refused request entered discovery")
        };
        assert_eq!(
            run_goal_campaign(
                root,
                second,
                run(first_campaign, request_id, 1, 10),
                || 10,
                accept,
                no_dispatch
            )
            .await,
            Err(Error::ReviewUnavailable)
        );
        assert_eq!(
            run_goal_campaign(
                root,
                first,
                run(first_campaign, request_id, 2, 10),
                || 10,
                accept,
                no_dispatch
            )
            .await,
            Err(Error::StaleRevision)
        );
        let calls = Cell::new(0);
        let source = "https://example.com/fixture";
        let attempt = run_goal_campaign(
            root,
            first,
            run(first_campaign, request_id, 1, 10),
            || 10,
            accept,
            |work| {
                calls.set(calls.get() + 1);
                assert_eq!(work.operation_id, request_id);
                assert_eq!(work.plan.goal_id, first);
                assert_eq!(work.plan.effective_search_budget().max_output_tokens, 2048);
                std::future::ready(completed(vec![Lead {
                    source_url: source.into(),
                    title: "Synthetic result".into(),
                }]))
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["status"], "completed");
        assert_eq!(attempt["leads"][0]["sourceUrl"], source);
        let repeated = run_goal_campaign(
            root,
            first,
            run(first_campaign, request_id, 1, 10),
            || 910,
            accept,
            no_dispatch,
        )
        .await
        .unwrap();
        assert_eq!(repeated, attempt);
        assert_eq!(
            run_goal_campaign(
                root,
                first,
                run(first_campaign, Uuid::new_v4(), 1, 10),
                || 910,
                accept,
                no_dispatch
            )
            .await,
            Err(Error::StaleOccurrence)
        );
        assert_eq!(
            run_goal_campaign(
                root,
                first,
                run(first_campaign, request_id, 1, 910),
                || 910,
                accept,
                no_dispatch
            )
            .await,
            Err(Error::RequestConflict)
        );
        assert_eq!(
            run_goal_campaign(
                root,
                second,
                run(second_campaign, request_id, 1, 10),
                || 910,
                accept,
                no_dispatch
            )
            .await,
            Err(Error::RequestConflict)
        );
        assert_eq!(calls.get(), 1);
        let next_id = Uuid::new_v4();
        assert_eq!(
            run_goal_campaign(
                root,
                first,
                run(first_campaign, next_id, 1, 910),
                || 909,
                accept,
                no_dispatch
            )
            .await
            .unwrap()["status"],
            "idle"
        );
        let next = run_goal_campaign(
            root,
            first,
            run(first_campaign, next_id, 1, 910),
            || 910,
            accept,
            |work| {
                calls.set(calls.get() + 1);
                assert_eq!(work.operation_id, next_id);
                std::future::ready(DiscoveryResult::Uncertain)
            },
        )
        .await
        .unwrap();
        assert_eq!(next["status"], "uncertain");
        assert_eq!(calls.get(), 2);
        let snapshot = |goal| {
            status_in_goal(
                root,
                Status {
                    version: 1,
                    ..Status::default()
                },
                910,
                Some(goal),
            )
            .unwrap()
        };
        let cold = snapshot(first);
        assert_eq!(cold["campaigns"].as_array().unwrap().len(), 1);
        let attempts = cold["campaigns"][0]["attempts"].as_array().unwrap();
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0]["operationId"], next_id.to_string());
        let saved = &attempts[1];
        assert_eq!(saved["operationId"], request_id.to_string());
        assert_eq!(saved["leads"], attempt["leads"]);
        let other = snapshot(second);
        assert_eq!(other["campaigns"].as_array().unwrap().len(), 1);
        assert_eq!(
            other["campaigns"][0]["campaignId"],
            second_campaign.to_string()
        );
        assert_eq!(other["campaigns"][0]["used"], 0);
        assert_eq!(other["campaigns"][0]["attempts"], json!([]));
    });
}

#[test]
fn installed_goal_controls_revoke_only_the_bound_revision_and_reopen_cold() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let goals = GoalStore::new(root);
    let goal = Uuid::new_v4();
    let other_goal = Uuid::new_v4();
    for id in [goal, other_goal] {
        goals
            .create_goal(crate::goals::CreateGoalInput {
                id: id.to_string(),
                title: "Synthetic campaign goal".into(),
                aim: None,
            })
            .unwrap();
    }
    let list = |goal| {
        worker::list_for_goal(root, stored(&json!({"goalId":goal}).to_string()).unwrap()).unwrap()
    };
    assert_eq!(list(goal)["campaigns"], json!([]));
    assert!(open(root, false).unwrap().is_none());

    let campaign = Uuid::new_v4();
    let other_campaign = Uuid::new_v4();
    authorize_plan(
        root,
        review_input(goal, campaign, "first", "example.com", 10),
        10,
    );
    authorize_plan(
        root,
        review_input(other_goal, other_campaign, "second", "example.com", 10),
        10,
    );
    let action = |goal, id, operation, control_revision| {
        worker::change_for_goal(root, stored(&json!({
            "version":1,"requestId":id,"goalId":goal,"campaignId":campaign,
            "expectedRevision":1,"expectedControlRevision":control_revision,"action":operation
        }).to_string()).unwrap(), 11)
    };
    let targeted = |goal, campaign| {
        let input = stored(&json!({"goalId":goal, "campaignId":campaign}).to_string()).unwrap();
        worker::list_for_goal(root, input).unwrap()["campaigns"].clone()
    };
    assert_eq!(targeted(goal, other_campaign), json!([]));
    assert_eq!(targeted(goal, campaign)[0]["backgroundEnabled"], false);
    assert_eq!(
        action(other_goal, Uuid::new_v4(), "enable_background", 0),
        Err(Error::ReviewUnavailable)
    );
    assert!(claim(root, 11, worker::Mode::Background).unwrap().is_none());
    action(goal, Uuid::new_v4(), "enable_background", 0).unwrap();
    assert_eq!(targeted(goal, campaign)[0]["backgroundEnabled"], true);
    let work = claim(root, 11, worker::Mode::Background).unwrap().unwrap();
    assert_eq!(work.campaign, campaign.to_string());
    assert_eq!(
        action(other_goal, Uuid::new_v4(), "pause", 1),
        Err(Error::ReviewUnavailable)
    );
    let paused = action(goal, Uuid::new_v4(), "pause", 1).unwrap();
    assert_eq!(paused["control"]["paused"], true);
    assert_eq!(list(goal)["campaigns"][0]["unsettled"], true);
    assert!(claim(root, 11, worker::Mode::Background).unwrap().is_none());
    assert_eq!(
        action(goal, Uuid::new_v4(), "resume", 1),
        Err(Error::StaleRevision)
    );
    assert_eq!(
        action(goal, Uuid::new_v4(), "resume", 2).unwrap()["control"]["paused"],
        false
    );
    let pending = review(
        root,
        Review {
            expected_revision: 1,
            ..review_input(goal, campaign, "candidate revision", "example.com", 11)
        },
        11,
        accept,
    )
    .unwrap();
    let authorize_pending = || {
        authorize(
            root,
            Authorize {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id: campaign,
                expected_revision: 1,
                review_digest: pending["reviewDigest"].as_str().unwrap().into(),
            },
            12,
            accept,
        )
    };
    assert_eq!(authorize_pending(), Err(Error::UncertainAttempt));
    let id = Uuid::new_v4();
    let revoked = action(goal, id, "revoke", 3).unwrap();
    assert_eq!(action(goal, id, "revoke", 3).unwrap(), revoked);
    assert_eq!(revoked["control"]["backgroundEnabled"], false);
    assert_eq!(list(goal)["campaigns"][0]["revoked"], true);
    assert_eq!(
        action(goal, Uuid::new_v4(), "resume", 4),
        Err(Error::ReviewUnavailable)
    );
    assert_eq!(
        list(other_goal)["campaigns"][0]["campaignId"],
        other_campaign.to_string()
    );
    assert_eq!(list(other_goal)["campaigns"][0]["revoked"], false);
    assert_eq!(
        worker::version(&open(root, false).unwrap().unwrap()).unwrap(),
        3
    );

    assert_eq!(authorize_pending(), Err(Error::ReviewUnavailable));
    finish(root, work, completed(vec![])).unwrap();
    assert_eq!(list(goal)["campaigns"][0]["unsettled"], false);
    let manual = claim(root, 910, worker::Mode::Manual).unwrap().unwrap();
    assert_eq!(manual.campaign, other_campaign.to_string());
    assert!(claim(root, 910, worker::Mode::Manual).unwrap().is_none());
    assert!(
        claim(root, 910, worker::Mode::Background)
            .unwrap()
            .is_none()
    );
}

#[test]
fn observed_stop_wins_before_the_next_due_claim() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let reply = worker::serve_until(
            dir.path(),
            Duration::ZERO,
            std::future::ready(Ok(())),
            |_| -> std::future::Ready<DiscoveryResult> { panic!("discovery entered after stop") },
        )
        .await
        .unwrap();
        assert_eq!(reply["status"], "worker_stopped");
        assert!(!dir.path().join(FILE).exists());
    });
}

#[cfg(windows)]
#[test]
fn installed_worker_settles_one_claim_and_stops_before_another() {
    use campaign_launcher::{Registration, RegistrationState, Scheduler};
    use std::cell::RefCell;

    #[derive(Default)]
    struct FixtureScheduler(RefCell<Option<Registration>>);

    impl Scheduler for FixtureScheduler {
        fn observe(
            &self,
            expected: Option<&Registration>,
        ) -> campaign_launcher::Result<RegistrationState> {
            Ok(match self.0.borrow().as_ref() {
                None => RegistrationState::Missing,
                Some(registered) if Some(registered) == expected => RegistrationState::Owned,
                Some(_) => RegistrationState::Foreign,
            })
        }

        fn create(&self, registration: &Registration) -> campaign_launcher::Result<()> {
            self.0.replace(Some(registration.clone()));
            Ok(())
        }

        fn remove(&self, _: &Registration) -> campaign_launcher::Result<()> {
            panic!("stop must keep the sign-in registration")
        }

        fn start(&self, _: &Registration) -> campaign_launcher::Result<()> {
            panic!("the fixture enters the managed worker directly")
        }
    }

    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let campaign = authorize_plan(
            root,
            review_input(
                Uuid::new_v4(),
                Uuid::new_v4(),
                "synthetic terms",
                "jobs.example.com",
                10,
            ),
            10,
        );
        change_control(root, campaign, 1, 0, "enable_background").unwrap();
        let os = FixtureScheduler::default();
        let installed = kareero_setup::InstalledWorker {
            executable: root.join("kareero.exe"),
            revision: "a".repeat(40),
            sha256: "b".repeat(64),
        };
        let review = campaign_launcher::review(root, &installed, 15).unwrap();
        campaign_launcher::enable(
            root,
            &os,
            installed.clone(),
            review.expected_revision,
            &review.review_digest,
            15,
        )
        .unwrap();
        let managed = campaign_launcher::enter(root, &os, &installed, 11).unwrap();
        let calls = Cell::new(0);
        assert!(
            worker::poll_installed(
                root,
                &managed,
                |_| true,
                || 11,
                accept,
                |_| {
                    calls.set(calls.get() + 1);
                    let live = campaign_launcher::status(root, &os, |_| true).unwrap();
                    assert!(live.running);
                    // This write uses the device lock. It must succeed during connector entry.
                    campaign_launcher::stop(root, live.revision).unwrap();
                    std::future::ready(completed(vec![]))
                }
            )
            .await
            .unwrap()
        );
        assert!(
            !worker::poll_installed(
                root,
                &managed,
                |_| true,
                || 1800,
                accept,
                |_| -> std::future::Ready<DiscoveryResult> { panic!("claim after device stop") }
            )
            .await
            .unwrap()
        );
        assert_eq!(calls.get(), 1);
        managed.drained(12).unwrap();
        let stopped = campaign_launcher::status(root, &os, |_| true).unwrap();
        assert_eq!(stopped.intent, campaign_launcher::Intent::Paused);
        assert!(!stopped.running);
        assert_eq!(
            stopped.activity.last_execution.unwrap().outcome,
            campaign_launcher::Outcome::Completed
        );
        let campaign_view = status(
            root,
            Status {
                version: 1,
                campaign_id: Some(campaign),
                ..Status::default()
            },
            12,
        )
        .unwrap();
        assert_eq!(campaign_view["campaigns"][0]["used"], 1);
    });
}

#[test]
fn generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations() {
    use crate::{
        campaign_materials::{FactChoice, Kind, NarrativeChoice, Request, Reviews},
        career_documents::{self, DocumentMember, DocumentStore},
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
    };
    tauri::async_runtime::block_on(async {
        let cold_root = std::env::var_os("KAREERO_MATERIALS_PREP_ROOT");
        for (index, (title, narrative, contribution)) in [
            (
                "Bakery role",
                "I value careful early preparation.",
                "I prepared dough for a small team.",
            ),
            (
                "Warehouse role",
                "I value orderly shared work.",
                "I maintained a stock record for the team.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if cold_root.is_some() && index > 0 {
                break;
            }
            let fixture = tempfile::tempdir().unwrap();
            let root = cold_root
                .as_deref()
                .map(Path::new)
                .unwrap_or(fixture.path());
            let goal = std::env::var("KAREERO_MATERIALS_PREP_GOAL")
                .ok()
                .map(|value| Uuid::parse_str(&value).unwrap())
                .unwrap_or_else(Uuid::new_v4);
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: goal.to_string(),
                    title: title.into(),
                    aim: None,
                })
                .unwrap();
            let campaign_id = Uuid::new_v4();
            let at = now();
            let url = "https://boards.greenhouse.io/synthetic/jobs/42";
            let mut plan = review_input(goal, campaign_id, title, "boards.greenhouse.io", at);
            plan.matching=Some(stored(&json!({"criteria":[{"key":"hours","label":"Weekly hours","mode":"required","rule":{"kind":"offer","phrases":[{"kind":"capture","prefix":"Weekly hours: ","suffix":""}],"accepted":"18 to 22 hours","values":{"kind":"number","unit":"hours","rangeSeparator":" to "}}}],"selectedFacts":[],"unknownEvidence":"ask","coverage":{"headings":["Requirements"],"obligationMarkers":["must"],"contextSentences":[],"noRequirementsSentences":["None"]},"semantic":{"connectionId":Uuid::new_v4(),"connectionGeneration":Uuid::new_v4(),"permission":"review","criteria":["hours"],"maxInterpretations":1}}).to_string()).unwrap());
            authorize_plan(root, plan, at);
            let attempt = run_due(
                root,
                RunDue { version: 1 },
                worker::Mode::Manual,
                || at,
                accept,
                |_| async {
                    completed(vec![Lead {
                        source_url: url.into(),
                        title: title.into(),
                    }])
                },
            )
            .await
            .unwrap();
            let operation_id = attempt["operationId"].as_str().unwrap();
            let verify_input=stored(&json!({"version":1,"campaignId":campaign_id,"operationId":operation_id,"sourceUrl":url,"allowedHosts":["boards.greenhouse.io","boards-api.greenhouse.io"]}).to_string()).unwrap();
            let verification = verify::execute(
                root,
                verify_input,
                || at,
                |_| async {
                    verify::RouteOutcome::Greenhouse(
                        provider_connections::greenhouse::VerifyOutcome::Verified(Box::new(
                            provider_connections::greenhouse::PostingObservation {
                                source_url: url.into(),
                                api_url:
                                    "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42"
                                        .into(),
                                tenant: "synthetic".into(),
                                posting_id: "42".into(),
                                title: title.into(),
                                company_name: None,
                                location: None,
                                content:
                                    "<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>"
                                        .into(),
                                response_sha256: "f".repeat(64),
                                contact_hints: Vec::new(),
                                reported_posting_url: None,
                            },
                        )),
                    )
                },
            )
            .await
            .unwrap();
            let assessment_id = Uuid::new_v4();
            let assess = json!({"version":1,"campaignId":campaign_id,"requestId":assessment_id,"expectedRevision":1,"operationId":operation_id,"verificationId":verification["verificationId"]});
            let decision = execute(
                root,
                Command::Assess,
                assess.to_string().as_bytes(),
                |_| async { panic!("no discovery") },
            )
            .await
            .unwrap();
            assert_eq!(decision["assessment"]["status"], "eligible");
            let adopted = matching::adopt_for_packet(root, campaign_id, assessment_id).unwrap();
            let input = normalize(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: contribution.into(),
                source: "Synthetic personal notes".into(),
            })
            .unwrap();
            let fact = match ProfileFactStore::new(root).confirm(input).unwrap() {
                ConfirmationResult::Committed { current_fact, .. } => current_fact,
                _ => panic!("confirmation"),
            };
            let library = DocumentStore::new(root);
            let cv_bytes = b"%PDF-1.7\nSynthetic CV retained exactly";
            let cv = career_documents::inspect("original.pdf", cv_bytes.to_vec()).unwrap();
            let cv = library
                .import(
                    &cv,
                    &cv.metadata().token,
                    &cv.metadata().content_digest,
                    "document",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let original_narrative = format!("{narrative}\r\nSecond source line.");
            let narrative_source =
                career_documents::inspect("story.txt", original_narrative.as_bytes().to_vec())
                    .unwrap();
            let story = library
                .import(
                    &narrative_source,
                    &narrative_source.metadata().token,
                    &narrative_source.metadata().content_digest,
                    "narrative",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let request = Request {
                operation_id: None,
                campaign_id: Some(campaign_id),
                panta_context_id: None,
                assessment_id,
                selection: adopted.selection.clone(),
                kind: Kind::Letter,
                language: "en".into(),
                facts: vec![FactChoice {
                    id: fact.id.clone(),
                    revision: fact.revision.clone(),
                    wording: fact.contribution.clone(),
                }],
                narrative: Some(NarrativeChoice {
                    file_version_id: story.file_version_id.clone(),
                    content_digest: story.content_digest.clone(),
                    excerpt: narrative.into(),
                }),
            };
            let reviews = Reviews::default();
            let mut unapproved = request.clone();
            unapproved.facts[0].wording = "Invented promotion".into();
            assert!(reviews.review(root, unapproved).is_err());
            let mut wrong_narrative = request.clone();
            wrong_narrative.narrative.as_mut().unwrap().excerpt = "A different story".into();
            assert!(reviews.review(root, wrong_narrative).is_err());
            let review = reviews.review(root, request.clone()).unwrap();
            let database_before =
                std::fs::read(root.join("campaign-reviewed-materials.sqlite3")).unwrap();
            let repeated = Reviews::default().review(root, request.clone()).unwrap();
            assert_eq!(repeated.operation, review.operation);
            assert_eq!(
                std::fs::read(root.join("campaign-reviewed-materials.sqlite3")).unwrap(),
                database_before
            );
            let source_page = crate::campaign_materials::narrative_page(
                root,
                &story.file_version_id,
                &story.content_digest,
                0,
            )
            .unwrap();
            assert_eq!(
                source_page.text,
                format!("{narrative}\nSecond source line.")
            );
            assert_eq!(
                library
                    .read_narrative_source(&story.file_version_id, &story.content_digest)
                    .unwrap(),
                original_narrative
            );
            assert_eq!(
                review
                    .draft
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>(),
                vec![title, narrative, contribution]
            );
            let saved = reviews.save(root, &review.operation).unwrap();
            assert_eq!(
                Reviews::default()
                    .check(root, &review.operation)
                    .unwrap()
                    .unwrap()
                    .file_version_id,
                saved.file_version_id
            );
            assert_eq!(reviews.save(root, &review.operation).unwrap(), saved);
            let refs = vec![
                DocumentMember {
                    file_version_id: cv.file_version_id.clone(),
                    filename: cv.filename.clone(),
                    content_digest: cv.content_digest.clone(),
                },
                DocumentMember {
                    file_version_id: saved.file_version_id.clone(),
                    filename: saved.filename.clone(),
                    content_digest: saved.content_digest.clone(),
                },
            ];
            let bytes = library.read_verified_members(&refs).unwrap();
            assert_eq!(bytes[0].bytes, cv_bytes);
            assert!(matches!(
                crate::campaign_materials::document_origin(
                    root,
                    &saved.file_version_id,
                    &saved.content_digest
                )
                .unwrap(),
                crate::campaign_materials::Origin::Generated { .. }
            ));
            let members = vec![
                crate::campaign_document_packet::Member {
                    role: crate::campaign_document_packet::Role::Cv,
                    file_version_id: cv.file_version_id,
                    filename: cv.filename,
                    content_digest: cv.content_digest,
                },
                crate::campaign_document_packet::Member {
                    role: crate::campaign_document_packet::Role::CoverLetter,
                    file_version_id: saved.file_version_id,
                    filename: saved.filename,
                    content_digest: saved.content_digest,
                },
            ];
            let packet_reviews = crate::campaign_document_packet::Reviews::default();
            let packet = packet_reviews
                .review(
                    root,
                    campaign_id,
                    assessment_id,
                    &adopted.selection,
                    &members,
                )
                .unwrap();
            assert_eq!(
                packet_reviews
                    .save(root, &packet.operation)
                    .unwrap()
                    .members(),
                members.as_slice()
            );
            assert!(
                super::with_eligible_vacancy(
                    root,
                    campaign_id,
                    assessment_id,
                    |eligibility, observation| {
                        crate::campaign_document_packet::verify_for_claim(
                            root,
                            campaign_id,
                            &packet.operation,
                            eligibility,
                            observation,
                        )
                        .map(|_| ())
                    }
                )
                .is_ok()
            );
            assert!(
                super::with_eligible_vacancy(
                    root,
                    campaign_id,
                    assessment_id,
                    |eligibility, observation| {
                        crate::campaign_document_packet::bind_delegated(
                            root,
                            campaign_id,
                            eligibility,
                            observation,
                            &adopted.selection,
                            &members[1],
                        )
                        .map(|_| ())
                    }
                )
                .is_ok()
            );
            if cold_root.is_none() {
                let review_store = root.join("campaign-reviewed-materials.sqlite3");
                let withheld_store = root.join("synthetic-withheld-materials.sqlite3");
                std::fs::rename(&review_store, &withheld_store).unwrap();
                assert!(
                    packet_reviews
                        .review(
                            root,
                            campaign_id,
                            assessment_id,
                            &adopted.selection,
                            &members
                        )
                        .is_err()
                );
                assert!(
                    crate::campaign_document_packet::check(root, &packet.operation)
                        .unwrap()
                        .is_some()
                );
                std::fs::rename(&withheld_store, &review_store).unwrap();
                assert!(
                    packet_reviews
                        .review(
                            root,
                            campaign_id,
                            assessment_id,
                            &adopted.selection,
                            &members
                        )
                        .is_ok()
                );
                // Simulate a process that admitted an import and disappeared before the outcome.
                let mut uncertain_request = request.clone();
                uncertain_request.language = "de".into();
                let uncertain = reviews.review(root, uncertain_request).unwrap();
                let db =
                    rusqlite::Connection::open(root.join("campaign-reviewed-materials.sqlite3"))
                        .unwrap();
                assert_eq!(
                    db.execute(
                        "UPDATE material_reviews SET save_attempted=1 WHERE operation=?",
                        [uncertain.operation.operation_id.to_string()]
                    )
                    .unwrap(),
                    1
                );
                drop(db);
                let restarted = Reviews::default();
                assert!(matches!(
                    restarted.present(root, &uncertain.operation).unwrap().state,
                    crate::campaign_materials::State::SavePending
                ));
                assert!(
                    restarted
                        .check(root, &uncertain.operation)
                        .unwrap()
                        .is_none()
                );
                assert!(restarted.save(root, &uncertain.operation).is_err());
                let mut cv_request = request.clone();
                cv_request.kind = Kind::Cv;
                cv_request.narrative = None;
                let cv_review = reviews.review(root, cv_request).unwrap();
                let cv_variant = reviews.save(root, &cv_review.operation).unwrap();
                assert_eq!(cv_variant.filename, "CV variant.docx");
                assert_ne!(cv_variant.file_version_id, members[0].file_version_id);
                assert_ne!(cv_variant.content_digest, members[0].content_digest);
                let mut stale_request = request.clone();
                let exact_id = Uuid::new_v4();
                stale_request.operation_id = Some(exact_id);
                stale_request.language = "fr".into();
                let stale = reviews.review(root, stale_request.clone()).unwrap();
                assert_eq!(stale.operation.operation_id, exact_id);
                let fresh = Reviews::default();
                let recovered = fresh.review(root, stale_request.clone()).unwrap();
                assert_eq!(recovered.operation, stale.operation);
                // This was an exact replay, so it cannot grant Save even while the facts still match.
                assert!(fresh.save(root, &stale.operation).is_err());
                let mut collision = stale_request.clone();
                collision.language = "it".into();
                assert!(fresh.review(root, collision).is_err());
                let changed = normalize(ConfirmationInput {
                    request_id: Uuid::new_v4().to_string(),
                    fact_id: Some(fact.id.clone()),
                    expected_revision: Some(fact.revision.clone()),
                    kind: "employment".into(),
                    contribution: "A later confirmed contribution.".into(),
                    source: "Synthetic personal notes".into(),
                })
                .unwrap();
                assert!(matches!(
                    ProfileFactStore::new(root).confirm(changed).unwrap(),
                    ConfirmationResult::Committed { .. }
                ));
                assert!(reviews.save(root, &stale.operation).is_err());
                assert!(reviews.check(root, &stale.operation).unwrap().is_none());
                assert!(fresh.present(root, &stale.operation).is_err());
                let materials_path = root.join("campaign-reviewed-materials.sqlite3");
                let snapshot = std::fs::read(&materials_path).unwrap();
                let replay = fresh.review(root, stale_request).unwrap();
                assert_eq!(replay.operation, stale.operation);
                assert_eq!(replay.draft, stale.draft);
                assert_eq!(std::fs::read(&materials_path).unwrap(), snapshot);
                assert!(
                    packet_reviews
                        .review(
                            root,
                            campaign_id,
                            assessment_id,
                            &adopted.selection,
                            &members
                        )
                        .is_err()
                );
                assert!(
                    crate::campaign_document_packet::check(root, &packet.operation)
                        .unwrap()
                        .is_some()
                );
            }
            if let Some(output) = std::env::var_os("KAREERO_RETAINED_CV_SAVE_WITNESS") {
                assert!(cold_root.is_some());
                assert_eq!(title, "Bakery role");
                save_synthetic_retained_cvs(root, goal, &reviews, &request, Path::new(&output));
            }
            if let Ok(id) = std::env::var("KAREERO_MATERIALS_LOST_REVIEW") {
                // Only the ID allocated before the request survives the simulated lost reply.
                let mut unacknowledged = request;
                unacknowledged.operation_id = Some(id.parse().unwrap());
                reviews.review(root, unacknowledged).unwrap();
            }
            if let Some(output) = std::env::var_os("KAREERO_SYNTHETIC_MATERIALS_OUTPUT") {
                let name = if title == "Bakery role" {
                    "bakery.docx"
                } else {
                    "warehouse.docx"
                };
                std::fs::write(Path::new(&output).join(name), &bytes[1].bytes).unwrap();
            }
        }
    });
}

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RetainedCvWitness {
    specimen: String,
    goal: Uuid,
    operation: crate::campaign_materials::Operation,
    file_version_id: String,
    filename: String,
    format: String,
    byte_count: u32,
    sha256: String,
    paragraphs: Vec<String>,
}

fn write_retained_cv_evidence(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

fn save_synthetic_retained_cvs(
    root: &Path,
    goal: Uuid,
    reviews: &crate::campaign_materials::Reviews,
    letter: &crate::campaign_materials::Request,
    witness_path: &Path,
) {
    use crate::{
        campaign_materials::{FactChoice, Kind},
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
    };

    let mut flowing = vec!["Stock practice".to_owned()];
    flowing.extend((1..=26).map(|batch| format!("I prepared and checked stock batch {batch:02}.")));
    flowing.extend([
        "I logged the last batch for the morning shift.".into(),
        "I checked the first crate for the afternoon shift.".into(),
        "I marked the crates ready for the next shift.".into(),
        "I reconciled the final stock count with the handover notes.".into(),
    ]);
    let short = |stock| {
        vec![
            "Stock practice".into(),
            format!("I organized l’atelier — café & {stock}."),
            "I checked the stock before handover.".into(),
        ]
    };
    let mut witnesses = Vec::new();
    for (specimen, paragraphs) in [
        ("short", short("stock")),
        ("flowing", flowing),
        ("replacement", short("supplies")),
    ] {
        let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
            .confirm(
                normalize(ConfirmationInput {
                    request_id: Uuid::new_v4().to_string(),
                    fact_id: None,
                    expected_revision: None,
                    kind: "employment".into(),
                    contribution: paragraphs.join("\n"),
                    source: "Synthetic stock practice".into(),
                })
                .unwrap(),
            )
            .unwrap()
        else {
            panic!("synthetic CV fact was not confirmed");
        };
        let mut request = letter.clone();
        request.kind = Kind::Cv;
        request.narrative = None;
        request.facts = vec![FactChoice {
            id: current_fact.id,
            revision: current_fact.revision,
            wording: current_fact.contribution,
        }];
        let review = reviews.review(root, request).unwrap();
        assert!(reviews.check(root, &review.operation).unwrap().is_none());
        let saved = reviews.save(root, &review.operation).unwrap();
        assert_eq!(saved.filename, "CV variant.docx");
        assert_eq!(saved.format, "docx");
        assert_eq!(saved.content_digest, review.content_digest);
        witnesses.push(RetainedCvWitness {
            specimen: specimen.into(),
            goal,
            operation: review.operation,
            file_version_id: saved.file_version_id,
            filename: saved.filename,
            format: saved.format,
            byte_count: saved.byte_length,
            sha256: saved.content_digest,
            paragraphs: review
                .draft
                .paragraphs
                .into_iter()
                .map(|p| p.text)
                .collect(),
        });
    }
    assert_ne!(witnesses[0].file_version_id, witnesses[2].file_version_id);
    assert_ne!(witnesses[0].sha256, witnesses[2].sha256);
    write_retained_cv_evidence(witness_path, &serde_json::to_vec(&witnesses).unwrap());
}

#[test]
fn reopen_synthetic_retained_cv_by_saved_version() {
    use crate::{
        campaign_materials::{Kind, Origin, Reviews},
        career_documents::{DocumentMember, DocumentOrigin, DocumentStore},
    };
    let Some(root) = std::env::var_os("KAREERO_RETAINED_CV_READ_ROOT") else {
        return;
    };
    let root = Path::new(&root);
    let output = std::env::var_os("KAREERO_RETAINED_CV_READ_OUTPUT").unwrap();
    let output = Path::new(&output);
    let requested = std::env::var("KAREERO_RETAINED_CV_READ_SPECIMEN").unwrap();
    assert!(matches!(
        requested.as_str(),
        "short" | "flowing" | "replacement"
    ));
    let witness_path = std::env::var_os("KAREERO_RETAINED_CV_SAVE_WITNESS").unwrap();
    let witnesses: Vec<RetainedCvWitness> =
        serde_json::from_slice(&std::fs::read(witness_path).unwrap()).unwrap();
    let witness = witnesses
        .iter()
        .find(|row| row.specimen == requested)
        .unwrap();
    assert_eq!(
        witness.goal,
        std::env::var("KAREERO_MATERIALS_PREP_GOAL")
            .unwrap()
            .parse::<Uuid>()
            .unwrap()
    );
    let saved = Reviews::default()
        .check(root, &witness.operation)
        .unwrap()
        .unwrap();
    assert_eq!(saved.file_version_id, witness.file_version_id);
    assert_eq!(saved.filename, witness.filename);
    assert_eq!(saved.format, witness.format);
    assert_eq!(saved.content_digest, witness.sha256);
    assert_eq!(saved.byte_length, witness.byte_count);
    let history = Reviews::default()
        .list_goal(
            root,
            witness.goal,
            None,
            Some(witness.operation.operation_id),
        )
        .unwrap();
    assert_eq!(history.reviews.len(), 1);
    assert_eq!(history.reviews[0].operation, witness.operation);
    let Origin::Generated { review } =
        crate::campaign_materials::document_origin(root, &witness.file_version_id, &witness.sha256)
            .unwrap()
    else {
        panic!("saved CV is missing its native review");
    };
    assert_eq!(review.operation, witness.operation);
    assert_eq!(review.draft.request.kind, Kind::Cv);
    assert_eq!(review.content_digest, witness.sha256);
    assert_eq!(
        review
            .draft
            .paragraphs
            .iter()
            .map(|p| &p.text)
            .collect::<Vec<_>>(),
        witness.paragraphs.iter().collect::<Vec<_>>()
    );
    let members = DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: witness.file_version_id.clone(),
            filename: witness.filename.clone(),
            content_digest: witness.sha256.clone(),
        }])
        .unwrap();
    assert_eq!(
        members[0].origin,
        DocumentOrigin::Generated {
            review_operation: witness.operation.operation_id.to_string(),
            review_digest: witness.operation.review_digest.clone(),
        }
    );
    assert_eq!(members[0].bytes.len(), witness.byte_count as usize);
    write_retained_cv_evidence(&output.join("CV variant.docx"), &members[0].bytes);
    write_retained_cv_evidence(
        &output.join("cold-read.json"),
        &serde_json::to_vec(witness).unwrap(),
    );
}

#[test]
fn same_name_retained_cvs_survive_the_writer_exit() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let goal = Uuid::new_v4().to_string();
    let witness = root.join("save.json");
    let executable = std::env::current_exe().unwrap();
    let writer = std::process::Command::new(&executable)
        .args([
            "--exact",
            "campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations",
        ])
        .env("KAREERO_MATERIALS_PREP_ROOT", root)
        .env("KAREERO_MATERIALS_PREP_GOAL", &goal)
        .env("KAREERO_RETAINED_CV_SAVE_WITNESS", &witness)
        .env_remove("KAREERO_MATERIALS_LOST_REVIEW")
        .env_remove("KAREERO_SYNTHETIC_MATERIALS_OUTPUT")
        .output()
        .unwrap();
    assert!(
        writer.status.success() && String::from_utf8_lossy(&writer.stdout).contains("1 passed"),
        "synthetic CV writer failed: {}",
        String::from_utf8_lossy(&writer.stderr)
    );
    let mut readbacks = Vec::new();
    for (attempt, specimen) in [
        ("short-first", "short"),
        ("flowing-first", "flowing"),
        ("replacement-first", "replacement"),
        ("short-retry", "short"),
    ] {
        let output = root.join(attempt);
        std::fs::create_dir(&output).unwrap();
        let reader = std::process::Command::new(&executable)
            .args([
                "--exact",
                "campaign::tests::reopen_synthetic_retained_cv_by_saved_version",
            ])
            .env("KAREERO_RETAINED_CV_READ_ROOT", root)
            .env("KAREERO_RETAINED_CV_READ_OUTPUT", &output)
            .env("KAREERO_RETAINED_CV_READ_SPECIMEN", specimen)
            .env("KAREERO_MATERIALS_PREP_GOAL", &goal)
            .env("KAREERO_RETAINED_CV_SAVE_WITNESS", &witness)
            .output()
            .unwrap();
        assert!(
            reader.status.success() && String::from_utf8_lossy(&reader.stdout).contains("1 passed"),
            "synthetic CV reader failed for {specimen}: {}",
            String::from_utf8_lossy(&reader.stderr)
        );
        let receipt: RetainedCvWitness =
            serde_json::from_slice(&std::fs::read(output.join("cold-read.json")).unwrap()).unwrap();
        assert_eq!(receipt.specimen, specimen);
        let bytes = std::fs::read(output.join("CV variant.docx")).unwrap();
        readbacks.push((receipt, bytes));
    }
    assert_eq!(readbacks[1].0.paragraphs.len(), 32);
    assert_eq!(readbacks[0], readbacks[3]);
    assert_ne!(
        readbacks[0].0.file_version_id,
        readbacks[2].0.file_version_id
    );
    assert_ne!(readbacks[0].1, readbacks[2].1);
}

#[test]
fn generated_material_is_found_after_the_writer_process_exits() {
    let fixture = tempfile::tempdir().unwrap();
    let goal = Uuid::new_v4();
    let lost = Uuid::new_v4();
    let executable = std::env::current_exe().unwrap();
    let writer=std::process::Command::new(&executable)
        .args(["--exact","campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations","--nocapture"])
        .env("KAREERO_MATERIALS_PREP_ROOT",fixture.path())
        .env("KAREERO_MATERIALS_PREP_GOAL",goal.to_string())
        .env("KAREERO_MATERIALS_LOST_REVIEW",lost.to_string())
        .output().unwrap();
    assert!(
        writer.status.success(),
        "writer failed: {}",
        String::from_utf8_lossy(&writer.stderr)
    );
    assert!(String::from_utf8_lossy(&writer.stdout).contains("1 passed"));
    // Neither campaign eligibility nor the profile facts are available to the cold reader.
    for leaf in ["campaigns.sqlite3", "career-profile.sqlite3"] {
        std::fs::rename(
            fixture.path().join(leaf),
            fixture.path().join(format!("{leaf}.withheld")),
        )
        .unwrap();
    }
    let reader = std::process::Command::new(executable)
        .args([
            "--exact",
            "campaign_materials::tests::cold_goal_reader_child",
            "--nocapture",
        ])
        .env("KAREERO_MATERIALS_READ_ROOT", fixture.path())
        .env("KAREERO_MATERIALS_READ_GOAL", goal.to_string())
        .env("KAREERO_MATERIALS_LOST_REVIEW", lost.to_string())
        .output()
        .unwrap();
    assert!(
        reader.status.success(),
        "reader failed: {}",
        String::from_utf8_lossy(&reader.stderr)
    );
    assert!(String::from_utf8_lossy(&reader.stdout).contains("1 passed"));
}

#[test]
fn current_draft_candidate_requires_the_existing_adopted_selection_and_publication() {
    use crate::{
        campaign_document_packet::Scope, profile_fact_store::ProfileFactStore,
        profile_facts::ConfirmationInput, vacancy_assessment::matching::ObservationVersion,
    };
    tauri::async_runtime::block_on(async {
        for route in ["campaign", "assessment-only", "panta"] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = Uuid::new_v4();
            GoalStore::new(root)
                .create_goal(crate::goals::CreateGoalInput {
                    id: goal.to_string(),
                    title: "Synthetic warehouse goal".into(),
                    aim: None,
                })
                .unwrap();
            ProfileFactStore::new(root)
                .confirm(ConfirmationInput {
                    request_id: Uuid::new_v4().to_string(),
                    fact_id: None,
                    expected_revision: None,
                    kind: "employment".into(),
                    contribution: "Checked stock.".into(),
                    source: "Synthetic note".into(),
                })
                .unwrap();
            let adopted = match route {
                "campaign" => draft_order_fixture::current_campaign(root, goal, "42").await,
                "assessment-only" => draft_order_fixture::assessment_only(root, goal, "42").await,
                _ => draft_order_fixture::retained_panta(root, goal).await,
            };
            let publication =
                with_draft_evidence(root, adopted.scope, adopted.assessment, |evidence| {
                    Ok(ObservationVersion::from(&evidence.observation))
                })
                .unwrap();
            let mut input = json!({"version":1,"goalId":goal,"assessmentId":adopted.assessment,
                "draftSource":{"selection":adopted.selection,"publication":publication}});
            match adopted.scope {
                Scope::Campaign(id) => {
                    input["action"] = json!("get");
                    input["campaignId"] = json!(id);
                }
                Scope::Panta { context, .. } => {
                    input["action"] = json!("get_panta");
                    input["contextId"] = json!(context);
                }
            }
            let candidate = |value: Value| {
                packet_picker::execute(root, serde_json::from_value(value).unwrap(), now())
            };
            let snapshot = || {
                let mut entries: Vec<_> = fs::read_dir(root)
                    .unwrap()
                    .map(|entry| entry.unwrap().path())
                    .filter(|path| path.is_file())
                    .map(|path| (path.clone(), fs::read(path).unwrap()))
                    .collect();
                entries.sort();
                entries
            };
            let before = snapshot();
            let confirmed = candidate(input.clone()).expect("existing exact current candidate");
            assert_eq!(confirmed["status"], "candidate");
            assert_eq!(confirmed["officialIdentity"], json!(publication.identity));
            if route == "panta" {
                assert_eq!(confirmed["selection"], json!(adopted.selection));
            }
            for field in ["revision", "vacancyId"] {
                let mut changed = input.clone();
                changed["draftSource"]["selection"][field] = json!("f".repeat(64));
                assert!(candidate(changed).is_err());
            }
            let mut changed = input.clone();
            changed["draftSource"]["publication"]["verificationId"] = json!(Uuid::new_v4());
            assert!(candidate(changed).is_err());
            assert!(
                snapshot() == before,
                "current candidate inspection must not change any store"
            );
            let original = root.join("goal-vacancies.sqlite3");
            let unavailable = root.join("retained-vacancies.sqlite3");
            fs::rename(&original, &unavailable).unwrap();
            let before = snapshot();
            assert!(
                candidate(input).is_err(),
                "missing adopted vacancy must be refused"
            );
            assert!(
                !original.exists() && snapshot() == before,
                "strict candidate read must not initialize a replacement"
            );
        }
    });
}
