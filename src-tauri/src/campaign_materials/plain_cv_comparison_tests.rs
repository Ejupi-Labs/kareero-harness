use super::{FactChoice, Kind, NarrativeChoice, Origin, Provenance, Request, Reviews};
use crate::{
    campaign::draft_order_fixture,
    campaign_document_packet::Scope,
    career_documents::{self, DocumentMember, DocumentOrigin, DocumentStore},
    goal_store::GoalStore,
    goals::CreateGoalInput,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult},
};
use serde_json::json;
use std::{env, fs, path::PathBuf};
use uuid::Uuid;

mod contact_details_form;
mod graphical;
mod saved_word_files;

const TITLE: &str = "Bakery role";
const NARRATIVE: &str = "Léa D’Avila\nGenève · lea.davila@example.invalid";
const STARTER_FACTS: [&str; 2] = [
    "Stock practice\nI organized l’atelier — café & stock.",
    "Shift handover\nI checked the first crate for the afternoon shift.",
];

#[test]
fn short_plain_cv_retains_seven_ordered_paragraphs() {
    tauri::async_runtime::block_on(verify_retained_plain_cv(
        "short",
        STARTER_FACTS.map(str::to_owned).to_vec(),
        7,
    ));
}

#[test]
fn long_plain_cv_retains_fifty_nine_ordered_paragraphs() {
    tauri::async_runtime::block_on(verify_retained_plain_cv("long", long_contributions(32), 59));
}

fn long_contributions(fillers: u8) -> Vec<String> {
    let mut contributions = STARTER_FACTS.map(str::to_owned).to_vec();
    contributions.extend((1..=fillers).step_by(8).map(|start| {
        (start..start + 8)
            .map(|number| format!("I checked crate {number:02}."))
            .collect::<Vec<_>>()
            .join("\n")
    }));
    let final_handover = std::iter::once("Final handover".to_owned())
        .chain((1..=19).map(|number| format!("I logged crate {number:02}.")))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(final_handover.chars().count(), 375);
    contributions.push(final_handover);
    contributions
}

async fn verify_retained_plain_cv(case: &str, contributions: Vec<String>, paragraph_count: usize) {
    let temporary = tempfile::tempdir().unwrap();
    let output = env::var_os("KAREERO_PLAIN_CV_COMPARISON_OUTPUT").map_or_else(
        || temporary.path().join(case),
        |path| PathBuf::from(path).join(case),
    );
    prepare_plain_cv(&output, case, contributions, paragraph_count).await;
}

async fn prepare_plain_cv(
    output: &std::path::Path,
    case: &str,
    contributions: Vec<String>,
    paragraph_count: usize,
) -> super::Review {
    fs::create_dir(output).unwrap();
    let root = output.join("profile");
    fs::create_dir(&root).unwrap();
    let goal = Uuid::new_v4();
    GoalStore::new(&root)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic bakery goal".into(),
            aim: None,
        })
        .expect("create synthetic goal");
    let adoption = draft_order_fixture::assessment_only_for_title(&root, goal, "42", TITLE).await;
    let Scope::Campaign(campaign_id) = adoption.scope else {
        panic!("expected an adopted Campaign source");
    };

    let documents = DocumentStore::new(&root);
    let original = career_documents::inspect("Narrative.txt", NARRATIVE.as_bytes().to_vec())
        .expect("inspect original narrative");
    let narrative = documents
        .import(
            &original,
            &original.metadata().token,
            &original.metadata().content_digest,
            "narrative",
            None,
            &Uuid::new_v4().to_string(),
        )
        .expect("retain exact narrative");
    assert_eq!(narrative.interpretation, "narrative");
    assert_eq!(narrative.format, "text");
    assert_eq!(
        documents
            .read_narrative_source(&narrative.file_version_id, &narrative.content_digest)
            .expect("read exact retained narrative"),
        NARRATIVE
    );

    let profile = ProfileFactStore::new(&root);
    // Store confirmations in the opposite order to the explicit selection.
    let mut confirmed = Vec::new();
    for contribution in contributions.iter().rev() {
        let ConfirmationResult::Committed {
            receipt,
            current_fact,
        } = profile
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: contribution.clone(),
                source: "Synthetic bakery work log".into(),
            })
            .expect("confirm exact contribution")
        else {
            panic!("expected a committed fact confirmation");
        };
        assert_eq!(&current_fact.contribution, contribution);
        assert_eq!(receipt.fact_id, current_fact.id);
        assert_eq!(receipt.result_revision, current_fact.revision);
        confirmed.push((receipt, current_fact));
    }
    confirmed.reverse();
    let (confirmations, facts): (Vec<_>, Vec<_>) = confirmed.into_iter().unzip();
    let request = Request {
        operation_id: Some(Uuid::new_v4()),
        campaign_id: Some(campaign_id),
        panta_context_id: None,
        assessment_id: adoption.assessment,
        selection: adoption.selection,
        kind: Kind::Cv,
        language: "en".into(),
        facts: facts
            .iter()
            .map(|fact| FactChoice {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
                wording: fact.contribution.clone(),
            })
            .collect(),
        narrative: Some(NarrativeChoice {
            file_version_id: narrative.file_version_id.clone(),
            content_digest: narrative.content_digest.clone(),
            excerpt: NARRATIVE.into(),
        }),
    };

    let reviews = Reviews::default();
    let review = reviews
        .review(&root, request.clone())
        .expect("materialize, write and retain the Plain CV review");
    assert_eq!(review.draft.request, request);
    assert_eq!(review.draft.source.listing_title, TITLE);
    assert_eq!(review.draft.source.goal_id, goal.to_string());
    assert_eq!(review.draft.source.vacancy_id, request.selection.vacancy_id);
    assert_eq!(review.draft.facts, facts);
    assert_eq!(review.draft.paragraphs.len(), paragraph_count);
    let mut expected = vec![(TITLE, Provenance::Opportunity)];
    let narrative_origin = Provenance::Narrative {
        file_version_id: narrative.file_version_id.clone(),
        content_digest: narrative.content_digest.clone(),
    };
    expected.extend(
        NARRATIVE
            .lines()
            .map(|line| (line, narrative_origin.clone())),
    );
    for fact in &facts {
        let fact_origin = Provenance::Fact {
            id: fact.id.clone(),
            revision: fact.revision.clone(),
        };
        expected.extend(
            fact.contribution
                .lines()
                .map(|line| (line, fact_origin.clone())),
        );
    }
    assert_eq!(
        review
            .draft
            .paragraphs
            .iter()
            .map(|paragraph| (paragraph.text.as_str(), &paragraph.provenance))
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(|(line, provenance)| (*line, provenance))
            .collect::<Vec<_>>()
    );
    assert!(reviews.check(&root, &review.operation).unwrap().is_none());

    let saved = reviews
        .save(&root, &review.operation)
        .expect("save the reviewed Plain CV");
    assert_eq!(saved.filename, "CV variant.docx");
    assert_eq!(saved.format, "docx");
    assert_eq!(saved.interpretation, "document");
    assert_eq!(saved.content_digest, review.content_digest);
    assert_eq!(
        Reviews::default().check(&root, &review.operation).unwrap(),
        Some(saved.clone())
    );
    let Origin::Generated { review: restored } =
        super::document_origin(&root, &saved.file_version_id, &saved.content_digest)
            .expect("reopen the exact Generated origin")
    else {
        panic!("the saved Plain CV did not retain its Generated review");
    };
    assert_eq!(restored.operation, review.operation);
    assert_eq!(restored.draft, review.draft);
    let retained = documents
        .read_verified_members(&[DocumentMember {
            file_version_id: saved.file_version_id.clone(),
            filename: saved.filename.clone(),
            content_digest: saved.content_digest.clone(),
        }])
        .expect("read exact retained Plain DOCX bytes");
    let [retained] = retained.as_slice() else {
        panic!("expected exactly one retained document");
    };
    assert_eq!(
        retained.origin,
        DocumentOrigin::Generated {
            review_operation: review.operation.operation_id.to_string(),
            review_digest: review.operation.review_digest.clone(),
        }
    );
    assert_eq!(retained.bytes.len(), saved.byte_length as usize);
    assert_eq!(
        retained.bytes,
        super::lookup(&root, &review.operation)
            .unwrap()
            .unwrap()
            .bytes
    );

    fs::write(output.join("CV variant.docx"), &retained.bytes).unwrap();
    fs::write(
        output.join("receipt.json"),
        serde_json::to_vec_pretty(&json!({
            "case": case,
            "nativeTestPid": std::process::id(),
            "goalId": goal,
            "review": restored,
            "document": saved,
            "providedNarrative": narrative,
            "factConfirmations": confirmations,
        }))
        .unwrap(),
    )
    .unwrap();
    *restored
}
