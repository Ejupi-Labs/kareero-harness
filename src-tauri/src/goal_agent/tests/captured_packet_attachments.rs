use super::*;
use crate::{
    application_packet::{self, PacketVersion, VersionId},
    goal_agent::captured_export::{export_reviewed, export_reviewed_checked, request},
    packet_export,
    packet_store::PacketStore,
    vacancies::GetInput,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, io::Read};

const TITLE: &str = "Coastal research assistant";
const NAME: &str = "Élodie Žiga";
const CV: &str = "Mapped câbles & water levels <5 m>.";
const LETTER: &str = "J’ai étudié la côte & les marées >2 m.";

fn capture(f: &Fixture, goal: &str, excerpt: &str) -> String {
    let listing: listing_inbox::Listing = serde_json::from_value(json!({
        "schemaVersion": 1, "title": TITLE, "employer": "Example laboratory", "excerpt": excerpt,
        "observedAt": "2026-11-30T12:00:00Z",
        "source": {"kind": "odoo-recruitment", "origin": "http://127.0.0.1:18669",
            "listingId": "1", "originalUrl":
                "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"}
    }))
    .unwrap();
    attach_capture(f, goal, listing)
}

pub(super) fn attach_capture(f: &Fixture, goal: &str, listing: listing_inbox::Listing) -> String {
    let inbox = listing_inbox::Inbox::new(f.root());
    let digest = listing.digest().unwrap();
    let operation = new_id();
    let request = json!({
        "kind": "SUBMIT", "version": 1, "exchangeId": new_id(), "operationId": operation,
        "payloadSha256": digest, "payload": listing
    });
    let response = inbox.exchange(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnop/",
        &listing_inbox::Request::decode(request.to_string().as_bytes()).unwrap(),
    );
    assert_eq!(response.outcome, listing_inbox::Outcome::Committed);
    let receipt = response.commit_receipt_id.unwrap();
    inbox.assign(&receipt, &operation, &digest, goal).unwrap();
    format!("browser:{receipt}:{operation}:{digest}")
}

pub(super) fn save(f: &Fixture, goal: &str, vacancy: &str, narrative: &str) -> PacketVersion {
    let context = application_packet::context(
        f.root(),
        GetInput {
            goal_id: goal.into(),
            vacancy_id: vacancy.into(),
        },
    )
    .unwrap();
    let draft = application_packet::PacketDraft {
        selection: context.postings[0].selection.clone(),
        base_version: context.history.first().map_or(0, |item| item.version),
        name: NAME.into(),
        contact: "synthetic@example.invalid".into(),
        narrative: narrative.into(),
        narrative_approved: true,
        facts: context
            .facts
            .iter()
            .map(|fact| application_packet::FactWording {
                id: fact.id.clone(),
                revision: fact.revision.clone(),
                cv: CV.into(),
                letter: LETTER.into(),
                wording_approved: true,
            })
            .collect(),
    };
    let reviews = PacketReviews::default();
    let preview = reviews.preview(f.root(), draft).unwrap();
    assert!(preview.questions.is_empty());
    reviews.save(f.root(), preview.operation.unwrap()).unwrap()
}

fn input(packet: &PacketVersion) -> CapturedPacketAttachmentsInput {
    serde_json::from_value(json!({"operation": packet.operation, "version": packet.version}))
        .unwrap()
}

fn export_input(f: &Fixture, packet: &PacketVersion) -> Value {
    let reviewed = captured_packet_attachments(f.root(), input(packet)).unwrap();
    json!({"input": {
        "operation": reviewed.packet.operation,
        "version": reviewed.packet.version,
        "attachments": reviewed.attachments,
    }})
}

#[test]
fn captured_export_requires_named_envelopes_and_both_exact_receipts() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Original synthetic capture.");
    let other_vacancy = capture(&f, SECOND, "Synthetic namesake on another goal.");
    let packet = save(&f, FIRST, &vacancy, "Original motivation.");
    let other = save(&f, SECOND, &other_vacancy, "Namesake motivation.");
    let valid = export_input(&f, &packet);
    let before = stored_tree(f.root());
    assert!(request("secondary", &valid).is_err());
    let mut extra = valid.clone();
    extra["path"] = json!("unexpected");
    assert!(request("main", &extra).is_err());
    for (field, substitute) in [
        (
            "operation",
            json!([
                packet.operation.goal_id,
                packet.operation.vacancy_id,
                packet.operation.operation_id,
                packet.operation.digest
            ]),
        ),
        ("attachments", json!([valid["input"]["attachments"][0]])),
        (
            "attachments",
            json!({"0":valid["input"]["attachments"][0],
            "1":valid["input"]["attachments"][1]}),
        ),
        (
            "attachments",
            json!([
                ["CV.docx", 1, "0".repeat(64)],
                valid["input"]["attachments"][1]
            ]),
        ),
        ("version", json!("1")),
        ("option", json!(true)),
    ] {
        let mut malformed = valid.clone();
        malformed["input"][field] = substitute;
        assert!(
            request("main", &malformed).is_err(),
            "accepted malformed {field}"
        );
    }
    let mut extra_member = valid.clone();
    extra_member["input"]["attachments"][0]["path"] = json!("unexpected");
    assert!(request("main", &extra_member).is_err());
    for (part, field, substitute) in [
        (0, "name", json!("Cover letter.docx")),
        (1, "bytes", json!(0)),
        (0, "bytes", json!(9_007_199_254_740_992_u64)),
        (1, "sha256", json!("F".repeat(64))),
        (0, "sha256", json!("0".repeat(64))),
    ] {
        let mut changed = valid.clone();
        changed["input"]["attachments"][part][field] = substitute;
        assert!(
            request("main", &changed)
                .and_then(|input| export_reviewed(f.root(), input))
                .is_err()
        );
    }
    let mut reversed = valid.clone();
    reversed["input"]["attachments"]
        .as_array_mut()
        .unwrap()
        .swap(0, 1);
    assert!(
        request("main", &reversed)
            .and_then(|input| export_reviewed(f.root(), input))
            .is_err()
    );
    let mut crossed = valid;
    crossed["input"]["operation"]["goalId"] = json!(other.operation.goal_id);
    crossed["input"]["operation"]["operationId"] = json!(other.operation.operation_id);
    assert!(
        request("main", &crossed)
            .and_then(|input| export_reviewed(f.root(), input))
            .is_err()
    );
    assert_eq!(stored_tree(f.root()), before);
}

#[test]
fn captured_export_publishes_the_reviewed_pair_and_preserves_every_previous_copy() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let other = capture(&f, FIRST, "Namesake capture in the same goal.");
    let vacancy = capture(&f, FIRST, "Original capture in the same goal.");
    save(&f, FIRST, &other, "Namesake motivation.");
    let packet = save(&f, FIRST, &vacancy, "Original motivation.");
    let envelope = export_input(&f, &packet);
    let source = stored_tree(f.root());
    let expected = packet_export::version_documents(f.root(), &id(&packet)).unwrap();
    let export = || {
        let response = export_reviewed(f.root(), request("main", &envelope).unwrap()).unwrap();
        let response = serde_json::to_value(response).unwrap();
        assert_eq!(response.as_object().unwrap().len(), 4);
        for field in ["operation", "version", "attachments"] {
            assert_eq!(response[field], envelope["input"][field]);
        }
        let folder = std::path::PathBuf::from(response["folder"].as_str().unwrap());
        assert!(folder.is_absolute() && folder.starts_with(f.root().join("application-exports")));
        assert_eq!(folder.file_name().unwrap(), "Version 1");
        assert_eq!(fs::read(folder.join("CV.docx")).unwrap(), expected.cv);
        assert_eq!(
            fs::read(folder.join("Cover letter.docx")).unwrap(),
            expected.letter
        );
        assert_eq!(folder.read_dir().unwrap().count(), 2);
        folder
    };
    let first = export();
    let second = export();
    assert_ne!(first, second);
    assert_eq!(fs::read(first.join("CV.docx")).unwrap(), expected.cv);
    assert_eq!(
        fs::read(first.join("Cover letter.docx")).unwrap(),
        expected.letter
    );
    let mut after = stored_tree(f.root());
    after.retain(|path, _| !path.starts_with("application-exports"));
    assert_eq!(source, after);
}

#[test]
fn captured_export_rechecks_the_current_pair_after_staging_before_publication() {
    let f = Fixture::new();
    let fact = f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Original synthetic capture.");
    let original = save(&f, FIRST, &vacancy, "Original motivation.");
    let envelope = export_input(&f, &original);
    let parent = f.root().join("application-exports");
    let result = export_reviewed_checked(f.root(), request("main", &envelope).unwrap(), || {
        let stage = parent
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join(".writing");
        assert_eq!(stage.read_dir().unwrap().count(), 2);
        f.fact(Some(&fact), "Changed confirmed facts after staging.");
    });
    assert!(result.is_err());
    assert_eq!(parent.read_dir().unwrap().count(), 0);
    assert_eq!(
        PacketStore::new(f.root()).get(&id(&original)).unwrap(),
        Some(original)
    );

    let updated = save(&f, FIRST, &vacancy, "Motivation using updated facts.");
    let envelope = export_input(&f, &updated);
    let mut latest = None;
    let result = export_reviewed_checked(f.root(), request("main", &envelope).unwrap(), || {
        latest = Some(save(&f, FIRST, &vacancy, "A superseding reviewed version."));
    });
    assert!(result.is_err());
    assert_eq!(parent.read_dir().unwrap().count(), 0);

    let latest = latest.unwrap();
    let envelope = export_input(&f, &latest);
    let receipt = &latest
        .reviewed
        .source
        .browser_observation
        .as_ref()
        .unwrap()
        .commit_receipt_id;
    let result = export_reviewed_checked(f.root(), request("main", &envelope).unwrap(), || {
        let db = rusqlite::Connection::open(f.root().join("browser-listings.sqlite3")).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE listings SET goal_id=? WHERE receipt=?",
                [SECOND, receipt.as_str()]
            )
            .unwrap(),
            1
        );
    });
    assert!(result.is_err());
    assert_eq!(parent.read_dir().unwrap().count(), 0);
}

fn refusal(f: &Fixture, packet: &PacketVersion) -> &'static str {
    captured_packet_attachments(f.root(), input(packet))
        .unwrap_err()
        .code
}

fn id(packet: &PacketVersion) -> VersionId {
    VersionId {
        goal_id: packet.operation.goal_id.clone(),
        vacancy_id: packet.operation.vacancy_id.clone(),
        operation_id: packet.operation.operation_id.clone(),
    }
}

fn replace_saved_record(f: &Fixture, packet: &PacketVersion) {
    let db = rusqlite::Connection::open(f.root().join("application-packets.sqlite3")).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE packet_versions SET record=? WHERE operation=?",
            [
                serde_json::to_string(packet).unwrap(),
                packet.operation.operation_id.clone(),
            ],
        )
        .unwrap(),
        1
    );
}

fn extracted_text(bytes: &[u8]) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml")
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

pub(super) fn stored_tree(root: &Path) -> BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
    fn collect(root: &Path, dir: &Path, files: &mut BTreeMap<std::path::PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            if entry.file_type().unwrap().is_dir() {
                files.insert(relative, None);
                collect(root, &path, files);
            } else {
                files.insert(relative, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut files = BTreeMap::new();
    collect(root, root, &mut files);
    files
}

#[test]
fn captured_read_matches_the_ordered_word_files_reviewed_and_delivered_to_local_mail() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "First captured coastal listing.");
    let other = capture(&f, FIRST, "Another captured listing at the same URL.");
    let _earlier = save(&f, FIRST, &vacancy, "Earlier approved motivation.");
    let packet = save(
        &f,
        FIRST,
        &vacancy,
        "I want to work with the laboratory & field teams.",
    );

    let before = stored_tree(f.root());
    let result = captured_packet_attachments(f.root(), input(&packet)).unwrap();
    assert_eq!(result.packet, packet);
    assert_eq!(result.attachments.len(), 2);
    assert_eq!(
        result
            .attachments
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["CV.docx", "Cover letter.docx"]
    );
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({"packet": packet, "attachments": result.attachments})
    );
    let repeated = captured_packet_attachments(f.root(), input(&packet)).unwrap();
    assert_eq!(repeated.packet, packet);
    assert_eq!(repeated.attachments, result.attachments);
    assert_eq!(stored_tree(f.root()), before);

    let selected = save(&f, FIRST, &other, "Other listing motivation.");
    f.update(
        FIRST,
        UpdateAction::UseReviewedPacket {
            vacancy_id: other,
            packet_operation_id: selected.operation.operation_id,
        },
    );
    let session_before = serde_json::to_value(f.session(FIRST)).unwrap();
    let before = stored_tree(f.root());
    let other_selection = captured_packet_attachments(f.root(), input(&packet)).unwrap();
    assert_eq!(other_selection.attachments, result.attachments);
    assert_eq!(
        serde_json::to_value(f.session(FIRST)).unwrap(),
        session_before
    );
    assert_eq!(stored_tree(f.root()), before);
    assert!(!f.root().join("application-exports").exists());

    f.update(
        FIRST,
        UpdateAction::UseReviewedPacket {
            vacancy_id: vacancy,
            packet_operation_id: packet.operation.operation_id.clone(),
        },
    );
    let mail = FakeMail::default();
    let app = update(
        f.root(),
        &mail,
        UpdateInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: f.session(FIRST).revision,
            action: UpdateAction::ReviewApplication {
                account_id: "synthetic-account".into(),
                account_generation: "original-generation".into(),
                recipient: "hiring@example.invalid".into(),
                subject: "Research application".into(),
                body: "Please find my materials attached.".into(),
                campaign_packet: None,
                panta_packet: None,
            },
        },
    )
    .unwrap()
    .applications
    .pop()
    .unwrap();
    assert_eq!(app.review.packet_version, packet.version);
    assert_eq!(
        app.review.packet_operation_id,
        packet.operation.operation_id
    );
    assert_eq!(app.review.attachments, result.attachments);
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
    let send = f.approve(FIRST, app);
    tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        &mail,
        send,
    ))
    .unwrap();
    let envelopes = mail.envelopes.lock().unwrap();
    assert_eq!(envelopes.len(), 1);
    let files = &envelopes[0].attachments;
    let generated = packet_export::version_documents(f.root(), &id(&packet)).unwrap();
    assert_eq!(files.len(), 2);
    for (index, (bytes, paragraphs)) in [
        (&generated.cv, &packet.reviewed.documents.cv),
        (&generated.letter, &packet.reviewed.documents.letter),
    ]
    .into_iter()
    .enumerate()
    {
        let receipt = &result.attachments[index];
        let actual = &files[index];
        assert_eq!(&actual.bytes, bytes);
        assert_eq!(actual.name, receipt.name);
        assert_eq!(actual.bytes.len(), receipt.bytes);
        assert!(receipt.bytes > 0);
        assert_eq!(store::sha_hex(&actual.bytes), receipt.sha256);
        let text = extracted_text(&actual.bytes);
        assert_eq!(
            text,
            paragraphs
                .iter()
                .map(|p| p.text.clone())
                .collect::<Vec<_>>()
        );
        assert!(text.contains(&NAME.to_string()));
        assert!(text.contains(&[CV, LETTER][index].to_string()));
    }
}

#[test]
fn captured_read_refuses_substituted_identity_history_source_or_fact_without_writes() {
    let f = Fixture::new();
    let fact = f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let target = capture(&f, FIRST, "Original listing.");
    let another = capture(&f, FIRST, "Different capture, identical title and URL.");
    let foreign = capture(&f, SECOND, "A listing attached to a different goal.");
    let earlier = save(&f, FIRST, &target, "Earlier motivation.");
    let current = save(&f, FIRST, &target, "Current motivation.");
    let other = save(&f, FIRST, &another, "Other motivation.");
    let foreign = save(&f, SECOND, &foreign, "Foreign motivation.");
    let ordinary = f.vacancy(FIRST, "example/coast");
    let ordinary = save(
        &f,
        FIRST,
        &ordinary.vacancy_id,
        "Same title from another source.",
    );
    let official = super::saved_manual_listings::adopt_official(&f);
    let official_choice = crate::assessment_store::choices(
        f.root(),
        GetInput {
            goal_id: FIRST.into(),
            vacancy_id: official.vacancy_id.clone(),
        },
    )
    .unwrap()
    .remove(0);
    // Even a structurally valid legacy row for this official source cannot grant this read.
    let mut reviewed = current.reviewed.clone();
    reviewed.source = official_choice.source;
    reviewed.draft.selection = official_choice.selection;
    reviewed.draft.base_version = 0;
    let official = PacketStore::new(f.root())
        .save(
            application_packet::PacketOperation {
                goal_id: FIRST.into(),
                vacancy_id: official.vacancy_id,
                operation_id: new_id(),
                digest: application_packet::evidence_digest(&reviewed).unwrap(),
            },
            reviewed,
        )
        .unwrap();
    let before = stored_tree(f.root());
    for (field, replacement) in [
        ("goalId", json!(SECOND)),
        ("vacancyId", json!(other.operation.vacancy_id)),
        ("vacancyId", json!(foreign.operation.vacancy_id)),
        ("operationId", json!(other.operation.operation_id)),
        ("operationId", json!(earlier.operation.operation_id)),
        ("operationId", json!(foreign.operation.operation_id)),
        ("digest", json!("0".repeat(64))),
        ("digest", json!(other.operation.digest)),
        ("digest", json!("Z".repeat(64))),
    ] {
        let mut substituted = serde_json::to_value(&current.operation).unwrap();
        substituted[field] = replacement;
        let request = serde_json::from_value(json!({
            "operation": substituted, "version": current.version
        }));
        if let Ok(request) = request {
            assert!(
                captured_packet_attachments(f.root(), request).is_err(),
                "accepted substituted {field}"
            );
        }
    }
    for version in [0, earlier.version, current.version + 1] {
        let request = serde_json::from_value::<CapturedPacketAttachmentsInput>(json!({
            "operation": current.operation, "version": version,
        }));
        if let Ok(request) = request {
            assert!(captured_packet_attachments(f.root(), request).is_err());
        }
    }
    assert_eq!(refusal(&f, &earlier), "stale_packet");
    assert!(captured_packet_attachments(f.root(), input(&ordinary)).is_err());
    assert!(captured_packet_attachments(f.root(), input(&official)).is_err());
    assert_eq!(
        captured_packet_attachments(f.root(), input(&other))
            .unwrap()
            .packet,
        other
    );
    assert_eq!(
        captured_packet_attachments(f.root(), input(&foreign))
            .unwrap()
            .packet,
        foreign
    );
    assert_eq!(stored_tree(f.root()), before);

    f.fact(Some(&fact), "Revised and documented coastal observations.");
    let before = stored_tree(f.root());
    assert_eq!(refusal(&f, &current), "stale_fact");
    assert_eq!(stored_tree(f.root()), before);
}

#[test]
fn captured_read_refuses_unknown_wire_fields_and_contradictory_saved_record() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Synthetic capture.");
    let mut packet = save(&f, FIRST, &vacancy, "Approved motivation.");
    let request = json!({"operation": packet.operation, "version": packet.version});
    for malformed in [
        json!([packet.operation, packet.version]),
        json!({
            "operation": [
                packet.operation.goal_id,
                packet.operation.vacancy_id,
                packet.operation.operation_id,
                packet.operation.digest
            ],
            "version": packet.version
        }),
        json!({"operation": packet.operation, "version": packet.version, "path": "anything"}),
        json!({"operation": packet.operation, "version": packet.version, "bytes": []}),
        json!({"operation": packet.operation, "version": packet.version, "accountId": "synthetic"}),
        json!({"operation": packet.operation, "version": packet.version, "attachments": []}),
        json!({"operation": packet.operation, "version": "1"}),
        json!({"operation": packet.operation, "version": -1}),
        json!({"operation": packet.operation, "version": 1.5}),
        json!({"operation": packet.operation}),
        json!({"version": packet.version}),
        Value::Null,
    ] {
        assert!(serde_json::from_value::<CapturedPacketAttachmentsInput>(malformed).is_err());
    }
    let mut malformed = request;
    malformed["operation"]["path"] = json!("anything");
    assert!(serde_json::from_value::<CapturedPacketAttachmentsInput>(malformed).is_err());

    packet.reviewed.documents.cv[0].text = "Replaced wording without a review".into();
    replace_saved_record(&f, &packet);
    let before = stored_tree(f.root());
    assert!(captured_packet_attachments(f.root(), input(&packet)).is_err());
    assert_eq!(stored_tree(f.root()), before);

    // Even a new self-consistent digest cannot make a mismatched selection current.
    packet.reviewed.draft.selection.revision = "0".repeat(64);
    packet.operation.digest = application_packet::evidence_digest(&packet.reviewed).unwrap();
    replace_saved_record(&f, &packet);
    let before = stored_tree(f.root());
    assert_eq!(refusal(&f, &packet), "stale_evidence");
    assert_eq!(stored_tree(f.root()), before);
}

#[test]
fn captured_read_rechecks_source_facts_and_latest_version_after_generating_documents() {
    let f = Fixture::new();
    let fact = f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Synthetic capture.");
    let first = save(&f, FIRST, &vacancy, "Original motivation.");
    let mut latest = None;
    let superseded = captured_packet_attachments_checked(f.root(), input(&first), || {
        latest = Some(save(&f, FIRST, &vacancy, "Newly reviewed motivation."));
    });
    assert_eq!(superseded.err().unwrap().code, "stale_packet");
    let latest = latest.unwrap();
    assert_eq!(
        captured_packet_attachments(f.root(), input(&latest))
            .unwrap()
            .packet,
        latest
    );

    let changed = captured_packet_attachments_checked(f.root(), input(&latest), || {
        f.fact(Some(&fact), "Revised and documented coastal observations.");
    });
    assert_eq!(changed.err().unwrap().code, "stale_fact");
    let latest = save(
        &f,
        FIRST,
        &vacancy,
        "Motivation with revised supporting fact.",
    );

    let changed = captured_packet_attachments_checked(f.root(), input(&latest), || {
        let db = rusqlite::Connection::open(f.root().join("goals.sqlite3")).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE goals SET title=? WHERE id=?",
                ["Revised synthetic goal", FIRST],
            )
            .unwrap(),
            1
        );
    });
    assert_eq!(changed.err().unwrap().code, "stale_evidence");
    assert_eq!(refusal(&f, &latest), "stale_evidence");
    assert_eq!(
        PacketStore::new(f.root()).get(&id(&latest)).unwrap(),
        Some(latest)
    );
}

#[test]
fn captured_read_cannot_return_a_capture_removed_from_the_goal_during_generation() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Synthetic capture.");
    let packet = save(&f, FIRST, &vacancy, "Approved motivation.");
    let receipt = packet
        .reviewed
        .source
        .browser_observation
        .as_ref()
        .unwrap()
        .commit_receipt_id
        .clone();
    let mut after_change = None;
    let changed = captured_packet_attachments_checked(f.root(), input(&packet), || {
        let db = rusqlite::Connection::open(f.root().join("browser-listings.sqlite3")).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE listings SET goal_id=? WHERE receipt=?",
                [SECOND, receipt.as_str()],
            )
            .unwrap(),
            1
        );
        drop(db);
        after_change = Some(stored_tree(f.root()));
    });
    assert!(changed.is_err());
    assert!(captured_packet_attachments(f.root(), input(&packet)).is_err());
    assert_eq!(stored_tree(f.root()), after_change.unwrap());
}

#[test]
fn public_posting_attachment_read_preserves_identity_and_unknown_listing_details() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let posting = new_id();
    let listing: listing_inbox::Listing = serde_json::from_value(json!({
        "schemaVersion": 2, "title": TITLE, "employer": null, "excerpt": null,
        "observedAt": "2026-11-30T12:00:00.000Z",
        "source": {"kind": "lever-posting", "origin": "https://jobs.lever.co",
            "listingId": posting, "originalUrl": format!("https://jobs.lever.co/example-lab/{posting}")}
    }))
    .unwrap();
    let vacancy = attach_capture(&f, FIRST, listing.clone());
    let packet = save(&f, FIRST, &vacancy, "Approved motivation.");
    let before = stored_tree(f.root());
    let result = captured_packet_attachments(f.root(), input(&packet)).unwrap();
    assert_eq!(result.packet, packet);
    let source = &result.packet.reviewed.source;
    assert_eq!(source.listing_id, posting);
    let payload = &source.browser_observation.as_ref().unwrap().payload;
    assert_eq!(payload, &listing);
    assert!(payload.employer.is_none() && payload.excerpt.is_none());
    assert_eq!(result.attachments.len(), 2);
    assert_eq!(stored_tree(f.root()), before);
}

#[test]
fn captured_read_refuses_a_mixed_entered_record_substituted_during_generation() {
    let f = Fixture::new();
    f.fact(
        None,
        "Documented synthetic observations of coastal conditions.",
    );
    let vacancy = capture(&f, FIRST, "Synthetic capture.");
    let packet = save(&f, FIRST, &vacancy, "Approved motivation.");
    let mut mixed = packet.clone();
    mixed.reviewed.source.reference_state = "entered".into();
    mixed.reviewed.draft.selection.revision =
        crate::assessment_store::evidence_revision(&mixed.reviewed.source).unwrap();
    mixed.operation.digest = application_packet::evidence_digest(&mixed.reviewed).unwrap();

    let mut after_change = None;
    let changed = captured_packet_attachments_checked(f.root(), input(&packet), || {
        replace_saved_record(&f, &mixed);
        after_change = Some(stored_tree(f.root()));
    });
    assert!(changed.is_err());
    assert!(captured_packet_attachments(f.root(), input(&mixed)).is_err());
    assert_eq!(stored_tree(f.root()), after_change.unwrap());
}
