//! Verify the original publisher through both public sources and the held account.
use super::{Entries, FirstApplicantAuthority, MailVisit, Path, ShortlistRow, Unavailable, Uuid};
use crate::{
    applicant_enrollment_bootstrap::linux::company_shelf::follow::FollowReceipt,
    campaign,
    goal_store::GoalStore,
    goals::CreateGoalInput,
    saved_goal_entries::{DiscoveryMatch, ProposalEmployer},
};
use provider_connections::company_source;
use serde_json::json;

const TITLE: &str = "Synthetic bakery posting";
const PUBLISHER: &str = "Synthetic Bakery";
pub(super) const CUES: [&str; 2] = [
    "rail.example · Trade register: Synthetic 47",
    "rail.example · Trade register: Synthetic 83",
];

struct Publisher {
    page: &'static str,
    organization: &'static str,
    registration: &'static str,
    posting: u32,
}

const PUBLISHERS: [Publisher; 2] = [
    Publisher {
        page: "https://rail.example/teams/rail/jobs/baker",
        organization: "https://rail.example/teams/rail",
        registration: "Synthetic 47",
        posting: 42,
    },
    Publisher {
        page: "https://rail.example/teams/signal/jobs/baker",
        organization: "https://rail.example/teams/signal",
        registration: "Synthetic 83",
        posting: 43,
    },
];

impl Publisher {
    fn board(&self) -> String {
        format!(
            "https://boards.greenhouse.io/synthetic/jobs/{}",
            self.posting
        )
    }
}

pub(super) fn save_accepted_publication(root: &Path) -> (Uuid, [ShortlistRow; 2], Uuid) {
    let goal = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic bakery goal".into(),
            aim: Some("Part-time bakery work".into()),
        })
        .unwrap();
    let [selected, namesake] = campaign::review_employer_packets(
        root,
        goal,
        PUBLISHERS.map(|publisher| (publisher.posting, publisher.page)),
        PUBLISHER,
        TITLE,
        campaign::now() - 30,
    );
    let rows = [&selected, &namesake].map(|packet| ShortlistRow {
        campaign_id: packet.campaign_id,
        assessment_id: packet.assessment_id,
    });
    let accepted = crate::goal_agent::tests::settle_synthetic_campaign_packet(
        root,
        &goal.to_string(),
        selected,
    );
    (goal, rows, accepted)
}

/// Independent fixture expectation from the settled original History row.
pub(super) fn accepted_timestamp(profile: &Path, goal: Uuid, attempt: Uuid) -> String {
    use rusqlite::{Connection, OpenFlags};
    let db = Connection::open_with_flags(
        profile.join("goal-agent.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let raw: String = db
        .query_row(
            "SELECT state FROM sessions WHERE goal_id=?1",
            [goal.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let state: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let [app] = state["applications"].as_array().unwrap().as_slice() else {
        panic!("one settled native Campaign application");
    };
    assert_eq!(app["status"], "sent");
    assert_eq!(app["receipt"]["attemptId"], json!(attempt));
    app["receipt"]["settledAt"].as_str().unwrap().to_owned()
}

pub(super) fn wait_for_exclusion_clock(accepted_at: &str) {
    use std::time::{Duration, Instant};
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let accepted = OffsetDateTime::parse(accepted_at, &Rfc3339).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while OffsetDateTime::now_utc().unix_timestamp() <= accepted.unix_timestamp() {
        assert!(
            Instant::now() < deadline,
            "fixture exclusion clock did not advance"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn follow(
    profile: &Path,
    config: &Path,
    issuer: &FirstApplicantAuthority,
    goal: Uuid,
    selected: bool,
) -> FollowReceipt {
    let publisher = if selected {
        &PUBLISHERS[0]
    } else {
        &PUBLISHERS[1]
    };
    let organization = format!("{}#organization", publisher.organization);
    let graph = json!({
        "@context": "https://schema.org",
        "@graph": [{
            "@type": "Organization", "@id": organization, "name": PUBLISHER,
            "url": publisher.organization,
            "identifier": {"@type": "PropertyValue", "propertyID": "Trade register", "value": publisher.registration}
        }, {
            "@type": "WebPage", "url": publisher.page, "datePublished": "2026-03-01"
        }, {
            "@type": "JobPosting", "title": TITLE, "hiringOrganization": {"@id": organization},
            "mainEntityOfPage": publisher.page, "url": publisher.board()
        }]
    });
    let body = format!(
        r#"<html><head><script type="application/ld+json">{graph}</script></head><body><main><h1>{PUBLISHER}</h1><p>Open position.</p></main></body></html>"#
    );
    let source =
        company_source::observed_opening(body.as_bytes(), publisher.page, campaign::now()).unwrap();
    assert!(
        source.1.is_some(),
        "the official company page must prove its board link"
    );
    Entries::follow_company_for_interview_history(profile, config, issuer, goal, source, selected)
}

pub(super) fn verify(
    profile: &Path,
    config: &Path,
    goal: Uuid,
    rows: [ShortlistRow; 2],
    selected_excluded: bool,
) -> [ProposalEmployer; 2] {
    let [selected, namesake] = rows;
    let verification = |row, publisher: &Publisher| {
        let visit = MailVisit::open(profile, config, goal, row);
        visit
            .entries
            .with_application_history(
                &visit.caller,
                visit.child,
                &visit.authority,
                |_, posting| {
                    assert!(posting.version.source_url == publisher.board());
                    assert!(
                        posting.version.title == TITLE
                            && posting.version.organization.as_deref() == Some(PUBLISHER)
                    );
                    Ok(posting.binding.verification_id)
                },
            )
            .expect("the original History child owns the exact posting verification")
    };
    let verifications = [
        verification(selected, &PUBLISHERS[0]),
        verification(namesake, &PUBLISHERS[1]),
    ];
    assert_ne!(verifications[0], verifications[1]);

    let issuer = FirstApplicantAuthority::new(config.to_path_buf());
    let at = campaign::now();
    Entries::with_interview_employer_evidence(profile, &issuer, goal, |evidence, current| {
        current()?;
        let prove = |index: usize| -> Result<ProposalEmployer, Unavailable> {
            let other = 1 - index;
            let row = rows[index];
            let publisher = &PUBLISHERS[index];
            let board = publisher.board();
            let joined = campaign::with_reviewed_application(
                profile,
                goal,
                row.campaign_id,
                row.assessment_id,
                evidence,
                |review| {
                    assert!(review.employer(verifications[other], at).is_err());
                    let original = review.employer(verifications[index], at)?;
                    review.confirm_current(original, at)?;
                    Ok(original)
                },
            )
            .map_err(|_| Unavailable)?
            .map_err(|_: campaign::Error| Unavailable)?;
            assert!(
                evidence.proposal_employer(publisher.page, &board, TITLE, PUBLISHER, at)
                    == Some(joined)
            );
            assert!(
                evidence
                    .proposal_employer(PUBLISHERS[other].page, &board, TITLE, PUBLISHER, at)
                    .is_none()
            );
            assert!(
                evidence
                    .proposal_employer(
                        publisher.page,
                        &board,
                        TITLE,
                        "Namesake without a source",
                        at
                    )
                    .is_none()
            );
            let scope = if index == 0 && selected_excluded {
                DiscoveryMatch::Excluded(joined.company)
            } else {
                DiscoveryMatch::Clear(joined.company)
            };
            assert!(evidence.resolve(publisher.page, &board, TITLE, PUBLISHER, at) == scope);
            Ok(joined)
        };
        let original = [prove(0)?, prove(1)?];
        assert!(original[0].company != original[1].company);
        assert!(original[0].association != original[1].association);
        assert!(original[0].observation != original[1].observation);
        current()?;
        Ok(original)
    })
    .expect("the original owners prove both publishing companies and the exact decision coverage")
}

pub(super) fn assert_followed(joined: [ProposalEmployer; 2], follows: [FollowReceipt; 2]) {
    for (proof, follow) in joined.into_iter().zip(follows) {
        assert!(proof.company == follow.company);
        assert!(proof.association == follow.association);
        assert!(proof.observation == follow.observation);
    }
}
