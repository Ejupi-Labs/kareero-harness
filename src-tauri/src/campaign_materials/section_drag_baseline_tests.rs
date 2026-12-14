use super::*;
use crate::{
    campaign_materials::{NarrativeChoice, Provenance},
    career_documents::{DocumentMember, DocumentOrigin, DocumentStore, StoredDocument, inspect},
};

#[derive(Deserialize)]
struct Section {
    label: String,
    source: String,
    paragraphs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Baseline {
    title: String,
    narrative: Vec<String>,
    sections: Vec<Section>,
    earlier_letter_section: String,
    initial_order: Vec<String>,
}

fn confirm_section(root: &Path, section: &Section) -> FactChoice {
    let ConfirmationResult::Committed { current_fact, .. } = ProfileFactStore::new(root)
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "employment".into(),
            contribution: section.paragraphs.join("\n"),
            source: section.source.clone(),
        })
        .unwrap()
    else {
        panic!("section fixture requires a confirmed source");
    };
    FactChoice {
        id: current_fact.id,
        revision: current_fact.revision,
        wording: current_fact.contribution,
    }
}

fn generated_bytes(root: &Path, document: &StoredDocument, operation: &Operation) -> Vec<u8> {
    let mut members = DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: document.file_version_id.clone(),
            filename: document.filename.clone(),
            content_digest: document.content_digest.clone(),
        }])
        .unwrap();
    let member = members.pop().unwrap();
    assert_eq!(member.bytes.len(), document.byte_length as usize);
    assert_eq!(
        member.origin,
        DocumentOrigin::Generated {
            review_operation: operation.operation_id.to_string(),
            review_digest: operation.review_digest.clone(),
        }
    );
    member.bytes
}

#[test]
fn saved_campaign_and_retained_panta_fixtures_bind_each_section_narrative_and_generated_file() {
    let baseline: Baseline = serde_json::from_str(include_str!(
        "../../tests/fixtures/cv-section-drag/saved-sections.json"
    ))
    .unwrap();
    assert_eq!(
        baseline
            .sections
            .iter()
            .map(|section| &section.label)
            .collect::<Vec<_>>(),
        baseline.initial_order.iter().collect::<Vec<_>>()
    );
    let temporary = tempfile::tempdir().unwrap();
    let output =
        std::env::var_os("KAREERO_SECTION_DRAG_FIXTURE_OUTPUT").map(std::path::PathBuf::from);
    let destination = output.as_deref().unwrap_or_else(|| temporary.path());
    tauri::async_runtime::block_on(async {
        for route in ["campaign", "retained-panta"] {
            let capture = destination.join(route);
            fs::create_dir(&capture).unwrap();
            let root = capture.join("profile");
            fs::create_dir(&root).unwrap();
            let goal_id = goal(&root);
            let adoption = if route == "campaign" {
                draft_order_fixture::current_campaign(&root, goal_id, "42").await
            } else {
                draft_order_fixture::retained_panta(&root, goal_id).await
            };
            let facts: Vec<_> = baseline
                .sections
                .iter()
                .map(|section| confirm_section(&root, section))
                .collect();
            let excerpt = baseline.narrative.join("\n");
            let inspected = inspect("shift-notes.txt", excerpt.as_bytes().to_vec()).unwrap();
            let narrative = DocumentStore::new(&root)
                .import(
                    &inspected,
                    &inspected.metadata().token,
                    &inspected.metadata().content_digest,
                    "narrative",
                    None,
                    &Uuid::new_v4().to_string(),
                )
                .unwrap();
            let reviews = Reviews::default();
            let letter_section = baseline
                .sections
                .iter()
                .position(|section| section.label == baseline.earlier_letter_section)
                .unwrap();
            let letter = reviews
                .review(
                    &root,
                    material(&adoption, Kind::Letter, vec![facts[letter_section].clone()]),
                )
                .unwrap();
            let saved_letter = reviews.save(&root, &letter.operation).unwrap();
            let mut input = material(&adoption, Kind::Cv, facts.clone());
            input.narrative = Some(NarrativeChoice {
                file_version_id: narrative.file_version_id.clone(),
                content_digest: narrative.content_digest.clone(),
                excerpt,
            });
            let review = reviews.review(&root, input).unwrap();
            let draft = selected(&root, &review);
            let file = export(&draft);
            present_file(&reviews, &root, file.clone()).unwrap();
            let receipt = save_file(&reviews, &root, file.clone()).unwrap();
            let cold = reopen(&root, &draft);
            assert_eq!(draft.head, cold.head);
            assert_eq!(draft.binding, cold.binding);
            assert_eq!(cold.head.ordinal, 1);
            assert_eq!(cold.head.operation, review.operation);
            assert_eq!(
                check_file(&root, file).unwrap().document.as_ref(),
                Some(&receipt.document)
            );
            assert_ne!(
                receipt.document.file_version_id,
                saved_letter.file_version_id
            );
            assert_ne!(receipt.revision.operation_id, letter.operation.operation_id);
            let mut expected = vec![(baseline.title.clone(), Provenance::Opportunity)];
            for line in &baseline.narrative {
                expected.push((
                    line.clone(),
                    Provenance::Narrative {
                        file_version_id: narrative.file_version_id.clone(),
                        content_digest: narrative.content_digest.clone(),
                    },
                ));
            }
            for (position, (section, fact)) in baseline.sections.iter().zip(&facts).enumerate() {
                let current = &cold.head.order[position];
                assert_eq!((&current.id, &current.revision), (&fact.id, &fact.revision));
                assert_eq!(cold.review.draft.facts[position].source, section.source);
                for line in &section.paragraphs {
                    expected.push((
                        line.clone(),
                        Provenance::Fact {
                            id: fact.id.clone(),
                            revision: fact.revision.clone(),
                        },
                    ));
                }
            }
            assert_eq!(
                cold.review
                    .draft
                    .paragraphs
                    .iter()
                    .map(|p| (p.text.clone(), p.provenance.clone()))
                    .collect::<Vec<_>>(),
                expected
            );
            let cv_bytes = generated_bytes(&root, &receipt.document, &receipt.revision);
            let letter_bytes = generated_bytes(&root, &saved_letter, &letter.operation);
            if output.is_some() {
                save_fixture(&capture, "confirmed-facts.json", &facts);
                save_fixture(&capture, "narrative-file.json", &narrative);
                save_fixture(&capture, "original-cv-receipt.json", &receipt);
                save_fixture(&capture, "cold-draft.json", &cold);
                save_fixture(&capture, "saved-letter.json", &saved_letter);
                save_fixture(&capture, "letter-review.json", &letter);
                fs::write(capture.join("original-cv.docx"), cv_bytes).unwrap();
                fs::write(capture.join("saved-letter.docx"), letter_bytes).unwrap();
            }
        }
    });
}
