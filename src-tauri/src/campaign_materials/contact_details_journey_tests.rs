//! A draft which holds contact details, through every path which rebuilds it.
//! Nothing in the application prepares one yet. Invented people and work.
use super::*;
use crate::{
    campaign,
    campaign_document_packet::{self as packet, with_scope},
    campaign_materials::{
        State,
        draft_order::graphical_file,
        letter_draft, lookup, retained_cv_text,
        standalone_letter::{self, OriginalLetter},
    },
    career_documents::{DocumentMember, DocumentStore, StoredDocument},
    contact_details::{Details, DocumentDetails},
    goal_agent::material_claim_refusal,
};

fn invented() -> Details {
    Details {
        name: Some("Zoë Placeholder-Åkesson".into()),
        email: Some("zoe@example.invalid".into()),
        phone: Some("+00 000 000 000".into()),
        place: Some("دبي".into()),
        lines: vec!["example.invalid/zoe".into(), "正體字".into()],
    }
}

/// The name and the other details, one line each.
fn detail_lines() -> Vec<String> {
    let details = invented();
    [details.name, details.email, details.phone, details.place]
        .into_iter()
        .flatten()
        .chain(details.lines)
        .collect()
}

fn block() -> DocumentDetails {
    DocumentDetails::of(&invented()).unwrap()
}

fn prepared(reviews: &Reviews, root: &Path, request: Request) -> Result<Review, Error> {
    reviews.review_at_commit(root, request, Some(&block()), campaign::now)
}

fn word_lines(root: &Path, document: &StoredDocument) -> Vec<String> {
    let bytes = DocumentStore::new(root)
        .read_verified_members(&[DocumentMember {
            file_version_id: document.file_version_id.clone(),
            filename: document.filename.clone(),
            content_digest: document.content_digest.clone(),
        }])
        .unwrap()
        .pop()
        .unwrap()
        .bytes;
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml.split(r#"<w:t xml:space="preserve">"#)
        .skip(1)
        .map(|rest| rest.split_once("</w:t>").unwrap().0.to_owned())
        .collect()
}

fn text(draft: &Draft) -> Vec<String> {
    draft.paragraphs.iter().map(|p| p.text.clone()).collect()
}

/// A CV starts with the details, a letter ends with them.
fn expected(draft: &Draft) -> Vec<String> {
    match draft.request.kind {
        Kind::Cv => detail_lines().into_iter().chain(text(draft)).collect(),
        Kind::Letter => text(draft).into_iter().chain(detail_lines()).collect(),
    }
}

/// The head keeps its details and reopens, and its Word file holds them once.
fn saved_file(root: &Path, view: &DraftView) -> StoredDocument {
    let view = reopen(root, view);
    assert_eq!(view.review.draft.contact_details, Some(block()));
    lookup(root, &view.head.operation).unwrap().unwrap();
    let reviews = Reviews::default();
    present_file(&reviews, root, export(&view)).unwrap();
    let receipt = save_file(&reviews, root, export(&view)).unwrap();
    let document = receipt.document.clone();
    assert_eq!(word_lines(root, &document), expected(&view.review.draft));
    // The saved CV compares with what it was saved from, details included.
    let compared = saved_binding::Lookup::parse(
        "main",
        &serde_json::json!({"kind":"draft_receipt",
            "goalId":view.review.draft.request.selection.goal_id,"receipt":receipt}),
    )
    .unwrap()
    .compare(root);
    let compared = serde_json::json!(compared);
    assert_eq!(compared["state"], "matches", "{compared}");
    assert_eq!(
        compared["paragraphs"].as_array().unwrap().len(),
        expected(&view.review.draft).len()
    );
    document
}

/// Adds the files to a packet and saves it, which rebuilds each from the facts.
fn saved_packet(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
    files: &[(packet::Role, &StoredDocument)],
) -> packet::Receipt {
    let Scope::Campaign(campaign_id) = adoption.scope else {
        panic!("expected a Campaign fixture");
    };
    let members: Vec<_> = files
        .iter()
        .map(|(role, file)| packet::Member {
            role: role.clone(),
            file_version_id: file.file_version_id.clone(),
            filename: file.filename.clone(),
            content_digest: file.content_digest.clone(),
        })
        .collect();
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
    packets.present(root, &reviewed.operation).unwrap();
    packets.save(root, &reviewed.operation).unwrap()
}

#[test]
fn a_cv_and_a_letter_with_details_reach_a_packet_and_its_claim() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let cv = material(
            &adoption,
            Kind::Cv,
            vec![fact(root, "Counted test cartons.\nRecorded the total.")],
        );
        let letter = material(&adoption, Kind::Letter, cv.facts.clone());
        let mut files = Vec::new();
        for request in [cv, letter] {
            let review = prepared(&reviews, root, request.clone()).unwrap();
            assert_eq!(review.draft.contact_details, Some(block()));
            // A lost reply reads the same review, and so does the same work.
            assert_eq!(
                prepared(&reviews, root, request.clone()).unwrap().operation,
                review.operation
            );
            let shown = Reviews::default();
            shown.present(root, &review.operation).unwrap();
            let document = shown.save(root, &review.operation).unwrap();
            assert_eq!(word_lines(root, &document), expected(&review.draft));
            let lost = prepared(&Reviews::default(), root, request).unwrap();
            assert!(matches!(lost.state, State::Saved));
            assert_eq!(lost.document.as_ref(), Some(&document));
            let retained = retained_cv_text(&review.draft, &review.operation);
            assert_eq!(
                retained
                    .paragraphs()
                    .map(|(_, paragraph)| paragraph.text.clone())
                    .collect::<Vec<_>>(),
                expected(&review.draft)
            );
            files.push((review, document));
        }

        let saved = saved_packet(
            root,
            &adoption,
            &[
                (packet::Role::Cv, &files[0].1),
                (packet::Role::CoverLetter, &files[1].1),
            ],
        );
        let Scope::Campaign(campaign_id) = adoption.scope else {
            unreachable!()
        };
        let (_, verified) = with_scope(
            root,
            adoption.scope,
            adoption.assessment,
            |eligibility, observation| {
                packet::verify_for_claim(
                    root,
                    campaign_id,
                    &saved.operation,
                    eligibility,
                    observation,
                )
            },
        )
        .unwrap();
        assert!(material_claim_refusal(root, &verified).is_none());

        // An active letter is rebuilt before it can be edited.
        let letter = &files[1].0;
        let anchor = standalone_letter::ActiveAnchor {
            vacancy: standalone_letter::Vacancy::Campaign { campaign_id },
            assessment: adoption.assessment,
            selection: adoption.selection.clone(),
            original: letter.operation.clone(),
        };
        assert!(matches!(
            standalone_letter::read_active(root, anchor.clone()).unwrap(),
            OriginalLetter::Editable { .. }
        ));

        // The file of an edited letter carries the details of its original.
        letter_draft::save(
            root,
            letter_draft::tests::request(
                anchor.clone(),
                None,
                letter_draft::tests::wording("Dear hiring team,", "My reason.", ""),
            ),
        )
        .unwrap();
        let revision = letter_draft::head(root, &letter.operation)
            .unwrap()
            .unwrap();
        let input = serde_json::from_value(serde_json::json!(
            {"anchor":anchor,"revisionId":serde_json::json!(revision)["id"]}
        ))
        .unwrap();
        let edited = serde_json::json!(letter_draft::file::review(root, input).unwrap());
        assert_eq!(edited["status"], "current");
        assert_eq!(
            edited["file"]["contents"]["contactDetails"],
            serde_json::json!(block())
        );
    });
}

#[test]
fn every_revision_of_an_edited_cv_keeps_its_details() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = if panta {
                draft_order_fixture::retained_panta(root, goal_id).await
            } else {
                draft_order_fixture::current_campaign(root, goal_id, "42").await
            };
            let request = material(
                &adoption,
                Kind::Cv,
                vec![
                    fact(root, "Counted test cartons.\nRecorded the total."),
                    fact(root, "Printed destination labels."),
                    fact(root, "Checked package weights."),
                ],
            );
            let review = prepared(&Reviews::default(), root, request).unwrap();
            let original = selected(root, &review);
            saved_file(root, &original);

            let reversed = original.head.order.iter().rev().cloned().collect();
            let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
            settle(root, &admitted).unwrap();
            let reordered = reopen(root, &original);
            saved_file(root, &reordered);

            let target = reordered.head.order[2].clone();
            let worded = author_occurrence(root, &reordered, &target, 1, "Counted 𐀀 cartons.");
            let document = saved_file(root, &worded);
            // Reading a committed wording rebuilds it from the original.
            lookup(root, &worded.head.operation).unwrap().unwrap();
            if !panta {
                saved_packet(root, &adoption, &[(packet::Role::Cv, &document)]);
            }

            let labels = worded.head.order[1].clone();
            let hidden = membership_save(root, &worded, omit(&worded, &labels));
            let document = saved_file(root, &hidden);
            if !panta {
                saved_packet(root, &adoption, &[(packet::Role::Cv, &document)]);
                let Scope::Campaign(campaign_id) = adoption.scope else {
                    unreachable!()
                };
                let member = packet::Member {
                    role: packet::Role::Cv,
                    file_version_id: document.file_version_id.clone(),
                    filename: document.filename.clone(),
                    content_digest: document.content_digest.clone(),
                };
                let read = crate::campaign_materials::packet_saved_cv::read(
                    root,
                    crate::campaign_materials::packet_saved_cv::FrozenScope {
                        campaign_id,
                        assessment_id: adoption.assessment,
                        selection: &adoption.selection,
                        eligibility: &hidden.review.draft.eligibility,
                        source: &hidden.review.draft.source,
                        permits_edited_cv: true,
                    },
                    &member,
                )
                .unwrap();
                assert_eq!(
                    read.retained_text().paragraphs().count(),
                    expected(&hidden.review.draft).len()
                );
                let reply = crate::campaign_materials::packet_saved_cv::serialize_review(
                    &read.review,
                    serde_json::value::Serializer,
                )
                .unwrap();
                assert_eq!(reply["draft"]["contactDetails"], serde_json::json!(block()));
            }

            let swapped: Vec<_> = hidden.head.order.iter().rev().cloned().collect();
            let moved = membership_save(root, &hidden, super::super::request(&hidden, swapped));
            saved_file(root, &moved);
            let target = moved.head.order[0].clone();
            let reworded = author_occurrence(root, &moved, &target, 1, "Weighed packages.");
            saved_file(root, &reworded);
            let mut order = reworded.head.order.clone();
            order.push(labels.clone());
            let restored =
                membership_save(root, &reworded, restore(&reworded, &labels, order.clone()));
            assert_eq!(restored.head.order, order);
            saved_file(root, &restored);
        }
    });
}

#[test]
fn a_later_or_changed_block_is_told_apart_and_nothing_is_rewritten() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let request = material(&adoption, Kind::Cv, vec![fact(root, "Counted cartons.")]);
        let review = prepared(&Reviews::default(), root, request).unwrap();
        let id = review.operation.operation_id.to_string();
        let materials = root.join(crate::campaign_materials::FILE);
        let db = rusqlite::Connection::open(&materials).unwrap();
        let record: String = db
            .query_row(
                "SELECT record FROM material_reviews WHERE operation=?",
                [&id],
                |row| row.get(0),
            )
            .unwrap();
        let block = serde_json::to_string(&block()).unwrap();
        assert!(record.ends_with(&format!(r#","contactDetails":{block}}}"#)));
        let changed = |from: &str, to: &str| {
            let altered = record.replacen(from, to, 1);
            assert_ne!(altered, record);
            db.execute(
                "UPDATE material_reviews SET record=? WHERE operation=?",
                [&altered, &id],
            )
            .unwrap();
            lookup(root, &review.operation).map(|_| ())
        };
        assert_eq!(
            changed(
                r#""contactDetails":{"version":"1""#,
                r#""contactDetails":{"version":"2","colour":"blue""#
            ),
            Err(Error::LaterVersion)
        );
        for (from, to) in [
            (block.as_str(), r#"{"version":"1","lines":[]}"#),
            (block.as_str(), "null"),
            (r#""name":"Zoë"#, r#""name":" Zoë"#),
            (r#""lines":["#, r#""colour":"blue","lines":["#),
            (r#""name":"Zoë"#, r#""name":"Zoe"#),
            // Decodes to the same draft, so only the record itself shows it.
            (r#"{"request""#, r#"{"extra":1,"request""#),
        ] {
            assert_eq!(changed(from, to), Err(Error::StoreUnavailable), "{to}");
        }
        db.execute(
            "UPDATE material_reviews SET record=? WHERE operation=?",
            [&record, &id],
        )
        .unwrap();
        lookup(root, &review.operation).unwrap().unwrap();
    });
}

#[test]
fn a_layout_which_cannot_carry_the_details_is_refused() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let request = material(
            &adoption,
            Kind::Cv,
            vec![
                fact(root, "Counted cartons."),
                fact(root, "Printed labels."),
            ],
        );
        let review = prepared(&Reviews::default(), root, request).unwrap();
        let view = selected(root, &review);
        let composition = serde_json::json!({"binding": view.binding, "root": view.root,
            "revision": view.head.operation,
            "layout": {"profile":"two_columns_v1", "widths":"equal",
                "startNext": view.head.order.get(1)}});
        let input = layout_preview::Input::parse(&composition).unwrap();
        assert!(matches!(
            layout_preview::preview_bytes(root, input),
            Err(Error::ReviewUnavailable)
        ));
    });
}

#[test]
fn a_two_column_record_with_details_is_refused_when_everything_else_agrees() {
    tauri::async_runtime::block_on(async {
        for details in [None, Some(block())] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
            let request = material(
                &adoption,
                Kind::Cv,
                vec![
                    fact(root, "Counted cartons."),
                    fact(root, "Printed labels."),
                ],
            );
            let review = Reviews::default()
                .review_at_commit(root, request, details.as_ref(), campaign::now)
                .unwrap();
            let view = selected(root, &review);
            let composition = serde_json::json!({"binding": view.binding, "root": view.root,
                "revision": view.head.operation,
                "layout": {"profile":"two_columns_v1", "widths":"equal",
                    "startNext": view.head.order.get(1)}});
            let input = layout_preview::Input::parse(&composition).unwrap();
            let goal = input.goal_id().unwrap();
            let id = graphical_file::keep_review_without_details(root, input).unwrap();
            let read = graphical_file::check(root, goal, id, None);
            match details {
                None => assert!(read.unwrap().is_some()),
                Some(_) => assert_eq!(read.map(drop), Err(Error::StoreUnavailable)),
            }
        }
    });
}
