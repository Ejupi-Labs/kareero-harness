use super::*;
use crate::{
    goal_store::GoalStore,
    goals::CreateGoalInput,
    manual_listings::{LinkListing, ListingStore, ReviewedListing},
    profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
};
use rusqlite::{Connection, params};

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn entered_version(dir: &Path) -> PacketVersion {
    let goal = GoalStore::new(dir)
        .create_goal(CreateGoalInput {
            id: id(),
            title: "Laboratory work".into(),
            aim: None,
        })
        .unwrap();
    let listings = ListingStore::new(dir);
    let listing = listings
        .save(ReviewedListing {
            listing_id: id(),
            title: "Research assistant".into(),
            employer: Some("Linden Lab".into()),
            excerpt: Some("Work on site in Lausanne.".into()),
            url: "https://jobs.example.invalid/roles/sample".into(),
        })
        .unwrap();
    let vacancy = format!("manual:{}", listing.listing_id);
    listings
        .link(LinkListing {
            listing,
            goal_id: goal.id.clone(),
        })
        .unwrap();
    let input = normalize(ConfirmationInput {
        request_id: id(),
        fact_id: None,
        expected_revision: None,
        kind: "project".into(),
        contribution: "I recorded water quality measurements.".into(),
        source: "Field notebook".into(),
    })
    .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } =
        ProfileFactStore::new(dir).confirm(input).unwrap()
    else {
        panic!("the contribution must be available before preparing a packet")
    };
    let choice = context(dir, scope(&goal.id, &vacancy))
        .unwrap()
        .postings
        .remove(0);
    let reviews = PacketReviews::default();
    let preview = reviews
        .preview(
            dir,
            PacketDraft {
                selection: choice.selection,
                base_version: 0,
                name: "A. Example".into(),
                contact: "applicant@example.invalid".into(),
                narrative: "I want to bring field measurements into a laboratory setting.".into(),
                narrative_approved: true,
                facts: vec![FactWording {
                    id: current_fact.id,
                    revision: current_fact.revision,
                    cv: current_fact.contribution.clone(),
                    letter: current_fact.contribution,
                    wording_approved: false,
                }],
            },
        )
        .unwrap();
    reviews.save(dir, preview.operation.unwrap()).unwrap()
}

#[test]
fn any_retained_manual_evidence_prevents_delivery_even_with_a_provider_label() {
    let home = tempfile::tempdir().unwrap();
    let saved = entered_version(home.path());
    let mut source = saved.reviewed.source;
    source.vacancy_id = id();
    source.provider = "Panta".into();
    source.reference_state = "saved".into();
    assert!(source.manual_observation.is_some());
    assert_eq!(
        require_delivery_evidence(&source).unwrap_err().code,
        "manual_listing_read_only"
    );
    source.manual_observation = None;
    source.reference_state = "entered".into();
    assert_eq!(
        require_delivery_evidence(&source).unwrap_err().code,
        "manual_listing_read_only"
    );
}

#[test]
fn an_entered_packet_reopens_from_its_own_facts_after_a_profile_edit() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let saved = entered_version(dir);
    let original = &saved.reviewed.facts[0];
    let change = normalize(ConfirmationInput {
        request_id: id(),
        fact_id: Some(original.id.clone()),
        expected_revision: Some(original.revision.clone()),
        kind: original.kind.clone(),
        contribution: "I recorded water quality and temperature.".into(),
        source: original.source.clone(),
    })
    .unwrap();
    assert!(matches!(
        ProfileFactStore::new(dir).confirm(change).unwrap(),
        ConfirmationResult::Committed { .. }
    ));
    assert_eq!(check(dir, &saved.operation).unwrap().as_ref(), Some(&saved));
    let context = context(
        dir,
        scope(&saved.operation.goal_id, &saved.operation.vacancy_id),
    )
    .unwrap();
    assert_eq!(context.history.len(), 1);
    assert_eq!(
        context.history[0].operation_id,
        saved.operation.operation_id
    );
    assert_ne!(context.facts[0].revision, original.revision);
}

#[test]
fn a_consistent_record_digest_cannot_substitute_unreviewed_manual_documents() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let original = entered_version(dir);
    let db = Connection::open(dir.join("application-packets.sqlite3")).unwrap();
    let changes: &[fn(&mut ReviewedPacket)] = &[
        |r| r.documents.letter[0].text = "A different employer".into(),
        |r| {
            r.documents.cv.pop().unwrap();
        },
        |r| r.draft.narrative_approved = false,
        |r| r.draft.facts[0].revision = id(),
        |r| r.facts[0].confirmed_at = "yesterday".into(),
        |r| r.facts.push(r.facts[0].clone()),
        |r| r.draft.selection.revision = "0".repeat(64),
        |r| r.draft.selection.goal_id = id(),
        |r| r.reviewed_at = "before review".into(),
        |r| {
            r.facts[0].contribution = "A different project.".into();
            r.draft.facts[0].wording_approved = false;
        },
    ];
    for change in changes {
        let mut changed = original.clone();
        change(&mut changed.reviewed);
        changed.operation.digest = evidence_digest(&changed.reviewed).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE packet_versions SET record=?1 WHERE operation=?2",
                params![
                    serde_json::to_string(&changed).unwrap(),
                    changed.operation.operation_id
                ],
            )
            .unwrap(),
            1
        );
        assert!(check(dir, &changed.operation).is_err());
        assert!(
            context(
                dir,
                scope(&changed.operation.goal_id, &changed.operation.vacancy_id)
            )
            .is_err()
        );
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM packet_versions", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
