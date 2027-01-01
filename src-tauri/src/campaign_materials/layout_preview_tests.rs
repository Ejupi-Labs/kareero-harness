use super::*;
use crate::{
    campaign_materials::{NarrativeChoice, Provenance, draft_order::layout_preview as native},
    career_documents::{self, DocumentMember, DocumentStore},
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const DUPLICATE: &str = "L’atelier & <stock>";
const AUTHORED: &str = "Vérifié & ajusté <stock> 𐀀e\u{301}";
const FINAL: &str = "Dernière ligne";
const NARRATIVE: &str = "Genève · travail local";

fn input(view: &DraftView, widths: &str, start: Option<&FactReference>) -> Value {
    json!({
        "binding": view.binding, "root": view.root, "revision": view.head.operation,
        "layout": {"profile": "two_columns_v1", "widths": widths, "startNext": start}
    })
}

fn read_preview(root: &Path, request: &Value) -> Result<Value, Error> {
    serde_json::to_value(native::preview(root, native::Input::parse(request)?)?)
        .map_err(|_| Error::StoreUnavailable)
}

fn stored_tree(root: &Path) -> BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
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

fn ordered_xml(bytes: &[u8]) -> (String, Vec<(bool, String)>) {
    let mut package = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(package.len(), 5);
    let mut names = package.file_names().collect::<Result<Vec<_>, _>>().unwrap();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "[Content_Types].xml",
            "_rels/.rels",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/styles.xml"
        ]
    );
    let mut relations = String::new();
    package
        .by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut relations)
        .unwrap();
    assert!(!relations.contains("TargetMode"));
    assert_eq!(relations.matches("<Relationship ").count(), 1);
    let mut xml = String::new();
    package
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let ordered = xml
        .split("<w:p>")
        .skip(1)
        .map(|p| {
            let p = p.split_once("</w:p>").unwrap().0;
            let text = p
                .split_once("<w:t xml:space=\"preserve\">")
                .unwrap()
                .1
                .split_once("</w:t>")
                .unwrap()
                .0
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            (p.contains("<w:br w:type=\"column\"/>"), text)
        })
        .collect();
    (xml, ordered)
}

async fn setup(root: &Path, panta: bool, reviews: &Reviews) -> DraftView {
    let goal_id = goal(root);
    let adoption = if panta {
        draft_order_fixture::retained_panta(root, goal_id).await
    } else {
        draft_order_fixture::current_campaign(root, goal_id, "42").await
    };
    let mut request = material(
        &adoption,
        Kind::Cv,
        vec![
            fact(root, &format!("{DUPLICATE}\n{DUPLICATE}")),
            fact(root, &format!("{DUPLICATE}\nOther section")),
            fact(root, FINAL),
        ],
    );
    let documents = DocumentStore::new(root);
    let narrative =
        career_documents::inspect("Narrative.txt", NARRATIVE.as_bytes().to_vec()).unwrap();
    let saved = documents
        .import(
            &narrative,
            &narrative.metadata().token,
            &narrative.metadata().content_digest,
            "narrative",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    request.narrative = Some(NarrativeChoice {
        file_version_id: saved.file_version_id,
        content_digest: saved.content_digest,
        excerpt: NARRATIVE.into(),
    });
    selected(root, &reviews.review(root, request).unwrap())
}

fn compare_bytes(
    root: &Path,
    view: &DraftView,
    request: &Value,
    break_index: Option<usize>,
    left: u32,
    right: u32,
) -> Vec<u8> {
    let (result, bytes) =
        native::preview_bytes(root, native::Input::parse(request).unwrap()).unwrap();
    let expected = json!({
        "binding": request["binding"], "root": request["root"], "revision": request["revision"],
        "layout": request["layout"], "paragraphs": view.review.draft.paragraphs,
        "byteLength": bytes.len(), "contentDigest": format!("{:x}", Sha256::digest(&bytes))
    });
    assert!(!bytes.is_empty());
    assert_eq!(serde_json::to_value(result).unwrap(), expected);
    assert_eq!(read_preview(root, request).unwrap(), expected);
    let (xml, paragraphs) = ordered_xml(&bytes);
    assert_eq!(
        paragraphs
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>(),
        view.review
            .draft
            .paragraphs
            .iter()
            .map(|paragraph| paragraph.text.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        paragraphs
            .iter()
            .enumerate()
            .filter_map(|(index, (start, _))| start.then_some(index))
            .collect::<Vec<_>>(),
        break_index.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(xml.matches("<w:sectPr>").count(), 2);
    assert_eq!(xml.matches("<w:cols w:num=\"1\"/>").count(), 1);
    assert!(xml.contains("<w:type w:val=\"continuous\"/>"));
    assert!(xml.contains("<w:pgSz w:w=\"11906\" w:h=\"16838\"/>"));
    assert!(xml.contains(&format!(
        "<w:col w:w=\"{left}\" w:space=\"360\"/><w:col w:w=\"{right}\" w:space=\"0\"/>"
    )));
    assert!(!xml.contains("<w:drawing"));
    assert!(!xml.contains("w:val=\"Title\""));
    assert!(!xml.contains("w:val=\"Heading1\""));
    bytes
}

#[test]
fn saved_layout_read_preserves_authored_duplicate_occurrences_widths_and_plain_custody() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let reviews = Reviews::default();
            let original = setup(root, panta, &reviews).await;
            present_file(&reviews, root, export(&original)).unwrap();
            let earlier = save_file(&reviews, root, export(&original)).unwrap();
            let earlier_bytes = || {
                DocumentStore::new(root)
                    .read_verified_members(&[DocumentMember {
                        file_version_id: earlier.document.file_version_id.clone(),
                        filename: earlier.document.filename.clone(),
                        content_digest: earlier.document.content_digest.clone(),
                    }])
                    .unwrap()
                    .pop()
                    .unwrap()
                    .bytes
            };
            let plain = earlier_bytes();
            let before = stored_tree(root);
            compare_bytes(
                root,
                &original,
                &input(&original, "equal", None),
                None,
                4333,
                4333,
            );
            assert_eq!(stored_tree(root), before);
            let authored = append_authored_paragraph(root, &original, AUTHORED);
            let reordered = stage(
                root,
                request(
                    &authored,
                    vec![
                        authored.head.order[1].clone(),
                        authored.head.order[0].clone(),
                        authored.head.order[2].clone(),
                    ],
                ),
            )
            .unwrap();
            settle(root, &reordered).unwrap();
            let head = reopen(root, &original);
            let expected = [
                head.review.draft.source.listing_title.as_str(),
                NARRATIVE,
                DUPLICATE,
                "Other section",
                DUPLICATE,
                AUTHORED,
                FINAL,
            ];
            assert_eq!(
                head.review
                    .draft
                    .paragraphs
                    .iter()
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            let before = stored_tree(root);
            let count = material_counts(root);
            let mut files = Vec::new();
            for (width, left, right) in [
                ("equal", 4333, 4333),
                ("wider_left", 5070, 3596),
                ("wider_right", 3596, 5070),
            ] {
                let request = input(&head, width, Some(&head.head.order[2]));
                let bytes = compare_bytes(root, &head, &request, Some(6), left, right);
                assert!(!files.contains(&bytes));
                files.push(bytes);
            }
            compare_bytes(
                root,
                &head,
                &input(&head, "equal", Some(&head.head.order[1])),
                Some(4),
                4333,
                4333,
            );
            compare_bytes(root, &head, &input(&head, "equal", None), None, 4333, 4333);
            assert_eq!(stored_tree(root), before);
            assert_eq!(material_counts(root), count);
            assert!(check_file(root, export(&head)).unwrap().document.is_none());
            assert!(matches!(
                save_file(&reviews, root, export(&head)),
                Err(Error::ReviewUnavailable)
            ));
            assert_eq!(stored_tree(root), before);
            assert_eq!(earlier_bytes(), plain);

            let omitted_ref = head.head.order[0].clone();
            let mut omission = request(&head, head.head.order[1..].to_vec());
            omission.intent = OrderIntent::OmitSection {
                target: omitted_ref.clone(),
            };
            let omission = stage(root, omission).unwrap();
            settle(root, &omission).unwrap();
            let omitted = reopen(root, &original);
            let preview = read_preview(root, &input(&omitted, "equal", None)).unwrap();
            let paragraphs: Vec<crate::campaign_materials::DraftParagraph> =
                serde_json::from_value(preview["paragraphs"].clone()).unwrap();
            assert!(paragraphs.iter().all(|p| !matches!(&p.provenance, Provenance::Fact {id, revision} if id == &omitted_ref.id && revision == &omitted_ref.revision)));
            assert!(paragraphs.iter().any(|p| p.text == AUTHORED));
            assert!(read_preview(root, &input(&omitted, "equal", Some(&omitted_ref))).is_err());
            let mut restore = request(&omitted, head.head.order.clone());
            restore.intent = OrderIntent::RestoreSection {
                target: omitted_ref,
            };
            let restore = stage(root, restore).unwrap();
            settle(root, &restore).unwrap();
            let restored = reopen(root, &original);
            let preview = read_preview(root, &input(&restored, "equal", None)).unwrap();
            assert_eq!(preview["paragraphs"], json!(head.review.draft.paragraphs));
        }
    });
}

#[test]
fn stale_mixed_pending_and_revised_sources_cannot_return_a_layout() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let reviews = Reviews::default();
        let original = setup(root, false, &reviews).await;
        let other = setup(root, true, &reviews).await;
        let authored = append_authored_paragraph(root, &original, AUTHORED);
        let current = input(&authored, "equal", None);
        let before = stored_tree(root);
        assert!(read_preview(root, &input(&original, "equal", None)).is_err());
        assert!(
            read_preview(
                root,
                &input(&authored, "equal", Some(&authored.head.order[0]))
            )
            .is_err()
        );
        assert!(
            read_preview(root, &input(&authored, "equal", Some(&other.head.order[1]))).is_err()
        );
        for (field, replacement) in [
            ("binding", json!(other.binding)),
            ("root", json!(other.root)),
            ("revision", json!(other.head.operation)),
        ] {
            let mut bad = current.clone();
            bad[field] = replacement;
            assert!(read_preview(root, &bad).is_err());
        }
        assert_eq!(stored_tree(root), before);
        let pending = stage(
            root,
            request(
                &authored,
                authored.head.order.iter().rev().cloned().collect(),
            ),
        )
        .unwrap();
        assert_eq!(pending.outcome, SaveOutcome::Pending);
        let before = stored_tree(root);
        assert!(read_preview(root, &current).is_err());
        assert_eq!(stored_tree(root), before);
        settle(root, &pending).unwrap();
        let latest = reopen(root, &original);
        let current = input(&latest, "equal", None);
        assert!(read_preview(root, &current).is_ok());
        let other_request = input(&other, "equal", None);
        assert!(read_preview(root, &other_request).is_ok());
        let context = other.binding.scope.context.panta_context_id.unwrap();
        let goal_id = Uuid::parse_str(&other.binding.scope.context.selection.goal_id).unwrap();
        let next = draft_order_fixture::prepare_panta_verification(root, goal_id, context).await;
        let verified =
            draft_order_fixture::persist_panta_verification(root, &next, &"b".repeat(64))
                .await
                .unwrap();
        assert_eq!(verified["status"], "verified");
        let before = stored_tree(root);
        assert!(read_preview(root, &other_request).is_err());
        assert_eq!(stored_tree(root), before);
        let fact = &latest.review.draft.facts[0];
        ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: Some(fact.id.clone()),
                expected_revision: Some(fact.revision.clone()),
                kind: fact.kind.clone(),
                contribution: "Changed synthetic evidence".into(),
                source: fact.source.clone(),
            })
            .unwrap();
        let before = stored_tree(root);
        assert!(read_preview(root, &current).is_err());
        assert_eq!(stored_tree(root), before);
    });
}

/// Another window saved first: a pending request whose expected revision has
/// been overtaken can never be saved, so the layout does not wait for it.
#[test]
fn a_request_which_can_no_longer_be_saved_does_not_hold_back_the_layout() {
    tauri::async_runtime::block_on(async {
        for wording_first in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let view = setup(root, false, &Reviews::default()).await;
            let reversed =
                |view: &DraftView| request(view, view.head.order.iter().rev().cloned().collect());
            if wording_first {
                let mut words = wording_input(&view, "Counted the deliveries again.");
                words.target.emitted_ordinal = 1;
                let review = wording::review(root, words).unwrap();
                wording::stage(root, approved_wording(&review)).unwrap();
            } else {
                // The same order as the parent, so that its saving changes nothing.
                stage(root, request(&view, view.head.order.clone())).unwrap();
            }
            // It can still be saved, so the layout waits for it.
            let current = input(&view, "equal", None);
            assert_eq!(read_preview(root, &current), Err(Error::ReviewUnavailable));
            let other = stage(root, reversed(&view)).unwrap();
            settle(root, &other).unwrap();
            let latest = reopen(root, &view);
            assert_ne!(latest.head, view.head);
            let before = stored_tree(root);
            let current = input(&latest, "equal", None);
            assert!(read_preview(root, &current).is_ok(), "{wording_first}");
            assert_eq!(stored_tree(root), before);
            // A request for the revision which is now saved holds it back again.
            stage(root, reversed(&latest)).unwrap();
            assert_eq!(read_preview(root, &current), Err(Error::ReviewUnavailable));
        }
    });
}

#[test]
fn layout_wire_requires_closed_named_objects_and_an_explicit_nullable_start() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = setup(root, false, &Reviews::default()).await;
        let valid = input(&view, "equal", None);
        assert!(native::Input::parse(&valid).is_ok());
        for pointer in [
            "/binding",
            "/binding/scope",
            "/binding/scope/context",
            "/binding/scope/context/selection",
            "/binding/scope/publication",
            "/root",
            "/revision",
            "/layout",
        ] {
            let mut extra = valid.clone();
            extra
                .pointer_mut(pointer)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .insert("extra".into(), json!(true));
            assert!(
                native::Input::parse(&extra).is_err(),
                "accepted extra field at {pointer}"
            );
            let mut positional = valid.clone();
            let nested = positional.pointer_mut(pointer).unwrap();
            *nested = Value::Array(nested.as_object().unwrap().values().cloned().collect());
            assert!(
                native::Input::parse(&positional).is_err(),
                "accepted positional object at {pointer}"
            );
        }
        let mut missing = valid.clone();
        missing["layout"]
            .as_object_mut()
            .unwrap()
            .remove("startNext");
        assert!(native::Input::parse(&missing).is_err());
        for (field, replacement) in [
            ("profile", json!("other")),
            ("widths", json!(5)),
            (
                "startNext",
                json!([view.head.order[1].id, view.head.order[1].revision]),
            ),
            (
                "startNext",
                json!({"id": "invalid", "revision": view.head.order[1].revision}),
            ),
        ] {
            let mut changed = valid.clone();
            changed["layout"][field] = replacement;
            assert!(native::Input::parse(&changed).is_err());
        }
        assert!(
            native::Input::parse(&json!([
                valid["binding"],
                valid["root"],
                valid["revision"],
                valid["layout"]
            ]))
            .is_err()
        );
        let mut extra = valid;
        extra["paragraphs"] = json!([]);
        assert!(native::Input::parse(&extra).is_err());
    });
}
