//! The real Campaign and retained Panta journeys, driven by a held native workspace owner.
use super::super::original_export;
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::workspace_birth::MaterialsOwner,
    career_documents::{DocumentFormat, DocumentStore, GeneratedFileBinding, ListedDocumentOrigin},
    saved_cv_inspection::contract::{
        FileFormat, FileInterpretation, OpportunityContext, SavedBinding, SavedLineage, sha256,
    },
    store_file::StoreFile,
};
use std::{collections::BTreeMap, ffi::OsString, os::unix::fs::MetadataExt};

const ORIGINAL_WORDS: [&str; 5] = [
    "Synthetic warehouse role",
    "Counted test cartons.",
    "Recorded the total.",
    "Printed destination labels.",
    "Checked package weights.",
];
const REVERSED_WORDS: [&str; 5] = [
    "Synthetic warehouse role",
    "Checked package weights.",
    "Printed destination labels.",
    "Counted test cartons.",
    "Recorded the total.",
];

#[derive(Eq, PartialEq)]
struct FileSnapshot {
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    bytes: Vec<u8>,
}

// Taken only at settled boundaries, with no SQLite connections open. Comparing
// privately in memory avoids disclosing the contents or paths on failure.
fn snapshot(root: &Path) -> BTreeMap<OsString, FileSnapshot> {
    fs::read_dir(root)
        .expect("read the synthetic workspace inventory")
        .map(|entry| {
            let entry = entry.expect("read a synthetic workspace entry");
            let metadata = fs::symlink_metadata(entry.path()).expect("read entry metadata");
            assert!(metadata.is_file(), "expected a regular workspace file");
            let bytes = fs::read(entry.path()).expect("read a settled workspace file");
            (
                entry.file_name(),
                FileSnapshot {
                    device: metadata.dev(),
                    inode: metadata.ino(),
                    mode: metadata.mode(),
                    links: metadata.nlink(),
                    bytes,
                },
            )
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Sample {
    Short,
    Flowing,
}

fn delivery_records(team: u8) -> impl Iterator<Item = String> {
    (1..=10).map(move |shift| {
        format!("I checked café deliveries for team {team} on shift {shift}. I logged the carton totals and marked fragile stock. I handed the signed inventory to the next supervisor.")
    })
}

impl Sample {
    fn review(
        self,
        root: &Path,
        adoption: &draft_order_fixture::Adoption,
        reviews: &Reviews,
    ) -> Review {
        match self {
            Self::Short => reviewed_synthetic_cv(root, adoption, reviews),
            Self::Flowing => {
                let contributions = (1..=3)
                    .map(|team| {
                        let text = delivery_records(team).collect::<Vec<_>>().join("\n");
                        fact(root, &text)
                    })
                    .collect();
                reviews
                    .review(root, material(adoption, Kind::Cv, contributions))
                    .expect("review all three confirmed delivery logs")
            }
        }
    }

    fn words(self, reversed: bool) -> Vec<String> {
        match self {
            Self::Short => {
                let ordered = if reversed {
                    REVERSED_WORDS
                } else {
                    ORIGINAL_WORDS
                };
                ordered.into_iter().map(str::to_owned).collect()
            }
            Self::Flowing => {
                let teams = if reversed { [3, 2, 1] } else { [1, 2, 3] };
                std::iter::once(ORIGINAL_WORDS[0].to_owned())
                    .chain(teams.into_iter().flat_map(delivery_records))
                    .collect()
            }
        }
    }
}

fn initial(
    owner: &MaterialsOwner<'_>,
    panta: bool,
    published: bool,
    sample: Sample,
) -> (Reviews, DraftView) {
    let root = owner.workspace();
    let reviews = Reviews::default();
    let view = tauri::async_runtime::block_on(async {
        let goal = goal(root);
        let adoption = if published {
            draft_order_fixture::published_original(root, goal, panta).await
        } else if panta {
            draft_order_fixture::retained_panta(root, goal).await
        } else {
            draft_order_fixture::current_campaign(root, goal, "42").await
        };
        selected(root, &sample.review(root, &adoption, &reviews))
    });
    assert!(
        view.head.ordinal == 1,
        "expected the first plain CV revision"
    );
    assert!(
        view.review
            .draft
            .paragraphs
            .iter()
            .map(|p| p.text.as_str())
            .eq(sample.words(false)),
        "the first explicit review must show the expected synthetic words"
    );
    (reviews, view)
}

fn present(root: &Path, reviews: &Reviews, view: &DraftView) -> ExportInput {
    let input = export(view);
    let before = snapshot(root);
    let check = check_file(root, input.clone()).expect("ordinary file Check before Save");
    assert!(
        check.document.is_none() && check.origin.is_none(),
        "unclaimed revision"
    );
    let presented = present_file(reviews, root, input.clone()).expect("explicit CV file review");
    assert!(
        presented.binding == view.binding
            && presented.revision == view.head.operation
            && presented.review.draft == view.review.draft
            && presented.review.content_digest == view.review.content_digest
            && matches!(presented.review.state, super::super::super::State::Reviewed)
            && presented.review.document.is_none(),
        "explicit review must freeze the exact unsaved revision"
    );
    assert!(
        snapshot(root) == before,
        "presenting a file review is read-only"
    );
    input
}

/// The interruption controller uses the first explicitly reviewed draft and
/// takes the actual Save itself at the relevant publication boundary.
pub(super) fn first(owner: &MaterialsOwner<'_>, panta: bool) -> (Reviews, ExportInput) {
    let (reviews, view) = initial(owner, panta, false, Sample::Short);
    let input = present(owner.workspace(), &reviews, &view);
    (reviews, input)
}

fn document_count(root: &Path) -> usize {
    let list = DocumentStore::new(root)
        .list_documents(None)
        .expect("list retained generated files");
    assert!(
        list.next_before.is_none(),
        "small synthetic document inventory"
    );
    assert!(
        list.documents
            .iter()
            .all(|row| matches!(row.origin, ListedDocumentOrigin::Generated)),
        "only explicitly saved synthetic CVs belong to this journey"
    );
    list.documents.len()
}

fn input_for(receipt: &ExportReceipt) -> ExportInput {
    ExportInput {
        scope: receipt.binding.scope.clone(),
        draft_id: receipt.binding.draft_id,
        revision: receipt.revision.clone(),
    }
}

fn checked(root: &Path, receipt: &ExportReceipt) {
    let check = check_file(root, input_for(receipt)).expect("recover ordinary file Check");
    assert!(
        check.binding == receipt.binding
            && check.revision == receipt.revision
            && check.document.as_ref() == Some(&receipt.document)
            && matches!(check.origin, Some(FileOrigin::Generated { review }) if review == receipt.revision),
        "ordinary Check must retain the exact generated receipt"
    );
}

fn assert_receipt(input: &ExportInput, view: &DraftView, receipt: &ExportReceipt) {
    assert!(
        receipt.binding == input.binding()
            && receipt.revision == input.revision
            && receipt.document.content_digest == view.review.content_digest
            && matches!(&receipt.origin, FileOrigin::Generated { review } if review == &input.revision),
        "Save must return the exact explicitly reviewed CV"
    );
}

fn replay(owner: &MaterialsOwner<'_>, receipt: &ExportReceipt, qualified: bool) {
    let root = owner.workspace();
    let before = snapshot(root);
    let counts = material_counts(root);
    let documents = document_count(root);
    let input = input_for(receipt);
    // There is no live presentation in this new Reviews instance. Exact Save
    // replay must resolve the existing file without another claim or import.
    let (ordinary, confirmation) = original_export::save(owner, &Reviews::default(), input.clone());
    let ordinary = ordinary.expect("controlled replay retains the ordinary receipt");
    let expected = encode(receipt).expect("encode the synthetic receipt");
    assert!(
        encode(&ordinary).expect("encode the replayed receipt") == expected,
        "controlled replay must return the same ordinary receipt"
    );
    assert!(
        confirmation.is_ok() == qualified,
        "repeated Save cannot confer provenance"
    );
    let older = save_file(&Reviews::default(), root, input).expect("ordinary exact Save replay");
    assert!(
        encode(&older).expect("encode ordinary replay") == expected,
        "ordinary replay must still return the same version"
    );
    checked(root, receipt);
    assert!(
        material_counts(root) == counts,
        "Save replay created another Materials row"
    );
    assert!(
        document_count(root) == documents,
        "Save replay imported another document"
    );
    assert!(
        snapshot(root) == before,
        "Save replay rewrote workspace files"
    );
}

fn save_controlled(
    owner: &MaterialsOwner<'_>,
    reviews: &Reviews,
    view: &DraftView,
) -> ExportReceipt {
    let root = owner.workspace();
    let counts = material_counts(root);
    let documents = document_count(root);
    let input = present(root, reviews, view);
    let (receipt, result) = original_export::save(owner, reviews, input.clone());
    let receipt = receipt.expect("actual controlled CV Save");
    assert!(
        result.is_ok(),
        "controlled Save must complete native evidence"
    );
    assert_receipt(&input, view, &receipt);
    assert!(
        material_counts(root) == (counts.0, counts.1, counts.2 + 1),
        "only the real new file claim may be added by Save"
    );
    assert!(
        document_count(root) == documents + 1,
        "one real generated file version"
    );
    replay(owner, &receipt, true);
    receipt
}

fn next_revision(
    root: &Path,
    current: &DraftView,
    order: Vec<FactReference>,
    restore_from: Option<&Operation>,
) -> DraftView {
    let mut input = request(current, order);
    if let Some(revision) = restore_from {
        input.intent = OrderIntent::Restore {
            revision: revision.clone(),
        };
    }
    let staged = stage(root, input).expect("stage real order operation");
    let settled = settle(root, &staged).expect("save real order operation");
    assert!(
        matches!(settled.outcome, SaveOutcome::Committed { .. }),
        "commit next revision"
    );
    let next = reopen(root, current);
    assert!(
        next.binding == current.binding
            && next.head.parent.as_ref() == Some(&current.head.operation)
            && next.head.ordinal == current.head.ordinal + 1
            && next.head.operation != current.head.operation,
        "later work must produce a distinct revision of the same draft"
    );
    next
}

/// The first three receipts qualify; the fourth is deliberately issued by the
/// older ordinary writer, even though its bytes duplicate the second receipt.
pub(super) fn issue(owner: &MaterialsOwner<'_>, panta: bool) -> Vec<ExportReceipt> {
    let root = owner.workspace();
    let materials = StoreFile::bind(root, super::super::super::FILE, true)
        .expect("bind the newly initialized Materials store");
    let witness = materials.witness().expect("original Materials witness");
    let (reviews, initial) = initial(owner, panta, false, Sample::Short);
    let input = export(&initial);
    let before = snapshot(root);
    let (ordinary, confirmation) = original_export::save(owner, &Reviews::default(), input);
    assert!(
        matches!(ordinary, Err(Error::ReviewUnavailable)),
        "Save requires explicit review"
    );
    assert!(
        confirmation.is_err(),
        "implicit Save cannot acquire evidence"
    );
    assert!(
        snapshot(root) == before,
        "unreviewed Save changed the workspace"
    );

    let original = save_controlled(owner, &reviews, &initial);
    let reversed = next_revision(
        root,
        &initial,
        initial.head.order.iter().rev().cloned().collect(),
        None,
    );
    let changed = save_controlled(owner, &reviews, &reversed);
    let restored = next_revision(
        root,
        &reversed,
        initial.head.order.clone(),
        Some(&initial.head.operation),
    );
    let equal = save_controlled(owner, &reviews, &restored);
    let older = next_revision(
        root,
        &restored,
        reversed.head.order.clone(),
        Some(&reversed.head.operation),
    );

    let ordinary_input = present(root, &reviews, &older);
    let counts = material_counts(root);
    let documents = document_count(root);
    let ordinary = save_file(&reviews, root, ordinary_input.clone()).expect("ordinary writer Save");
    assert_receipt(&ordinary_input, &older, &ordinary);
    assert!(
        material_counts(root) == (counts.0, counts.1, counts.2 + 1)
            && document_count(root) == documents + 1,
        "ordinary Save uses the same claim and import path"
    );
    replay(owner, &ordinary, false);
    replay(owner, &original, true);
    assert!(
        materials
            .witness()
            .expect("recheck Materials after ordinary and controlled work")
            == witness,
        "initial bound database must survive the normal catalogue upgrade and later work"
    );
    vec![original, changed, equal, ordinary]
}

fn anchor_for(receipt: &ExportReceipt) -> HistoryAnchor {
    HistoryAnchor {
        goal_id: Uuid::parse_str(&receipt.binding.scope.context.selection.goal_id)
            .expect("synthetic goal identity"),
        review: receipt.revision.clone(),
    }
}

fn compare_words(
    root: &Path,
    reference: serde_json::Value,
    binding: &SavedBinding,
    stored: &Stored,
    words: &[impl AsRef<str>],
) {
    let comparison = saved_binding::Lookup::parse("main", &reference)
        .expect("parse the exact ordinary comparison request")
        .compare(root);
    let response = serde_json::to_value(comparison).expect("encode ordinary comparison");
    assert!(
        response["state"] == "matches" && response["binding"] == json!(binding),
        "ordinary comparison must recover this exact version"
    );
    let paragraphs = response["paragraphs"]
        .as_array()
        .expect("compared paragraphs");
    assert!(
        paragraphs
            .iter()
            .map(|p| p["text"].as_str())
            .eq(words.iter().map(|word| Some(word.as_ref()))),
        "compared DOCX must retain the exact intended paragraph order"
    );
    assert!(
        paragraphs.len() == stored.draft.paragraphs.len()
            && paragraphs
                .iter()
                .zip(&stored.draft.paragraphs)
                .all(|(actual, retained)| {
                    actual["text"] == retained.text
                        && actual["source"] == json!(retained.provenance)
                        && actual["equivalent"] == false
                }),
        "every compared occurrence must also agree with its retained review"
    );
}

fn assert_binding(
    binding: &SavedBinding,
    receipt: &ExportReceipt,
    initial: &ExportReceipt,
    parent: Option<&ExportReceipt>,
) {
    let scope = &receipt.binding.scope;
    let context = match (scope.context.campaign_id, scope.context.panta_context_id) {
        (Some(id), None) => OpportunityContext::Campaign {
            campaign_id: id.to_string(),
        },
        (None, Some(id)) => OpportunityContext::Panta {
            panta_context_id: id.to_string(),
        },
        _ => panic!("expected a single frozen opportunity context"),
    };
    let opportunity = &binding.opportunity;
    let publication = &scope.publication;
    assert!(
        opportunity.context == context
            && opportunity.goal_id == scope.context.selection.goal_id
            && opportunity.assessment_id == scope.context.assessment_id.to_string()
            && opportunity.vacancy_id == scope.context.selection.vacancy_id
            && opportunity.selection_revision == scope.context.selection.revision
            && opportunity.posting_index
                == scope
                    .context
                    .selection
                    .posting_index
                    .map(|index| u32::try_from(index).expect("posting index"))
            && opportunity.observation.verification_id == publication.verification_id.to_string()
            && opportunity.observation.authority == publication.identity.authority
            && opportunity.observation.tenant == publication.identity.tenant
            && opportunity.observation.posting_id == publication.identity.posting_id
            && opportunity.observation.response_sha256 == publication.response_sha256
            && opportunity.observation.content_sha256 == publication.content_sha256
            && opportunity.observation.text_sha256 == publication.text_sha256,
        "saved opportunity must preserve the exact frozen source and selection"
    );
    assert!(
        binding.review.operation_id == receipt.revision.operation_id.to_string()
            && binding.review.review_digest == receipt.revision.review_digest
            && binding.generated_origin == binding.review
            && binding.file_version_id == receipt.document.file_version_id
            && binding.filename == receipt.document.filename
            && binding.format == FileFormat::Docx
            && binding.interpretation == FileInterpretation::Document
            && binding.byte_length == u64::from(receipt.document.byte_length)
            && binding.content_digest == receipt.document.content_digest,
        "binding must name the exact generated file and review"
    );
    let SavedLineage::Draft {
        claim_id,
        draft_id,
        root,
        revision_id,
        parent_revision_id,
        exported_review,
    } = &binding.lineage
    else {
        panic!("draft Save must establish draft lineage");
    };
    assert!(
        claim_id == &binding.review.operation_id
            && draft_id == &receipt.binding.draft_id.to_string()
            && root.operation_id == initial.revision.operation_id.to_string()
            && root.review_digest == initial.revision.review_digest
            && revision_id == &binding.review.operation_id
            && *parent_revision_id == parent.map(|prior| prior.revision.operation_id.to_string())
            && exported_review == &binding.review,
        "lineage must identify the exact claim, original draft and immediate parent"
    );
}

fn recover_one(
    owner: &MaterialsOwner<'_>,
    receipts: &[ExportReceipt],
    index: usize,
    sample: Sample,
) -> Stored {
    let root = owner.workspace();
    let receipt = &receipts[index];
    let words = sample.words(!index.is_multiple_of(2));
    let anchor = anchor_for(receipt);
    let history = Reviews::default()
        .list_goal(root, anchor.goal_id, None, Some(anchor.review.operation_id))
        .expect("read exact goal History");
    let [saved] = history.reviews.as_slice() else {
        panic!("expected one exact History entry");
    };
    assert!(
        matches!(saved.state, super::super::super::State::Saved)
            && saved.operation == receipt.revision
            && saved.document.as_ref() == Some(&receipt.document),
        "History must retain the exact saved version"
    );
    let stored = lookup_in_test(root, &receipt.revision);
    assert!(
        stored.save_attempted
            && stored.draft == saved.draft
            && stored.digest == receipt.document.content_digest
            && sha256(&stored.bytes) == stored.digest,
        "retained material must agree with the exact History review and bytes"
    );
    let claim: (String, String) = read(root, |db| {
        db.query_row(
            "SELECT draft,review_digest FROM cv_draft_file_claims WHERE operation=?",
            [receipt.revision.operation_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| Error::StoreUnavailable)
    })
    .expect("read the original Save claim")
    .expect("Materials store");
    assert!(
        claim.0 == receipt.binding.draft_id.to_string()
            && claim.1 == receipt.revision.review_digest,
        "the real committed claim must bind this revision and draft"
    );
    // Independently ask the ordinary Documents resolver to cross-check the native
    // import token, expected bytes, document origin and duplicate relationship.
    let operation = receipt.revision.operation_id.to_string();
    let (file, bytes) = DocumentStore::new(root)
        .read_saved_campaign_cv(GeneratedFileBinding {
            format: DocumentFormat::Word,
            operation: &operation,
            review_digest: &receipt.revision.review_digest,
            token: &stored.token,
            filename: &receipt.document.filename,
            content_digest: &stored.digest,
            bytes: &stored.bytes,
        })
        .expect("recover exact generated Documents import");
    assert!(
        file == receipt.document && bytes == stored.bytes,
        "original import must agree byte for byte"
    );
    assert!(
        file.format == "docx"
            && file.interpretation == "document"
            && file.parent_version_id.is_none(),
        "original generated DOCX metadata"
    );
    checked(root, receipt);

    let document = saved.document.as_ref().expect("History generated document");
    for (entry, reference) in [
        (
            SavedCvEntry::Receipt(receipt),
            json!({"kind":"draft_receipt", "goalId":anchor.goal_id, "receipt":receipt}),
        ),
        (
            SavedCvEntry::History {
                anchor: &anchor,
                document,
            },
            json!({"kind":"history", "goalId":anchor.goal_id, "operation":anchor.review, "document":document}),
        ),
    ] {
        let ordinary =
            read_historical_saved_cv(root, entry).expect("ordinary historical file resolution");
        let binding = ordinary.version.binding();
        assert_binding(
            binding,
            receipt,
            &receipts[0],
            index.checked_sub(1).map(|i| &receipts[i]),
        );
        assert!(
            ordinary.token == stored.token,
            "ordinary source must retain the original native token"
        );
        let original = original_export::verify(owner, entry);
        if index < 3 {
            let verified = original.expect("confirm the original saved CV from its exact entry");
            assert!(
                verified.version.binding() == binding
                    && verified.adoption == ordinary.adoption
                    && verified.token == stored.token,
                "native original evidence, ordinary historical resolution and real import must agree"
            );
        } else {
            assert!(
                original.is_err(),
                "an ordinary writer's earlier claim remains unqualified"
            );
        }
        compare_words(root, reference, binding, &stored, &words);
    }
    stored
}

fn reject_crossed_entries(owner: &MaterialsOwner<'_>, receipts: &[ExportReceipt]) {
    // A qualified peer or an unqualified ordinary peer may have exactly equal
    // bytes. Neither can stand in for the other generated version or operation.
    for (source, peer) in [(0, 2), (2, 0), (1, 3), (3, 1)] {
        let source = &receipts[source];
        let peer = &receipts[peer];
        let crossed = ExportReceipt {
            binding: source.binding.clone(),
            revision: source.revision.clone(),
            document: peer.document.clone(),
            origin: FileOrigin::Generated {
                review: source.revision.clone(),
            },
        };
        let anchor = anchor_for(source);
        for entry in [
            SavedCvEntry::Receipt(&crossed),
            SavedCvEntry::History {
                anchor: &anchor,
                document: &peer.document,
            },
        ] {
            assert!(
                original_export::verify(owner, entry).is_err(),
                "equal bytes cannot substitute for a different file version"
            );
        }
    }

    let receipt = &receipts[0];
    let mut wrong = ExportReceipt {
        binding: receipt.binding.clone(),
        revision: receipt.revision.clone(),
        document: receipt.document.clone(),
        origin: FileOrigin::Generated {
            review: receipt.revision.clone(),
        },
    };
    wrong.binding.scope.publication.verification_id = Uuid::new_v4();
    assert!(
        original_export::verify(owner, SavedCvEntry::Receipt(&wrong)).is_err(),
        "a changed frozen source is not this saved CV"
    );
    wrong.binding = receipt.binding.clone();
    wrong.binding.draft_id = Uuid::new_v4();
    assert!(
        original_export::verify(owner, SavedCvEntry::Receipt(&wrong)).is_err(),
        "the wrong draft cannot claim this operation"
    );
    let mut anchor = anchor_for(receipt);
    anchor.goal_id = Uuid::new_v4();
    assert!(
        original_export::verify(
            owner,
            SavedCvEntry::History {
                anchor: &anchor,
                document: &receipt.document
            }
        )
        .is_err(),
        "a different goal's History cannot claim this file"
    );
}

/// A new reader has only the prior receipts and the already held existing owner.
/// It must resolve the earlier files following newer work without modifying state.
pub(super) fn recover(owner: &MaterialsOwner<'_>, receipts: &[ExportReceipt]) {
    recover_sample(owner, receipts, Sample::Short)
}

pub(super) fn recover_sample(
    owner: &MaterialsOwner<'_>,
    receipts: &[ExportReceipt],
    sample: Sample,
) {
    assert!(
        receipts.len() == 4,
        "expected three controlled Saves and one ordinary Save"
    );
    let root = owner.workspace();
    let before = snapshot(root);
    let materials = StoreFile::bind(root, super::super::super::FILE, true)
        .expect("bind retained Materials store");
    let witness = materials.witness().expect("retained Materials witness");
    let counts = material_counts(root);
    assert!(
        counts.2 == 4 && document_count(root) == 4,
        "only the four explicit Saves exist"
    );
    let mut recovered = Vec::new();
    for (index, receipt) in receipts.iter().enumerate() {
        assert!(
            receipt.binding == receipts[0].binding
                && receipts[..index].iter().all(|earlier| {
                    earlier.revision != receipt.revision
                        && earlier.document.file_version_id != receipt.document.file_version_id
                }),
            "each Save must retain a distinct operation and document version"
        );
        let stored = recover_one(owner, receipts, index, sample);
        assert!(
            recovered
                .iter()
                .all(|earlier: &Stored| earlier.token != stored.token),
            "each operation has its own native import token"
        );
        recovered.push(stored);
    }
    for (original, duplicate) in [(0, 2), (1, 3)] {
        assert!(
            recovered[original].bytes == recovered[duplicate].bytes
                && receipts[original].document.duplicate_of.is_none()
                && receipts[duplicate].document.duplicate_of.as_ref()
                    == Some(&receipts[original].document.file_version_id),
            "equal bytes must retain separate versions and their actual duplicate relationship"
        );
    }
    assert!(
        recovered[0].bytes != recovered[1].bytes,
        "reordered words must create a different DOCX"
    );
    reject_crossed_entries(owner, receipts);
    assert!(
        materials.witness().expect("recheck retained Materials") == witness
            && material_counts(root) == counts
            && document_count(root) == 4
            && snapshot(root) == before,
        "cold recovery and refusals may not change workspace files or import anything"
    );
}

/// The ordinary published account calls the same Save entry as the main window,
/// without passing a controlled owner or a provenance trace to the Save caller.
pub(super) fn issue_published(root: &Path, panta: bool, sample: Sample) -> Vec<ExportReceipt> {
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::with_published_materials;
    assert!(!panta || sample == Sample::Short);
    let (reviews, initial) =
        with_published_materials(root, true, |owner| initial(owner, panta, true, sample))
            .expect("open the independently published original");
    let before = snapshot(root);
    assert!(matches!(
        save_file_with_published_owner(&Reviews::default(), root, export(&initial)),
        Err(Error::ReviewUnavailable)
    ));
    assert!(snapshot(root) == before);
    let save = |view: &DraftView| {
        let input = present(root, &reviews, view);
        let receipt = save_file_with_published_owner(&reviews, root, input.clone())
            .expect("ordinary eligible Save");
        assert_receipt(&input, view, &receipt);
        checked(root, &receipt);
        let before = snapshot(root);
        let replay = save_file_with_published_owner(&Reviews::default(), root, input)
            .expect("ordinary Save replay");
        assert!(encode(&replay).unwrap() == encode(&receipt).unwrap());
        assert!(snapshot(root) == before);
        with_published_materials(root, false, |owner| {
            assert!(original_export::verify(owner, SavedCvEntry::Receipt(&receipt)).is_ok());
        })
        .expect("verify qualified receipt from the original publication");
        receipt
    };
    let original = save(&initial);
    let reversed = next_revision(
        root,
        &initial,
        initial.head.order.iter().rev().cloned().collect(),
        None,
    );
    let changed = save(&reversed);
    let restored = next_revision(
        root,
        &reversed,
        initial.head.order.clone(),
        Some(&initial.head.operation),
    );
    let equal = save(&restored);
    assert!(
        original.document.content_digest == equal.document.content_digest
            && original.document.file_version_id != equal.document.file_version_id
    );
    assert!(changed.document.content_digest != original.document.content_digest);
    let older = next_revision(
        root,
        &restored,
        reversed.head.order.clone(),
        Some(&reversed.head.operation),
    );
    let ordinary_input = present(root, &reviews, &older);
    let ordinary =
        save_file(&reviews, root, ordinary_input.clone()).expect("earlier ordinary writer Save");
    assert_receipt(&ordinary_input, &older, &ordinary);
    let before = snapshot(root);
    let replay = save_file_with_published_owner(&Reviews::default(), root, ordinary_input)
        .expect("ordinary replay stays available");
    assert!(encode(&replay).unwrap() == encode(&ordinary).unwrap());
    assert!(snapshot(root) == before);
    with_published_materials(root, false, |owner| {
        assert!(original_export::verify(owner, SavedCvEntry::Receipt(&ordinary)).is_err());
    })
    .expect("ordinary claim leaves the original owner readable");
    vec![original, changed, equal, ordinary]
}

/// Separate current writer process on the same positively published original.
/// Preparation is completed before announcing readiness to the supervisor.
pub(super) fn qualify_writer(root: &Path, receipts: &[ExportReceipt], route: &str, order: &str) {
    use super::{
        reservation_writer_arm, reservation_writer_finish, reservation_writer_pause,
        reservation_writer_ready,
    };
    let receipt = receipts.last().unwrap();
    let current = read_draft(
        root,
        ReadInput {
            context: receipt.binding.scope.context.clone(),
            draft_id: Some(receipt.binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    let reviews = Reviews::default();
    let mut generic = current.review.draft.request.clone();
    generic.operation_id = Some(Uuid::new_v4());
    let action: Box<dyn Fn() -> Result<(), Error> + '_> = match route {
        "review" => Box::new(|| reviews.review(root, generic.clone()).map(|_| ())),
        "legacy-file" => {
            let reviewed = reviews.review(root, generic).unwrap();
            reviews.present(root, &reviewed.operation).unwrap();
            Box::new(move || reviews.save(root, &reviewed.operation).map(|_| ()))
        }
        "draft-stage" => {
            let input = request(&current, current.head.order.iter().rev().cloned().collect());
            Box::new(move || stage(root, input.clone()).map(|_| ()))
        }
        "draft-save" => {
            let input = request(&current, current.head.order.iter().rev().cloned().collect());
            let staged = stage(root, input).unwrap();
            Box::new(move || {
                settle(root, &staged).map(|result| {
                    assert!(matches!(result.outcome, SaveOutcome::Committed { .. }));
                })
            })
        }
        "draft-file" | "published-file" => {
            let next = next_revision(
                root,
                &current,
                current.head.order.iter().rev().cloned().collect(),
                None,
            );
            let input = export(&next);
            let file = check_file(root, input.clone()).unwrap();
            assert!(file.document.is_none());
            present_file(&reviews, root, input.clone()).unwrap();
            Box::new(move || {
                {
                    if route == "published-file" {
                        save_file_with_published_owner(&reviews, root, input.clone())
                    } else {
                        save_file(&reviews, root, input.clone())
                    }
                }
                .map(|_| ())
            })
        }
        "letter-draft" | "letter-file" => {
            use super::super::super::{
                letter_draft,
                standalone_letter::{ActiveAnchor, Vacancy},
            };
            generic.kind = Kind::Letter;
            let reviewed = reviews.review(root, generic).unwrap();
            let request = &reviewed.draft.request;
            let vacancy = match (request.campaign_id, request.panta_context_id) {
                (Some(campaign_id), None) => Vacancy::Campaign { campaign_id },
                (None, Some(panta_context_id)) => Vacancy::Panta { panta_context_id },
                _ => panic!("expected one retained source"),
            };
            let anchor = ActiveAnchor {
                vacancy,
                assessment: request.assessment_id,
                selection: request.selection.clone(),
                original: reviewed.operation,
            };
            let input: letter_draft::SaveInput = serde_json::from_value(json!({
                "anchor": anchor, "requestId": Uuid::new_v4(), "expectedParent": null,
                "wording": {"opening": "Synthetic reviewed opening", "motivation": "", "closing": ""}
            })).unwrap();
            if route == "letter-draft" {
                Box::new(move || {
                    letter_draft::save(root, input.clone()).map(|result| {
                        assert_eq!(
                            serde_json::to_value(result).unwrap()["outcome"]["status"],
                            "saved"
                        );
                    })
                })
            } else {
                use letter_draft::file::{
                    self, FileSaveInput, ReviewInput,
                    presentation::{ActiveView, Presentations},
                };
                let saved = serde_json::to_value(letter_draft::save(root, input).unwrap()).unwrap();
                assert_eq!(saved["outcome"]["status"], "saved");
                let selected =
                    json!({"anchor":anchor,"revisionId":saved["outcome"]["revision"]["id"]});
                let selected_input: ReviewInput = serde_json::from_value(selected.clone()).unwrap();
                let views = Presentations::default();
                let generation = Uuid::new_v4();
                views
                    .set_active(Some(ActiveView {
                        applicant: Uuid::new_v4(),
                        generation,
                        window: "main".into(),
                        root: root.to_owned(),
                        profile: StoreFile::bind(root, super::super::super::FILE, true)
                            .unwrap()
                            .witness()
                            .unwrap()
                            .0,
                    }))
                    .unwrap();
                views.allow_controlled_presentation();
                let id = Uuid::new_v4();
                let continuing = std::cell::Cell::new(false);
                Box::new(move || {
                    let shown = serde_json::to_value(views.review_with_access(
                        root,
                        "main",
                        Some(generation),
                        Some(Uuid::new_v4()),
                        selected_input.clone(),
                        crate::campaign_materials::prepared_letter::OriginalAccess::plain(),
                    )?)
                    .unwrap();
                    assert_eq!(shown["canSave"], true);
                    let token = serde_json::from_value(shown["presentation"].clone()).unwrap();
                    let input: FileSaveInput = serde_json::from_value(json!({
                        "review":selected,"requestId":id,"reviewDigest":shown["file"]["reviewDigest"]
                    })).unwrap();
                    let result = file::save_presented(
                        root,
                        &views,
                        "main",
                        Some(token),
                        input,
                        continuing.replace(true),
                    )?;
                    if serde_json::to_value(result).unwrap()["status"] == "saved" {
                        Ok(())
                    } else {
                        Err(Error::ReviewUnavailable)
                    }
                })
            }
        }
        _ => panic!("unknown reservation writer route"),
    };
    let material = root.join(super::super::super::FILE);
    // No raw main-file descriptor is retained when the actual domain operation starts.
    let before = fs::read(&material).unwrap();
    reservation_writer_ready();
    reservation_writer_arm(root, order == "writer-first");
    let result = action();
    let boundaries = reservation_writer_finish();
    assert!(
        boundaries.0 > 0,
        "current writer never reached an observed reservation boundary"
    );
    let after = fs::read(&material).unwrap();
    if order == "guard-first" {
        assert!(
            result.is_err() && boundaries.1 == 0 && before == after,
            "held original must exclude the actual writer without changing Materials"
        );
        reservation_writer_pause("WRITER BLOCKED");
        reservation_writer_arm(root, false);
        let recovered = action();
        let released = reservation_writer_finish();
        assert!(
            recovered.is_ok() && released.1 > 0 && fs::read(&material).unwrap() != before,
            "the same native writer must be able to commit only after release"
        );
    } else {
        assert!(matches!(order, "baseline" | "writer-first"));
        assert!(
            result.is_ok() && boundaries.1 > 0 && before != after,
            "the same native writer must really commit after release"
        );
    }
}

fn later_head(root: &Path, original: &ExportReceipt) -> DraftView {
    read_draft(
        root,
        ReadInput {
            context: original.binding.scope.context.clone(),
            draft_id: Some(original.binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap()
}

fn checked_receipt(root: &Path, input: ExportInput) -> ExportReceipt {
    let found = check_file(root, input.clone()).unwrap();
    assert_eq!(found.binding, input.binding());
    assert_eq!(found.revision, input.revision);
    let receipt = ExportReceipt {
        binding: found.binding,
        revision: found.revision,
        document: found.document.expect("the actual confirmed Word file"),
        origin: found.origin.expect("the generated original"),
    };
    checked(root, &receipt);
    receipt
}

/// The exact later revision and its original are checked in a fresh process.
/// The independently observed ordinary document is also checked via History;
/// only an actual published winner can acquire additional original evidence.
pub(super) fn cold_later_file(root: &Path, receipts: &[ExportReceipt], route: &str) {
    use crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::with_published_materials;
    assert!(matches!(route, "draft-file" | "published-file"));
    let qualified = route == "published-file";
    let digest = with_published_materials(root, false, |owner| {
        let earlier = &receipts[0];
        let original = recover_one(owner, receipts, 0, Sample::Short);
        let head = later_head(root, earlier);
        assert!(head.head.ordinal >= 5);
        let current = checked_receipt(root, export(&head));
        let parent = checked_receipt(root, ExportInput {
            scope: head.binding.scope.clone(), draft_id: head.binding.draft_id,
            revision: head.head.parent.clone().unwrap(),
        });
        assert_ne!(current.document.file_version_id, earlier.document.file_version_id);
        assert_ne!(current.revision, earlier.revision);
        let stored = lookup_in_test(root, &current.revision);
        assert!(stored.save_attempted && stored.token != original.token);
        let anchor = anchor_for(&current);
        let history = Reviews::default().list_goal(root, anchor.goal_id, None, Some(anchor.review.operation_id)).unwrap();
        let [saved] = history.reviews.as_slice() else { panic!("expected one later History entry") };
        assert!(matches!(saved.state, super::super::super::State::Saved)
            && saved.document.as_ref() == Some(&current.document) && saved.operation == current.revision);
        let words = if head.head.ordinal % 2 == 1 { ORIGINAL_WORDS } else { REVERSED_WORDS };
        for (entry, reference) in [
            (SavedCvEntry::Receipt(&current), json!({"kind":"draft_receipt", "goalId":anchor.goal_id, "receipt":current})),
            (SavedCvEntry::History { anchor: &anchor, document: &current.document },
             json!({"kind":"history", "goalId":anchor.goal_id, "operation":anchor.review, "document":current.document})),
        ] {
            let ordinary = read_historical_saved_cv(root, entry).unwrap();
            let binding = ordinary.version.binding();
            assert_binding(binding, &current, earlier, Some(&parent));
            assert_eq!(ordinary.token, stored.token);
            let proof = original_export::verify(owner, entry);
            assert_eq!(proof.is_ok(), qualified);
            if let Ok(verified) = proof {
                assert_eq!(verified.version.binding(), binding);
                assert_eq!(verified.token, stored.token);
            }
            compare_words(root, reference, binding, &stored, &words);
        }
        sha256(&serde_json::to_vec(&current).unwrap())
    }).expect("independent reopening of both Word versions");
    super::reservation_writer_pause(&format!("WRITER COLD {digest}"));
}

/// Exercise only the actual Save entry points, keeping draft preparation and
/// each deliberate Save separated at observable native boundaries.
pub(super) fn qualify_later_file(
    root: &Path,
    receipts: &[ExportReceipt],
    route: &str,
    order: &str,
) {
    use super::{reservation_writer_arm, reservation_writer_finish, reservation_writer_pause};
    use std::io::Write;
    assert!(matches!(route, "draft-file" | "published-file"));
    assert!(matches!(order, "baseline" | "writer-first" | "guard-first"));
    checked(root, &receipts[0]);
    let current = later_head(root, &receipts[0]);
    let next = next_revision(
        root,
        &current,
        current.head.order.iter().rev().cloned().collect(),
        None,
    );
    let reviews = Reviews::default();
    let input = export(&next);
    let prepare = || {
        let check = check_file(root, input.clone()).unwrap();
        assert!(check.document.is_none() && check.origin.is_none());
        let presented = present_file(&reviews, root, input.clone()).unwrap();
        assert!(
            presented.binding == next.binding
                && presented.revision == next.head.operation
                && presented.review.draft == next.review.draft
                && presented.review.document.is_none()
        );
    };
    prepare();
    let operation = input.revision.operation_id;
    let input_digest = sha256(&serde_json::to_vec(&input).unwrap());
    reservation_writer_pause(&format!("WRITER PREPARED {operation} {input_digest}"));
    let material = root.join(super::super::super::FILE);
    let before = fs::read(&material).unwrap();
    let action = || {
        if route == "published-file" {
            save_file_with_published_owner(&reviews, root, input.clone())
        } else {
            save_file(&reviews, root, input.clone())
        }
    };
    reservation_writer_arm(root, order == "writer-first");
    let mut result = action();
    let boundaries = reservation_writer_finish();
    // The published winner borrows an already qualified marker handle.
    // The ordinary path opens the store and checks the schema before the claim.
    let completed = if route == "published-file" {
        (1, 1)
    } else {
        (3, 2)
    };
    if order == "guard-first" {
        // A held owner leaves the published dispatcher on the ordinary fallback.
        assert!(matches!(&result, Err(Error::StoreUnavailable)) && boundaries == (2, 0));
        assert_eq!(fs::read(&material).unwrap(), before);
        assert!(check_file(root, input.clone()).unwrap().document.is_none());
        reservation_writer_pause("WRITER BLOCKED StoreUnavailable");
        // A new deliberate Save is armed only by the supervisor after the
        // previous caller returned definite refusal and the guard has left.
        prepare();
        reservation_writer_arm(root, false);
        result = action();
        assert_eq!(reservation_writer_finish(), completed);
    } else {
        assert_eq!(boundaries, completed);
    }
    let saved = result.expect("the actual later Word Save must complete");
    assert_receipt(&input, &next, &saved);
    assert_ne!(
        saved.document.file_version_id,
        receipts[0].document.file_version_id
    );
    assert_ne!(fs::read(&material).unwrap(), before);
    checked(root, &saved);
    checked(root, &receipts[0]);
    println!(
        "WRITER SAVED {}",
        sha256(&serde_json::to_vec(&saved).unwrap())
    );
    std::io::stdout().flush().unwrap();
}

#[test]
fn the_flowing_original_is_reviewed_before_reordering_whole_contributions() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let review = Sample::Flowing.review(root, &adoption, &reviews);
        let first = selected(root, &review);
        assert_eq!(first.head.order.len(), 3);
        let changed = next_revision(
            root,
            &first,
            first.head.order.iter().rev().cloned().collect(),
            None,
        );
        let restored = next_revision(
            root,
            &changed,
            first.head.order.clone(),
            Some(&first.head.operation),
        );
        for (view, reversed) in [(&first, false), (&changed, true), (&restored, false)] {
            let actual: Vec<_> = view
                .review
                .draft
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect();
            assert_eq!(actual.len(), 31);
            assert_eq!(actual[0], "Synthetic warehouse role");
            for (index, record) in actual[1..].iter().enumerate() {
                let team = if reversed {
                    3 - index / 10
                } else {
                    1 + index / 10
                };
                let shift = 1 + index % 10;
                assert_eq!(
                    *record,
                    format!(
                        "I checked café deliveries for team {team} on shift {shift}. I logged the carton totals and marked fragile stock. I handed the signed inventory to the next supervisor."
                    )
                );
            }
            assert_eq!(actual, Sample::Flowing.words(reversed));
            assert_ne!(actual, Sample::Short.words(reversed));
        }
    });
}
