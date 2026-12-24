use super::*;
use crate::campaign_materials::{Origin, State, document_origin, recorded_review};
use crate::saved_cv_inspection::native_custody::InspectionProfile;

#[path = "section_file_custody_tests.rs"]
mod custody;

#[path = "historical_campaign_file_tests.rs"]
mod historical_campaign;

#[path = "saved_binding_tests.rs"]
mod saved_binding_tests;

#[path = "long_saved_history_tests.rs"]
#[cfg(unix)]
mod long_saved_history;

#[test]
fn packet_original_requires_the_local_marker_and_exact_section_file_claim() {
    use crate::{
        campaign_document_packet::{Member, Role, saved_cv::Reason},
        campaign_materials::packet_saved_cv::{FrozenScope, read},
    };

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let hidden = membership_save(root, &original, omit(&original, &original.head.order[0]));
        let input = export(&hidden);
        present_file(&reviews, root, input.clone()).unwrap();
        let saved = save_file(&reviews, root, input).unwrap();
        let member = Member {
            role: Role::Cv,
            file_version_id: saved.document.file_version_id.clone(),
            filename: saved.document.filename.clone(),
            content_digest: saved.document.content_digest.clone(),
        };
        let Scope::Campaign(campaign_id) = adoption.scope else {
            panic!("expected a Campaign fixture");
        };
        let scope = FrozenScope {
            campaign_id,
            assessment_id: adoption.assessment,
            selection: &adoption.selection,
            eligibility: &original.review.draft.eligibility,
            source: &original.review.draft.source,
            permits_edited_cv: false,
        };
        assert!(matches!(
            read(root, scope, &member),
            Err(Reason::UnsupportedOriginal)
        ));
        let marked = FrozenScope {
            permits_edited_cv: true,
            ..scope
        };
        let confirmed = read(root, marked, &member).unwrap();
        assert!(confirmed.edited());
        assert_eq!(confirmed.review.operation, hidden.review.operation);
        assert_eq!(confirmed.review.document, Some(saved.document.clone()));
        assert_eq!(confirmed.bytes, read_saved_bytes(root, &saved));

        let connection = Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
        assert_eq!(
            connection
                .execute(
                    "DELETE FROM cv_draft_file_claims WHERE operation=?",
                    [saved.revision.operation_id.to_string()],
                )
                .unwrap(),
            1
        );
        assert!(matches!(
            read(root, marked, &member),
            Err(Reason::ReviewUnconfirmed)
        ));
    });
}

fn read_saved_bytes(root: &Path, receipt: &ExportReceipt) -> Vec<u8> {
    let file = &receipt.document;
    let version = DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: file.file_version_id.clone(),
            filename: file.filename.clone(),
            content_digest: file.content_digest.clone(),
        }])
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        version.origin,
        DocumentOrigin::Generated {
            review_operation: receipt.revision.operation_id.to_string(),
            review_digest: receipt.revision.review_digest.clone(),
        }
    );
    assert_eq!(version.bytes.len(), file.byte_length as usize);
    assert_eq!(version.bytes, lookup_in_test(root, &receipt.revision).bytes);
    let Origin::Generated { review } =
        document_origin(root, &file.file_version_id, &file.content_digest).unwrap()
    else {
        panic!("missing generated origin")
    };
    assert_eq!(review.operation, receipt.revision);
    assert_eq!(review.document.as_ref(), Some(file));
    version.bytes
}

fn exact_historical_file(
    profile: &InspectionProfile,
    receipt: &ExportReceipt,
) -> Option<HistoricalSavedCv> {
    let root = profile.root();
    let input = ExportInput {
        scope: receipt.binding.scope.clone(),
        draft_id: receipt.binding.draft_id,
        revision: receipt.revision.clone(),
    };
    let checked = check_file(root, input.clone()).unwrap();
    assert_eq!(checked.binding, receipt.binding);
    assert_eq!(checked.revision, receipt.revision);
    assert_eq!(checked.document.as_ref(), Some(&receipt.document));
    assert!(
        matches!(checked.origin, Some(FileOrigin::Generated { review }) if review == receipt.revision)
    );
    assert_eq!(
        save_file(&Reviews::default(), root, input)
            .unwrap()
            .document,
        receipt.document
    );
    let anchor = HistoryAnchor {
        goal_id: Uuid::parse_str(&receipt.binding.scope.context.selection.goal_id).unwrap(),
        review: receipt.revision.clone(),
    };
    let record = recorded_review(root, anchor.goal_id, receipt.revision.operation_id)
        .unwrap()
        .unwrap();
    assert!(matches!(record.state, State::Saved));
    assert_eq!(record.operation, receipt.revision);
    let document = record.document.unwrap();
    assert_eq!(document, receipt.document);
    let history = SavedCvEntry::History {
        anchor: &anchor,
        document: &document,
    };
    let exact = SavedCvEntry::Receipt(receipt);
    use crate::saved_cv_inspection::contract::OpportunityContext;
    let context = &receipt.binding.scope.context;
    let expected = match (context.campaign_id, context.panta_context_id) {
        (Some(id), None) => OpportunityContext::Campaign {
            campaign_id: id.to_string(),
        },
        (None, Some(id)) => OpportunityContext::Panta {
            panta_context_id: id.to_string(),
        },
        _ => panic!("expected an exact saved opportunity"),
    };
    let recovered = read_historical_saved_cv(root, history).unwrap();
    for entry in [history, exact] {
        let (version, _) = profile.prepare_saved_draft(entry).unwrap();
        assert_eq!(version.binding(), recovered.version.binding());
        let opportunity = &version.binding().opportunity;
        assert_eq!(opportunity.context, expected);
        assert_eq!(opportunity.selection_revision, context.selection.revision);
        assert_eq!(opportunity.assessment_id, context.assessment_id.to_string());
        assert_eq!(
            opportunity.observation.verification_id,
            receipt
                .binding
                .scope
                .publication
                .verification_id
                .to_string()
        );
        assert_eq!(
            version.binding().file_version_id,
            receipt.document.file_version_id
        );
        assert_eq!(
            version.binding().review.operation_id,
            receipt.revision.operation_id.to_string()
        );
        assert_eq!(
            version.binding().review.review_digest,
            receipt.revision.review_digest
        );
        assert_eq!(
            version.binding().content_digest,
            receipt.document.content_digest
        );
    }
    Some(recovered)
}

fn reviewed_file(root: &Path, view: &DraftView, expected: &[&str]) -> ExportReceipt {
    let reviews = Reviews::default();
    let input = export(view);
    assert_eq!(
        view.review
            .draft
            .paragraphs
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>(),
        expected
    );
    let before = material_counts(root);
    let materials = root.join(crate::campaign_materials::FILE);
    let unchanged = fs::read(&materials).unwrap();
    assert!(check_file(root, input.clone()).unwrap().document.is_none());
    assert!(matches!(
        save_file(&reviews, root, input.clone()),
        Err(Error::ReviewUnavailable)
    ));
    assert!(matches!(
        reviews.save(root, &view.head.operation),
        Err(Error::DraftOwnsReview)
    ));
    let presented = present_file(&reviews, root, input.clone()).unwrap();
    assert_eq!(presented.binding, view.binding);
    assert_eq!(presented.revision, view.head.operation);
    assert_eq!(presented.review.draft, view.review.draft);
    assert!(matches!(presented.review.state, State::Reviewed));
    assert_eq!(fs::read(&materials).unwrap(), unchanged);
    assert!(matches!(
        save_file_at_commit(&reviews, root, input.clone(), || i64::MAX),
        Err(Error::StaleEvidence)
    ));
    assert_eq!(fs::read(&materials).unwrap(), unchanged);
    let receipt = save_file(&reviews, root, input).unwrap();
    assert_eq!(receipt.binding, view.binding);
    assert_eq!(receipt.revision, view.head.operation);
    assert_eq!(receipt.document.content_digest, view.review.content_digest);
    assert_eq!(material_counts(root), (before.0, before.1, before.2 + 1));
    receipt
}

fn capture(label: &str, root: &Path, view: &DraftView, expected: &[&str], receipt: &ExportReceipt) {
    let bytes = read_saved_bytes(root, receipt);
    let Some(base) = std::env::var_os("KAREERO_CV_FILE_TEST_OUTPUT") else {
        return;
    };
    let route = if view.binding.scope.context.panta_context_id.is_some() {
        "panta"
    } else {
        "campaign"
    };
    let output = Path::new(&base).join(format!("{route}-{label}"));
    fs::create_dir(&output).unwrap();
    save_fixture(&output, "ledger.json", &expected);
    save_fixture(&output, "review.json", view);
    save_fixture(&output, "receipt.json", receipt);
    save_fixture(
        &output,
        "check.json",
        &check_file(root, export(view)).unwrap(),
    );
    fs::write(output.join("saved.docx"), bytes).unwrap();
}

#[test]
fn reviewed_membership_files_keep_their_own_claim_words_and_historical_binding() {
    tauri::async_runtime::block_on(async {
        for panta in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let profile =
                InspectionProfile::provision_new(&directory.path().join("synthetic")).unwrap();
            let root = profile.root();
            let original = section_revisions::reviewed_sections(root, panta).await;
            let [hospitality, project, inventory, training] = original.head.order.as_slice() else {
                unreachable!()
            };
            let role = "Synthetic warehouse role";
            let night = "Hospitality at night shift.";
            let day = "Trainer at day shift.";
            let original_words = [
                role,
                night,
                REPEATED,
                PROJECT_WORDS,
                REPEATED,
                REPEATED,
                day,
            ];
            let omitted_words = [role, INVENTORY_WORDS, REPEATED, day, night];
            let restored_words = [
                role,
                INVENTORY_WORDS,
                REPEATED,
                REPEATED,
                PROJECT_WORDS,
                day,
                night,
            ];
            let guarded = [
                root.join("career-profile.sqlite3"),
                root.join("saved-cv-inspection-custody.sqlite3"),
            ];
            let untouched = guarded.each_ref().map(|p| fs::read(p).unwrap());

            let first = reviewed_file(root, &original, &original_words);
            capture("first", root, &original, &original_words, &first);
            let earlier = exact_historical_file(&profile, &first);
            let documents = root.join("career-documents.sqlite3");
            let first_version = fs::read(&documents).unwrap();

            let hidden = membership_save(root, &original, omit(&original, project));
            let moved = membership_save(
                root,
                &hidden,
                request(
                    &hidden,
                    vec![inventory.clone(), training.clone(), hospitality.clone()],
                ),
            );
            let edited = author_occurrence(root, &moved, inventory, 1, INVENTORY_WORDS);
            assert_eq!(fs::read(&documents).unwrap(), first_version);
            let second = reviewed_file(root, &edited, &omitted_words);
            capture("omitted", root, &edited, &omitted_words, &second);
            let held = exact_historical_file(&profile, &second);
            let two_versions = fs::read(&documents).unwrap();

            let adjusted = vec![
                inventory.clone(),
                project.clone(),
                training.clone(),
                hospitality.clone(),
            ];
            let restored =
                membership_save(root, &edited, restore(&edited, project, adjusted.clone()));
            assert_eq!(restored.head.order, adjusted);
            assert_eq!(fs::read(&documents).unwrap(), two_versions);
            let third = reviewed_file(root, &restored, &restored_words);
            capture("restored", root, &restored, &restored_words, &third);
            let completed = exact_historical_file(&profile, &third);
            let later = membership_save(root, &restored, omit(&restored, inventory));
            assert_eq!(later.head.ordinal, restored.head.ordinal + 1);
            assert!(check_file(root, export(&later)).unwrap().document.is_none());
            assert_eq!(material_counts(root).2, 3);

            let stores = [documents, root.join(crate::campaign_materials::FILE)];
            let recorded = stores.each_ref().map(|p| fs::read(p).unwrap());
            let reopened = InspectionProfile::open_provisioned(root, profile.generation()).unwrap();
            let mut versions = std::collections::HashSet::new();
            for (receipt, previous) in [(&first, &earlier), (&second, &held), (&third, &completed)]
            {
                assert!(versions.insert(&receipt.document.file_version_id));
                let recovered = exact_historical_file(&reopened, receipt);
                let historical = recovered.unwrap();
                assert_eq!(
                    historical.version.binding(),
                    previous.as_ref().unwrap().version.binding()
                );
                assert_eq!(historical.adoption, earlier.as_ref().unwrap().adoption);
                save_fixture(
                    root,
                    "file-input.json",
                    &ExportInput {
                        scope: receipt.binding.scope.clone(),
                        draft_id: receipt.binding.draft_id,
                        revision: receipt.revision.clone(),
                    },
                );
                save_fixture(root, "file-version.json", &receipt.document.file_version_id);
                succeeded(child(root, "read-older-authored-file"));
            }
            assert_eq!(recorded, stores.each_ref().map(|p| fs::read(p).unwrap()));
            assert_eq!(untouched, guarded.each_ref().map(|p| fs::read(p).unwrap()));
        }
    });
}
