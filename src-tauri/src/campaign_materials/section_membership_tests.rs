use super::*;
use crate::campaign_materials::Provenance;

const ORIGINAL: &str = "Checked the deliveries.";
const AUTHORED: &str = "Checked the deliveries before dispatch. 𐀀e\u{301}";
const THIRD: &str = "Checked the shift log.";

pub(super) async fn saved_wording_and_order(root: &Path) -> (DraftView, DraftView, ExportReceipt) {
    let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
    let reviews = Reviews::default();
    let repeated = format!("{ORIGINAL}\n\n{ORIGINAL}");
    let choices = vec![
        fact(root, &repeated),
        fact(root, &repeated),
        fact(root, THIRD),
    ];
    let review = reviews
        .review(root, material(&adoption, Kind::Cv, choices))
        .unwrap();
    let original = selected(root, &review);
    let authored = append_authored_paragraph(root, &original, AUTHORED);
    let reordered = stage(
        root,
        request(
            &authored,
            authored.head.order.iter().rev().cloned().collect(),
        ),
    )
    .unwrap();
    settle(root, &reordered).unwrap();
    let parent = reopen(root, &authored);
    let file = export(&parent);
    present_file(&reviews, root, file.clone()).unwrap();
    let saved = save_file(&reviews, root, file).unwrap();
    (original, parent, saved)
}

// The fixture supplies the persisted representation independently of the product projector.
pub(super) fn omit_fixture(original: &DraftView, parent: &DraftView, index: usize) -> Draft {
    let source = &original.head.order[index];
    let mut visible = parent.review.draft.clone();
    visible.request.operation_id = Some(Uuid::new_v4());
    visible.request.facts.retain(|f| f.id != source.id);
    visible.facts.retain(|f| f.id != source.id);
    let mut effective = Vec::new();
    visible.paragraphs.retain(|paragraph| {
        if matches!(&paragraph.provenance, Provenance::Fact { id, revision } if *id == source.id && *revision == source.revision) {
            effective.push(paragraph.text.clone());
            false
        } else {
            true
        }
    });
    let parent_json = serde_json::to_value(&parent.review.draft).unwrap();
    let mut omitted = parent_json
        .pointer("/sectionMembership/omitted")
        .and_then(|blocks| blocks.as_array())
        .cloned()
        .unwrap_or_default();
    omitted.push(json!({
        "source": source, "capturedFrom": parent.head.operation, "orderAtOmission": parent.head.order,
        "effectiveParagraphs": effective
    }));
    visible.section_membership = Some(
        serde_json::from_value(json!({
            "version": "1", "draftId": original.binding.draft_id, "root": original.root,
            "original": original.head.order, "included": order_for(&visible), "omitted": omitted
        }))
        .unwrap(),
    );
    visible
}

pub(super) fn append_fixture(
    db: &Connection,
    parent: &DraftView,
    candidate: Draft,
) -> Result<Revision, Error> {
    let retained = RetainedDraft::exact(db, &parent.binding.scope, parent.binding.draft_id)?;
    PreparedRevision::new(candidate, &parent.head)?.append(db, &retained)
}

#[test]
fn cold_membership_read_retains_both_omission_orders_authored_occurrences_and_earlier_file_claim() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (original, parent, earlier_file) = saved_wording_and_order(root).await;
        let first = omit_fixture(&original, &parent, 0);
        let saved_first = write(root, |db| append_fixture(db, &parent, first.clone())).unwrap();
        let first_read = reopen(root, &original);
        assert_eq!(first_read.head, saved_first);
        assert_eq!(first_read.review.draft, first);
        assert_eq!(
            first_read
                .review
                .draft
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            ["Synthetic warehouse role", THIRD, ORIGINAL, ORIGINAL]
        );
        let second = omit_fixture(&original, &first_read, 1);
        let saved_second =
            write(root, |db| append_fixture(db, &first_read, second.clone())).unwrap();
        let db_path = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&db_path).unwrap();
        let latest = reopen(root, &original);
        assert_eq!(latest.head, saved_second);
        assert_eq!(latest.review.draft, second);
        assert_eq!(latest.head.order, vec![original.head.order[2].clone()]);
        let proof = serde_json::to_value(&latest.review.draft.section_membership).unwrap();
        assert_eq!(proof["original"], json!(original.head.order));
        assert_eq!(proof["omitted"][0]["source"], json!(original.head.order[0]));
        assert_eq!(
            proof["omitted"][0]["orderAtOmission"],
            json!(parent.head.order)
        );
        assert_eq!(
            proof["omitted"][0]["effectiveParagraphs"],
            json!([ORIGINAL, AUTHORED])
        );
        assert_eq!(proof["omitted"][1]["source"], json!(original.head.order[1]));
        assert_eq!(
            proof["omitted"][1]["orderAtOmission"],
            json!(first_read.head.order)
        );
        assert_eq!(
            proof["omitted"][1]["effectiveParagraphs"],
            json!([ORIGINAL, ORIGINAL])
        );
        assert_eq!(
            latest
                .review
                .draft
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            ["Synthetic warehouse role", THIRD]
        );
        let prior = check_file(root, export(&parent)).unwrap();
        assert_eq!(prior.document.as_ref(), Some(&earlier_file.document));
        let Some(FileOrigin::Generated {
            review: prior_origin,
        }) = prior.origin
        else {
            panic!("earlier generated file lost its review origin");
        };
        let FileOrigin::Generated {
            review: original_origin,
        } = earlier_file.origin;
        assert_eq!(prior_origin, original_origin);
        assert_eq!(
            Reviews::default()
                .check(root, &parent.head.operation)
                .unwrap(),
            prior.document
        );
        assert!(
            check_file(root, export(&latest))
                .unwrap()
                .document
                .is_none()
        );
        let presented = present_file(&Reviews::default(), root, export(&latest)).unwrap();
        assert_eq!(presented.revision, latest.head.operation);
        assert_eq!(presented.review.draft, latest.review.draft);
        assert!(presented.review.document.is_none());
        assert_eq!(fs::read(&db_path).unwrap(), before);

        // Equal visible content cannot change a descendant's persisted lineage to the old format.
        let mut old_encoding = original.review.draft.clone();
        old_encoding.request.operation_id = Some(Uuid::new_v4());
        let rollback: Result<(), Error> = write(root, |db| {
            let revision = append_fixture(db, &latest, old_encoding)?;
            assert!(lookup_in(db, &revision.operation).is_err());
            Err(Error::ReviewUnavailable)
        });
        assert!(matches!(rollback, Err(Error::ReviewUnavailable)));
        assert_eq!(fs::read(db_path).unwrap(), before);
        let unchanged = stage(root, request(&latest, latest.head.order.clone())).unwrap();
        assert_eq!(
            settle(root, &unchanged).unwrap().outcome,
            SaveOutcome::Unchanged {
                revision: latest.head
            }
        );
    });
}

#[test]
fn incomplete_coverage_changed_occurrences_or_unbound_omission_order_cannot_reopen() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (original, parent, _) = saved_wording_and_order(root).await;
        let first = omit_fixture(&original, &parent, 0);
        let base = serde_json::to_value(&first).unwrap();
        for (description, pointer, replacement) in [
            ("missing source", "/sectionMembership/omitted", json!([])),
            (
                "duplicate coverage",
                "/sectionMembership/included/0",
                json!(original.head.order[0]),
            ),
            (
                "different revision",
                "/sectionMembership/original/0/revision",
                json!(original.head.order[1].revision),
            ),
            (
                "wrong root",
                "/sectionMembership/root",
                json!(parent.head.operation),
            ),
            (
                "different draft",
                "/sectionMembership/draftId",
                json!(Uuid::new_v4()),
            ),
            (
                "order copied from root",
                "/sectionMembership/omitted/0/orderAtOmission",
                json!(original.head.order),
            ),
            (
                "unrecorded omission",
                "/sectionMembership/omitted/0/capturedFrom",
                json!(original.root),
            ),
            (
                "lost authored occurrence",
                "/sectionMembership/omitted/0/effectiveParagraphs",
                json!([ORIGINAL, ORIGINAL]),
            ),
            (
                "changed visible output",
                "/paragraphs/1/text",
                json!(AUTHORED),
            ),
        ] {
            let mut value = base.clone();
            *value.pointer_mut(pointer).unwrap() = replacement;
            let candidate: Draft = serde_json::from_value(value).unwrap();
            let rollback: Result<(), Error> = write(root, |db| {
                let revision = append_fixture(db, &parent, candidate)?;
                assert!(lookup_in(db, &revision.operation).is_err(), "{description}");
                Err(Error::ReviewUnavailable)
            });
            assert!(
                matches!(rollback, Err(Error::ReviewUnavailable)),
                "{description}"
            );
        }
        // Omit an unedited sibling. A self-consistent deterministic projection must still
        // preserve the parent's authored text on the other, included section.
        let mut lost_visible_edit = omit_fixture(&original, &parent, 1);
        lost_visible_edit.authored_wording = None;
        let edited = lost_visible_edit
            .paragraphs
            .iter_mut()
            .find(|p| p.text == AUTHORED)
            .unwrap();
        edited.text = ORIGINAL.to_string();
        let rollback: Result<(), Error> = write(root, |db| {
            let revision = append_fixture(db, &parent, lost_visible_edit)?;
            assert!(
                lookup_in(db, &revision.operation).is_err(),
                "lost surviving sibling's edit"
            );
            Err(Error::ReviewUnavailable)
        });
        assert!(matches!(rollback, Err(Error::ReviewUnavailable)));

        for replacement in [json!(null), json!({"version":"2"})] {
            let mut value = base.clone();
            value["sectionMembership"] = replacement;
            assert!(serde_json::from_value::<Draft>(value).is_err());
        }
        for marker in [None, Some("0".repeat(64))] {
            let rollback: Result<(), Error> = write(root, |db| {
                let mut revision = append_fixture(db, &parent, first.clone())?;
                revision.section_membership_digest = marker;
                db.execute(
                    "UPDATE cv_draft_revisions SET record=? WHERE operation=?",
                    params![
                        encode(&revision)?,
                        revision.operation.operation_id.to_string()
                    ],
                )
                .unwrap();
                assert!(
                    lookup_in(db, &revision.operation).is_err(),
                    "unbound membership digest"
                );
                Err(Error::ReviewUnavailable)
            });
            assert!(matches!(rollback, Err(Error::ReviewUnavailable)));
        }

        let mut no_content = base;
        no_content["sectionMembership"]["included"] = json!([]);
        for (index, paragraphs) in [(1, json!([ORIGINAL, ORIGINAL])), (2, json!([THIRD]))] {
            no_content["sectionMembership"]["omitted"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "source":original.head.order[index], "capturedFrom": parent.head.operation,
                    "orderAtOmission":parent.head.order, "effectiveParagraphs":paragraphs
                }));
        }
        no_content["request"]["facts"] = json!([]);
        no_content["facts"] = json!([]);
        no_content["paragraphs"].as_array_mut().unwrap().truncate(1);
        let rollback: Result<(), Error> = write(root, |db| {
            let revision =
                append_fixture(db, &parent, serde_json::from_value(no_content).unwrap())?;
            assert!(lookup_in(db, &revision.operation).is_err(), "title alone");
            Err(Error::ReviewUnavailable)
        });
        assert!(matches!(rollback, Err(Error::ReviewUnavailable)));
        assert_eq!(reopen(root, &original).head, parent.head);

        let omitted_sibling = omit_fixture(&original, &parent, 1);
        write(root, |db| append_fixture(db, &parent, omitted_sibling)).unwrap();
        let membership_parent = reopen(root, &original);
        for reorder in [false, true] {
            let mut lost_anchor = membership_parent.review.draft.clone();
            lost_anchor.request.operation_id = Some(Uuid::new_v4());
            lost_anchor.authored_wording = None;
            if reorder {
                lost_anchor.facts.reverse();
                lost_anchor.request.facts.reverse();
            }
            lost_anchor.paragraphs = crate::campaign_materials::deterministic_paragraphs(
                &lost_anchor.request,
                &lost_anchor.source,
                &lost_anchor.facts,
            )
            .unwrap();
            let mut value = serde_json::to_value(&lost_anchor).unwrap();
            value["sectionMembership"]["included"] = json!(order_for(&lost_anchor));
            let rollback: Result<(), Error> = write(root, |db| {
                let revision = append_fixture(
                    db,
                    &membership_parent,
                    serde_json::from_value(value).unwrap(),
                )?;
                assert!(
                    lookup_in(db, &revision.operation).is_err(),
                    "lost visible anchor, reordered={reorder}"
                );
                Err(Error::ReviewUnavailable)
            });
            assert!(matches!(rollback, Err(Error::ReviewUnavailable)));
        }
        assert_eq!(reopen(root, &original).head, membership_parent.head);
    });
}
