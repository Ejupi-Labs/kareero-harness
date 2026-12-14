use super::section_membership_reads::{append_fixture, omit_fixture, saved_wording_and_order};
use super::*;

const COLD_PARENT: &str = "KAREERO_CV_ANCESTRY_TEST_DIRECTORY";

fn append_as_historical_fixture(root: &Path, parent: &mut DraftView, material: Draft) {
    let next = write(root, |db| append_fixture(db, parent, material.clone())).unwrap();
    parent.previous = Some(std::mem::replace(&mut parent.head, next.clone()));
    parent.review.operation = next.operation;
    parent.review.draft = material;
}

fn read_in_fresh_process(root: &Path, expected: &DraftView, with_complete_evidence: bool) {
    let input = json!({
        "context": expected.binding.scope.context, "draftId": expected.binding.draft_id,
        "review": null
    });
    let outcome = Command::new(std::env::current_exe().unwrap())
        .args([
            "campaign_materials::draft_order::tests::section_ancestry::cold_reader",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(COLD_PARENT, root)
        .env("KAREERO_CV_ANCESTRY_READ", input.to_string())
        .env(
            "KAREERO_CV_ANCESTRY_HEAD",
            serde_json::to_string(&expected.head).unwrap(),
        )
        .env(
            "KAREERO_CV_ANCESTRY_COMPLETE",
            if with_complete_evidence { "yes" } else { "no" },
        )
        .output()
        .unwrap();
    assert!(
        outcome.status.success(),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert!(String::from_utf8_lossy(&outcome.stdout).contains("1 passed; 0 failed"));
}

#[test]
fn cold_reader() {
    let Some(root) = std::env::var_os(COLD_PARENT) else {
        return;
    };
    let root = Path::new(&root);
    let input = serde_json::from_str(&std::env::var("KAREERO_CV_ANCESTRY_READ").unwrap()).unwrap();
    let expected: Revision =
        serde_json::from_str(&std::env::var("KAREERO_CV_ANCESTRY_HEAD").unwrap()).unwrap();
    let result = read_draft(root, input);
    let file = Reviews::default().check(root, &expected.operation);
    if std::env::var("KAREERO_CV_ANCESTRY_COMPLETE").as_deref() == Ok("yes") {
        assert_eq!(result.unwrap().unwrap().head, expected);
        assert!(file.unwrap().is_none());
    } else {
        assert!(matches!(
            result,
            Err(Error::StoreUnavailable | Error::ReviewUnavailable)
        ));
        assert!(matches!(
            file,
            Err(Error::StoreUnavailable | Error::ReviewUnavailable)
        ));
    }
}

#[test]
fn cold_head_rejects_an_intermediate_membership_that_lost_a_surviving_authored_occurrence() {
    tauri::async_runtime::block_on(async {
        for complete in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let (original, mut parent, earlier_file) = saved_wording_and_order(root).await;
            let file = export(&parent);
            let mut first = omit_fixture(&original, &parent, 1);
            if !complete {
                first.authored_wording = None;
                first.paragraphs = crate::campaign_materials::deterministic_paragraphs(
                    &first.request,
                    &first.source,
                    &first.facts,
                )
                .unwrap();
            }
            append_as_historical_fixture(root, &mut parent, first);
            // The child is locally consistent with that intermediate: both carry the same
            // wording, captured blocks and surviving A section. Only the older material
            // can establish whether A's authored second occurrence is still present.
            let second = omit_fixture(&original, &parent, 2);
            append_as_historical_fixture(root, &mut parent, second);
            let material_store = root.join(crate::campaign_materials::FILE);
            let bytes_before = fs::read(&material_store).unwrap();
            read_in_fresh_process(root, &parent, complete);
            assert_eq!(fs::read(material_store).unwrap(), bytes_before);
            assert_eq!(
                check_file(root, file).unwrap().document,
                Some(earlier_file.document)
            );
            if complete {
                let read = reopen(root, &original);
                assert_eq!(
                    read.review.draft.paragraphs[2].text,
                    "Checked the deliveries before dispatch. 𐀀e\u{301}"
                );
            }
        }
    });
}

#[test]
fn cold_head_requires_each_prior_membership_review_even_when_its_omitted_capture_is_available() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (original, mut parent, earlier_file) = saved_wording_and_order(root).await;
        let old_file = export(&parent);
        let first = omit_fixture(&original, &parent, 1);
        append_as_historical_fixture(root, &mut parent, first);
        let removed = parent.head.operation.operation_id;
        for _ in 0..2 {
            let mut carried = parent.review.draft.clone();
            carried.request.operation_id = Some(Uuid::new_v4());
            append_as_historical_fixture(root, &mut parent, carried);
        }
        read_in_fresh_process(root, &parent, true);
        write(root, |db| {
            assert_eq!(
                db.execute(
                    "DELETE FROM material_reviews WHERE operation=?",
                    [removed.to_string()]
                )
                .unwrap(),
                1
            );
            Ok(())
        })
        .unwrap();
        let material_store = root.join(crate::campaign_materials::FILE);
        let bytes_before = fs::read(&material_store).unwrap();
        read_in_fresh_process(root, &parent, false);
        assert_eq!(fs::read(material_store).unwrap(), bytes_before);
        assert_eq!(
            check_file(root, old_file).unwrap().document,
            Some(earlier_file.document)
        );
    });
}

fn next_fixture_order(parent: &DraftView) -> Draft {
    let mut reordered = parent.review.draft.clone();
    reordered.request.operation_id = Some(Uuid::new_v4());
    reordered.request.facts.rotate_left(1);
    reordered.facts.rotate_left(1);
    reordered.paragraphs = crate::campaign_materials::deterministic_paragraphs(
        &reordered.request,
        &reordered.source,
        &reordered.facts,
    )
    .unwrap();
    if let Some(membership) = &reordered.section_membership {
        let mut record = serde_json::to_value(membership).unwrap();
        record["included"] = json!(order_for(&reordered));
        reordered.section_membership = Some(serde_json::from_value(record).unwrap());
    }
    reordered
}

fn append_prior_orders(root: &Path, parent: &mut DraftView, count: usize) {
    write(root, |db| {
        for _ in 0..count {
            let material = next_fixture_order(parent);
            let revision = append_fixture(db, parent, material.clone())?;
            parent.head = revision;
            parent.review.draft = material;
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn cold_membership_ancestry_preserves_a_long_edited_cv_and_allows_its_next_omission() {
    const EARLIER_ORDERS: usize = 137;
    const MEMBERSHIP_ORDERS: usize = 139;

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let mut parent = reopen(root, &original);
        append_prior_orders(root, &mut parent, EARLIER_ORDERS);
        let target = original.head.order[0].clone();
        let mut omission = request(
            &parent,
            parent
                .head
                .order
                .iter()
                .filter(|item| **item != target)
                .cloned()
                .collect(),
        );
        omission.intent = OrderIntent::OmitSection { target };
        let admitted = stage(root, omission).unwrap();
        settle(root, &admitted).unwrap();
        parent = reopen(root, &original);
        read_in_fresh_process(root, &parent, true);

        append_prior_orders(root, &mut parent, MEMBERSHIP_ORDERS);
        read_in_fresh_process(root, &parent, true);
        let target = parent.head.order[0].clone();
        let mut one_more = request(&parent, parent.head.order[1..].to_vec());
        one_more.intent = OrderIntent::OmitSection { target };
        let pending = stage(root, one_more).unwrap();
        assert_eq!(pending.outcome, SaveOutcome::Pending);
        let final_save = settle(root, &pending).unwrap();
        let SaveOutcome::Committed { revision } = &final_save.outcome else {
            panic!("expected later omission")
        };
        let latest = reopen(root, &original);
        assert_eq!(&latest.head, revision);
        assert_eq!(
            latest.head.ordinal as usize,
            1 + EARLIER_ORDERS + 1 + MEMBERSHIP_ORDERS + 1
        );
        assert_eq!(latest.head.order.len(), 1);
        read_in_fresh_process(root, &latest, true);
        assert!(
            lookup_in_test(root, &original.head.operation)
                .draft
                .section_membership
                .is_none()
        );
    });
}
