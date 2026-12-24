//! Prepare two independently verified Campaign packets for an enrolled fixture.
use super::*;
use crate::{
    campaign_document_packet::{Reviews, State},
    goal_agent::CampaignMailPacket,
    vacancy_assessment::Selection,
};
use provider_connections::greenhouse::VerifyOutcome;
use verify::{
    RouteOutcome, RouteRequest,
    public_openings::employer_search_tests::{board_mail_job, saved_employer_page},
};

const BOARD: &str = "https://boards.greenhouse.io/synthetic/jobs/";
const MAILBOX: &str = "hiring@example.invalid";

/// Save two actual reviewed PDF-and-Word packets in the supplied account and
/// goal. The loopback fixture supplies the two external posting responses.
pub(crate) fn review_employer_packets(
    root: &Path,
    goal: Uuid,
    postings: [(u32, &str); 2],
    publisher: &str,
    title: &str,
    observed_at: i64,
) -> [CampaignMailPacket; 2] {
    // This is the existing loopback receiver's allowlist. Reject inputs it
    // cannot serve before starting a receiver that would wait for a request.
    assert!(postings.iter().all(|(id, _)| (42..=83).contains(id)));
    assert_ne!(postings[0].0, postings[1].0);
    assert_ne!(postings[0].1, postings[1].1);
    let active_goal = GoalStore::new(root)
        .get_existing_goal(&goal.to_string())
        .unwrap();
    let campaign_id = Uuid::new_v4();
    let mut plan = review_input(
        goal,
        campaign_id,
        title,
        "boards.greenhouse.io",
        observed_at,
    );
    plan.source_policy = Some(SourcePolicy::OfficialBoardsV1);
    plan.matching = Some(report_hours_matching());
    // Keep this plan eligible past the independent one-day posting expiry.
    plan.expires_at = observed_at.checked_add(7 * 86_400).unwrap();
    authorize_plan(root, plan, observed_at);

    // Provider fixture configuration is disposable and does not occupy a
    // provider or mailbox store in the original application profile.
    let receiver_root = tempfile::tempdir().unwrap();
    let assessed = tauri::async_runtime::block_on(async {
        let attempt = run_goal_campaign(
            root,
            goal,
            GoalRun {
                version: 1,
                request_id: Uuid::new_v4(),
                campaign_id,
                expected_revision: 1,
                expected_due: observed_at,
            },
            || observed_at,
            accept,
            |_| async {
                completed(
                    postings
                        .iter()
                        .map(|(id, _)| Lead {
                            source_url: format!("{BOARD}{id}"),
                            title: title.into(),
                        })
                        .collect(),
                )
            },
        )
        .await
        .unwrap();
        assert_eq!(attempt["status"], "completed");
        let mut assessed = Vec::with_capacity(postings.len());
        for (id, page) in postings {
            let source_url = format!("{BOARD}{id}");
            let request = stored(
                &json!({
                    "version": 1,
                    "campaignId": campaign_id,
                    "operationId": attempt["operationId"],
                    "sourceUrl": source_url,
                    "allowedHosts": ["boards.greenhouse.io", "boards-api.greenhouse.io"],
                })
                .to_string(),
            )
            .unwrap();
            let (receiver, received) =
                board_mail_job(receiver_root.path(), id, page, publisher, title);
            let verified = verify::execute(root, request, || observed_at, |request| async move {
                let RouteRequest::Greenhouse(request) = request else {
                    panic!("the packet fixture requires the official board adapter");
                };
                let (outcome, company_page) = receiver.verify_posting_with_page(request).await;
                assert!(matches!((&outcome, &company_page),
                    (VerifyOutcome::Verified(posting), Some(link)) if link.company_url_for(posting) == Some(page)));
                RouteOutcome::GreenhouseWithPage(outcome, company_page.map(Box::new))
            }).await.unwrap();
            received.join().unwrap();
            assert_eq!(verified["status"], "verified");
            let verification_id: Uuid =
                serde_json::from_value(verified["verificationId"].clone()).unwrap();
            assert_eq!(
                saved_employer_page(root, campaign_id, verification_id).as_deref(),
                Some(page)
            );
            let assessment_id = Uuid::new_v4();
            let assess = stored(
                &json!({
                    "version": 1,
                    "requestId": assessment_id,
                    "campaignId": campaign_id,
                    "expectedRevision": 1,
                    "operationId": attempt["operationId"],
                    "verificationId": verification_id,
                })
                .to_string(),
            )
            .unwrap();
            assert_eq!(
                matching::assess(root, assess, observed_at).unwrap()["assessment"]["status"],
                "eligible"
            );
            with_eligible_vacancy(
                root,
                campaign_id,
                assessment_id,
                |eligibility, observation| {
                    assert_eq!(eligibility.goal_id, goal);
                    assert_eq!(observation.verification_id, verification_id);
                    assert_eq!(observation.observed_at, observed_at);
                    assert_eq!(observation.source_url, source_url);
                    assert_eq!(observation.title, title);
                    assert_eq!(observation.organization.as_deref(), Some(publisher));
                    assert_eq!(
                        observation
                            .application_email
                            .as_ref()
                            .map(|email| email.mailbox.as_str()),
                        Some(MAILBOX)
                    );
                    Ok(())
                },
            )
            .unwrap();
            assessed.push((id, assessment_id, verification_id));
        }
        assessed
    });

    let pick = |input: Value| {
        packet_picker::execute(root, stored(&input.to_string()).unwrap(), now()).unwrap()
    };
    let members = report_mail_members(root);
    let reviews = Reviews::default();
    let packets: Vec<_> = assessed.into_iter().map(|(id, assessment_id, verification_id)| {
        let selected = pick(json!({"version":1,"action":"get","goalId":goal,"campaignId":campaign_id,"assessmentId":assessment_id}));
        assert_eq!(selected["status"], "candidate");
        assert_eq!(selected["officialIdentity"], json!({"authority":"greenhouse","tenant":"synthetic","postingId": id.to_string()}));
        assert_eq!(selected["title"], title);
        assert_eq!(selected["organization"], publisher);
        let adopted = pick(json!({"version":1,"action":"adopt","goalId":goal,"campaignId":campaign_id,
            "assessmentId":assessment_id,"candidateDigest":selected["candidateDigest"]}));
        assert_eq!(adopted["status"], "adopted");
        assert_eq!(adopted["eligibility"]["observationRevision"]["verificationId"], json!(verification_id));
        let selection: Selection = serde_json::from_value(adopted["selection"].clone()).unwrap();
        let reviewed = reviews.review(root, campaign_id, assessment_id, &selection, &members).unwrap();
        assert_eq!(reviewed.state, State::Reviewed);
        assert_eq!(reviewed.members(), members.as_slice());
        let saved = reviews.save(root, &reviewed.operation).unwrap();
        assert!(saved.belongs_to(goal, campaign_id, assessment_id));
        assert_eq!(saved.members(), members.as_slice());
        CampaignMailPacket { campaign_id, assessment_id, operation: saved.operation }
    }).collect();
    let packets: [CampaignMailPacket; 2] = packets
        .try_into()
        .expect("two independently reviewed packets");
    assert_ne!(packets[0].assessment_id, packets[1].assessment_id);
    assert_ne!(packets[0].operation, packets[1].operation);
    assert_eq!(
        GoalStore::new(root)
            .get_existing_goal(&goal.to_string())
            .unwrap(),
        active_goal
    );
    packets
}
