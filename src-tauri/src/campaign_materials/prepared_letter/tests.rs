//! Exercise the real material operation under the original applicant's writing store.
use super::*;
use crate::applicant_enrollment_review::local_letter_test_owner as owner;
use crate::campaign_materials::{
    letter_draft::{self, file, recovery},
    local_letter::{Applicability, Style},
    standalone_letter::{
        self, ActiveAnchor, HistoryAnchor, OriginalLetter, Vacancy, tests::letter_fixture,
    },
};
use crate::career_documents::{DocumentMember, DocumentOrigin, DocumentStore, StoredDocument};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read};

fn material_count(root: &Path) -> i64 {
    let store = store(root, false).unwrap().unwrap();
    store
        .db
        .query_row("SELECT COUNT(*) FROM material_reviews", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn claimed(root: &Path, operation: &Operation) -> (String, Vec<u8>) {
    let store = store(root, false).unwrap().unwrap();
    store
        .db
        .query_row(
            "SELECT record,docx FROM material_reviews WHERE operation=? AND review_digest=?",
            params![operation.operation_id.to_string(), operation.review_digest],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

fn application(root: &Path) -> Request {
    let mut request = tauri::async_runtime::block_on(letter_fixture(root, false)).request;
    request.operation_id = Some(Uuid::new_v4());
    request.language = "it".into();
    request
}

const PERSONAL_OPENING: &str = "Desidero presentare la mia candidatura.";

fn word_bytes(root: &Path, document: &StoredDocument, operation: &Operation) -> Vec<u8> {
    let member = DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: document.file_version_id.clone(),
            filename: document.filename.clone(),
            content_digest: document.content_digest.clone(),
        }])
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        member.origin,
        DocumentOrigin::Generated {
            review_operation: operation.operation_id.to_string(),
            review_digest: operation.review_digest.clone(),
        }
    );
    assert_eq!(member.bytes.len(), document.byte_length as usize);
    assert_eq!(
        format!("{:x}", Sha256::digest(&member.bytes)),
        document.content_digest
    );
    member.bytes
}

fn word_paragraphs(bytes: &[u8]) -> Vec<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml.split("<w:t xml:space=\"preserve\">")
        .skip(1)
        .map(|part| {
            part.split_once("</w:t>")
                .unwrap()
                .0
                .replace("&gt;", ">")
                .replace("&lt;", "<")
                .replace("&amp;", "&")
        })
        .collect()
}

fn material_and_document_bytes(root: &Path) -> (Vec<u8>, Vec<u8>) {
    (
        std::fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
        std::fs::read(root.join(crate::career_documents::FILE)).unwrap(),
    )
}

mod active_document;

struct EditedProof {
    query: Value,
    file: file::FileSaveInput,
}

fn exercise_personal_opening(
    applicant: &owner::Fixture,
    request: &Request,
    original: &Review,
    intent: &Intent,
    original_document: &StoredDocument,
    frozen: &(String, Vec<u8>),
) -> EditedProof {
    let (config, root) = (&applicant.config, &applicant.root);
    let operation = &original.operation;
    let projection = original.local_letter.as_deref().unwrap();
    assert!(request.panta_context_id.is_none());
    let anchor = ActiveAnchor {
        vacancy: Vacancy::Campaign {
            campaign_id: request.campaign_id.unwrap(),
        },
        assessment: request.assessment_id,
        selection: request.selection.clone(),
        original: operation.clone(),
    };
    let goal = Uuid::parse_str(&anchor.selection.goal_id).unwrap();
    let history_anchor = || HistoryAnchor {
        goal,
        original: operation.clone(),
    };
    let draft_history = || recovery::History {
        goal,
        original: operation.clone(),
        before: None,
    };

    // The historical letter and its separately saved Word document are open
    // under the same retained owner even though the direction was withdrawn.
    let original_held = with_original(Some(config), root, operation, |access| {
        let active = standalone_letter::read_active_with_access(root, anchor.clone(), access)?;
        let OriginalLetter::Editable {
            original,
            draft_revision: None,
        } = active
        else {
            panic!("the original applicant should be able to edit the retained letter");
        };
        assert_eq!(original.operation, *operation);
        assert_eq!(original.local_letter.as_deref(), Some(projection));
        assert_eq!(original.document.as_ref(), Some(original_document));
        assert!(matches!(original.state, State::Saved));
        assert_eq!(
            serde_json::to_value(&original).unwrap(),
            serde_json::to_value(standalone_letter::read_history_with_access(
                root,
                history_anchor(),
                access
            )?)
            .unwrap()
        );
        assert!(word_bytes(root, original_document, operation) == frozen.1);
        Ok(serde_json::to_value(original).unwrap())
    })
    .unwrap();

    // One authored opening changes; the other two person-authored slots and
    // the already reviewed local letter stay exactly as they were.
    let empty = json!({"opening":"","motivation":"","closing":""});
    let wording = json!({"opening":PERSONAL_OPENING,"motivation":"","closing":""});
    let edit = Uuid::new_v4();
    let input: letter_draft::SaveInput = serde_json::from_value(json!({
        "anchor":anchor,"requestId":edit,"expectedParent":null,"wording":wording
    }))
    .unwrap();
    let query = json!({
        "goal":goal,"original":operation,"requestId":edit,"expectedParent":null,"wording":wording
    });
    let recover_edit = || serde_json::from_value::<recovery::Request>(query.clone()).unwrap();
    let document_count = DocumentStore::new(root)
        .list_documents(None)
        .unwrap()
        .documents
        .len();
    let before = material_and_document_bytes(root);
    assert!(letter_draft::save(root, input.clone()).is_err());
    assert!(standalone_letter::read_active(root, anchor.clone()).is_err());
    assert!(standalone_letter::read_history(root, history_anchor()).is_err());
    assert!(recovery::history(root, draft_history()).is_err());
    assert!(recovery::check(root, recover_edit()).is_err());
    assert!(recovery::continue_save(root, recover_edit()).is_err());
    assert!(material_and_document_bytes(root) == before);

    let saved = with_original(Some(config), root, operation, |access| {
        Ok(
            serde_json::to_value(letter_draft::save_with_access(root, input.clone(), access)?)
                .unwrap(),
        )
    })
    .unwrap();
    assert_eq!(saved["requestId"], json!(edit));
    assert_eq!(saved["original"], json!(operation));
    assert_eq!(saved["intended"], wording);
    assert_eq!(saved["outcome"]["status"], "saved");
    let revision = &saved["outcome"]["revision"];
    let revision_id = Uuid::parse_str(revision["id"].as_str().unwrap()).unwrap();
    assert_eq!(revision["original"], json!(operation));
    assert_eq!(revision["parent"], Value::Null);
    assert_eq!(revision["ordinal"], 1);
    assert_eq!(revision["author"], "local_person");
    assert_eq!(revision["before"], empty);
    assert_eq!(revision["wording"], wording);
    assert_eq!(revision["changedSlots"], json!(["opening"]));
    assert!(claimed(root, operation) == *frozen);

    let held = material_and_document_bytes(root);
    // Acquire fresh historical authority for this exact persisted revision.
    // Neither history nor a recovered Save grants admission to a new file.
    with_original(Some(config), root, operation, |access| {
        let active = standalone_letter::read_active_with_access(root, anchor.clone(), access)?;
        let OriginalLetter::Editable {
            original,
            draft_revision: Some(draft),
        } = active
        else {
            panic!("the approved owner should reopen the exact personal revision");
        };
        assert_eq!(serde_json::to_value(original).unwrap(), original_held);
        assert_eq!(serde_json::to_value(draft).unwrap(), *revision);
        let history = standalone_letter::read_history_with_access(root, history_anchor(), access)?;
        assert_eq!(serde_json::to_value(history).unwrap(), original_held);
        let list = serde_json::to_value(recovery::history_with_access(
            root,
            draft_history(),
            access,
        )?)
        .unwrap();
        assert_eq!(list["saves"], json!([saved]));
        assert_eq!(list["nextBefore"], Value::Null);
        let checked =
            serde_json::to_value(recovery::check_with_access(root, recover_edit(), access)?)
                .unwrap();
        assert_eq!(checked["result"]["save"], saved);
        let resumed = serde_json::to_value(recovery::continue_save_with_access(
            root,
            recover_edit(),
            access,
        )?)
        .unwrap();
        assert_eq!(resumed, checked);
        assert_eq!(
            serde_json::to_value(letter_draft::save_with_access(root, input.clone(), access)?)
                .unwrap(),
            saved
        );
        Ok(())
    })
    .unwrap();
    assert!(material_and_document_bytes(root) == held);

    let selected: file::ReviewInput = serde_json::from_value(json!({
        "anchor":anchor,"revisionId":revision_id
    }))
    .unwrap();
    assert!(file::review(root, selected.clone()).is_err());
    let passive = with_original(Some(config), root, operation, |access| {
        Ok(
            serde_json::to_value(file::review_with_access(root, selected.clone(), access)?)
                .unwrap(),
        )
    })
    .unwrap();
    assert_eq!(passive["status"], "current");
    assert_eq!(passive["canSave"], false);
    assert!(passive.get("presentation").is_none());
    let reviewed = &passive["file"];
    assert_eq!(reviewed["contents"]["revision"], *revision);
    assert_eq!(reviewed["contents"]["localLetter"], json!(projection));
    assert_eq!(reviewed["contents"]["facts"], json!(request.facts));
    assert_eq!(reviewed["contents"]["narrative"], json!(request.narrative));
    assert!(material_and_document_bytes(root) == held);

    let file_request = Uuid::new_v4();
    let file_input: file::FileSaveInput = serde_json::from_value(json!({
        "review":selected,"requestId":file_request,"reviewDigest":reviewed["reviewDigest"]
    }))
    .unwrap();
    assert!(file::check(root, file_input.clone()).is_err());
    assert!(file::finish(root, file_input.clone()).is_err());
    let unobserved = with_original(Some(config), root, operation, |access| {
        Ok(
            serde_json::to_value(file::check_with_access(root, file_input.clone(), access)?)
                .unwrap(),
        )
    })
    .unwrap();
    assert_eq!(unobserved["status"], "not_observed");
    assert_eq!(unobserved["file"], *reviewed);
    assert!(material_and_document_bytes(root) == held);
    let retained = json!({
        "input":{"action":"recover_local_letter","request":request,"intent":intent},
        "expected":{"status":"found","review":original},
    });
    let stored =
        active_document::claim_once(applicant, &selected, reviewed, file_request, &retained);
    assert_eq!(stored["status"], "saved");
    assert_eq!(stored["requestId"], json!(file_request));
    assert_eq!(stored["file"], *reviewed);
    let origin: Operation = serde_json::from_value(stored["origin"].clone()).unwrap();
    assert_eq!(origin.operation_id, file_request);
    assert_eq!(json!(origin.review_digest), reviewed["reviewDigest"]);
    let document: StoredDocument = serde_json::from_value(stored["document"].clone()).unwrap();
    assert_ne!(document.file_version_id, original_document.file_version_id);
    assert_ne!(document.content_digest, original_document.content_digest);
    assert_eq!(document.filename, "Cover letter.docx");
    assert_eq!(json!(document.filename), reviewed["filename"]);
    assert_eq!(document.format, "docx");
    assert_eq!(
        DocumentStore::new(root)
            .list_documents(None)
            .unwrap()
            .documents
            .len(),
        document_count + 1
    );
    let public = stored.to_string();
    for secret in [
        "Use short sentences.",
        "applicantId",
        "ownerScope",
        "directionEvidence",
    ] {
        assert!(!public.contains(secret));
    }
    assert_eq!(json!(document.content_digest), reviewed["contentDigest"]);
    assert_eq!(json!(document.byte_length), reviewed["byteLength"]);

    let after = material_and_document_bytes(root);
    let actual = with_original(Some(config), root, operation, |access| {
        let checked =
            serde_json::to_value(file::check_with_access(root, file_input.clone(), access)?)
                .unwrap();
        assert_eq!(checked, stored);
        let finished =
            serde_json::to_value(file::finish_with_access(root, file_input.clone(), access)?)
                .unwrap();
        assert_eq!(finished, stored);
        let original_read =
            standalone_letter::read_history_with_access(root, history_anchor(), access)?;
        assert_eq!(serde_json::to_value(original_read).unwrap(), original_held);
        let active = standalone_letter::read_active_with_access(root, anchor.clone(), access)?;
        let OriginalLetter::Editable {
            draft_revision: Some(draft),
            ..
        } = active
        else {
            panic!("the approved applicant should reopen the saved edit");
        };
        assert_eq!(serde_json::to_value(draft).unwrap(), *revision);
        assert!(word_bytes(root, original_document, operation) == frozen.1);
        Ok(word_bytes(root, &document, &origin))
    })
    .unwrap();
    let mut expected = word_paragraphs(&frozen.1);
    assert!(expected.len() > 2);
    assert!(
        !expected
            .iter()
            .any(|paragraph| paragraph == PERSONAL_OPENING)
    );
    match projection.letter.version {
        crate::campaign_materials::local_letter::WriterVersion::V1 => {
            expected.insert(1, PERSONAL_OPENING.into())
        }
        crate::campaign_materials::local_letter::WriterVersion::V2 => {
            expected[1] = PERSONAL_OPENING.into()
        }
    }
    assert_eq!(word_paragraphs(&actual), expected);
    assert!(claimed(root, operation) == *frozen);

    assert!(letter_draft::save(root, input).is_err());
    assert!(standalone_letter::read_active(root, anchor).is_err());
    assert!(standalone_letter::read_history(root, history_anchor()).is_err());
    assert!(recovery::history(root, draft_history()).is_err());
    assert!(recovery::check(root, recover_edit()).is_err());
    assert!(recovery::continue_save(root, recover_edit()).is_err());
    assert!(file::review(root, selected).is_err());
    assert!(file::check(root, file_input.clone()).is_err());
    assert!(file::finish(root, file_input.clone()).is_err());
    assert!(
        file::save_presented(
            root,
            &file::presentation::Presentations::default(),
            "main",
            None,
            file_input.clone(),
            false
        )
        .is_err()
    );
    assert_eq!(
        DocumentStore::new(root)
            .list_documents(None)
            .unwrap()
            .documents
            .len(),
        document_count + 1
    );
    assert!(material_and_document_bytes(root) == after);

    EditedProof {
        query,
        file: file_input,
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn the_same_letter_and_word_file_survive_a_direction_change_and_a_new_review_session() {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let mut request = application(root);
    let original = owner::save_short(&applicant);
    let prior = material_count(root);
    let initial = expected(config, root, &request).unwrap();
    active_document::check_choice(root, config, &request, &initial);
    assert!(matches!(initial.direction, PublicDirection::Applied { .. }));
    assert_eq!(material_count(root), prior);
    let reviews = Reviews::default();
    assert_eq!(json!(initial.intent)["version"], "v2");
    let before_lookup = material_and_document_bytes(root);
    active_document::look_for_preparation(root, config, &request, &initial.intent, None);
    assert!(
        recover(config, root, &request, &initial.intent)
            .unwrap()
            .is_none()
    );
    assert_eq!(material_count(root), prior);
    assert!(before_lookup == material_and_document_bytes(root));

    // Obtain an outstanding first-writer intent using the earlier serialization,
    // with an independent operation on the same sources and direction.
    let mut earlier = request.clone();
    earlier.operation_id = Some(Uuid::new_v4());
    let first_intent = preparation::with_current(config, root, |guard| {
        with_sources(root, &earlier, None, |draft, _| {
            guard.original_expectation(inputs(&draft))
        })
    })
    .unwrap();
    let next = expected(config, root, &earlier).unwrap();
    let mut forged = json!(first_intent);
    forged["version"] = json!("v2");
    let crossed: Intent = serde_json::from_value(forged).unwrap();
    assert_ne!(crossed, next.intent);
    assert!(recover(config, root, &earlier, &crossed).is_err());
    assert!(prepare(&reviews, config, root, &earlier, &crossed).is_err());
    assert!(
        recover(config, root, &earlier, &first_intent)
            .unwrap()
            .is_none()
    );
    assert_eq!(material_count(root), prior);

    let review = prepare(&reviews, config, root, &request, &initial.intent).unwrap();
    let operation = &review.operation;
    assert_eq!(operation.operation_id, request.operation_id.unwrap());
    let local = review.local_letter.as_deref().unwrap();
    assert_eq!(local.direction, initial.direction);
    assert_eq!(local.letter.style, Style::ShortSentences);
    let snapshot = serde_json::to_value(&review).unwrap();
    assert!(snapshot.get("localLetter").is_some());
    let public = snapshot.to_string();
    for secret in [
        "Use short sentences.",
        "applicantId",
        "ownerScope",
        "expected",
        "directionEvidence",
    ] {
        assert!(!public.contains(secret));
    }
    let frozen = claimed(root, operation);
    assert!(frozen.0.contains("Use short sentences."));
    assert_eq!(frozen.1, original_bytes(&local.letter, None).unwrap());
    let document = String::from_utf8_lossy(&frozen.1);
    for text in [
        &request.facts[0].wording,
        &request.narrative.as_ref().unwrap().excerpt,
    ] {
        assert_eq!(document.matches(text.as_str()).count(), 1);
    }
    assert_eq!(material_count(root), prior + 1);
    assert!(reviews.review(root, request.clone()).is_err());
    assert!(reviews.present(root, operation).is_err());
    assert!(reviews.save(root, operation).is_err());
    let legacy = prepare(&reviews, config, root, &earlier, &first_intent).unwrap();
    let legacy_operation = &legacy.operation;
    let legacy_snapshot = json!(legacy);
    assert_eq!(legacy_snapshot["localLetter"]["letter"]["version"], "v1");
    assert_eq!(snapshot["localLetter"]["letter"]["version"], "v2");
    assert!(recover(config, root, &earlier, &next.intent).is_err());
    assert!(prepare(&reviews, config, root, &earlier, &next.intent).is_err());
    let mut foreign = earlier.clone();
    foreign.selection.goal_id = Uuid::new_v4().to_string();
    assert!(recover(config, root, &foreign, &first_intent).is_err());
    let earlier_bytes = claimed(root, legacy_operation);
    let unchanged = material_and_document_bytes(root);
    active_document::look_for_preparation(root, config, &request, &initial.intent, Some(&snapshot));
    assert!(material_and_document_bytes(root) == unchanged);
    // The first Prepare may have completed after an empty Check. Retrying
    // converges on that operation and leaves both documents unchanged.
    let late = prepare(&Reviews::default(), config, root, &request, &initial.intent).unwrap();
    assert_eq!(json!(late), snapshot);
    assert_eq!(material_count(root), prior + 2);
    assert!(claimed(root, operation) == frozen);

    owner::withdraw(&applicant, &original, Uuid::new_v4()).unwrap();
    let reopened = Reviews::default();
    // Start the retry after its first empty lookup. The other caller has now
    // finished and the direction has been withdrawn before this admission.
    let stable = material_and_document_bytes(root);
    let winner =
        prepare_after_miss(&reopened, config, root, &request, &initial.intent, None).unwrap();
    assert_eq!(json!(winner), snapshot);
    assert!(prepare_after_miss(&reopened, config, root, &earlier, &next.intent, None).is_err());
    assert!(save(&reopened, config, root, operation).is_err());
    assert!(material_and_document_bytes(root) == stable);
    active_document::recover_original(root, config, &request, &initial.intent, &snapshot);
    let recovered = prepare(&reopened, config, root, &request, &initial.intent).unwrap();
    assert_eq!(serde_json::to_value(&recovered).unwrap(), snapshot);
    assert!(save(&reopened, config, root, operation).is_err());
    let presented = present(&reopened, config, root, operation).unwrap();
    assert_eq!(serde_json::to_value(&presented).unwrap(), snapshot);
    let stored = save(&reopened, config, root, operation).unwrap();
    assert_eq!(stored.content_digest, review.content_digest);
    assert_eq!(
        check(config, root, operation).unwrap(),
        Some(stored.clone())
    );
    assert_eq!(
        save(&Reviews::default(), config, root, operation).unwrap(),
        stored
    );
    assert_eq!(claimed(root, operation), frozen);
    let after_save = present(&reopened, config, root, operation).unwrap();
    assert_eq!(after_save.document.as_ref(), Some(&stored));
    let edited = exercise_personal_opening(
        &applicant,
        &request,
        &after_save,
        &initial.intent,
        &stored,
        &frozen,
    );
    active_document::look_for_preparation(
        root,
        config,
        &earlier,
        &first_intent,
        Some(&legacy_snapshot),
    );
    active_document::look_for_preparation(
        root,
        config,
        &request,
        &initial.intent,
        Some(&json!(after_save)),
    );
    let old_replay = prepare(&reopened, config, root, &earlier, &first_intent).unwrap();
    assert_eq!(json!(old_replay), legacy_snapshot);
    assert!(save(&reopened, config, root, legacy_operation).is_err());
    let presented_legacy = present(&reopened, config, root, legacy_operation).unwrap();
    assert_eq!(json!(presented_legacy), legacy_snapshot);
    let earlier_document = save(&reopened, config, root, legacy_operation).unwrap();
    assert_eq!(earlier_document.content_digest, legacy.content_digest);
    assert!(word_bytes(root, &earlier_document, legacy_operation) == earlier_bytes.1);
    let saved_legacy = present(&reopened, config, root, legacy_operation).unwrap();
    assert_eq!(saved_legacy.document.as_ref(), Some(&earlier_document));
    exercise_personal_opening(
        &applicant,
        &earlier,
        &saved_legacy,
        &first_intent,
        &earlier_document,
        &earlier_bytes,
    );
    assert!(claimed(root, legacy_operation) == earlier_bytes);
    assert!(claimed(root, operation) == frozen);
    assert_eq!(material_count(root), prior + 2);

    let another = Uuid::new_v4();
    request.operation_id = Some(another);
    assert!(prepare(&reopened, config, root, &request, &initial.intent).is_err());
    let later = expected(config, root, &request).unwrap();
    assert!(matches!(later.direction, PublicDirection::Withdrawn { .. }));
    let regular = prepare(&reopened, config, root, &request, &later.intent).unwrap();
    let current = regular.local_letter.unwrap();
    assert_eq!(current.letter.style, Style::Regular);
    assert_eq!(current.letter.applicability, Applicability::Withdrawn);
    assert_ne!(regular.content_digest, review.content_digest);
    assert_eq!(material_count(root), prior + 3);
    owner::retire(&applicant);
    assert!(recover(config, root, &earlier, &first_intent).is_err());
    assert!(present(&reopened, config, root, operation).is_err());
    assert!(check(config, root, operation).is_err());
    assert!(save(&reopened, config, root, operation).is_err());
    let retired = material_and_document_bytes(root);
    assert!(
        with_original(Some(config), root, operation, |access| {
            recovery::check_with_access(
                root,
                serde_json::from_value(edited.query.clone()).unwrap(),
                access,
            )
        })
        .is_err()
    );
    assert!(
        with_original(Some(config), root, operation, |access| {
            file::check_with_access(root, edited.file.clone(), access)
        })
        .is_err()
    );
    assert!(
        with_original(Some(config), root, operation, |access| {
            file::finish_with_access(root, edited.file, access)
        })
        .is_err()
    );
    assert!(material_and_document_bytes(root) == retired);
    assert_eq!(claimed(root, operation), frozen);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_changed_direction_precedes_the_material_operation_and_does_not_claim_a_result() {
    let applicant = owner::initialized();
    let (config, root) = (&applicant.config, &applicant.root);
    let request = application(root);
    let reviews = Reviews::default();
    let prior = material_count(root);
    let empty = expected(config, root, &request).unwrap();
    assert_eq!(empty.direction, PublicDirection::VerifiedEmpty);
    let revision = owner::save_short(&applicant);
    assert!(prepare(&reviews, config, root, &request, &empty.intent).is_err());
    let initial = expected(config, root, &request).unwrap();
    let mut changed = request.clone();
    changed.language = "fr-CH".into();
    assert!(prepare(&reviews, config, root, &changed, &initial.intent).is_err());
    changed.kind = Kind::Cv;
    assert!(expected(config, root, &changed).is_err());
    owner::withdraw(&applicant, &revision, Uuid::new_v4()).unwrap();
    assert!(prepare(&reviews, config, root, &request, &initial.intent).is_err());
    assert_eq!(material_count(root), prior);
    let older = reviews.review(root, request.clone()).unwrap();
    assert!(older.local_letter.is_none());
    assert!(
        serde_json::to_value(older)
            .unwrap()
            .get("localLetter")
            .is_none()
    );
    assert!(prepare(&reviews, config, root, &request, &initial.intent).is_err());
    assert_eq!(material_count(root), prior + 1);
}
