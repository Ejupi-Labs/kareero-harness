//! A draft which holds contact details, through every path which rebuilds it.
//! Invented people and work.
use super::*;

#[path = "other_system_file_tests.rs"]
mod other_system_files;

#[path = "saved_file_check_tests.rs"]
mod saved_file_checks;

use crate::{
    campaign,
    campaign_document_packet::{self as packet, with_scope},
    campaign_materials::{
        State,
        draft_order::{graphical_file, layout_preview},
        kept_word_files::as_written_here,
        letter_draft, lookup, retained_cv_text,
        standalone_letter::{self, OriginalLetter},
    },
    career_documents::{DocumentMember, DocumentStore, StoredDocument},
    contact_details::{self, Details, DocumentDetails, SaveInput, Stored, TypedDetails},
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

const HEBREW_FACTS: [&str; 2] = [
    "ספרתי ארגזים במחסן בכל בוקר ורשמתי את הסכום ביומן העבודה של הצוות.",
    "Excel ברמת מומחה, כולל טבלאות ציר ודוחות שבועיים למנהלת המחסן.",
];
const ENGLISH_FACTS: [&str; 2] = [
    "Counted crates in the store room every morning and wrote the total in the team log.",
    "Made the weekly stock report for the store manager.",
];

/// A CV of these facts, and the choice of a two-column layout of it with the
/// second fact in the next column.
async fn two_column_layout(
    root: &Path,
    facts: [&str; 2],
    widths: &str,
    details: Option<&DocumentDetails>,
) -> (DraftView, layout_preview::Input) {
    let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
    let request = material(
        &adoption,
        Kind::Cv,
        facts.map(|words| fact(root, words)).to_vec(),
    );
    let review = Reviews::default()
        .review_at_commit(root, request, details, campaign::now)
        .unwrap();
    let view = selected(root, &review);
    let composition = serde_json::json!({"binding": view.binding, "root": view.root,
        "revision": view.head.operation,
        "layout": {"profile":"two_columns_v1", "widths":widths,
            "startNext": view.head.order.get(1)}});
    let input = layout_preview::Input::parse(&composition).unwrap();
    (view, input)
}

/// Writes the file where a person who wants to look at it asks for it.
fn keep_to_look_at(name: &str, bytes: &[u8]) {
    if let Some(folder) = std::env::var_os("KAREERO_CONTACT_DETAILS_OUTPUT") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(Path::new(&folder).join(name), bytes).unwrap();
    }
}

fn document_part(bytes: &[u8]) -> String {
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

/// Each paragraph of the file with its style, whether it reads from right to
/// left, whether it is aligned to its far end, and its words.
fn marked_lines(xml: &str) -> Vec<(&str, bool, bool, &str)> {
    xml.split("<w:p>")
        .skip(1)
        .map(|paragraph| {
            let style = paragraph.split_once(r#"<w:pStyle w:val=""#).unwrap().1;
            let text = paragraph
                .split_once(r#"<w:t xml:space="preserve">"#)
                .unwrap()
                .1;
            (
                style.split_once('"').unwrap().0,
                paragraph.contains("<w:bidi/>") && paragraph.contains("<w:rtl/>"),
                paragraph.contains(r#"<w:jc w:val="right"/>"#),
                text.split_once("</w:t>").unwrap().0,
            )
        })
        .collect()
}

/// The writer and the reader of this layout share one function for the header, so
/// the lines, their order and the side of the document are named here by
/// themselves.
#[test]
fn a_two_column_cv_writes_the_details_in_order_and_on_the_side_of_its_text() {
    const NORMAL: &str = "Normal";
    const NAME: &str = "Zoë Placeholder-Åkesson";
    const EMAIL: &str = "zoe@example.invalid";
    const PHONE: &str = "+00 000 000 000";
    const LINK: &str = "example.invalid/zoe";
    const HAN: &str = "正體字";
    const JOB: &str = "Synthetic warehouse role";
    tauri::async_runtime::block_on(async {
        // On the left only the Arabic place reads against the side. On the right
        // it is the only one of the details which does not.
        for (facts, on_the_right) in [(ENGLISH_FACTS, false), (HEBREW_FACTS, true)] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            // Only a document which stands on the left has unequal columns.
            let widths = if on_the_right { "equal" } else { "wider_left" };
            let (view, input) = two_column_layout(root, facts, widths, Some(&block())).await;
            assert_eq!(
                serde_json::to_value(&view).unwrap().get("equalColumnsOnly"),
                on_the_right.then_some(&serde_json::Value::Bool(true))
            );
            let (_, bytes) = layout_preview::preview_bytes(root, input).unwrap();
            keep_to_look_at(
                if on_the_right {
                    "two-column-on-the-right.docx"
                } else {
                    "two-column-on-the-left.docx"
                },
                &bytes,
            );
            let xml = document_part(&bytes);
            let side = on_the_right;
            assert_eq!(
                marked_lines(&xml),
                [
                    ("Title", false, side, NAME),
                    (NORMAL, false, side, EMAIL),
                    (NORMAL, false, side, PHONE),
                    (NORMAL, true, !side, "دبي"),
                    (NORMAL, false, side, LINK),
                    (NORMAL, false, side, HAN),
                    (NORMAL, false, side, JOB),
                    (NORMAL, side, false, facts[0]),
                    (NORMAL, side, false, facts[1]),
                ]
            );
            // The job title alone is bold and stands apart from the details.
            let title_line = xml
                .split("<w:p>")
                .find(|paragraph| paragraph.contains(JOB))
                .unwrap();
            assert!(title_line.contains(r#"<w:spacing w:before="180"/>"#));
            assert!(title_line.contains(r#"<w:rPr><w:b/><w:bCs/><w:szCs w:val="24"/>"#));
            assert_eq!(xml.matches("<w:b/>").count(), 1);
            assert_eq!(xml.matches("<w:spacing ").count(), 1);
            // The columns run the way of the document.
            let (first, second, direction) = if on_the_right {
                (4333, 4333, "<w:bidi/>")
            } else {
                (5070, 3596, "")
            };
            assert!(xml.ends_with(&format!(
                r#"<w:col w:w="{first}" w:space="360"/><w:col w:w="{second}" w:space="0"/></w:cols>{direction}</w:sectPr></w:body></w:document>"#
            )));
        }
    });
}

#[test]
fn a_cv_on_the_right_with_details_takes_equal_columns_only() {
    tauri::async_runtime::block_on(async {
        // On the left, and without the details, all three widths stay.
        for (facts, details, equal_only) in [
            (HEBREW_FACTS, Some(block()), true),
            (ENGLISH_FACTS, Some(block()), false),
            (HEBREW_FACTS, None, false),
        ] {
            for widths in ["equal", "wider_left", "wider_right"] {
                let directory = tempfile::tempdir().unwrap();
                let root = directory.path();
                let (_, input) = two_column_layout(root, facts, widths, details.as_ref()).await;
                let preview = layout_preview::preview(root, input.clone())
                    .map(|preview| serde_json::json!(preview));
                // The review names the file which the page saw. A refused one
                // saw none.
                let seen = preview.clone().unwrap_or_else(
                    |_| serde_json::json!({"contentDigest": "a".repeat(64), "byteLength": 1}),
                );
                let review = graphical_file::Input::parse(&serde_json::json!({
                    "kind": "review", "requestId": Uuid::new_v4(),
                    "composition": input, "photo": "off",
                    "contentDigest": seen["contentDigest"], "byteLength": seen["byteLength"],
                }))
                .unwrap();
                let review = graphical_file::handle(&Reviews::default(), root, review).map(|_| ());
                if equal_only && widths != "equal" {
                    assert_eq!(
                        preview.map(|_| ()),
                        Err(Error::EqualColumnsOnly),
                        "{widths}"
                    );
                    assert_eq!(review, Err(Error::EqualColumnsOnly), "{widths}");
                } else {
                    assert!(preview.is_ok(), "{widths}");
                    assert_eq!(review, Ok(()), "{widths}");
                }
            }
        }
    });
}

#[test]
fn a_two_column_cv_on_the_right_keeps_its_bytes() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let details = Details {
            name: Some("נועה דוגמה".into()),
            ..invented()
        };
        let block = block_of(&details);
        let (_, input) = two_column_layout(root, HEBREW_FACTS, "equal", block.as_ref()).await;
        let (_, bytes) = layout_preview::preview_bytes(root, input).unwrap();
        keep_to_look_at("contact-cv-two-column.docx", &bytes);
        // Block version 1 is written this way forever.
        assert_eq!(
            bytes,
            as_written_here(include_bytes!(
                "plain_cv_comparison_tests/saved_word_files/contact-cv-two-column.docx"
            ))
        );
    });
}

/// The same package with another document part.
fn with_document(bytes: &[u8], change: impl Fn(&str) -> String) -> Vec<u8> {
    let mut package = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut written = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut changed = false;
    for index in 0..package.len() {
        let mut part = package.by_index(index).unwrap();
        let name = part.name().unwrap().to_string();
        let mut content = String::new();
        part.read_to_string(&mut content).unwrap();
        if name == "word/document.xml" {
            let next = change(&content);
            changed = next != content;
            content = next;
        }
        written
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        std::io::Write::write_all(&mut written, content.as_bytes()).unwrap();
    }
    assert!(changed, "the change did not apply");
    written.finish().unwrap().into_inner()
}

/// The first paragraph of a document part, from its start to its end.
fn first_paragraph(xml: &str) -> &str {
    let start = xml.find("<w:p>").unwrap();
    let end = xml.find("</w:p>").unwrap() + "</w:p>".len();
    &xml[start..end]
}

#[test]
fn a_two_column_record_is_read_only_with_exactly_its_header_and_marks() {
    type Change = fn(&str) -> String;
    let changes: [(&str, Change); 11] = [
        ("a detail is left out", |xml| {
            xml.replacen(first_paragraph(xml), "", 1)
        }),
        ("a detail is added", |xml| {
            let first = first_paragraph(xml);
            xml.replacen(first, &first.repeat(2), 1)
        }),
        ("the name loses its title style", |xml| {
            xml.replacen(r#"w:val="Title""#, r#"w:val="Normal""#, 1)
        }),
        ("the name stands on the other side", |xml| {
            xml.replacen(r#"<w:jc w:val="right"/>"#, "", 1)
        }),
        ("a line loses its reading direction", |xml| {
            xml.replacen("<w:bidi/>", "", 1).replacen("<w:rtl/>", "", 1)
        }),
        ("a column line loses its complex size", |xml| {
            let line = xml.rfind(r#"<w:szCs w:val="24"/>"#).unwrap();
            let mut changed = xml.to_owned();
            changed.replace_range(line..line + r#"<w:szCs w:val="24"/>"#.len(), "");
            changed
        }),
        ("the columns run the other way", |xml| {
            xml.replacen("</w:cols><w:bidi/>", "</w:cols>", 1)
        }),
        ("a detail has other words", |xml| {
            xml.replacen("zoe@example.invalid", "zoe@example.invalid ", 1)
        }),
        ("the job title is not bold", |xml| {
            xml.replacen(
                "<w:b/><w:bCs/><w:szCs w:val=\"24\"/>",
                "<w:szCs w:val=\"24\"/>",
                1,
            )
        }),
        ("the job title loses its space", |xml| {
            xml.replacen(r#"<w:spacing w:before="180"/>"#, "", 1)
        }),
        ("the columns are unequal", |xml| {
            xml.replacen(r#"w:w="4333""#, r#"w:w="5070""#, 1).replacen(
                r#"w:w="4333""#,
                r#"w:w="3596""#,
                1,
            )
        }),
    ];
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let details = Details {
            name: Some("נועה דוגמה".into()),
            ..invented()
        };
        let block = block_of(&details);
        let (_, input) = two_column_layout(root, HEBREW_FACTS, "equal", block.as_ref()).await;
        let goal = input.goal_id().unwrap();
        let (_, written) = layout_preview::preview_bytes(root, input.clone()).unwrap();
        let read = |file: &dyn Fn(&Draft, Vec<u8>) -> Vec<u8>| {
            let id = graphical_file::keep_review_of_file(root, input.clone(), file).unwrap();
            graphical_file::check(root, goal, id, None).map(|review| review.is_some())
        };
        assert_eq!(read(&|_, bytes| bytes), Ok(true));
        // Each changed file is made before a write starts, so that a change
        // which does not apply fails here and leaves no store open.
        // The first is the file as it was written before this layout could hold
        // the details.
        let header = detail_lines().len();
        let without_details = with_document(&written, |xml| {
            (0..header).fold(xml.to_owned(), |xml, _| {
                xml.replacen(first_paragraph(&xml), "", 1)
            })
        });
        let changed: Vec<_> = std::iter::once(("the details are left out", without_details))
            .chain(
                changes
                    .into_iter()
                    .map(|(name, change)| (name, with_document(&written, change))),
            )
            .collect();
        for (name, file) in changed {
            assert_eq!(
                read(&|_, _| file.clone()),
                Err(Error::StoreUnavailable),
                "{name}"
            );
        }
    });
}

/// Saves these details in place of whatever is saved, as Career profile does.
fn keep_details(root: &Path, details: &Details) {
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
                name: details.name.clone().unwrap_or_default(),
                email: details.email.clone().unwrap_or_default(),
                phone: details.phone.clone().unwrap_or_default(),
                place: details.place.clone().unwrap_or_default(),
                lines: details.lines.clone(),
            },
        },
    )
    .unwrap();
}

fn named(name: &str) -> Details {
    Details {
        name: Some(name.into()),
        ..invented()
    }
}

fn block_of(details: &Details) -> Option<DocumentDetails> {
    DocumentDetails::of(details)
}

fn use_details(view: &DraftView, contact_details: Option<DocumentDetails>) -> StageInput {
    let mut input = request(view, view.head.order.clone());
    input.intent = OrderIntent::UseDetails { contact_details };
    input
}

/// Everything a revision holds except its own ID and its contact details.
fn work(draft: &Draft) -> Draft {
    let mut draft = draft.clone();
    draft.request.operation_id = None;
    draft.contact_details = None;
    draft
}

/// Saves the details and gives them to the CV, checking that nothing else
/// changes and that the revision before stays as it was, its file included.
fn give(root: &Path, view: &DraftView, details: &Details) -> DraftView {
    let earlier_file = saved_document(root, view);
    let earlier = lookup(root, &view.head.operation).unwrap().unwrap();
    keep_details(root, details);
    let input = use_details(view, block_of(details));
    let admitted = stage(root, input.clone()).unwrap();
    let settled = settle(root, &admitted).unwrap();
    let current = reopen(root, view);
    assert!(
        matches!(&settled.outcome, SaveOutcome::Committed { revision } if *revision == current.head)
    );
    assert_eq!(current.head.operation.operation_id, input.request_id);
    assert_eq!(current.head.ordinal, view.head.ordinal + 1);
    assert_eq!(current.head.order, view.head.order);
    assert_eq!(current.review.draft.contact_details, block_of(details));
    assert_eq!(work(&current.review.draft), work(&view.review.draft));
    assert_eq!(
        serde_json::json!(current.head)["contactDetailsFrom"],
        serde_json::json!(input.request_id)
    );
    // A repeated request after a lost reply answers with the same revision.
    let counts = material_counts(root);
    assert_eq!(stage(root, input).unwrap(), settled);
    assert_eq!(settle(root, &admitted).unwrap(), settled);
    assert_eq!(material_counts(root), counts);
    // Asking for what the CV already holds adds no revision.
    let again = stage(root, use_details(&current, block_of(details))).unwrap();
    let again = settle(root, &again).unwrap();
    assert!(
        matches!(&again.outcome, SaveOutcome::Unchanged { revision } if *revision == current.head)
    );
    assert_eq!(material_counts(root), counts);
    let kept = lookup(root, &view.head.operation).unwrap().unwrap();
    assert_eq!(kept.draft, earlier.draft);
    assert_eq!(kept.bytes, earlier.bytes);
    assert_eq!(
        saved_binding_document(root, &view.review.draft, &earlier_file),
        "matches"
    );
    current
}

/// Saves the head as a Word file, once.
fn saved_document(root: &Path, view: &DraftView) -> ExportReceipt {
    let reviews = Reviews::default();
    present_file(&reviews, root, export(view)).unwrap();
    save_file(&reviews, root, export(view)).unwrap()
}

fn saved_binding_document(root: &Path, draft: &Draft, receipt: &ExportReceipt) -> String {
    let compared = saved_binding::Lookup::parse(
        "main",
        &serde_json::json!({"kind":"draft_receipt",
            "goalId":draft.request.selection.goal_id,"receipt":receipt}),
    )
    .unwrap()
    .compare(root);
    serde_json::json!(compared)["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The head keeps these details, reopens, and its saved Word file holds them.
fn holds(root: &Path, view: &DraftView, details: &Details) -> StoredDocument {
    let view = reopen(root, view);
    assert_eq!(view.review.draft.contact_details, block_of(details));
    lookup(root, &view.head.operation).unwrap().unwrap();
    let receipt = saved_document(root, &view);
    let lines = word_lines(root, &receipt.document);
    assert_eq!(
        lines.first(),
        details.name.as_ref().or(view
            .review
            .draft
            .paragraphs
            .first()
            .map(|paragraph| &paragraph.text))
    );
    assert_eq!(
        saved_binding_document(root, &view.review.draft, &receipt),
        "matches"
    );
    receipt.document
}

#[test]
fn an_edited_cv_takes_new_details_or_none_and_keeps_the_rest() {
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
            let request_of = material(
                &adoption,
                Kind::Cv,
                vec![
                    fact(root, "Counted test cartons.\nRecorded the total."),
                    fact(root, "Printed destination labels."),
                    fact(root, "Checked package weights."),
                ],
            );
            // The original holds other details than any later revision.
            let review = prepared(&Reviews::default(), root, request_of).unwrap();
            let original = selected(root, &review);
            let reversed = original.head.order.iter().rev().cloned().collect();
            let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
            settle(root, &admitted).unwrap();
            let reordered = reopen(root, &original);
            let target = reordered.head.order[2].clone();
            let worded = author_occurrence(root, &reordered, &target, 1, "Counted 𐀀 cartons.");

            // A wording edit and a reorder rebuild from the original review and
            // must keep the block of the revision.
            let second = named("Second Placeholder");
            let renamed = give(root, &worded, &second);
            holds(root, &renamed, &second);
            let target = renamed.head.order[1].clone();
            let reworded = author_occurrence(root, &renamed, &target, 1, "Printed labels twice.");
            holds(root, &reworded, &second);
            let swapped = reworded.head.order.iter().rev().cloned().collect();
            let admitted = stage(root, super::super::request(&reworded, swapped)).unwrap();
            settle(root, &admitted).unwrap();
            let moved = reopen(root, &original);
            let document = holds(root, &moved, &second);
            if !panta {
                saved_packet(root, &adoption, &[(packet::Role::Cv, &document)]);
            }

            // The same with a section left out: omission, wording, order and
            // restoring project the original with the block of the revision.
            let labels = moved.head.order[1].clone();
            let hidden = membership_save(root, &moved, omit(&moved, &labels));
            holds(root, &hidden, &second);
            let third = named("Third Placeholder");
            let renamed = give(root, &hidden, &third);
            holds(root, &renamed, &third);
            let target = renamed.head.order[0].clone();
            let reworded = author_occurrence(root, &renamed, &target, 1, "Weighed packages.");
            holds(root, &reworded, &third);
            let swapped = reworded.head.order.iter().rev().cloned().collect();
            let moved = membership_save(root, &reworded, super::super::request(&reworded, swapped));
            let document = holds(root, &moved, &third);
            if !panta {
                saved_packet(root, &adoption, &[(packet::Role::Cv, &document)]);
            }
            let mut order = moved.head.order.clone();
            order.push(labels.clone());
            let restored = membership_save(root, &moved, restore(&moved, &labels, order));
            holds(root, &restored, &third);

            // Cleared details: none, which the next edit keeps.
            let none = Details::default();
            let cleared = give(root, &restored, &none);
            assert_eq!(cleared.review.draft.contact_details, None);
            holds(root, &cleared, &none);
            let target = cleared.head.order[0].clone();
            let reworded = author_occurrence(root, &cleared, &target, 1, "Weighed every package.");
            let document = holds(root, &reworded, &none);
            if !panta {
                saved_packet(root, &adoption, &[(packet::Role::Cv, &document)]);
            }
        }
    });
}

/// A campaign draft whose original holds no details, because none are saved.
async fn prepared_without_details(root: &Path) -> (draft_order_fixture::Adoption, DraftView) {
    let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
    let request = material(
        &adoption,
        Kind::Cv,
        vec![
            fact(root, "Counted cartons."),
            fact(root, "Printed labels."),
            fact(root, "Checked weights."),
        ],
    );
    let review = Reviews::default().review(root, request).unwrap();
    let view = selected(root, &review);
    (adoption, view)
}

/// The order requests which were recorded.
fn saves(root: &Path) -> i64 {
    read(root, |db| {
        db.query_row("SELECT count(*) FROM cv_order_saves", [], |row| row.get(0))
            .map_err(|_| Error::StoreUnavailable)
    })
    .unwrap()
    .unwrap_or_default()
}

#[test]
fn details_which_change_after_staging_leave_nothing_pending() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, view) = prepared_without_details(root).await;
        keep_details(root, &invented());

        // Nothing is recorded for details which are not the saved ones.
        for wrong in [None, block_of(&named("Other Placeholder"))] {
            assert_eq!(
                stage(root, use_details(&view, wrong)),
                Err(Error::ContactDetailsChanged)
            );
        }
        assert_eq!(saves(root), 0);
        let mut reordered = use_details(&view, Some(block()));
        reordered.order.reverse();
        assert!(matches!(
            stage(root, reordered).unwrap().outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidOrder
            }
        ));

        // A reorder which is still pending when the details change.
        let pending = stage(
            root,
            super::super::request(&view, view.head.order.iter().rev().cloned().collect()),
        )
        .unwrap();
        let admitted = stage(root, use_details(&view, Some(block()))).unwrap();
        // No other review may take the ID which the revision will have.
        let mut taken = view.review.draft.request.clone();
        taken.operation_id = Some(admitted.request.request_id);
        assert_eq!(
            Reviews::default().review(root, taken).map(drop),
            Err(Error::RequestConflict)
        );
        std::fs::write(root.join("contact-details.json"), b"damaged").unwrap();
        assert_eq!(
            stage(root, use_details(&view, None)),
            Err(Error::ContactDetailsUnreadable)
        );
        std::fs::remove_file(root.join("contact-details.json")).unwrap();
        let settled = settle(root, &admitted).unwrap();
        let current = reopen(root, &view);
        assert!(
            matches!(&settled.outcome, SaveOutcome::Committed { revision } if *revision == current.head)
        );
        assert_eq!(current.review.draft.contact_details, Some(block()));

        // The earlier request's parent and the saved head differ only in their
        // details, which is not damage.
        let observed = serde_json::json!(observe(root, &pending, None));
        assert_eq!(observed["observation"], "observed");
        assert_eq!(
            observed["advisory"]["head"],
            serde_json::json!(current.head),
            "{observed}"
        );
        assert_eq!(settle(root, &pending), Err(Error::StaleParent));
    });
}

#[test]
fn an_order_request_names_its_details_or_an_explicit_null() {
    let intent = |value: serde_json::Value| serde_json::from_value::<OrderIntent>(value);
    let block = serde_json::json!(block());
    assert!(matches!(
        intent(serde_json::json!({"kind":"use_details","contactDetails":block})),
        Ok(OrderIntent::UseDetails {
            contact_details: Some(_)
        })
    ));
    assert!(matches!(
        intent(serde_json::json!({"kind":"use_details","contactDetails":null})),
        Ok(OrderIntent::UseDetails {
            contact_details: None
        })
    ));
    for wrong in [
        serde_json::json!({"kind":"use_details"}),
        serde_json::json!({"kind":"use_details","contactDetails":{"version":"1","lines":[]}}),
        serde_json::json!({"kind":"use_details","contactDetails":null,"target":null}),
    ] {
        assert!(intent(wrong.clone()).is_err(), "{wrong}");
    }
}

/// Appends `candidate` as the next revision, naming the given request where one
/// is given, and reports whether reading it back accepts it. Nothing is kept.
fn accepts(
    root: &Path,
    parent: &DraftView,
    candidate: &Draft,
    contact_details_from: Option<Option<Uuid>>,
) -> bool {
    let mut candidate = candidate.clone();
    candidate.request.operation_id = Some(Uuid::new_v4());
    if let Some(membership) = &candidate.section_membership {
        let order = order_for(&candidate);
        let mut record = serde_json::json!(membership);
        record["included"] = serde_json::json!(order);
        candidate.section_membership = Some(serde_json::from_value(record).unwrap());
    }
    let mut accepted = false;
    let kept = write::<()>(root, |db| {
        let draft = RetainedDraft::exact(db, &parent.binding.scope, parent.binding.draft_id)?;
        let mut prepared = PreparedRevision::new(candidate, &parent.head).unwrap();
        if let Some(from) = contact_details_from {
            prepared.revision.contact_details_from = from;
        }
        let revision = prepared.append(db, &draft).unwrap();
        accepted = super::super::super::lookup_in(db, &revision.operation).is_ok();
        Err(Error::ReviewUnavailable)
    });
    assert_eq!(kept, Err(Error::ReviewUnavailable));
    accepted
}

#[test]
fn a_block_without_its_recorded_request_is_refused() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let reversed = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let plain = reopen(root, &original);

        let changed = |view: &DraftView, contact_details: Option<DocumentDetails>| {
            let mut draft = view.review.draft.clone();
            draft.contact_details = contact_details;
            draft
        };
        let other = block_of(&named("Unrecorded Placeholder"));
        let refused = |view: &DraftView| {
            // What the next revision would be without any change of details.
            assert!(accepts(root, view, &view.review.draft, None));
            assert!(!accepts(root, view, &changed(view, other.clone()), None));
            // Naming a request which set nothing, or none at all, does not help.
            for from in [admitted.request.request_id, Uuid::new_v4()] {
                assert!(!accepts(
                    root,
                    view,
                    &changed(view, other.clone()),
                    Some(Some(from))
                ));
            }
        };
        refused(&plain);
        let target = plain.head.order[0].clone();
        let worded = author_occurrence(root, &plain, &target, 1, "Sorted cartons.");
        refused(&worded);
        let labels = worded.head.order[1].clone();
        let hidden = membership_save(root, &worded, omit(&worded, &labels));
        refused(&hidden);

        // After a request has set details, the revisions which follow hold
        // exactly those, and keep saying which request it was.
        let second = named("Second Placeholder");
        let renamed = give(root, &hidden, &second);
        let from = renamed.head.contact_details_from;
        assert!(from.is_some());
        refused(&renamed);
        assert!(!accepts(root, &renamed, &changed(&renamed, None), None));
        assert!(!accepts(
            root,
            &renamed,
            &changed(&renamed, None),
            Some(None)
        ));
        assert!(!accepts(
            root,
            &renamed,
            &changed(&renamed, other.clone()),
            Some(from)
        ));
        let cleared = give(root, &renamed, &Details::default());
        refused(&cleared);
        // The request which was replaced no longer counts.
        assert!(!accepts(
            root,
            &cleared,
            &changed(&cleared, block_of(&second)),
            Some(from)
        ));
    });
}

#[test]
fn history_without_the_original_still_checks_a_recorded_block() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let goal_id = Uuid::parse_str(&original.binding.scope.context.selection.goal_id).unwrap();
        let labels = original.head.order[1].clone();
        let hidden = membership_save(root, &original, omit(&original, &labels));
        let renamed = give(root, &hidden, &invented());
        let page = || {
            Reviews::default()
                .catalogue(root, goal_id, None)
                .map(|page| serde_json::json!(page))
        };
        write(root, |db| {
            db.execute(
                "DELETE FROM material_reviews WHERE operation=?",
                [original.root.operation_id.to_string()],
            )
            .map_err(|_| Error::StoreUnavailable)
        })
        .unwrap();
        let listed = page().unwrap().to_string();
        assert!(listed.contains("section_unavailable"), "{listed}");
        assert!(listed.contains(&renamed.head.operation.operation_id.to_string()));
        // The request's own record is still required. Without it the revision is
        // held, and nothing of it is shown.
        write(root, |db| {
            db.execute(
                "DELETE FROM cv_order_saves WHERE request=?",
                [renamed.head.operation.operation_id.to_string()],
            )
            .map_err(|_| Error::StoreUnavailable)
        })
        .unwrap();
        let held = serde_json::json!({"state":"unreadable_review","goalId":goal_id,
            "operationId":renamed.head.operation.operation_id,"kind":"cv","reason":"damaged"});
        let listed = page().unwrap();
        assert!(
            listed["reviews"].as_array().unwrap().contains(&held),
            "{listed}"
        );
    });
}

#[test]
fn details_which_do_not_fit_the_record_are_refused_before_anything_is_recorded() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let limit = crate::campaign_materials::RECORD_LIMIT;
        let facts = facts_near_the_record_limit(root, &adoption);
        let review = Reviews::default()
            .review(root, material(&adoption, Kind::Cv, facts))
            .unwrap();
        let size = serde_json::to_string(&review.draft).unwrap().len();
        assert!(size <= limit && limit - size < 2 * ROOM, "{size}");
        let view = selected(root, &review);
        let long = long_details();
        keep_details(root, &long);
        assert_eq!(
            stage(root, use_details(&view, block_of(&long))),
            Err(Error::TooLongWithContactDetails)
        );
        assert_eq!(saves(root), 0);
        // A short name still fits.
        let short = Details {
            name: Some("Z".into()),
            ..Details::default()
        };
        give(root, &view, &short);
    });
}

/// Room which the record of a CV near its limit leaves, less than long details take.
const ROOM: usize = 100;

fn long_details() -> Details {
    Details {
        name: Some("Long Placeholder".into()),
        lines: vec!["x".repeat(200), "y".repeat(200), "z".repeat(190)],
        ..Details::default()
    }
}

/// The facts of a CV whose record leaves about `ROOM` bytes below its limit.
fn facts_near_the_record_limit(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
) -> Vec<FactChoice> {
    let limit = crate::campaign_materials::RECORD_LIMIT;
    let length = |facts: &[FactChoice]| {
        let review = Reviews::default()
            .review(root, material(adoption, Kind::Cv, facts.to_vec()))
            .unwrap();
        serde_json::to_string(&review.draft).unwrap().len()
    };
    // Facts of the longest length until another one would not fit.
    let mut facts = vec![fact(root, &"a".repeat(2000))];
    let one = length(&facts);
    facts.push(fact(root, &"b".repeat(2000)));
    let mut size = length(&facts);
    let each = size - one;
    while size + each < limit {
        facts.push(fact(root, &"c".repeat(2000)));
        size += each;
    }
    // The last one then leaves room for less than a full set of details.
    facts.push(fact(root, "d"));
    let short = length(&facts);
    facts.pop();
    facts.push(fact(root, &"e".repeat(1 + (limit - ROOM - short) / 3)));
    facts
}

/// The material reviews which were recorded.
fn reviews_kept(root: &Path) -> i64 {
    read(root, |db| {
        db.query_row("SELECT count(*) FROM material_reviews", [], |row| {
            row.get(0)
        })
        .map_err(|_| Error::StoreUnavailable)
    })
    .unwrap()
    .unwrap_or_default()
}

fn damage_the_details(root: &Path) {
    std::fs::write(root.join("contact-details.json"), "{").unwrap();
    assert!(matches!(
        contact_details::read(root),
        Stored::Unreadable { .. }
    ));
}

#[test]
fn a_new_cv_and_letter_carry_the_details_which_are_saved_when_they_are_prepared() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let facts = vec![fact(root, "Counted test cartons.")];
        let prepare = |kind| {
            let request = material(&adoption, kind, facts.clone());
            reviews
                .review(root, request.clone())
                .map(|review| (request, review))
        };
        let mut without = Vec::new();
        for kind in [Kind::Cv, Kind::Letter] {
            let (_, review) = prepare(kind).unwrap();
            assert_eq!(review.draft.contact_details, None);
            without.push(review);
        }
        // Details saved with every field empty are no details: the same work
        // is written to the same bytes.
        keep_details(root, &Details::default());
        for (kind, earlier) in [Kind::Cv, Kind::Letter].into_iter().zip(&without) {
            let (_, review) = prepare(kind).unwrap();
            assert_eq!(review.draft.contact_details, None);
            assert_eq!(review.content_digest, earlier.content_digest);
        }

        keep_details(root, &invented());
        let mut carried = Vec::new();
        for kind in [Kind::Cv, Kind::Letter] {
            let (request, review) = prepare(kind).unwrap();
            assert_eq!(review.draft.contact_details, Some(block()));
            let document = reviews.save(root, &review.operation).unwrap();
            assert_eq!(word_lines(root, &document), expected(&review.draft));
            carried.push((request, review.operation));
        }

        // A recorded preparation answers as recorded, whatever is saved now.
        keep_details(root, &named("Later Placeholder"));
        for (request, operation) in &carried {
            let lost = reviews.review(root, request.clone()).unwrap();
            assert_eq!(&lost.operation, operation);
            assert_eq!(lost.draft.contact_details, Some(block()));
        }
        damage_the_details(root);
        let kept = reviews_kept(root);
        for (request, operation) in &carried {
            let lost = reviews.review(root, request.clone()).unwrap();
            assert_eq!(&lost.operation, operation);
        }
        // Details which cannot be read are never left out silently.
        for kind in [Kind::Cv, Kind::Letter] {
            assert_eq!(
                prepare(kind).map(drop),
                Err(Error::ContactDetailsUnreadable)
            );
        }
        assert_eq!(reviews_kept(root), kept);
    });
}

#[test]
fn a_new_cv_which_fits_only_without_its_details_is_refused_before_it_is_kept() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let mut facts = facts_near_the_record_limit(root, &adoption);
        let kept = reviews_kept(root);
        keep_details(root, &long_details());
        let prepare = |facts: &[FactChoice]| {
            Reviews::default()
                .review(root, material(&adoption, Kind::Cv, facts.to_vec()))
                .map(drop)
        };
        assert_eq!(prepare(&facts), Err(Error::TooLongWithContactDetails));
        // Too long even without them is not put down to the details.
        facts.push(fact(root, &"f".repeat(2000)));
        assert_eq!(prepare(&facts), Err(Error::ReviewUnavailable));
        assert_eq!(reviews_kept(root), kept);
    });
}

/// Changes one recorded request, as only damage or a later version would.
fn change_request(
    root: &Path,
    id: Uuid,
    column: &str,
    change: impl FnOnce(&mut serde_json::Value),
) {
    let mut change = Some(change);
    write(root, |db| {
        let kept: String = db
            .query_row(
                &format!("SELECT {column} FROM cv_order_saves WHERE request=?"),
                [id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&kept).unwrap();
        change.take().unwrap()(&mut value);
        db.execute(
            &format!("UPDATE cv_order_saves SET {column}=? WHERE request=?"),
            [&value.to_string(), &id.to_string()],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_request_for_new_details_takes_no_used_id() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let reversed = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let moved = reopen(root, &original);
        keep_details(root, &invented());
        // The original revision has no request of its own under this ID.
        let mut taken = use_details(&moved, Some(block()));
        taken.request_id = original.head.operation.operation_id;
        assert_eq!(stage(root, taken), Err(Error::RequestConflict));
        assert_eq!(saves(root), 1);
    });
}

#[test]
fn details_are_set_only_by_the_committed_request_which_records_that_revision() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let renamed = give(root, &original, &invented());
        let id = renamed.head.operation.operation_id;
        let read_head = || lookup(root, &renamed.head.operation).map(|found| found.is_some());
        let mut kept = serde_json::Value::Null;
        change_request(root, id, "outcome", |outcome| kept = outcome.clone());
        type Change = fn(&mut serde_json::Value);
        let changes: [(&str, Change); 2] = [
            ("the request is not committed", |outcome| {
                *outcome = serde_json::json!(SaveOutcome::Pending);
            }),
            ("the request records another revision", |outcome| {
                outcome["revision"]["savedAt"] = "2000-01-01T00:00:00Z".into();
            }),
        ];
        for (name, change) in changes {
            change_request(root, id, "outcome", change);
            assert_eq!(read_head(), Err(Error::StoreUnavailable), "{name}");
            change_request(root, id, "outcome", |outcome| *outcome = kept.clone());
            assert_eq!(read_head(), Ok(true), "{name}");
        }
        // A later block version in the request is not damage.
        change_request(root, id, "record", |record| {
            record["intent"]["contactDetails"]["version"] = "2".into();
        });
        assert_eq!(read_head(), Err(Error::LaterVersion));
    });
}

#[test]
fn a_reordered_cv_opens_when_its_original_cannot_be_read() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (_, original) = prepared_without_details(root).await;
        let reversed = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let moved = reopen(root, &original);
        let id = original.root.operation_id.to_string();
        for column in ["record", "docx"] {
            let set = |value: &[u8]| {
                write(root, |db| {
                    let sql = format!(
                        "UPDATE material_reviews SET {column}=CAST(?1 AS {}) WHERE operation=?2",
                        if column == "record" { "TEXT" } else { "BLOB" }
                    );
                    db.execute(&sql, rusqlite::params![value, id]).unwrap();
                    Ok(())
                })
                .unwrap();
            };
            let kept: Vec<u8> = read(root, |db| {
                db.query_row(
                    &format!(
                        "SELECT CAST({column} AS BLOB) FROM material_reviews WHERE operation=?"
                    ),
                    [&id],
                    |row| row.get(0),
                )
                .map_err(|_| Error::StoreUnavailable)
            })
            .unwrap()
            .unwrap();
            set(b"{}");
            assert!(lookup(root, &original.root).is_err(), "{column}");
            assert!(
                lookup(root, &moved.head.operation).unwrap().is_some(),
                "{column}"
            );
            assert_eq!(reopen(root, &original).head, moved.head, "{column}");
            set(&kept);
            assert!(lookup(root, &original.root).is_ok(), "{column}");
        }
    });
}

#[test]
fn details_which_do_not_fit_a_cv_with_a_left_out_section_are_named_as_such() {
    tauri::async_runtime::block_on(async {
        let long = Details {
            name: Some("Long Placeholder".into()),
            lines: vec!["x".repeat(200), "y".repeat(200), "z".repeat(190)],
            ..Details::default()
        };
        let limit = crate::campaign_materials::RECORD_LIMIT;
        // A CV of as many long facts as fit, then one of the given length and a
        // short one which is left out. The second entry is its record's size.
        let shortened = |long_facts: usize, last: usize| {
            let long_words = "a".repeat(2000);
            async move {
                let directory = tempfile::tempdir().unwrap();
                let root = directory.path().to_path_buf();
                let adoption =
                    draft_order_fixture::current_campaign(&root, goal(&root), "42").await;
                let mut facts: Vec<_> = (0..long_facts).map(|_| fact(&root, &long_words)).collect();
                facts.push(fact(&root, &"e".repeat(last)));
                facts.push(fact(&root, "d"));
                let review = Reviews::default()
                    .review(&root, material(&adoption, Kind::Cv, facts))
                    .ok()?;
                let view = selected(&root, &review);
                let left_out = view.head.order.last().unwrap().clone();
                let hidden = membership_save(&root, &view, omit(&view, &left_out));
                let size = serde_json::to_string(&hidden.review.draft).unwrap().len();
                Some((directory, hidden, size))
            }
        };
        // Each long fact adds the same size, and each letter of the last three.
        let (_, _, one) = shortened(1, 1).await.unwrap();
        let (_, _, two) = shortened(2, 1).await.unwrap();
        let each = two - one;
        let mut count = 1 + (limit - 100 - one) / each;
        if one + (count - 1) * each + 3 * 1999 < limit - 100 {
            count += 1;
        }
        let size = one + (count - 1) * each;
        let (count, last) = if size <= limit - 100 {
            (count, 1 + (limit - 100 - size) / 3)
        } else {
            (count - 1, 1 + (limit - 100 - (size - each)) / 3)
        };
        let (directory, hidden, size) = shortened(count, last.min(2000)).await.unwrap();
        let root = directory.path();
        assert!(size <= limit && limit - size < 200, "{size}");
        keep_details(root, &long);
        let recorded = saves(root);
        assert_eq!(
            stage(root, use_details(&hidden, block_of(&long))),
            Err(Error::TooLongWithContactDetails)
        );
        assert_eq!(saves(root), recorded);
    });
}

/// What the draft pages read about one CV: the draft, its two-column preview,
/// and that file at review and once saved.
fn page_replies(root: &Path, view: &DraftView) -> serde_json::Value {
    let view = reopen(root, view);
    let goal_id = view.review.draft.request.selection.goal_id.clone();
    let composition = serde_json::json!({"binding": view.binding, "root": view.root,
        "revision": view.head.operation,
        "layout": {"profile":"two_columns_v1","widths":"equal","startNext":null}});
    let preview =
        layout_preview::preview(root, layout_preview::Input::parse(&composition).unwrap()).unwrap();
    let preview = serde_json::json!(preview);
    let reviews = Reviews::default();
    let answer = |input: serde_json::Value| {
        let input = graphical_file::Input::parse(&input).unwrap();
        serde_json::to_value(graphical_file::handle(&reviews, root, input).unwrap()).unwrap()
    };
    let reviewed = answer(
        serde_json::json!({"kind":"review","requestId":Uuid::new_v4(),
        "composition":composition,"photo":"off","contentDigest":preview["contentDigest"],
        "byteLength":preview["byteLength"]}),
    );
    let saved = answer(
        serde_json::json!({"kind":"save","goalId":goal_id,"operation":reviewed["operation"]}),
    );
    // A page reads the original of a CV with left-out sections by itself.
    let original: crate::campaign_materials::CataloguePage = reviews
        .list_goal_with_applicant(
            None,
            root,
            Uuid::parse_str(&goal_id).unwrap(),
            None,
            Some(view.root.operation_id),
        )
        .unwrap()
        .into();
    serde_json::json!({"view":view,"preview":preview,"reviewed":reviewed,"saved":saved,
        "original":original})
}

/// Replaces what differs from run to run, keeping which values are equal.
fn settled_values(value: &mut serde_json::Value, seen: &mut Vec<String>) {
    match value {
        serde_json::Value::Array(items) => {
            items.iter_mut().for_each(|item| settled_values(item, seen))
        }
        serde_json::Value::Object(members) => members
            .values_mut()
            .for_each(|item| settled_values(item, seen)),
        serde_json::Value::String(text) => {
            let id = text.len() == 36 && Uuid::parse_str(text).is_ok();
            let digest = text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
            if id || digest {
                let place = seen
                    .iter()
                    .position(|known| known == text)
                    .unwrap_or_else(|| {
                        seen.push(text.clone());
                        seen.len() - 1
                    });
                *text = format!("{} {place}", if id { "id" } else { "digest" });
            } else if time::OffsetDateTime::parse(
                text,
                &time::format_description::well_known::Rfc3339,
            )
            .is_ok()
            {
                *text = "a time".into();
            }
        }
        serde_json::Value::Number(number)
            if number.as_u64().is_some_and(|number| number > 1_000_000_000) =>
        {
            *value = "a time".into();
        }
        _ => {}
    }
}

/// The page tests read these replies. They must stay what the commands answer.
#[test]
fn the_kept_page_replies_are_what_the_commands_answer() {
    tauri::async_runtime::block_on(async {
        let mut all = serde_json::Map::new();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let facts = vec![
            fact(root, "Counted test cartons.\nRecorded the total."),
            fact(root, "Printed destination labels."),
            fact(root, "Checked package weights."),
        ];
        let request_of = material(&adoption, Kind::Cv, facts);
        let original = selected(
            root,
            &prepared(&Reviews::default(), root, request_of).unwrap(),
        );
        let reversed = original.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::request(&original, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let reordered = reopen(root, &original);
        let target = reordered.head.order[2].clone();
        let worded = author_occurrence(root, &reordered, &target, 1, "Counted cartons.");
        let labels = worded.head.order[1].clone();
        let hidden = membership_save(root, &worded, omit(&worded, &labels));
        let mut order = hidden.head.order.clone();
        order.push(labels.clone());
        let restored = membership_save(root, &hidden, restore(&hidden, &labels, order));
        let renamed = give(root, &restored, &named("Second Placeholder"));
        all.insert(
            "newDetailsAfterSectionChanges".into(),
            page_replies(root, &renamed),
        );

        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let facts = vec![
            fact(root, "Counted test cartons."),
            fact(root, "Printed destination labels."),
        ];
        let request_of = material(&adoption, Kind::Cv, facts);
        let original = selected(
            root,
            &prepared(&Reviews::default(), root, request_of).unwrap(),
        );
        let renamed = give(root, &original, &named("Second Placeholder"));
        let reversed = renamed.head.order.iter().rev().cloned().collect();
        let admitted = stage(root, super::super::request(&renamed, reversed)).unwrap();
        settle(root, &admitted).unwrap();
        let moved = reopen(root, &renamed);
        all.insert(
            "reorderedAfterNewDetails".into(),
            page_replies(root, &moved),
        );
        let cleared = give(root, &moved, &Details::default());
        all.insert("detailsCleared".into(), page_replies(root, &cleared));

        let mut answered = serde_json::Value::Object(all);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/campaign_materials/contact-details-page-replies.json");
        if !path.exists() {
            std::fs::write(&path, serde_json::to_vec(&answered).unwrap()).unwrap();
            panic!("wrote the replies which the page tests read; run the test again");
        }
        let mut kept: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        settled_values(&mut answered, &mut Vec::new());
        settled_values(&mut kept, &mut Vec::new());
        assert_eq!(
            answered, kept,
            "the replies changed: delete {path:?} and run again, then run the page tests"
        );
    });
}

#[test]
fn a_record_with_the_block_is_one_held_row_without_the_names_of_its_fields() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let cv = |contribution| material(&adoption, Kind::Cv, vec![fact(root, contribution)]);
        reviews.review(root, cv("Counted test cartons.")).unwrap();
        keep_details(root, &invented());
        let signed = reviews.review(root, cv("Printed labels.")).unwrap();
        let path = root.join(crate::campaign_materials::FILE);
        // A version without the block cannot rebuild the record, as here.
        Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?",
                [signed.operation.operation_id.to_string()],
            )
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        let rows = || {
            let page = reviews.catalogue(root, goal_id, None).unwrap();
            let page = serde_json::to_value(page).unwrap();
            page["reviews"].as_array().unwrap().clone()
        };
        let held = |rows: &[serde_json::Value]| {
            rows.iter()
                .filter_map(|row| row["reason"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_ne!(held(&rows()), ["newer"]);
        let _earlier = crate::campaign_materials::catalogue::forget_contact_fields();
        let listed = rows();
        assert_eq!(listed.len(), 2);
        assert_eq!(held(&listed), ["newer"]);
        assert!(std::fs::read(&path).unwrap() == before);
    })
}
