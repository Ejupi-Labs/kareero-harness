#[cfg(target_os = "linux")]
#[path = "word_copy.rs"]
mod word_copy;

use super::{
    authored::{contact_paths, reference, retain_unmarked_packet},
    *,
};

const OMITTED_WORDS: &str = "Filed the excluded transit register.";
const OMITTED_EDIT: &str = "Checked the excluded transit register number twice.";
const LATER_WORDS: &str = "Checked the dispatch list on a later assignment.";
const CURRENT_ROOT: &str = "KAREERO_SELECTED_SECTIONS_PACKET_TEST_ROOT";
const COLD_PACKETS: &str = "selected-sections-packet-return.json";

fn revise(
    root: &Path,
    view: &DraftView,
    order: Vec<FactReference>,
    intent: OrderIntent,
) -> DraftView {
    let mut input = request(view, order.clone());
    input.intent = intent;
    let receipt = settle(root, &stage(root, input).unwrap()).unwrap();
    let next = reopen(root, view);
    assert!(
        matches!(receipt.outcome, SaveOutcome::Committed { revision } if revision == next.head)
    );
    assert_eq!(next.head.parent.as_ref(), Some(&view.head.operation));
    assert_eq!(next.head.order, order);
    next
}

fn author_second_line(
    root: &Path,
    view: &DraftView,
    source: &FactReference,
    words: &str,
) -> DraftView {
    let mut input = wording_input(view, words);
    input.target.fact_id.clone_from(&source.id);
    input.target.fact_revision.clone_from(&source.revision);
    let review = wording::review(root, input).unwrap();
    wording::stage(root, approved_wording(&review)).unwrap();
    wording::commit(root, wording_key(&review)).unwrap();
    let next = reopen(root, view);
    assert_eq!(next.head.operation, review.wording.candidate);
    next
}

fn export_word(root: &Path, view: &DraftView) -> StoredDocument {
    let reviews = Reviews::default();
    let input = export(view);
    assert!(check_file(root, input.clone()).unwrap().document.is_none());
    present_file(&reviews, root, input.clone()).unwrap();
    let saved = save_file(&reviews, root, input.clone()).unwrap();
    assert_eq!(saved.revision, view.head.operation);
    assert_eq!(
        check_file(root, input).unwrap().document,
        Some(saved.document.clone())
    );
    saved.document
}

fn expected_packet_review(
    root: &Path,
    goal: Uuid,
    view: &DraftView,
    word: &StoredDocument,
) -> Value {
    let retained =
        campaign_materials::recorded_review(root, goal, view.head.operation.operation_id)
            .unwrap()
            .unwrap();
    assert!(matches!(retained.state, campaign_materials::State::Saved));
    assert_eq!(retained.operation, view.head.operation);
    assert_eq!(retained.draft, view.review.draft);
    assert_eq!(retained.document.as_ref(), Some(word));
    let mut wire = json!(retained);
    let draft = wire["draft"].as_object_mut().unwrap();
    let membership = draft.remove("sectionMembership").unwrap();
    assert_eq!(membership["draftId"], json!(view.binding.draft_id));
    assert_eq!(membership["root"], json!(view.root));
    assert_eq!(membership["included"], json!(view.head.order));
    draft.insert(
        "packetSections".into(),
        json!({"draftId":view.binding.draft_id,"root":view.root}),
    );
    if let Some(overlay) = draft.get_mut("authoredWording") {
        let edits = overlay["edits"].as_array_mut().unwrap();
        edits.retain(|edit| {
            view.head.order.iter().any(|included| {
                edit["anchor"]["factId"] == included.id
                    && edit["anchor"]["factRevision"] == included.revision
            })
        });
        if edits.is_empty() {
            draft.remove("authoredWording");
        }
    }
    wire
}

fn expected_paragraphs(view: &DraftView) -> Vec<Value> {
    view.review.draft.paragraphs.iter().map(|line| json!({
        "style": if matches!(line.provenance, Provenance::Opportunity) {"title"} else {"body"},
        "text": line.text, "source": line.provenance, "equivalent": false
    })).collect()
}

fn assert_packet_words(root: &Path, saved: &Value, excluded: Option<&FactReference>) {
    let reference = &saved["reference"];
    let review = &saved["review"];
    let before = files(root);
    let replies = [
        identify(root, reference),
        compare(root, &compare_input(reference, review)),
    ];
    assert_eq!(
        replies[0],
        json!({"state":"confirmed","reference":reference,"review":review})
    );
    assert_eq!(
        replies[1],
        json!({"state":"matches","reference":reference,"review":review,
        "paragraphs":saved["paragraphs"]})
    );
    for reply in replies {
        let wire = reply.to_string();
        for private in [
            "\"sectionMembership\"",
            "\"membershipRoot\"",
            "\"effectiveParagraphs\"",
            "\"orderAtOmission\"",
        ] {
            assert!(!wire.contains(private));
        }
        if let Some(excluded) = excluded {
            for private in [
                OMITTED_WORDS,
                OMITTED_EDIT,
                excluded.id.as_str(),
                excluded.revision.as_str(),
            ] {
                assert!(!wire.contains(private));
            }
        }
        assert!(!wire.contains(LATER_WORDS));
    }
    assert_eq!(files(root), before);
}

fn decoded_word(root: &Path, file: &StoredDocument, expected: &[&str]) -> (Vec<u8>, String) {
    let bytes = original_bytes(root, file);
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let mut remaining = xml.as_str();
    for &line in expected {
        remaining = remaining
            .split_once(line)
            .expect("missing ordered Word text")
            .1;
    }
    assert!(!xml.contains(LATER_WORDS));
    drop(archive);
    (bytes, xml)
}

#[test]
fn cold_membership_packets_reopen_their_original_word_versions() {
    let Some(root) = std::env::var_os(CURRENT_ROOT) else {
        return;
    };
    let root = Path::new(&root);
    let held: Value = load_fixture(root, COLD_PACKETS);
    let excluded: FactReference = serde_json::from_value(held["excluded"].clone()).unwrap();
    let goal: Uuid =
        serde_json::from_value(held["omitted"]["reference"]["entry"]["goalId"].clone()).unwrap();
    let listed = packet::list_goal(root, goal, None).unwrap();
    assert_eq!(
        json!(listed.packets),
        json!([
            held["pending"],
            held["restored"]["reference"]["packet"],
            held["omitted"]["reference"]["packet"],
            held["ordinary"]
        ])
    );
    assert!(listed.next_before.is_none());
    assert_packet_words(root, &held["omitted"], Some(&excluded));
    assert_packet_words(root, &held["restored"], None);
    #[cfg(target_os = "linux")]
    word_copy::cold(
        root,
        &held["omitted"]["reference"],
        &held["restored"]["reference"],
    );
    println!("Both original Word files were read from their saved membership packets.");
}

fn exercise(root: &Path, adopted: &draft_order_fixture::Adoption, authored: bool) {
    let Scope::Campaign(campaign) = adopted.scope else {
        panic!("expected a Campaign posting")
    };
    let goal = Uuid::parse_str(&adopted.selection.goal_id).unwrap();
    let reviews = Reviews::default();
    let included_fact = fact(root, &format!("{REPEATED}\n\n{REPEATED}"));
    let excluded_fact = fact(root, &format!("{OMITTED_WORDS}\n\n{REPEATED}"));
    let cv = reviews
        .review(
            root,
            material(
                adopted,
                Kind::Cv,
                vec![included_fact.clone(), excluded_fact],
            ),
        )
        .unwrap();
    let ordinary_word = reviews.save(root, &cv.operation).unwrap();
    let letter = reviews
        .review(root, material(adopted, Kind::Letter, vec![included_fact]))
        .unwrap();
    let letter = reviews.save(root, &letter.operation).unwrap();
    let letter_bytes = original_bytes(root, &letter);
    let letter_member = member(&letter, packet::Role::CoverLetter);
    let packets = packet::Reviews::default();
    let review_packet = |members: &[packet::Member]| {
        packets.review(
            root,
            campaign,
            adopted.assessment,
            &adopted.selection,
            members,
        )
    };
    let save_pair = |word: &StoredDocument, local| {
        let members = [member(word, packet::Role::Cv), letter_member.clone()];
        let review =
            review_packet(&members).expect("the selected version must prepare its local packet");
        assert_eq!(review.members(), members.as_slice());
        if local {
            assert_eq!(json!(review)["binding"]["localPreparation"], "edited_cv");
        } else {
            assert!(json!(review)["binding"].get("localPreparation").is_none());
        }
        assert_eq!(packets.present(root, &review.operation).unwrap(), review);
        let saved = packets.save(root, &review.operation).unwrap();
        assert_eq!(saved.state, packet::State::Saved);
        assert_eq!(json!(saved)["binding"], json!(review)["binding"]);
        saved
    };
    let ordinary = save_pair(&ordinary_word, false);
    let original = selected(root, &cv);
    let [included, excluded] = original.head.order.as_slice() else {
        panic!("expected two facts")
    };
    let parent = if authored {
        author_second_line(root, &original, excluded, OMITTED_EDIT)
    } else {
        reopen(root, &original)
    };
    let omitted = revise(
        root,
        &parent,
        vec![included.clone()],
        OrderIntent::OmitSection {
            target: excluded.clone(),
        },
    );
    let omitted_word = export_word(root, &omitted);
    let omitted_packet = save_pair(&omitted_word, true);
    #[cfg(target_os = "linux")]
    let _outside = word_copy::save(
        root,
        &reference(&omitted_packet, goal, campaign, 0),
        &reference(&ordinary, goal, campaign, 0),
        &omitted_word,
        &letter,
    );

    // Restore in the first position instead of its original last position.
    let restored = revise(
        root,
        &omitted,
        vec![excluded.clone(), included.clone()],
        OrderIntent::RestoreSection {
            target: excluded.clone(),
        },
    );
    let restored_word = export_word(root, &restored);
    let restored_packet = save_pair(&restored_word, true);
    assert_eq!(omitted_word.filename, restored_word.filename);
    assert_ne!(omitted_word.file_version_id, restored_word.file_version_id);
    assert_ne!(omitted_word.content_digest, restored_word.content_digest);
    contact_paths(root, adopted, campaign, &omitted_packet, &ordinary);
    contact_paths(root, adopted, campaign, &restored_packet, &ordinary);

    let (omitted_bytes, omitted_xml) = decoded_word(root, &omitted_word, &[REPEATED, REPEATED]);
    assert!(!omitted_xml.contains(OMITTED_WORDS));
    assert!(!omitted_xml.contains(OMITTED_EDIT));
    let restored_line = if authored { OMITTED_EDIT } else { REPEATED };
    let (restored_bytes, _) = decoded_word(
        root,
        &restored_word,
        &[OMITTED_WORDS, restored_line, REPEATED, REPEATED],
    );
    let saved_selection = |saved: &packet::Receipt, view: &DraftView, word: &StoredDocument| {
        json!({
            "reference": reference(saved, goal, campaign, 0), "review": expected_packet_review(root, goal, view, word),
            "paragraphs": expected_paragraphs(view)
        })
    };
    let earlier = saved_selection(&omitted_packet, &omitted, &omitted_word);
    let later = saved_selection(&restored_packet, &restored, &restored_word);
    assert!(earlier["review"]["draft"].get("authoredWording").is_none());
    assert_eq!(
        later["review"]["draft"].get("authoredWording").is_some(),
        authored
    );
    let exact = author_second_line(root, &restored, included, LATER_WORDS);
    assert!(check_file(root, export(&exact)).unwrap().document.is_none());
    assert_packet_words(root, &earlier, Some(excluded));
    assert_packet_words(root, &later, None);

    #[cfg(target_os = "linux")]
    word_copy::changed_letter(root, &earlier["reference"], &letter);

    let crossed = compare_input(&earlier["reference"], &later["review"]);
    assert_unavailable(compare(root, &crossed));
    let refuse = |saved: &Value| {
        assert_unavailable(identify(root, &saved["reference"]));
        assert_unavailable(compare(
            root,
            &compare_input(&saved["reference"], &saved["review"]),
        ));
    };
    modify(
        root,
        campaign_materials::FILE,
        "DELETE FROM cv_draft_revisions WHERE operation=?",
        &original.root.operation_id.to_string(),
        || {
            refuse(&earlier);
            refuse(&later);
        },
    );
    modify(
        root,
        career_documents::FILE,
        "UPDATE document_versions SET bytes=zeroblob(length(bytes)) WHERE version_id=?",
        &omitted_word.file_version_id,
        || {
            refuse(&earlier);
            assert_packet_words(root, &later, None);
        },
    );

    let members = [member(&omitted_word, packet::Role::Cv), letter_member];
    // The omitted file is no longer the editor head, yet its exact current evidence still permits a fresh review.
    let pending = review_packet(&members).unwrap();
    assert_eq!(packets.present(root, &pending.operation).unwrap(), pending);
    let fact = original
        .review
        .draft
        .facts
        .iter()
        .find(|fact| fact.id == excluded.id)
        .unwrap();
    let changed = ProfileFactStore::new(root)
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: Some(fact.id.clone()),
            expected_revision: Some(fact.revision.clone()),
            kind: fact.kind.clone(),
            contribution: fact.contribution.clone(),
            source: "Reconfirmed the source in a later shift log".into(),
        })
        .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } = changed else {
        panic!("expected a changed excluded fact")
    };
    assert_eq!(current_fact.contribution, fact.contribution);
    assert_ne!(current_fact.revision, fact.revision);
    let before = files(root);
    assert!(packets.present(root, &pending.operation).is_err());
    assert!(packets.save(root, &pending.operation).is_err());
    assert!(review_packet(&members).is_err());
    assert_eq!(
        packets.save(root, &omitted_packet.operation).unwrap(),
        omitted_packet
    );
    assert_eq!(
        packets.save(root, &restored_packet.operation).unwrap(),
        restored_packet
    );
    assert_packet_words(root, &earlier, Some(excluded));
    assert_packet_words(root, &later, None);
    assert_eq!(original_bytes(root, &omitted_word), omitted_bytes);
    assert_eq!(original_bytes(root, &restored_word), restored_bytes);
    assert_eq!(original_bytes(root, &letter), letter_bytes);
    assert_eq!(files(root), before);

    save_fixture(
        root,
        COLD_PACKETS,
        &json!({"omitted":earlier,"restored":later,"excluded":excluded,"ordinary":ordinary,"pending":pending}),
    );
    let before = files(root);
    let name = concat!(
        module_path!(),
        "::cold_membership_packets_reopen_their_original_word_versions"
    );
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
        .env(CURRENT_ROOT, root)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("Both original Word files were read from their saved membership packets.")
    );
    succeeded(output);
    assert_eq!(files(root), before);

    let unmarked = retain_unmarked_packet(root, &restored_packet);
    assert_unavailable(identify(root, &reference(&unmarked, goal, campaign, 0)));
    let equal = import(root, DOCUMENT_NAME, omitted_bytes.clone(), "document");
    assert_ne!(equal.file_version_id, omitted_word.file_version_id);
    assert_eq!(equal.content_digest, omitted_word.content_digest);
    let substitute = packet::retain_equal_byte_member_for_approval_fixture(
        root,
        &omitted_packet,
        member(&equal, packet::Role::Cv),
    );
    assert_unavailable(identify(root, &reference(&substitute, goal, campaign, 0)));
}

#[test]
fn selected_sections_prepare_two_local_packets_with_or_without_authored_wording() {
    tauri::async_runtime::block_on(async {
        for authored in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let adopted = draft_order_fixture::current_campaign(root, goal(root), "42").await;
            exercise(root, &adopted, authored);
        }
    });
}
