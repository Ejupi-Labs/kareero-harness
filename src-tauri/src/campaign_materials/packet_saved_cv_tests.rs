use super::*;
use crate::{
    campaign_document_packet::{
        self as packet,
        saved_cv::{CompareLookup, Lookup, Reason, Reference, Reply},
    },
    campaign_materials::{self, NarrativeChoice, Provenance, storage_schema::Catalogue},
    career_documents::{self, DocumentStore, StoredDocument},
};
use serde_json::Value;
use std::collections::BTreeMap;

#[path = "packet_saved_cv_tests/authored.rs"]
mod authored;

#[path = "packet_saved_cv_tests/membership.rs"]
mod membership;

const REPEATED: &str = "Checked the same delivery.";
const DOCUMENT_NAME: &str = "CV variant.docx";
const PACKETS: &str = "campaign-document-packets.sqlite3";

fn files(root: &Path) -> BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| (entry.file_name(), fs::read(entry.path()).unwrap()))
        .collect()
}

fn identify(root: &Path, reference: &Value) -> Value {
    read(root, &json!({"input": reference}))
}

fn read(root: &Path, envelope: &Value) -> Value {
    let reply = match Lookup::parse("main", envelope) {
        Ok(lookup) => lookup.read(root),
        Err(reason) => Reply::unavailable(reason),
    };
    serde_json::to_value(reply).unwrap()
}

fn compare_input(reference: &Value, review: &Value) -> Value {
    json!({"input": {
        "reference": reference,
        "material": {"operation": review["operation"], "document": review["document"]}
    }})
}

fn compare(root: &Path, envelope: &Value) -> Value {
    let reply = match CompareLookup::parse("main", envelope) {
        Ok(lookup) => lookup.read(root),
        Err(reason) => Reply::unavailable(reason),
    };
    serde_json::to_value(reply).unwrap()
}

fn unavailable(reason: &str) -> Value {
    json!({"state": "unavailable", "reason": reason})
}

fn assert_unavailable(reply: Value) {
    let reason = reply["reason"].as_str().unwrap();
    assert!(matches!(
        reason,
        "reference_unavailable"
            | "packet_unconfirmed"
            | "unsupported_original"
            | "review_unconfirmed"
            | "file_unconfirmed"
            | "unsupported_document"
            | "workspace_unavailable"
    ));
    assert_eq!(reply, unavailable(reason));
}

fn original_bytes(root: &Path, document: &StoredDocument) -> Vec<u8> {
    Connection::open(root.join(career_documents::FILE))
        .unwrap()
        .query_row(
            "SELECT bytes FROM document_versions WHERE version_id=?",
            [&document.file_version_id],
            |row| row.get(0),
        )
        .unwrap()
}

fn import(root: &Path, filename: &str, body: Vec<u8>, interpretation: &str) -> StoredDocument {
    let inspected = career_documents::inspect(filename, body).unwrap();
    DocumentStore::new(root)
        .import(
            &inspected,
            &inspected.metadata().token,
            &inspected.metadata().content_digest,
            interpretation,
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap()
}

fn member(document: &StoredDocument, role: packet::Role) -> packet::Member {
    packet::Member {
        role,
        file_version_id: document.file_version_id.clone(),
        filename: document.filename.clone(),
        content_digest: document.content_digest.clone(),
    }
}

struct Fixture {
    goal: Uuid,
    campaign: Uuid,
    first: Review,
    second: Review,
    first_doc: StoredDocument,
    second_doc: StoredDocument,
    packet: packet::Receipt,
    later_packet: packet::Receipt,
}

impl Fixture {
    fn reference(&self, index: usize) -> Value {
        json!({
            "packet": self.packet,
            "memberIndex": index,
            "entry": {
                "goalId": self.goal, "campaignId": self.campaign,
                "vacancyId": self.packet.selection().vacancy_id
            }
        })
    }

    fn saved_review(&self, root: &Path, review: &Review) -> Value {
        let retained = Reviews::default()
            .list_goal(root, self.goal, None, Some(review.operation.operation_id))
            .unwrap();
        assert_eq!(retained.reviews.len(), 1);
        assert!(matches!(
            retained.reviews[0].state,
            crate::campaign_materials::State::Saved
        ));
        json!(retained.reviews[0])
    }

    fn check(&self, root: &Path, index: usize, review: &Review) {
        let reference = self.reference(index);
        let expected = self.saved_review(root, review);
        let before = files(root);
        assert_eq!(
            identify(root, &reference),
            json!({"state":"confirmed","reference":reference,"review":expected})
        );
        let paragraphs: Vec<_> = review.draft.paragraphs.iter().map(|paragraph| json!({
            "style": if matches!(paragraph.provenance, Provenance::Opportunity) { "title" } else { "body" },
            "text": paragraph.text,
            "source": paragraph.provenance,
            "equivalent": false
        })).collect();
        assert_eq!(
            paragraphs.iter().filter(|p| p["text"] == REPEATED).count(),
            3
        );
        assert_eq!(
            compare(root, &compare_input(&reference, &expected)),
            json!({"state":"matches","reference":reference,"review":expected,"paragraphs":paragraphs})
        );
        assert_eq!(before, files(root));
    }

    fn legacy_reader_refuses(&self, root: &Path, review: &Review, document: &StoredDocument) {
        let before = files(root);
        for kind in ["material_receipt", "history"] {
            let input = json!({"kind":kind,"goalId":self.goal,
                "operation":review.operation,"document":document});
            let lookup = saved_binding::Lookup::parse("main", &input).unwrap();
            assert_eq!(json!(lookup.read(root))["state"], "unconfirmed");
            let lookup = saved_binding::Lookup::parse("main", &input).unwrap();
            assert_eq!(json!(lookup.compare(root))["state"], "unavailable");
        }
        assert_eq!(before, files(root));
    }
}

async fn fixture(root: &Path, current_catalogue: bool) -> Fixture {
    if current_catalogue {
        let other = draft_order_fixture::current_campaign(root, goal(root), "41").await;
        selected(
            root,
            &reviewed_synthetic_cv(root, &other, &Reviews::default()),
        );
    }
    let goal_id = goal(root);
    let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
    let Scope::Campaign(campaign_id) = adoption.scope else {
        panic!("expected Campaign");
    };
    let narrative = import(
        root,
        "Narrative.txt",
        REPEATED.as_bytes().to_vec(),
        "narrative",
    );
    let mut request = material(
        &adoption,
        Kind::Cv,
        vec![
            fact(root, REPEATED),
            fact(root, &format!("{REPEATED}\nPrepared the second crate.")),
        ],
    );
    request.narrative = Some(NarrativeChoice {
        file_version_id: narrative.file_version_id,
        content_digest: narrative.content_digest,
        excerpt: REPEATED.into(),
    });
    let reviews = Reviews::default();
    let first = reviews.review(root, request.clone()).unwrap();
    let first_doc = reviews.save(root, &first.operation).unwrap();
    request.operation_id = Some(Uuid::new_v4());
    let second = reviews.review(root, request).unwrap();
    let second_doc = reviews.save(root, &second.operation).unwrap();
    assert_ne!(first.operation, second.operation);
    assert_ne!(first_doc.file_version_id, second_doc.file_version_id);
    assert_eq!(first_doc.filename, DOCUMENT_NAME);
    assert_eq!(first_doc.filename, second_doc.filename);
    assert_eq!(first_doc.content_digest, second_doc.content_digest);
    let bytes = original_bytes(root, &first_doc);
    assert_eq!(bytes, original_bytes(root, &second_doc));

    let provided = import(root, DOCUMENT_NAME, bytes, "document");
    let pdf = import(
        root,
        "Other.pdf",
        b"%PDF-1.7\nSynthetic other".to_vec(),
        "document",
    );
    let mut members = vec![
        member(&first_doc, packet::Role::Cv),
        member(&second_doc, packet::Role::Cv),
        member(&provided, packet::Role::Cv),
        member(&pdf, packet::Role::Other),
    ];
    let packets = packet::Reviews::default();
    let reviewed = packets
        .review(
            root,
            campaign_id,
            adoption.assessment,
            &adoption.selection,
            &members,
        )
        .unwrap();
    let original = packets.save(root, &reviewed.operation).unwrap();
    members.swap(0, 1);
    let reviewed = packets
        .review(
            root,
            campaign_id,
            adoption.assessment,
            &adoption.selection,
            &members,
        )
        .unwrap();
    let later_packet = packets.save(root, &reviewed.operation).unwrap();
    assert_ne!(original.operation, later_packet.operation);
    let catalogue = campaign_materials::storage_schema::recognize(
        &Connection::open(root.join(campaign_materials::FILE)).unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalogue,
        if current_catalogue {
            Catalogue::CvDraft
        } else {
            Catalogue::Legacy
        }
    );
    Fixture {
        goal: goal_id,
        campaign: campaign_id,
        first,
        second,
        first_doc,
        second_doc,
        packet: original,
        later_packet,
    }
}

#[test]
fn original_generic_campaign_packet_reads_both_catalogues_without_draft_claims() {
    tauri::async_runtime::block_on(async {
        for current in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let fixture = fixture(root, current).await;
            fixture.check(root, 0, &fixture.first);
            fixture.check(root, 1, &fixture.second);
            fixture.legacy_reader_refuses(root, &fixture.first, &fixture.first_doc);
            fixture.legacy_reader_refuses(root, &fixture.second, &fixture.second_doc);
            let draft = selected(root, &fixture.first);
            assert!(check_file(root, export(&draft)).unwrap().document.is_none());
            let reversed = draft.head.order.iter().rev().cloned().collect();
            let changed = stage(root, request(&draft, reversed)).unwrap();
            settle(root, &changed).unwrap();
            assert_ne!(reopen(root, &draft).head.operation, fixture.first.operation);
            draft_order_fixture::retain_newer_observation(root, fixture.campaign, false);
            fixture.check(root, 0, &fixture.first);
            fixture.check(root, 1, &fixture.second);
            fixture.legacy_reader_refuses(root, &fixture.first, &fixture.first_doc);
        }
    });
}

#[test]
fn saved_two_file_packet_retains_its_wording_while_the_exact_draft_changes() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adopted = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let Scope::Campaign(campaign_id) = adopted.scope else {
            panic!("expected a Campaign posting");
        };
        let other = draft_order_fixture::current_campaign(root, goal_id, "43").await;
        let reviews = Reviews::default();
        let same_title = reviewed_synthetic_cv(root, &other, &reviews);
        let other_draft = selected(root, &same_title);
        let other_scope = &other_draft.binding.scope;

        let choices = vec![
            fact(root, "Counted warehouse cartons.\nRecorded the total."),
            fact(root, "Printed dispatch labels."),
        ];
        let cv = reviews
            .review(root, material(&adopted, Kind::Cv, choices.clone()))
            .unwrap();
        let letter = reviews
            .review(root, material(&adopted, Kind::Letter, choices))
            .unwrap();
        let cv_file = reviews.save(root, &cv.operation).unwrap();
        let letter_file = reviews.save(root, &letter.operation).unwrap();
        let members = [
            member(&cv_file, packet::Role::Cv),
            member(&letter_file, packet::Role::CoverLetter),
        ];
        let packets = packet::Reviews::default();
        let reviewed = packets
            .review(
                root,
                campaign_id,
                adopted.assessment,
                &adopted.selection,
                &members,
            )
            .unwrap();
        let packet = packets.save(root, &reviewed.operation).unwrap();
        assert_eq!(packet.members(), members.as_slice());
        assert!(packet.belongs_to(goal_id, campaign_id, adopted.assessment));
        let reference = json!({
            "packet":packet,"memberIndex":0,
            "entry":{"goalId":goal_id,"campaignId":campaign_id,"vacancyId":adopted.selection.vacancy_id}
        });
        let protected_files = || {
            let mut originals = files(root);
            originals.remove(std::ffi::OsStr::new(campaign_materials::FILE));
            originals
        };
        let originals = protected_files();
        let cv_bytes = original_bytes(root, &cv_file);
        let letter_bytes = original_bytes(root, &letter_file);

        let before = files(root);
        let confirmed = identify(root, &reference);
        assert_eq!(confirmed["state"], "confirmed");
        assert_eq!(confirmed["reference"], reference);
        assert_eq!(confirmed["review"]["document"], json!(cv_file));
        let original: Operation =
            serde_json::from_value(confirmed["review"]["operation"].clone()).unwrap();
        assert_eq!(original, cv.operation);
        let scope = DraftScope::from_material(&cv.draft).unwrap();
        assert_eq!(scope.context.selection, adopted.selection);
        assert_eq!(scope.publication.title, other_scope.publication.title);
        assert_ne!(scope.publication.identity, other_scope.publication.identity);
        let candidate = || {
            draft_order_fixture::read_current_campaign_packet_candidate(
                root,
                &adopted,
                &scope.publication,
            )
        };
        let current_publication = candidate().unwrap();
        assert_eq!(current_publication["status"], "candidate");
        assert_eq!(
            current_publication["officialIdentity"],
            json!(scope.publication.identity)
        );
        assert!(
            draft_order_fixture::read_current_campaign_packet_candidate(
                root,
                &adopted,
                &other_scope.publication
            )
            .is_err()
        );
        let read_exact = |context: &DraftContext, draft_id, review: &Operation| {
            read_draft(
                root,
                ReadInput {
                    context: context.clone(),
                    draft_id,
                    review: Some(review.clone()),
                },
            )
        };
        assert!(
            read_exact(&scope.context, None, &original)
                .unwrap()
                .is_none()
        );
        assert!(
            read_exact(
                &other_scope.context,
                Some(other_draft.binding.draft_id),
                &original
            )
            .unwrap()
            .is_none()
        );
        let comparison = compare_input(&reference, &confirmed["review"]);
        let saved_words = compare(root, &comparison);
        assert_eq!(saved_words["state"], "matches");
        let expected_paragraphs: Vec<_> = cv.draft.paragraphs.iter().map(|paragraph| json!({
            "style": if matches!(paragraph.provenance, Provenance::Opportunity) {"title"} else {"body"},
            "text":paragraph.text,"source":paragraph.provenance,"equivalent":false
        })).collect();
        assert_eq!(saved_words["paragraphs"], json!(expected_paragraphs));
        assert_eq!(files(root), before);

        let draft = selected(root, &cv);
        let first = read_exact(&scope.context, None, &original)
            .unwrap()
            .unwrap();
        assert_eq!(first.binding, draft.binding);
        assert_eq!(first.root, original);
        assert_eq!(first.head.operation, original);
        assert_eq!(first.review.draft.paragraphs, cv.draft.paragraphs);
        let id = first.binding.draft_id;

        let before = files(root);
        assert!(file_receipt(root, &export(&first)).unwrap().is_none());
        assert_eq!(compare(root, &comparison), saved_words);
        assert_eq!(files(root), before);
        let revised =
            append_authored_paragraph(root, &first, "Recorded the final warehouse total.");
        let reversed = revised.head.order.iter().rev().cloned().collect();
        let reordered = stage(root, request(&revised, reversed)).unwrap();
        let SaveOutcome::Committed { revision } = settle(root, &reordered).unwrap().outcome else {
            panic!("the draft reorder was not saved");
        };

        let before = files(root);
        assert_eq!(candidate().unwrap(), current_publication);
        let latest = read_exact(&scope.context, Some(id), &original)
            .unwrap()
            .unwrap();
        assert_eq!(latest.binding, first.binding);
        assert_eq!(latest.root, original);
        assert_ne!(latest.head, first.head);
        assert_eq!(latest.head, revision);
        assert_eq!(latest.previous.as_ref(), Some(&revised.head));
        assert_eq!(latest.review.draft.eligibility, cv.draft.eligibility);
        assert!(file_receipt(root, &export(&latest)).unwrap().is_none());
        let revised_text: Vec<_> = latest
            .review
            .draft
            .paragraphs
            .iter()
            .skip(1)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(
            revised_text,
            [
                "Printed dispatch labels.",
                "Counted warehouse cartons.",
                "Recorded the final warehouse total."
            ]
        );
        assert_eq!(identify(root, &reference), confirmed);
        assert_eq!(compare(root, &comparison), saved_words);
        let finished = read_exact(&scope.context, Some(id), &original)
            .unwrap()
            .unwrap();
        assert_eq!(json!(finished), json!(latest));
        assert!(
            read_exact(
                &scope.context,
                Some(other_draft.binding.draft_id),
                &original
            )
            .unwrap()
            .is_none()
        );
        assert!(
            read_exact(&scope.context, Some(id), &same_title.operation)
                .unwrap()
                .is_none()
        );
        let mut crossed_operation = original.clone();
        crossed_operation.review_digest = same_title.operation.review_digest.clone();
        assert!(read_exact(&scope.context, Some(id), &crossed_operation).is_err());
        let mut crossed_word = comparison;
        crossed_word["input"]["material"]["document"] = json!(letter_file);
        assert_unavailable(compare(root, &crossed_word));
        assert_eq!(
            packet::check(root, &packet.operation).unwrap(),
            Some(packet)
        );
        assert_eq!(original_bytes(root, &cv_file), cv_bytes);
        assert_eq!(original_bytes(root, &letter_file), letter_bytes);
        assert_eq!(files(root), before);
        assert_eq!(protected_files(), originals);
    });
}

#[test]
fn references_pin_full_packet_scope_member_and_original_material() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fixture = fixture(root, false).await;
        let exact = fixture.reference(0);
        let original = fixture.saved_review(root, &fixture.first);
        let second = fixture.saved_review(root, &fixture.second);
        let before = files(root);
        let mut bad = exact.clone();
        bad["packet"]["binding"]["members"]
            .as_array_mut()
            .unwrap()
            .swap(0, 1);
        assert_eq!(identify(root, &bad), unavailable("packet_unconfirmed"));
        let mut bad = exact.clone();
        bad["packet"]["binding"]["eligibility"]["observationRevision"]["sourceUrl"] =
            json!("https://example.invalid/another");
        assert_unavailable(identify(root, &bad));
        let mut bad = exact.clone();
        bad["packet"]["binding"]["eligibility"]["interpretationId"] = json!(Uuid::new_v4());
        assert_unavailable(identify(root, &bad));
        let mut bad = exact.clone();
        bad["packet"]["operation"] = json!(fixture.later_packet.operation);
        assert_unavailable(identify(root, &bad));
        for (path, replacement) in [
            ("/entry/goalId", json!(Uuid::new_v4())),
            ("/entry/campaignId", json!(Uuid::new_v4())),
            ("/entry/vacancyId", json!(Uuid::new_v4())),
            ("/packet/state", json!("reviewed")),
            ("/packet/binding/assessmentId", json!(Uuid::new_v4())),
            ("/packet/binding/selection/revision", json!("e".repeat(64))),
            (
                "/packet/binding/members/0/fileVersionId",
                json!(fixture.second_doc.file_version_id),
            ),
            (
                "/packet/binding/members/0/filename",
                json!("Different.docx"),
            ),
            (
                "/packet/binding/members/0/contentDigest",
                json!("f".repeat(64)),
            ),
            ("/memberIndex", json!(4)),
            ("/memberIndex", json!(-1)),
        ] {
            let mut bad = exact.clone();
            *bad.pointer_mut(path).unwrap() = replacement;
            assert_unavailable(identify(root, &bad));
            assert_unavailable(compare(root, &compare_input(&bad, &original)));
        }
        assert_eq!(
            identify(root, &fixture.reference(2)),
            unavailable("unsupported_original")
        );
        assert_eq!(
            identify(root, &fixture.reference(3)),
            unavailable("unsupported_original")
        );
        assert_unavailable(compare(root, &compare_input(&exact, &second)));
        let mut crossed = compare_input(&exact, &original);
        crossed["input"]["material"]["document"]["fileVersionId"] =
            json!(fixture.second_doc.file_version_id);
        assert_unavailable(compare(root, &crossed));
        assert_eq!(before, files(root));
    });
}

fn modify(root: &Path, leaf: &str, sql: &str, value: &str, check: impl FnOnce()) {
    let file = root.join(leaf);
    let original = fs::read(&file).unwrap();
    {
        let db = Connection::open(&file).unwrap();
        assert_eq!(db.execute(sql, [value]).unwrap(), 1);
        db.close().unwrap();
    }
    let before = files(root);
    check();
    assert_eq!(before, files(root));
    fs::write(file, original).unwrap();
}

#[test]
fn both_reads_refuse_changed_or_missing_native_evidence_without_repair() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fixture = fixture(root, false).await;
        let exact = fixture.reference(0);
        let original = fixture.saved_review(root, &fixture.first);
        let comparison = compare_input(&exact, &original);
        let packet_id = fixture.packet.operation.packet_version_id.to_string();
        let operation_id = fixture.first.operation.operation_id.to_string();
        let denied = || {
            assert_unavailable(identify(root, &exact));
            assert_unavailable(compare(root, &comparison));
        };
        for (leaf, sql, id) in [
            (
                PACKETS,
                "UPDATE packet_selections SET state='reviewed' WHERE operation=?",
                packet_id.as_str(),
            ),
            (
                PACKETS,
                "DELETE FROM packet_selections WHERE operation=?",
                packet_id.as_str(),
            ),
            (
                campaign_materials::FILE,
                "UPDATE material_reviews SET save_attempted=0 WHERE operation=?",
                operation_id.as_str(),
            ),
            (
                campaign_materials::FILE,
                "UPDATE material_reviews SET token=lower(hex(randomblob(16))) WHERE operation=?",
                operation_id.as_str(),
            ),
            (
                campaign_materials::FILE,
                "DELETE FROM material_reviews WHERE operation=?",
                operation_id.as_str(),
            ),
            (
                career_documents::FILE,
                "UPDATE document_versions SET bytes=zeroblob(byte_length) WHERE version_id=?",
                fixture.first_doc.file_version_id.as_str(),
            ),
            (
                career_documents::FILE,
                "DELETE FROM document_versions WHERE version_id=?",
                fixture.first_doc.file_version_id.as_str(),
            ),
            (
                career_documents::FILE,
                "UPDATE document_versions SET duplicate_of=version_id WHERE version_id=?",
                fixture.first_doc.file_version_id.as_str(),
            ),
        ] {
            modify(root, leaf, sql, id, denied);
            fixture.check(root, 0, &fixture.first);
        }
        for leaf in [PACKETS, campaign_materials::FILE, career_documents::FILE] {
            let path = root.join(leaf);
            let parked = root.join("temporarily-absent");
            fs::rename(&path, &parked).unwrap();
            let before = files(root);
            denied();
            assert_eq!(before, files(root));
            fs::rename(&parked, &path).unwrap();
            for suffix in ["-wal", "-shm", "-journal"] {
                let sidecar = root.join(format!("{leaf}{suffix}"));
                fs::write(&sidecar, b"incomplete evidence").unwrap();
                let before = files(root);
                denied();
                assert_eq!(before, files(root));
                fs::remove_file(sidecar).unwrap();
            }
        }
        fixture.check(root, 0, &fixture.first);
    });
}

// Make a deliberately inconsistent synthetic record whose custody checks still
// agree on one actual Word file. The comparison must read that Word file and
// detect its disagreement with the original retained paragraph evidence.
fn replace_second_file(root: &Path, fixture: &Fixture, bytes: Vec<u8>) -> Value {
    use crate::application_packet::evidence_digest;
    use sha2::{Digest, Sha256};
    let document = &fixture.second_doc;
    let operation = fixture.second.operation.operation_id.to_string();
    let inspected = career_documents::inspect(DOCUMENT_NAME, bytes.clone()).unwrap();
    let digest = &inspected.metadata().content_digest;
    let review_digest = evidence_digest(&(&fixture.second.draft, digest)).unwrap();
    let db = Connection::open(root.join(campaign_materials::FILE)).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE material_reviews SET review_digest=?,docx=?,content_digest=? WHERE operation=?",
            params![review_digest, bytes, digest, operation],
        )
        .unwrap(),
        1
    );
    db.close().unwrap();
    let db = Connection::open(root.join(career_documents::FILE)).unwrap();
    assert_eq!(db.execute(
        "UPDATE document_versions SET bytes=?,digest=?,byte_length=?,duplicate_of=NULL WHERE version_id=?",
        params![bytes, digest, bytes.len() as u32, document.file_version_id],
    ).unwrap(), 1);
    assert_eq!(
        db.execute(
            "UPDATE document_origins SET review_digest=? WHERE version_id=?",
            params![review_digest, document.file_version_id],
        )
        .unwrap(),
        1
    );
    db.close().unwrap();
    let db = Connection::open(root.join(PACKETS)).unwrap();
    let packet_id = fixture.packet.operation.packet_version_id.to_string();
    let record: String = db
        .query_row(
            "SELECT record FROM packet_selections WHERE operation=?",
            [&packet_id],
            |row| row.get(0),
        )
        .unwrap();
    let fragment = |digest: &str| {
        format!(
            r#""fileVersionId":"{}","filename":"{}","contentDigest":"{}""#,
            document.file_version_id, document.filename, digest
        )
    };
    let original = fragment(&document.content_digest);
    assert_eq!(record.matches(original.as_str()).count(), 1);
    let record = record.replacen(original.as_str(), &fragment(digest), 1);
    let packet_digest = format!("{:x}", Sha256::digest(record.as_bytes()));
    assert_eq!(
        db.execute(
            "UPDATE packet_selections SET record=?,review_digest=? WHERE operation=?",
            params![record, packet_digest, packet_id],
        )
        .unwrap(),
        1
    );
    db.close().unwrap();
    let mut reference = fixture.reference(1);
    reference["packet"]["operation"]["reviewDigest"] = json!(packet_digest);
    reference["packet"]["binding"]["members"][1]["contentDigest"] = json!(digest);
    reference
}

fn add_unsupported_part(bytes: Vec<u8>) -> Vec<u8> {
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let mut input = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let options = || SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for index in 0..input.len() {
        let mut file = input.by_index(index).unwrap();
        let name = file.name().unwrap().into_owned();
        output.start_file(name, options()).unwrap();
        std::io::copy(&mut file, &mut output).unwrap();
    }
    output.start_file("word/extra.xml", options()).unwrap();
    output.write_all(b"<extra/>").unwrap();
    output.finish().unwrap().into_inner()
}

#[test]
fn exact_word_custody_still_requires_the_original_ordered_text_and_supported_parts() {
    use crate::{
        application_packet::{Paragraph, ParagraphStyle},
        packet_export::doc_bytes,
    };
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fixture = fixture(root, false).await;
        let baseline = files(root);
        let paragraphs: Vec<_> = fixture
            .second
            .draft
            .paragraphs
            .iter()
            .map(|p| Paragraph {
                style: if matches!(p.provenance, Provenance::Opportunity) {
                    ParagraphStyle::Title
                } else {
                    ParagraphStyle::Body
                },
                text: p.text.clone(),
            })
            .collect();
        let mut changed = paragraphs.clone();
        changed[1].text = "A different retained Word paragraph.".into();
        let mut missing = paragraphs.clone();
        missing.pop().unwrap();
        let mut extra = paragraphs.clone();
        extra.push(Paragraph {
            style: ParagraphStyle::Body,
            text: "An unexpected retained Word paragraph.".into(),
        });
        for (body, difference) in [
            (doc_bytes(&changed).unwrap(), Some(("changed", 2))),
            (
                doc_bytes(&missing).unwrap(),
                Some(("missing", paragraphs.len())),
            ),
            (
                doc_bytes(&extra).unwrap(),
                Some(("unexpected", paragraphs.len() + 1)),
            ),
            (add_unsupported_part(doc_bytes(&paragraphs).unwrap()), None),
        ] {
            let reference = replace_second_file(root, &fixture, body);
            let original = fixture.saved_review(root, &fixture.second);
            let before = files(root);
            assert_eq!(
                identify(root, &reference),
                json!({"state":"confirmed","reference":reference,"review":original})
            );
            let reply = compare(root, &compare_input(&reference, &original));
            if let Some((issue, paragraph)) = difference {
                assert_eq!(
                    reply,
                    json!({"state":"different","reference":reference,
                    "review":original,"issue":issue, "paragraph":paragraph})
                );
            } else {
                assert_eq!(reply, unavailable("unsupported_document"));
            }
            assert_eq!(before, files(root));
            for leaf in [PACKETS, campaign_materials::FILE, career_documents::FILE] {
                fs::write(root.join(leaf), &baseline[std::ffi::OsStr::new(leaf)]).unwrap();
            }
            assert_eq!(baseline, files(root));
        }
        fixture.check(root, 1, &fixture.second);
    });
}

#[test]
fn packet_cv_wire_is_closed_canonical_and_bounded() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let fixture = fixture(root, false).await;
        let exact = fixture.reference(0);
        let original = fixture.saved_review(root, &fixture.first);
        let before = files(root);
        for path in ["/packet", "/packet/binding", "/entry"] {
            let mut bad = exact.clone();
            bad.pointer_mut(path).unwrap()["extra"] = json!("unexpected");
            assert_eq!(identify(root, &bad), unavailable("reference_unavailable"));
        }
        let mut bad = exact.clone();
        bad["entry"]["campaignId"] = json!(fixture.campaign.simple().to_string());
        assert_eq!(identify(root, &bad), unavailable("reference_unavailable"));
        assert_eq!(
            read(root, &json!({"input":exact,"path":"external"})),
            unavailable("reference_unavailable")
        );
        let mut oversized = exact.clone();
        oversized["packet"]["binding"]["eligibility"]["oversized"] = json!("x".repeat(512 * 1024));
        assert_eq!(
            identify(root, &oversized),
            unavailable("reference_unavailable")
        );
        assert_eq!(
            compare(root, &compare_input(&oversized, &original)),
            unavailable("reference_unavailable")
        );
        assert!(Lookup::parse("other", &json!({"input":exact})).is_err());
        assert!(CompareLookup::parse("other", &compare_input(&exact, &original)).is_err());
        let mut oversized = exact.clone();
        oversized["packet"]["binding"]["eligibility"]["oversized"] = json!("x".repeat(1024 * 1024));
        let oversized: Reference = serde_json::from_value(oversized).unwrap();
        let review = Reviews::default()
            .list_goal(
                root,
                fixture.goal,
                None,
                Some(fixture.first.operation.operation_id),
            )
            .unwrap()
            .reviews
            .remove(0);
        let bounded = Reply::Confirmed {
            reference: Box::new(oversized),
            review: Box::new(review),
        }
        .bounded();
        assert_eq!(
            json!(bounded),
            json!(Reply::unavailable(Reason::WorkspaceUnavailable))
        );
        assert_eq!(before, files(root));
    });
}

#[cfg(target_os = "linux")]
#[test]
fn bundled_packet_cv_commands_serve_only_the_local_main_window() {
    use tauri::{
        Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    const CHILD: &str = "KAREERO_SYNTHETIC_PACKET_CV_PROFILE";
    const LOCAL: &str = "tauri://localhost";
    const READ: &str = "read_saved_campaign_packet_cv";
    const COMPARE: &str = "compare_saved_campaign_packet_cv_text";
    const DONE: &str = "Local main packet CV commands verified.";
    let Some(directory) = std::env::var_os(CHILD) else {
        let temporary = tempfile::tempdir().unwrap();
        let name = concat!(
            module_path!(),
            "::bundled_packet_cv_commands_serve_only_the_local_main_window"
        );
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--show-output"])
            .env(CHILD, temporary.path())
            .env("XDG_DATA_HOME", temporary.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line == DONE)
        );
        return;
    };
    use crate::campaign_document_packet_commands as commands;
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            commands::read_saved_campaign_packet_cv,
            commands::compare_saved_campaign_packet_cv_text
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    assert_eq!(root, Path::new(&directory).join(&app.config().identifier));
    let window = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .data_directory(Path::new(&directory).join("synthetic-webview-data"))
            .build()
            .unwrap()
    };
    let main = window("main");
    let other = window("other");
    let invoke = |command: &str, window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: command.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let prepared = tempfile::tempdir_in(&directory).unwrap();
    let profile = prepared.path().join("prepared");
    let fixture = tauri::async_runtime::block_on(fixture(&profile, true));
    let reference = fixture.reference(0);
    let original = fixture.saved_review(&profile, &fixture.first);
    let read = json!({"input":reference});
    let comparison = compare_input(&reference, &original);
    assert!(!root.exists());
    for (command, payload) in [(READ, &read), (COMPARE, &comparison)] {
        assert_eq!(
            invoke(command, &main, LOCAL, payload.clone()).unwrap(),
            unavailable("workspace_unavailable")
        );
        assert!(invoke(command, &other, LOCAL, payload.clone()).is_err());
        assert!(invoke(command, &main, "https://example.invalid", payload.clone()).is_err());
        let mut bad = payload.clone();
        bad["secondInput"] = json!("unexpected");
        assert_eq!(
            invoke(command, &main, LOCAL, bad).unwrap(),
            unavailable("reference_unavailable")
        );
    }
    assert!(!root.exists());
    fs::rename(&profile, &root).unwrap();
    let before = files(&root);
    assert_eq!(
        invoke(READ, &main, LOCAL, read).unwrap()["state"],
        "confirmed"
    );
    assert_eq!(
        invoke(COMPARE, &main, LOCAL, comparison).unwrap()["state"],
        "matches"
    );
    assert_eq!(before, files(&root));
    println!("{DONE}");
}
