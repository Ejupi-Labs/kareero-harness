use super::*;
use crate::campaign_materials::Provenance;
use crate::career_documents::{DocumentMember, DocumentOrigin, DocumentStore};

const REPEATED: &str = "Checked the deliveries.";
const PROJECT_WORDS: &str = "Checked the deliveries against the manifest. 𐀀e\u{301}";
const INVENTORY_WORDS: &str = "Checked the inventory register.";

#[path = "section_revision_tests.rs"]
mod section_revisions;

#[path = "section_recovery_tests.rs"]
mod section_recovery;

#[path = "section_file_tests.rs"]
mod section_files;

#[path = "contact_details_journey_tests.rs"]
mod contact_details_journey;

#[cfg(target_os = "linux")]
#[path = "section_catalogue_tests.rs"]
mod section_catalogue;

fn omit(view: &DraftView, target: &FactReference) -> StageInput {
    let order = view
        .head
        .order
        .iter()
        .filter(|source| *source != target)
        .cloned()
        .collect();
    let mut input = request(view, order);
    input.intent = OrderIntent::OmitSection {
        target: target.clone(),
    };
    input
}

fn restore(view: &DraftView, target: &FactReference, order: Vec<FactReference>) -> StageInput {
    let mut input = request(view, order);
    input.intent = OrderIntent::RestoreSection {
        target: target.clone(),
    };
    input
}

fn membership_save(root: &Path, view: &DraftView, input: StageInput) -> DraftView {
    let admitted = stage(root, input).unwrap();
    let settled = settle(root, &admitted).unwrap();
    let current = reopen(root, view);
    assert!(
        matches!(settled.outcome, SaveOutcome::Committed { revision } if revision == current.head)
    );
    current
}

fn author_occurrence(
    root: &Path,
    view: &DraftView,
    target: &FactReference,
    occurrence: u8,
    text: &str,
) -> DraftView {
    let mut input = wording_input(view, text);
    input.target.fact_id.clone_from(&target.id);
    input.target.fact_revision.clone_from(&target.revision);
    input.target.emitted_ordinal = occurrence;
    let review = wording::review(root, input).unwrap();
    wording::stage(root, approved_wording(&review)).unwrap();
    wording::commit(root, wording_key(&review)).unwrap();
    reopen(root, view)
}

fn assert_restored_paragraphs(
    view: &DraftView,
    inventory: &FactReference,
    project: &FactReference,
) {
    let paragraphs = &view.review.draft.paragraphs;
    assert_eq!(
        paragraphs
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>(),
        [
            "Synthetic warehouse role",
            INVENTORY_WORDS,
            REPEATED,
            REPEATED,
            PROJECT_WORDS,
            "Trainer at day shift.",
            "Hospitality at night shift.",
        ]
    );
    for (index, source) in [(1, inventory), (2, inventory), (3, project), (4, project)] {
        assert_eq!(
            paragraphs[index].provenance,
            Provenance::Fact {
                id: source.id.clone(),
                revision: source.revision.clone(),
            }
        );
    }
}

fn reconfirm_same_words(root: &Path, draft: &DraftView, target: &FactReference) {
    let fact = draft
        .review
        .draft
        .facts
        .iter()
        .find(|f| f.id == target.id)
        .unwrap();
    let reply = ProfileFactStore::new(root)
        .confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: Some(fact.id.clone()),
            expected_revision: Some(fact.revision.clone()),
            kind: fact.kind.clone(),
            contribution: fact.contribution.clone(),
            source: "Newly confirmed synthetic source".into(),
        })
        .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } = reply else {
        panic!("expected a changed source revision")
    };
    assert_eq!(current_fact.id, target.id);
    assert_ne!(current_fact.revision, target.revision);
    assert_eq!(current_fact.contribution, fact.contribution);
}

#[test]
fn the_first_restore_save_and_cold_read_use_the_adjusted_position_and_exact_authored_occurrences() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let repeated = format!("{REPEATED}\n\n{REPEATED}");
        let facts = vec![
            fact(root, "Hospitality at night shift."),
            fact(root, &repeated),
            fact(root, &repeated),
            fact(root, "Trainer at day shift."),
        ];
        let original = selected(
            root,
            &reviews
                .review(root, material(&adoption, Kind::Cv, facts))
                .unwrap(),
        );
        let refs = &original.head.order;
        let (hospitality, project, inventory, training) = (&refs[0], &refs[1], &refs[2], &refs[3]);
        let edited = author_occurrence(root, &original, project, 2, PROJECT_WORDS);
        let edited = author_occurrence(root, &edited, inventory, 1, INVENTORY_WORDS);
        let file = export(&edited);
        present_file(&reviews, root, file.clone()).unwrap();
        let previous_file = save_file(&reviews, root, file.clone()).unwrap();
        let document_store = root.join("career-documents.sqlite3");
        let documents_before = fs::read(&document_store).unwrap();
        let facts_before = fs::read(root.join("career-profile.sqlite3")).unwrap();

        let omitted = membership_save(root, &edited, omit(&edited, project));
        let twice_omitted = membership_save(root, &omitted, omit(&omitted, hospitality));
        let unrelated_capture = serde_json::to_value(
            &twice_omitted.review.draft.section_membership,
        )
        .unwrap()["omitted"][0]
            .clone();
        assert_eq!(unrelated_capture["source"], json!(project));
        assert_eq!(unrelated_capture["orderAtOmission"], json!(refs));
        assert_eq!(
            unrelated_capture["effectiveParagraphs"],
            json!([REPEATED, PROJECT_WORDS])
        );
        // A separate native membership save moves Hospitality to the end and keeps Project omitted.
        let survivor_order = vec![inventory.clone(), training.clone(), hospitality.clone()];
        let parent = membership_save(
            root,
            &twice_omitted,
            restore(&twice_omitted, hospitality, survivor_order.clone()),
        );
        let parent_membership =
            serde_json::to_value(&parent.review.draft.section_membership).unwrap();
        assert_eq!(parent.head.order, survivor_order);
        assert_eq!(parent_membership["omitted"], json!([unrelated_capture]));
        // The source's nearest surviving predecessor suggests the last position after Hospitality.
        let suggested = vec![
            inventory.clone(),
            training.clone(),
            hospitality.clone(),
            project.clone(),
        ];
        let adjusted = vec![
            inventory.clone(),
            project.clone(),
            training.clone(),
            hospitality.clone(),
        ];
        let selected_position = restore(&parent, project, adjusted.clone());
        let differently_placed = restore(&parent, project, suggested.clone());
        let competing = stage(root, differently_placed).unwrap();
        let before = material_counts(root);
        let pending = stage(root, selected_position.clone()).unwrap();
        assert_eq!(pending.outcome, SaveOutcome::Pending);
        assert_eq!(pending.request.order, adjusted);
        assert_eq!(pending.payload_digest, key(&selected_position).unwrap());
        let mut substituted = selected_position.clone();
        substituted.order.clone_from(&suggested);
        assert_ne!(key(&substituted).unwrap(), pending.payload_digest);
        assert!(matches!(
            stage(root, substituted.clone()),
            Err(Error::RequestConflict)
        ));
        assert_eq!(reopen(root, &original).head, parent.head);
        assert_eq!(material_counts(root), before);

        let settled = settle(root, &pending).unwrap();
        let SaveOutcome::Committed { revision } = &settled.outcome else {
            panic!("expected a restore revision")
        };
        let latest = reopen(root, &original);
        assert_eq!(&latest.head, revision);
        assert_eq!(latest.head.parent.as_ref(), Some(&parent.head.operation));
        assert_eq!(latest.head.ordinal, parent.head.ordinal + 1);
        assert_eq!(latest.head.order, adjusted);
        assert_eq!(
            latest.review.draft.authored_wording,
            edited.review.draft.authored_wording
        );
        assert_eq!(
            serde_json::to_value(&latest.review.draft.section_membership).unwrap()["omitted"],
            json!([])
        );
        assert_restored_paragraphs(&latest, inventory, project);
        let after = (before.0 + 1, before.1 + 1, before.2);
        assert_eq!(material_counts(root), after);
        assert_eq!(stage(root, selected_position.clone()).unwrap(), settled);
        assert_eq!(settle(root, &pending).unwrap(), settled);
        assert!(matches!(
            stage(root, substituted),
            Err(Error::RequestConflict)
        ));
        assert!(matches!(settle(root, &competing), Err(Error::StaleParent)));
        let advisory = observe(root, &competing, None).advisory.unwrap();
        assert_eq!(advisory.head.as_ref(), Some(&latest.head));
        assert!(matches!(advisory.evidence, SourceEligibility::Current));
        assert_eq!(material_counts(root), after);

        let capture = directory.path().join("restore-readback");
        fs::create_dir(&capture).unwrap();
        for (name, value) in [
            (
                "original-root-review.json",
                serde_json::to_value(&original.review).unwrap(),
            ),
            (
                "authored-before-omission.json",
                serde_json::to_value(&edited).unwrap(),
            ),
            (
                "omitted-project-head.json",
                serde_json::to_value(&omitted).unwrap(),
            ),
            (
                "restore-parent.json",
                serde_json::to_value(&parent).unwrap(),
            ),
            (
                "restore-request.json",
                serde_json::to_value(&selected_position).unwrap(),
            ),
            (
                "pending-receipt.json",
                serde_json::to_value(&pending).unwrap(),
            ),
            (
                "settled-receipt.json",
                serde_json::to_value(&settled).unwrap(),
            ),
            (
                "first-restored-head.json",
                serde_json::to_value(&latest).unwrap(),
            ),
            (
                "source-references.json",
                json!({ "inventory": inventory, "project": project, "suggested": suggested, "adjusted": adjusted }),
            ),
            (
                "old-file.json",
                serde_json::to_value(&previous_file).unwrap(),
            ),
        ] {
            save_fixture(&capture, name, &value);
        }
        // Preserve the actual reviewed native bytes for comparison with the accepted order.
        // Draft Save has not imported a new Documents version.
        let reviewed_restore = lookup_in_test(root, &latest.head.operation);
        assert_eq!(reviewed_restore.digest, latest.review.content_digest);
        fs::write(
            capture.join("reviewed-restore.docx"),
            reviewed_restore.bytes,
        )
        .unwrap();
        let reviewed_omission = lookup_in_test(root, &omitted.head.operation);
        fs::write(
            capture.join("reviewed-omission.docx"),
            reviewed_omission.bytes,
        )
        .unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "campaign_materials::draft_order::tests::section_restore::cold_restore_reader",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("KAREERO_CV_RESTORE_TEST_ROOT", root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        if let Some(destination) = std::env::var_os("KAREERO_CV_RESTORE_TEST_OUTPUT") {
            for entry in fs::read_dir(&capture).unwrap() {
                let entry = entry.unwrap();
                fs::copy(
                    entry.path(),
                    Path::new(&destination).join(entry.file_name()),
                )
                .unwrap();
            }
        }
        assert_eq!(
            fs::read(root.join("career-profile.sqlite3")).unwrap(),
            facts_before
        );
        assert_eq!(
            check_file(root, file).unwrap().document,
            Some(previous_file.document.clone())
        );
        let verified = DocumentStore::new(root)
            .read_verified_members(&[DocumentMember {
                file_version_id: previous_file.document.file_version_id.clone(),
                filename: previous_file.document.filename.clone(),
                content_digest: previous_file.document.content_digest.clone(),
            }])
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(
            verified.origin,
            DocumentOrigin::Generated {
                review_operation: edited.head.operation.operation_id.to_string(),
                review_digest: edited.head.operation.review_digest.clone(),
            }
        );
        assert_eq!(
            verified.bytes,
            crate::campaign_materials::docx(&edited.review.draft).unwrap()
        );
        assert_eq!(fs::read(document_store).unwrap(), documents_before);

        let next = membership_save(root, &latest, omit(&latest, project));
        reconfirm_same_words(root, &original, project);
        assert_eq!(settle(root, &pending).unwrap(), settled);
        assert_eq!(stage(root, selected_position).unwrap(), settled);
        assert_eq!(reopen(root, &original).head, next.head);
    });
}

#[test]
fn cold_restore_reader() {
    let Some(root) = std::env::var_os("KAREERO_CV_RESTORE_TEST_ROOT") else {
        return;
    };
    let root = Path::new(&root);
    let capture = root.join("restore-readback");
    let staged: StageInput = load_fixture(&capture, "restore-request.json");
    let settled: OrderSave = load_fixture(&capture, "settled-receipt.json");
    let pending: OrderSave = load_fixture(&capture, "pending-receipt.json");
    let sources: serde_json::Value = load_fixture(&capture, "source-references.json");
    let view = read_draft(
        root,
        ReadInput {
            context: staged.binding.scope.context,
            draft_id: Some(staged.binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(view.head.order, staged.order);
    assert_eq!(view.head.parent.as_ref(), Some(&staged.parent));
    assert_eq!(observe(root, &pending, None).save, Some(settled.clone()));
    assert!(
        matches!(settled.outcome, SaveOutcome::Committed { revision } if revision == view.head)
    );
    let project = serde_json::from_value(sources["project"].clone()).unwrap();
    let inventory = serde_json::from_value(sources["inventory"].clone()).unwrap();
    assert_restored_paragraphs(&view, &inventory, &project);
    assert!(check_file(root, export(&view)).unwrap().document.is_none());
    save_fixture(&capture, "cold-restored-head.json", &view);
}

#[test]
fn restore_rejects_an_unbound_target_missing_or_swapped_survivors_and_a_second_restored_block() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let target = &original.head.order[0];
        let second = &original.head.order[1];
        let third = &original.head.order[2];
        let current = membership_save(root, &original, omit(&original, target));
        let before = material_counts(root);
        let mut wrong_revision = target.clone();
        wrong_revision.revision = Uuid::new_v4().to_string();
        let foreign = FactReference {
            id: Uuid::new_v4().to_string(),
            revision: Uuid::new_v4().to_string(),
        };
        for wrong in [second, &wrong_revision, &foreign] {
            let refused =
                stage(root, restore(&current, wrong, original.head.order.clone())).unwrap();
            assert_eq!(
                refused.outcome,
                SaveOutcome::Refused {
                    reason: Refusal::InvalidSectionRestore
                }
            );
            assert_eq!(settle(root, &refused).unwrap(), refused);
        }
        for order in [
            vec![target.clone(), third.clone(), second.clone()],
            vec![target.clone(), second.clone()],
            vec![second.clone(), third.clone(), foreign.clone()],
            vec![
                second.clone(),
                target.clone(),
                third.clone(),
                foreign.clone(),
            ],
        ] {
            let refused = stage(root, restore(&current, target, order)).unwrap();
            assert_eq!(
                refused.outcome,
                SaveOutcome::Refused {
                    reason: Refusal::InvalidOrder
                }
            );
            assert_eq!(settle(root, &refused).unwrap(), refused);
        }
        let duplicated = restore(
            &current,
            target,
            vec![
                target.clone(),
                target.clone(),
                second.clone(),
                third.clone(),
            ],
        );
        let duplicate_id = duplicated.request_id;
        assert!(matches!(
            stage(root, duplicated),
            Err(Error::InvalidRequest)
        ));
        assert!(matches!(
            check(
                root,
                CheckInput {
                    binding: current.binding.clone(),
                    request_id: duplicate_id,
                    history: None,
                }
            )
            .unwrap()
            .observation,
            Observation::Unobserved
        ));
        assert_eq!(reopen(root, &original).head, current.head);
        assert_eq!(material_counts(root), before);

        let twice = membership_save(root, &current, omit(&current, second));
        let mut both = original.review.draft.clone();
        both.request.operation_id = Some(Uuid::new_v4());
        let mut claimed = serde_json::to_value(&twice.review.draft.section_membership).unwrap();
        claimed["included"] = json!(original.head.order);
        claimed["omitted"] = json!([]);
        both.section_membership = Some(serde_json::from_value(claimed).unwrap());
        let rejected: Result<(), Error> = write(root, |db| {
            let revision = section_membership_reads::append_fixture(db, &twice, both)?;
            assert!(
                lookup_in(db, &revision.operation).is_err(),
                "two returned blocks in one revision"
            );
            Err(Error::ReviewUnavailable)
        });
        assert!(matches!(rejected, Err(Error::ReviewUnavailable)));
        assert_eq!(reopen(root, &original).head, twice.head);
    });
}

#[test]
fn pending_restore_keeps_the_omission_and_original_file_when_the_provided_facts_go_offline_or_change()
 {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::retained_panta(root, goal(root)).await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let file = export(&original);
        present_file(&reviews, root, file.clone()).unwrap();
        let original_file = save_file(&reviews, root, file.clone()).unwrap();
        let historical =
            read_historical_saved_cv(root, SavedCvEntry::Receipt(&original_file)).unwrap();
        let target = &original.head.order[0];
        let parent = membership_save(root, &original, omit(&original, target));
        let request = restore(&parent, target, original.head.order.clone());
        let pending = stage(root, request.clone()).unwrap();
        assert_eq!(pending.outcome, SaveOutcome::Pending);
        let before = material_counts(root);
        let original_facts = root.join("career-profile.sqlite3");
        let retained_facts = root.join("saved-confirmed-source");
        fs::rename(&original_facts, &retained_facts).unwrap();
        fs::create_dir(&original_facts).unwrap();
        let unavailable = observe(root, &pending, None).advisory.unwrap();
        assert_eq!(unavailable.head.as_ref(), Some(&parent.head));
        assert!(matches!(
            unavailable.evidence,
            SourceEligibility::Unavailable
        ));
        assert!(matches!(
            settle(root, &pending),
            Err(Error::StoreUnavailable)
        ));
        assert_eq!(reopen(root, &original).review.draft, parent.review.draft);
        assert_eq!(material_counts(root), before);
        fs::remove_dir(&original_facts).unwrap();
        fs::rename(&retained_facts, &original_facts).unwrap();
        assert!(matches!(
            observe(root, &pending, None).advisory.unwrap().evidence,
            SourceEligibility::Current
        ));

        reconfirm_same_words(root, &original, target);
        let stale = observe(root, &pending, None).advisory.unwrap();
        assert_eq!(stale.head.as_ref(), Some(&parent.head));
        assert!(matches!(stale.evidence, SourceEligibility::StaleEvidence));
        assert!(matches!(settle(root, &pending), Err(Error::StaleEvidence)));
        let mut fresh = request;
        fresh.request_id = Uuid::new_v4();
        let fresh_key = fresh.request_id;
        assert!(matches!(stage(root, fresh), Err(Error::StaleEvidence)));
        assert!(matches!(
            check(
                root,
                CheckInput {
                    binding: parent.binding.clone(),
                    request_id: fresh_key,
                    history: None,
                }
            )
            .unwrap()
            .observation,
            Observation::Unobserved
        ));
        assert_eq!(observe(root, &pending, None).save, Some(pending));
        assert_eq!(reopen(root, &original).review.draft, parent.review.draft);
        assert_eq!(material_counts(root), before);
        assert_eq!(
            check_file(root, file).unwrap().document,
            Some(original_file.document.clone())
        );
        let later = read_historical_saved_cv(root, SavedCvEntry::Receipt(&original_file)).unwrap();
        assert_eq!(later.version.binding(), historical.version.binding());
    });
}
