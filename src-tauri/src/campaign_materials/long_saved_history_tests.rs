use super::super::super::section_membership_reads::append_fixture;
use super::*;
use crate::campaign_materials::Provenance;
use crate::saved_cv_inspection::contract::sha256;
use serde_json::Value;
use std::collections::BTreeMap;

const COLD_ROOT: &str = "KAREERO_LONG_SAVED_HISTORY_ROOT";
const COLD_EXPECTED: &str = "KAREERO_LONG_SAVED_HISTORY_EXPECTED";

#[derive(Deserialize, Serialize)]
struct ExportedFile {
    ordinal: u32,
    references: [Value; 3],
    expected: Value,
}

fn append_prepared_orders(root: &Path, view: &mut DraftView, last: u32) {
    write(root, |db| {
        while view.head.ordinal < last {
            let mut candidate = view.review.draft.clone();
            candidate.request.operation_id = Some(Uuid::new_v4());
            candidate.request.facts.rotate_left(1);
            candidate.facts.rotate_left(1);
            candidate
                .paragraphs
                .retain(|paragraph| !matches!(paragraph.provenance, Provenance::Fact { .. }));
            let order = order_for(&candidate);
            for source in &order {
                candidate.paragraphs.extend(
                    view.review
                        .draft
                        .paragraphs
                        .iter()
                        .filter(|paragraph| {
                            matches!(&paragraph.provenance,
                            Provenance::Fact { id, revision }
                                if id == &source.id && revision == &source.revision)
                        })
                        .cloned(),
                );
            }
            if let Some(membership) = &candidate.section_membership {
                let mut record = json!(membership);
                record["included"] = json!(order);
                candidate.section_membership = Some(serde_json::from_value(record).unwrap());
            }
            view.head = append_fixture(db, view, candidate.clone())?;
            view.review.draft = candidate;
        }
        Ok(())
    })
    .unwrap();
    *view = reopen(root, view);
    assert_eq!(view.head.ordinal, last);
}

fn move_last_section_first(root: &Path, view: &DraftView) -> DraftView {
    let mut order = view.head.order.clone();
    order.rotate_right(1);
    membership_save(root, view, request(view, order))
}

fn save_expected_file(root: &Path, view: &DraftView, withhold_reply: bool) -> ExportedFile {
    let input = export(view);
    let reviews = Reviews::default();
    let before = material_counts(root);
    assert!(check_file(root, input.clone()).unwrap().document.is_none());
    let file_review = present_file(&reviews, root, input.clone()).unwrap();
    assert_eq!(file_review.binding, view.binding);
    assert_eq!(file_review.revision, view.head.operation);
    assert_eq!(file_review.review.draft, view.review.draft);
    assert!(file_review.review.document.is_none());
    let receipt = if withhold_reply {
        // A separate writer delivers no receipt. Recover the exact operation through Check.
        save_fixture(root, "file-input.json", &input);
        succeeded(child(root, "save-draft-file"));
        fs::remove_file(root.join("file-input.json")).unwrap();
        let checked = check_file(root, input).unwrap();
        ExportReceipt {
            binding: checked.binding,
            revision: checked.revision,
            document: checked.document.unwrap(),
            origin: checked.origin.unwrap(),
        }
    } else {
        save_file(&reviews, root, input).unwrap()
    };
    assert_eq!(material_counts(root), (before.0, before.1, before.2 + 1));
    assert_eq!(receipt.binding, view.binding);
    assert_eq!(receipt.revision, view.head.operation);
    assert!(
        matches!(&receipt.origin, FileOrigin::Generated { review } if review == &receipt.revision)
    );

    let bytes = read_saved_bytes(root, &receipt);
    let document = &receipt.document;
    assert_eq!(sha256(&bytes), document.content_digest);
    assert_eq!(file_review.review.content_digest, document.content_digest);
    let scope = &view.binding.scope;
    let context = &scope.context;
    let goal = &context.selection.goal_id;
    let opportunity = match (context.campaign_id, context.panta_context_id) {
        (Some(campaign_id), None) => json!({"kind": "campaign", "campaignId": campaign_id}),
        (None, Some(panta_id)) => json!({"kind": "panta", "pantaContextId": panta_id}),
        _ => panic!("expected one typed opportunity"),
    };
    let history = recorded_review(
        root,
        Uuid::parse_str(goal).unwrap(),
        view.head.operation.operation_id,
    )
    .unwrap()
    .unwrap();
    assert_eq!(history.operation, view.head.operation);
    assert!(matches!(history.state, State::Saved));
    assert_eq!(history.document.as_ref(), Some(document));

    let expected = json!({
        "state": "confirmed",
        "binding": {
            "opportunity": {
                "goalId": goal,
                "context": opportunity,
                "assessmentId": context.assessment_id,
                "vacancyId": context.selection.vacancy_id,
                "postingIndex": context.selection.posting_index,
                "selectionRevision": context.selection.revision,
                "observation": {
                    "authority": scope.publication.identity.authority,
                    "tenant": scope.publication.identity.tenant,
                    "postingId": scope.publication.identity.posting_id,
                    "verificationId": scope.publication.verification_id,
                    "responseSha256": scope.publication.response_sha256,
                    "contentSha256": scope.publication.content_sha256,
                    "textSha256": scope.publication.text_sha256,
                },
            },
            "review": view.head.operation,
            "generatedOrigin": view.head.operation,
            "fileVersionId": document.file_version_id,
            "filename": document.filename,
            "byteLength": bytes.len(),
            "contentDigest": sha256(&bytes),
            "format": "docx",
            "interpretation": "document",
            "lineage": {
                "kind": "draft",
                "claimId": view.head.operation.operation_id,
                "draftId": view.binding.draft_id,
                "root": view.root,
                "revisionId": view.head.operation.operation_id,
                "parentRevisionId": view.head.parent.as_ref().map(|parent| parent.operation_id),
                "exportedReview": view.head.operation,
            },
        },
    });
    println!(
        "Saved revision {}, recovered={withhold_reply}, independently recorded {expected}",
        view.head.ordinal,
    );
    ExportedFile {
        ordinal: view.head.ordinal,
        references: [
            json!({"kind": "draft_receipt", "goalId": goal, "receipt": receipt}),
            json!({"kind": "material_receipt", "goalId": goal, "operation": history.operation, "document": history.document}),
            json!({"kind": "history", "goalId": goal, "operation": history.operation, "document": history.document.unwrap()}),
        ],
        expected,
    }
}

fn inventory(root: &Path) -> BTreeMap<std::path::PathBuf, (u64, u64, String)> {
    use std::os::unix::fs::MetadataExt;
    fn scan(root: &Path, files: &mut BTreeMap<std::path::PathBuf, (u64, u64, String)>) {
        for entry in fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let digest = if metadata.is_dir() {
                scan(&path, files);
                String::new()
            } else {
                assert!(metadata.is_file());
                sha256(&fs::read(&path).unwrap())
            };
            files.insert(path, (metadata.dev(), metadata.ino(), digest));
        }
    }
    let mut files = BTreeMap::new();
    scan(root, &mut files);
    files
}

fn compare_references(root: &Path, files: &[ExportedFile], round: &str) {
    let before = inventory(root);
    let counts = material_counts(root);
    for file in files {
        for reference in &file.references {
            let (actual, reads) = measured_lookup(root, reference);
            let route = &file.expected["binding"]["opportunity"]["context"]["kind"];
            let kind = &reference["kind"];
            println!(
                "{round}: {route} revision {} {kind} => {}, {reads:?}",
                file.ordinal, actual["state"],
            );
            assert_eq!(
                actual, file.expected,
                "{round}: {route} {} {kind}",
                file.ordinal
            );
            // Count the first read and the independent final recheck.
            assert_eq!(reads.material, 2 * file.ordinal as usize);
            assert!(reads.revisions <= 8 * file.ordinal as usize + 4);
        }
    }
    assert_eq!(material_counts(root), counts);
    assert_eq!(inventory(root), before);
}

fn measured_lookup(root: &Path, reference: &Value) -> (Value, historical_row_reads::Counts) {
    let lookup = saved_binding::Lookup::parse("main", reference).unwrap();
    let (actual, reads) = historical_row_reads::measure(|| lookup.read(root));
    (json!(actual), reads)
}

fn copy_profile(source: &Path, destination: &Path) {
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir(&target).unwrap();
            fs::set_permissions(&target, entry.metadata().unwrap().permissions()).unwrap();
            copy_profile(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn revision_at(db: &Connection, draft_id: Uuid, ordinal: u32) -> Revision {
    let record: String = db
        .query_row(
            "SELECT record FROM cv_draft_revisions WHERE draft=? AND ordinal=?",
            params![draft_id.to_string(), ordinal],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&record).unwrap()
}

fn write_test_revision(db: &Connection, revision: &Revision) {
    assert_eq!(
        db.execute(
            "UPDATE cv_draft_revisions SET ordinal=?,record=? WHERE operation=?",
            params![
                revision.ordinal,
                json!(revision).to_string(),
                revision.operation.operation_id.to_string(),
            ],
        )
        .unwrap(),
        1
    );
}

// Recompute the altered record and immediate link so the next row still names an
// exact predecessor. Hash and ordinal checks alone cannot reject these controls.
fn replace_ancestor(db: &Connection, draft: Uuid, ordinal: u32, change: impl FnOnce(&mut Draft)) {
    let old = revision_at(db, draft, ordinal);
    let mut child = revision_at(db, draft, ordinal + 1);
    let parent = revision_at(db, draft, ordinal - 1);
    assert_eq!(child.parent.as_ref(), Some(&old.operation));
    let mut material = crate::campaign_materials::lookup_review_row(db, &old.operation)
        .unwrap()
        .unwrap();
    assert!(!material.save_attempted);
    change(&mut material.draft);
    let prepared = PreparedRevision::new(material.draft, &parent).unwrap();
    assert_ne!(prepared.revision.operation, old.operation);
    assert_eq!(
        db.execute(
            "UPDATE material_reviews SET review_digest=?,draft_digest=?,record=?,docx=?,content_digest=? WHERE operation=?",
            params![prepared.revision.operation.review_digest, prepared.draft_digest, prepared.record,
                prepared.bytes, prepared.content_digest, old.operation.operation_id.to_string()],
        )
        .unwrap(),
        1
    );
    write_test_revision(db, &prepared.revision);
    child.parent = Some(prepared.revision.operation);
    write_test_revision(db, &child);
}

#[derive(Clone, Copy, Debug)]
enum DamagedEvidence {
    MissingEarlierMaterial,
    ChangedEarlierWording,
    InvalidEarlierParent,
    WrongOpportunity,
    ChangedOmissionCapture,
    UnsupportedOrdinal,
}

impl DamagedEvidence {
    fn apply(self, db: &Connection, receipt: &ExportReceipt, ordinal: u32) {
        let draft = receipt.binding.draft_id;
        match self {
            Self::MissingEarlierMaterial => {
                let revision = revision_at(db, draft, 50);
                assert_eq!(
                    db.execute(
                        "DELETE FROM material_reviews WHERE operation=?",
                        [revision.operation.operation_id.to_string()],
                    )
                    .unwrap(),
                    1
                );
            }
            Self::ChangedEarlierWording => replace_ancestor(db, draft, 60, |material| {
                let paragraph = material
                    .paragraphs
                    .iter_mut()
                    .find(|paragraph| paragraph.text == PROJECT_WORDS)
                    .unwrap();
                paragraph.text = "Checked the deliveries against a different list.".to_owned();
            }),
            Self::InvalidEarlierParent => {
                let mut revision = revision_at(db, draft, 70);
                revision.parent = Some(revision_at(db, draft, 68).operation);
                write_test_revision(db, &revision);
            }
            Self::WrongOpportunity => replace_ancestor(db, draft, 80, |material| {
                if material.request.campaign_id.is_some() {
                    material.request.campaign_id = Some(Uuid::new_v4());
                } else {
                    material.request.panta_context_id = Some(Uuid::new_v4());
                }
            }),
            Self::ChangedOmissionCapture => {
                let earlier = revision_at(db, draft, 119);
                replace_ancestor(db, draft, 200, |material| {
                    let mut membership = json!(material.section_membership);
                    membership["omitted"][0]["capturedFrom"] = json!(earlier.operation);
                    material.section_membership = Some(serde_json::from_value(membership).unwrap());
                });
            }
            Self::UnsupportedOrdinal => {
                let mut revision = revision_at(db, draft, ordinal);
                revision.ordinal = u32::MAX;
                revision.parent.as_mut().unwrap().operation_id = Uuid::new_v4();
                write_test_revision(db, &revision);
            }
        }
    }
}

fn retained_document(root: &Path, receipt: &ExportReceipt) -> Vec<u8> {
    DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: receipt.document.file_version_id.clone(),
            filename: receipt.document.filename.clone(),
            content_digest: receipt.document.content_digest.clone(),
        }])
        .unwrap()
        .pop()
        .unwrap()
        .bytes
}

fn compare_damaged_profiles(root: &Path, export: &ExportedFile) {
    use DamagedEvidence::*;

    let receipt: ExportReceipt =
        serde_json::from_value(export.references[0]["receipt"].clone()).unwrap();
    let original_bytes = retained_document(root, &receipt);
    assert_eq!(sha256(&original_bytes), receipt.document.content_digest);
    for damage in [
        MissingEarlierMaterial,
        ChangedEarlierWording,
        InvalidEarlierParent,
        WrongOpportunity,
        ChangedOmissionCapture,
        UnsupportedOrdinal,
    ] {
        let copy = tempfile::tempdir().unwrap();
        let copy = copy.path();
        copy_profile(root, copy);
        assert_eq!(
            measured_lookup(copy, &export.references[2]).0,
            export.expected
        );
        write(copy, |db| {
            damage.apply(db, &receipt, export.ordinal);
            Ok(())
        })
        .unwrap();
        assert_eq!(retained_document(copy, &receipt), original_bytes);
        let before = inventory(copy);
        let counts = material_counts(copy);
        for reference in &export.references {
            let started = Instant::now();
            let (result, reads) = measured_lookup(copy, reference);
            let elapsed = started.elapsed();
            let route = &export.expected["binding"]["opportunity"]["context"]["kind"];
            let kind = &reference["kind"];
            assert_eq!(
                result,
                json!({"state": "unconfirmed", "reason": "evidence_unavailable"}),
                "{damage:?} {kind}",
            );
            println!(
                "damaged {route} revision {} {kind}: {damage:?}, {reads:?}, {elapsed:?}",
                export.ordinal,
            );
            if matches!(damage, UnsupportedOrdinal) {
                assert_eq!(reads.material, 0);
                assert!(reads.revisions <= 3);
            }
        }
        assert_eq!(material_counts(copy), counts);
        assert_eq!(inventory(copy), before);
        assert_eq!(retained_document(copy, &receipt), original_bytes);
    }
}

#[test]
fn saved_files_resolve_after_a_long_editing_history() {
    if let Some(root) = std::env::var_os(COLD_ROOT) {
        let root = Path::new(&root);
        let exports: Vec<ExportedFile> =
            serde_json::from_str(&std::env::var(COLD_EXPECTED).unwrap()).unwrap();
        compare_references(root, &exports, "cold after supersession");
        return;
    }
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let mut view = section_revisions::reviewed_sections(root, panta).await;
            assert_eq!(view.head.ordinal, 2);
            let first_order = view.head.order.clone();
            let target = &first_order[1];
            view = move_last_section_first(root, &view);
            assert_eq!(view.head.ordinal, 3);
            append_prepared_orders(root, &mut view, 120);
            view = membership_save(root, &view, omit(&view, target));
            assert_eq!(view.head.ordinal, 121);
            view = author_occurrence(root, &view, &first_order[2], 1, INVENTORY_WORDS);
            assert_eq!(view.head.ordinal, 122);
            append_prepared_orders(root, &mut view, 127);
            view = move_last_section_first(root, &view);
            assert_eq!(view.head.ordinal, 128);
            let at_cutoff = save_expected_file(root, &view, false);
            compare_references(root, std::slice::from_ref(&at_cutoff), "warm");
            view = move_last_section_first(root, &view);
            assert_eq!(view.head.ordinal, 129);
            let above_cutoff = save_expected_file(root, &view, panta);
            compare_references(root, std::slice::from_ref(&above_cutoff), "warm");
            append_prepared_orders(root, &mut view, 278);
            let mut order = view.head.order.clone();
            order.insert(1, target.clone());
            view = membership_save(root, &view, restore(&view, target, order));
            assert_eq!(view.head.ordinal, 279);
            assert!(
                view.review
                    .draft
                    .paragraphs
                    .iter()
                    .any(|entry| entry.text == PROJECT_WORDS)
            );
            let deep = save_expected_file(root, &view, false);
            compare_references(root, std::slice::from_ref(&deep), "warm");
            let latest = move_last_section_first(root, &view);
            assert_eq!(latest.head.ordinal, 280);
            assert!(
                check_file(root, export(&latest))
                    .unwrap()
                    .document
                    .is_none()
            );
            let exports = [at_cutoff, above_cutoff, deep];
            compare_references(root, &exports, "warm after supersession");
            let module = module_path!().split_once("::").unwrap().1;
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    &format!("{module}::saved_files_resolve_after_a_long_editing_history"),
                    "--nocapture",
                ])
                .env(COLD_ROOT, root)
                .env(COLD_EXPECTED, serde_json::to_string(&exports).unwrap())
                .output()
                .unwrap();
            println!("{}", String::from_utf8_lossy(&output.stdout));
            succeeded(output);
            compare_damaged_profiles(root, &exports[2]);
        }
    });
}

/// Gives the head invented details under this name, as a page would after the
/// person saved them in Career profile, or none for an empty name.
fn set_details(root: &Path, view: &DraftView, name: &str) -> DraftView {
    use crate::contact_details::{self, Details, DocumentDetails, SaveInput, Stored, TypedDetails};
    let replaces = match contact_details::read(root) {
        Stored::Saved { record } => Some(record.revision),
        _ => None,
    };
    contact_details::save(
        root,
        &SaveInput {
            request_id: Uuid::new_v4().to_string(),
            replaces,
            details: TypedDetails {
                name: name.into(),
                email: String::new(),
                phone: String::new(),
                place: String::new(),
                lines: Vec::new(),
            },
        },
    )
    .unwrap();
    let mut input = request(view, view.head.order.clone());
    input.intent = OrderIntent::UseDetails {
        contact_details: DocumentDetails::of(&Details {
            name: (!name.is_empty()).then(|| name.into()),
            ..Details::default()
        }),
    };
    membership_save(root, view, input)
}

#[test]
fn a_long_history_with_new_details_reads_a_fixed_number_of_rows_for_each_revision() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let facts = vec![
            fact(root, "Counted test cartons."),
            fact(root, "Printed destination labels."),
            fact(root, "Checked package weights."),
        ];
        let review = Reviews::default()
            .review(root, material(&adoption, Kind::Cv, facts))
            .unwrap();
        let mut view = selected(root, &review);
        view = move_last_section_first(root, &view);
        // Half of each history stands on the original's block, half on requests.
        for length in [40, 80] {
            append_prepared_orders(root, &mut view, length / 2);
            view = set_details(root, &view, "First Placeholder");
            append_prepared_orders(root, &mut view, length * 3 / 4);
            view = set_details(root, &view, "");
            append_prepared_orders(root, &mut view, length - 2);
            view = set_details(root, &view, "Second Placeholder");
            view = move_last_section_first(root, &view);
            assert_eq!(view.head.ordinal, length);
            let file = save_expected_file(root, &view, false);
            for reference in &file.references {
                let (actual, reads) = measured_lookup(root, reference);
                let kind = &reference["kind"];
                println!("details history of {length}, {kind}: {reads:?}");
                assert_eq!(actual, file.expected, "{length} {kind}");
                let length = length as usize;
                assert_eq!(reads.material, 2 * length, "{length} {kind}");
                assert!(reads.revisions <= 16 * length, "{length} {kind} {reads:?}");
            }
        }
    });
}
