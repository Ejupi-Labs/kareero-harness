use super::*;

const CORRECTION: &str = "Checked the dispatch copy before loading.";
const OTHER_FACT: &str = "Printed the original destination labels.";

fn fact_paragraphs(view: &DraftView) -> Vec<&str> {
    view.review
        .draft
        .paragraphs
        .iter()
        .filter(|paragraph| matches!(paragraph.provenance, Provenance::Fact { .. }))
        .map(|paragraph| paragraph.text.as_str())
        .collect()
}

fn reverse_order(root: &Path, view: &DraftView) -> DraftView {
    let order: Vec<_> = view.head.order.iter().rev().cloned().collect();
    let saved = settle(root, &stage(root, request(view, order.clone())).unwrap()).unwrap();
    let SaveOutcome::Committed { revision } = saved.outcome else {
        panic!("the reviewed draft order did not settle");
    };
    let current = reopen(root, view);
    assert_eq!(current.head, revision);
    assert_eq!(current.head.order, order);
    current
}

#[test]
fn reviewed_edited_word_and_letter_prepare_one_local_campaign_packet() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adopted = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let Scope::Campaign(campaign) = adopted.scope else {
            panic!("expected a Campaign posting");
        };
        let reviews = Reviews::default();
        let choices = vec![
            fact(root, &format!("{REPEATED}\n\n{REPEATED}")),
            fact(root, OTHER_FACT),
        ];
        let original = reviews
            .review(root, material(&adopted, Kind::Cv, choices.clone()))
            .unwrap();
        let letter = reviews
            .review(root, material(&adopted, Kind::Letter, choices))
            .unwrap();
        let letter = reviews.save(root, &letter.operation).unwrap();
        let original = selected(root, &original);
        assert_eq!(fact_paragraphs(&original), [REPEATED, REPEATED, OTHER_FACT]);
        let confirmed = append_authored_paragraph(root, &original, CORRECTION);
        assert_eq!(fact_paragraphs(&confirmed), [REPEATED, CORRECTION, OTHER_FACT]);
        let reordered = reverse_order(root, &confirmed);
        assert_eq!(fact_paragraphs(&reordered), [OTHER_FACT, REPEATED, CORRECTION]);
        assert!(reordered.review.draft.authored_wording.is_some());

        let file = export(&reordered);
        present_file(&reviews, root, file.clone()).unwrap();
        let word = save_file(&reviews, root, file).unwrap().document;
        let bytes = original_bytes(root, &word);
        assert_eq!(bytes, lookup_in_test(root, &reordered.head.operation).bytes);
        assert_docx_order(root, &reordered.review, &[OTHER_FACT, REPEATED, CORRECTION]);
        let members = [member(&word, packet::Role::Cv), member(&letter, packet::Role::CoverLetter)];

        let packets = packet::Reviews::default();
        let review = packets
            .review(root, campaign, adopted.assessment, &adopted.selection, &members)
            .expect("the exact edited Word version must be eligible for a local Campaign packet");
        assert_eq!(review.state, packet::State::Reviewed);
        assert_eq!(review.members(), members.as_slice());
        assert_eq!(json!(review)["binding"]["localPreparation"], "edited_cv");

        drop(packets);
        let reopened = packet::Reviews::default();
        assert!(reopened.save(root, &review.operation).is_err());
        let before = files(root);
        assert_eq!(reopened.present(root, &review.operation).unwrap(), review);
        assert_eq!(files(root), before);
        let saved = reopened.save(root, &review.operation).unwrap();
        assert_eq!(saved.state, packet::State::Saved);
        assert_eq!(saved.operation, review.operation);
        assert_eq!(saved.members(), members.as_slice());
        assert_eq!(json!(saved)["binding"], json!(review)["binding"]);
        assert_eq!(original_bytes(root, &word), bytes);
    });
}
