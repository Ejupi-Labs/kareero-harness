use super::*;
use sha2::{Digest, Sha256};

const CORRECTION: &str = "Checked the dispatch copy before loading.";
const OTHER_FACT: &str = "Printed the original destination labels.";
const LATER_CORRECTION: &str = "Checked the signed dispatch copy before loading.";
const COLD_ROOT: &str = "KAREERO_AUTHORED_CAMPAIGN_PACKET_TEST_ROOT";
const COLD_SELECTION: &str = "edited-campaign-packet-return.json";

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

pub(super) fn reference(
    packet: &packet::Receipt,
    goal: Uuid,
    campaign: Uuid,
    member: usize,
) -> Value {
    json!({
        "packet": packet,
        "memberIndex": member,
        "entry": { "goalId": goal, "campaignId": campaign, "vacancyId": packet.selection().vacancy_id }
    })
}

pub(super) fn contact_paths(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
    campaign: Uuid,
    local: &packet::Receipt,
    ordinary: &packet::Receipt,
) {
    let before = files(root);
    packet::with_scope(
        root,
        adoption.scope,
        adoption.assessment,
        |eligibility, observation| {
            let claim = |receipt: &packet::Receipt| {
                packet::verify_for_claim(
                    root,
                    campaign,
                    &receipt.operation,
                    eligibility,
                    observation,
                )
            };
            let delegate = |cv: &packet::Member| {
                packet::bind_delegated(
                    root,
                    campaign,
                    eligibility,
                    observation,
                    &adoption.selection,
                    cv,
                )
            };
            assert_eq!(claim(ordinary).unwrap().0, *ordinary);
            assert_eq!(delegate(&ordinary.members()[0]).unwrap().2.len(), 1);
            assert!(claim(local).is_err());
            assert!(delegate(&local.members()[0]).is_err());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(files(root), before);
}

// Re-seal the exact stored binding after removing only the local classification.
// The refusal must not depend on a caller supplying an old packet digest.
pub(super) fn retain_unmarked_packet(root: &Path, saved: &packet::Receipt) -> packet::Receipt {
    let db = Connection::open(root.join(PACKETS)).unwrap();
    let record: String = db
        .query_row(
            "SELECT record FROM packet_selections WHERE operation=?",
            [saved.operation.packet_version_id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let field = r#""localPreparation":"edited_cv""#;
    assert_eq!(record.matches(field).count(), 1);
    let unmarked = if record.contains(&format!(",{field}")) {
        record.replacen(&format!(",{field}"), "", 1)
    } else {
        record.replacen(&format!("{field},"), "", 1)
    };
    assert_ne!(unmarked, record);
    let operation = packet::Operation {
        packet_version_id: Uuid::new_v4(),
        review_digest: format!("{:x}", Sha256::digest(unmarked.as_bytes())),
    };
    let inserted = db
        .execute(
            "INSERT INTO packet_selections(operation,goal,review_digest,state,record) VALUES(?,?,?,'saved',?)",
            params![operation.packet_version_id.to_string(), saved.selection().goal_id, operation.review_digest, unmarked],
        )
        .unwrap();
    assert_eq!(inserted, 1);
    db.close().unwrap();
    serde_json::from_value(json!({
        "operation": operation,
        "state": "saved",
        "binding": serde_json::from_str::<Value>(&unmarked).unwrap()
    }))
    .unwrap()
}

#[test]
fn cold_edited_campaign_packet_reopens_its_actual_word_and_ordered_members() {
    let Some(root) = std::env::var_os(COLD_ROOT) else {
        return;
    };
    let root = Path::new(&root);
    let selection: Value = load_fixture(root, COLD_SELECTION);
    let goal: Uuid =
        serde_json::from_value(selection["reference"]["entry"]["goalId"].clone()).unwrap();
    let saved: packet::Receipt =
        serde_json::from_value(selection["reference"]["packet"].clone()).unwrap();
    let later_packet: packet::Receipt =
        serde_json::from_value(selection["laterPacket"].clone()).unwrap();
    let before = files(root);
    let visible = packet::list_goal(root, goal, None).unwrap();
    assert_eq!(visible.packets, [later_packet, saved.clone()]);
    assert!(visible.next_before.is_none());
    assert_eq!(packet::check(root, &saved.operation).unwrap(), Some(saved));
    let read = identify(root, &selection["reference"]);
    assert_eq!(
        read,
        json!({"state":"confirmed", "reference":selection["reference"], "review":selection["review"]})
    );
    let compared = compare(root, &compare_input(&read["reference"], &read["review"]));
    assert_eq!(
        compared,
        json!({"state":"matches", "reference":read["reference"],
            "review":read["review"], "paragraphs":selection["paragraphs"]})
    );
    assert_eq!(files(root), before);
    println!("The earlier edited packet and original Word text were recovered.");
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
        let narrative = import(
            root,
            "Narrative.txt",
            b"Printed the shift summary.".to_vec(),
            "narrative",
        );
        let mut cv_request = material(&adopted, Kind::Cv, choices.clone());
        cv_request.narrative = Some(NarrativeChoice {
            file_version_id: narrative.file_version_id.clone(),
            content_digest: narrative.content_digest.clone(),
            excerpt: "Printed the shift summary.".into(),
        });
        let original = reviews.review(root, cv_request).unwrap();
        let ordinary_word = reviews.save(root, &original.operation).unwrap();
        let letter = reviews
            .review(root, material(&adopted, Kind::Letter, choices))
            .unwrap();
        let letter = reviews.save(root, &letter.operation).unwrap();
        let original = selected(root, &original);
        assert_eq!(fact_paragraphs(&original), [REPEATED, REPEATED, OTHER_FACT]);
        let confirmed = append_authored_paragraph(root, &original, CORRECTION);
        assert_eq!(
            fact_paragraphs(&confirmed),
            [REPEATED, CORRECTION, OTHER_FACT]
        );
        let reordered = reverse_order(root, &confirmed);
        assert_eq!(
            fact_paragraphs(&reordered),
            [OTHER_FACT, REPEATED, CORRECTION]
        );
        assert!(reordered.review.draft.authored_wording.is_some());

        let file = export(&reordered);
        present_file(&reviews, root, file.clone()).unwrap();
        let word = save_file(&reviews, root, file.clone()).unwrap().document;
        let bytes = original_bytes(root, &word);
        let letter_bytes = original_bytes(root, &letter);
        assert_eq!(bytes, lookup_in_test(root, &reordered.head.operation).bytes);
        assert_docx_order(root, &reordered.review, &[OTHER_FACT, REPEATED, CORRECTION]);
        let letter_member = member(&letter, packet::Role::CoverLetter);
        let members = [member(&word, packet::Role::Cv), letter_member.clone()];

        let packets = packet::Reviews::default();
        let review = packets
            .review(
                root,
                campaign,
                adopted.assessment,
                &adopted.selection,
                &members,
            )
            .expect("the exact edited Word version must be eligible for a local Campaign packet");
        assert_eq!(review.state, packet::State::Reviewed);
        assert_eq!(review.members(), members.as_slice());
        assert_eq!(json!(review)["binding"]["localPreparation"], "edited_cv");

        drop(packets);
        let reopened = packet::Reviews::default();
        let review_members = |members: &[packet::Member]| {
            reopened.review(
                root,
                campaign,
                adopted.assessment,
                &adopted.selection,
                members,
            )
        };
        assert!(reopened.save(root, &review.operation).is_err());
        let before = files(root);
        assert_eq!(reopened.present(root, &review.operation).unwrap(), review);
        assert_eq!(files(root), before);
        let saved = reopened.save(root, &review.operation).unwrap();
        assert_eq!(saved.state, packet::State::Saved);
        assert_eq!(saved.operation, review.operation);
        assert_eq!(saved.members(), members.as_slice());
        assert_eq!(json!(saved)["binding"], json!(review)["binding"]);

        let ordinary =
            review_members(&[member(&ordinary_word, packet::Role::Cv), letter_member]).unwrap();
        let ordinary = reopened.save(root, &ordinary.operation).unwrap();
        assert!(json!(ordinary)["binding"].get("localPreparation").is_none());
        contact_paths(root, &adopted, campaign, &saved, &ordinary);

        let mut later_input = wording_input(&confirmed, LATER_CORRECTION);
        later_input.parent = reordered.head.operation.clone();
        let later_edit = wording::review(root, later_input).unwrap();
        wording::stage(root, approved_wording(&later_edit)).unwrap();
        wording::commit(root, wording_key(&later_edit)).unwrap();
        let current = reopen(root, &reordered);
        assert_eq!(current.head.operation, later_edit.wording.candidate);
        assert_ne!(current.head.operation, reordered.head.operation);
        assert_eq!(current.previous.as_ref(), Some(&reordered.head));
        assert_eq!(
            fact_paragraphs(&current),
            [OTHER_FACT, REPEATED, LATER_CORRECTION]
        );
        assert!(
            check_file(root, export(&current))
                .unwrap()
                .document
                .is_none()
        );
        assert_eq!(check_file(root, file).unwrap().document, Some(word.clone()));

        let goal = Uuid::parse_str(&adopted.selection.goal_id).unwrap();
        let earlier = reference(&saved, goal, campaign, 0);
        let original_review = Reviews::default()
            .list_goal(
                root,
                goal,
                None,
                Some(reordered.head.operation.operation_id),
            )
            .unwrap();
        let [retained] = original_review.reviews.as_slice() else {
            panic!("expected one exact retained review");
        };
        assert_eq!(retained.operation, reordered.head.operation);
        assert_eq!(retained.draft, reordered.review.draft);
        assert_eq!(retained.document.as_ref(), Some(&word));
        let draft_wire = json!(retained.draft);
        let edits = draft_wire["authoredWording"]["edits"].as_array().unwrap();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0]["anchor"]["emittedOrdinal"], 2);
        assert_eq!(edits[0]["text"], CORRECTION);
        let fact = confirmed.review.draft.facts.first().unwrap();
        assert_eq!(edits[0]["anchor"]["factId"], fact.id);
        assert_eq!(edits[0]["anchor"]["factRevision"], fact.revision);
        assert_eq!(
            edits[0]["originalTextSha256"],
            format!("{:x}", Sha256::digest(REPEATED.as_bytes()))
        );
        assert_eq!(
            edits[0]["confirmedSourceDigest"],
            crate::application_packet::evidence_digest(fact).unwrap()
        );
        assert_eq!(fact.contribution, format!("{REPEATED}\n\n{REPEATED}"));
        assert_eq!(
            draft_wire["request"]["narrative"]["fileVersionId"],
            narrative.file_version_id
        );
        assert!(draft_wire.get("sectionMembership").is_none());

        let paragraphs: Vec<_> = retained.draft.paragraphs.iter().map(|paragraph| json!({
            "style": if matches!(paragraph.provenance, Provenance::Opportunity) {"title"} else {"body"},
            "text": paragraph.text, "source": paragraph.provenance, "equivalent": false
        })).collect();
        save_fixture(
            root,
            COLD_SELECTION,
            &json!({"reference":earlier,"review":retained,"paragraphs":paragraphs,"laterPacket":ordinary}),
        );
        let before = files(root);
        let name = concat!(
            module_path!(),
            "::cold_edited_campaign_packet_reopens_its_actual_word_and_ordered_members"
        );
        let selector = name.split_once("::").unwrap().1;
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", selector, "--nocapture"])
            .env(COLD_ROOT, root)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("The earlier edited packet and original Word text were recovered.")
        );
        succeeded(output);
        assert_eq!(files(root), before);
        assert_eq!(original_bytes(root, &word), bytes);
        assert_eq!(original_bytes(root, &letter), letter_bytes);

        let original_read = identify(root, &earlier);
        let compare_exact = compare_input(&earlier, &original_read["review"]);
        let original_words = compare(root, &compare_exact);
        assert_eq!(original_words["state"], "matches");
        let before = files(root);
        for role in [packet::Role::CoverLetter, packet::Role::Other] {
            assert!(review_members(&[member(&word, role)]).is_err());
        }
        let mut crossed_operation = compare_exact;
        crossed_operation["input"]["material"]["operation"] = json!(current.head.operation);
        assert_unavailable(compare(root, &crossed_operation));
        for malformed in [Value::Null, json!("contact_ready"), json!(["edited_cv"])] {
            let mut changed = earlier.clone();
            changed["packet"]["binding"]["localPreparation"] = malformed;
            assert_unavailable(identify(root, &changed));
        }
        let injected = json!({
            "campaignId":campaign,"assessmentId":adopted.assessment,"selection":adopted.selection,
            "members":members,"localPreparation":"edited_cv"
        });
        assert!(
            serde_json::from_value::<crate::campaign_document_packet_commands::ReviewInput>(
                injected
            )
            .is_err()
        );
        assert_eq!(files(root), before);

        for sql in [
            "DELETE FROM cv_draft_file_claims WHERE operation=?",
            "UPDATE cv_draft_file_claims SET review_digest=lower(hex(zeroblob(32))) WHERE operation=?",
        ] {
            modify(
                root,
                campaign_materials::FILE,
                sql,
                &reordered.head.operation.operation_id.to_string(),
                || {
                    assert_unavailable(identify(root, &earlier));
                    assert_unavailable(compare(
                        root,
                        &compare_input(&earlier, &original_read["review"]),
                    ));
                    assert!(review_members(&members).is_err());
                    assert_eq!(
                        packet::check(root, &saved.operation).unwrap(),
                        Some(saved.clone())
                    );
                },
            );
        }

        let mut mixed_members = members.to_vec();
        mixed_members.push(member(&ordinary_word, packet::Role::Cv));
        let mixed = review_members(&mixed_members).unwrap();
        let mixed = reopened.save(root, &mixed.operation).unwrap();
        assert_eq!(mixed.members(), mixed_members.as_slice());
        assert_eq!(json!(mixed)["binding"]["localPreparation"], "edited_cv");
        let mixed_ordinary = identify(root, &reference(&mixed, goal, campaign, 2));
        assert_eq!(mixed_ordinary["state"], "confirmed");
        assert_eq!(mixed_ordinary["review"]["document"], json!(ordinary_word));
        contact_paths(root, &adopted, campaign, &mixed, &ordinary);

        let unmarked = retain_unmarked_packet(root, &saved);
        assert_ne!(unmarked.operation, saved.operation);
        assert_eq!(unmarked.members(), saved.members());
        assert_unavailable(identify(root, &reference(&unmarked, goal, campaign, 0)));
        contact_paths(root, &adopted, campaign, &unmarked, &ordinary);

        let duplicate = import(root, DOCUMENT_NAME, bytes.clone(), "document");
        assert_ne!(duplicate.file_version_id, word.file_version_id);
        assert_eq!(duplicate.content_digest, word.content_digest);
        let substitute = packet::retain_equal_byte_member_for_approval_fixture(
            root,
            &saved,
            member(&duplicate, packet::Role::Cv),
        );
        let substituted = reference(&substitute, goal, campaign, 0);
        assert_unavailable(identify(root, &substituted));
        assert_unavailable(compare(
            root,
            &compare_input(&substituted, &original_read["review"]),
        ));

        let awaiting = review_members(&members).unwrap();
        let changed_fact = ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: Some(fact.id.clone()),
            expected_revision: Some(fact.revision.clone()),
            kind: fact.kind.clone(),
            contribution: "Checked outgoing deliveries on a later assignment.".into(),
            source: fact.source.clone(),
        };
        let ConfirmationResult::Committed { current_fact, .. } =
            ProfileFactStore::new(root).confirm(changed_fact).unwrap()
        else {
            panic!("the later fact revision was not confirmed");
        };
        assert_ne!(current_fact.revision, fact.revision);
        let before = files(root);
        assert!(reopened.present(root, &awaiting.operation).is_err());
        assert!(reopened.save(root, &awaiting.operation).is_err());
        assert!(review_members(&members).is_err());
        assert_eq!(
            packet::check(root, &awaiting.operation).unwrap(),
            Some(awaiting)
        );
        assert_eq!(
            packet::Reviews::default()
                .save(root, &saved.operation)
                .unwrap(),
            saved
        );
        assert_eq!(identify(root, &earlier), original_read);
        assert_eq!(
            compare(root, &compare_input(&earlier, &original_read["review"])),
            original_words
        );
        assert_eq!(files(root), before);
        assert_eq!(original_bytes(root, &word), bytes);
        assert_eq!(original_bytes(root, &letter), letter_bytes);
    });
}
