// Shared by the historical CV-order fixture and the current migration comparisons.
use serde_json::Value as NativeValue;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn order_fixture_paths() -> (PathBuf, PathBuf) {
    let output = PathBuf::from(std::env::var_os("KAREERO_ORDER_FIXTURE_WORK").unwrap());
    (output.join("profile"), output)
}

fn order_fixture_record() -> NativeValue {
    let file = std::env::var_os("KAREERO_ORDER_FIXTURE_RECORD").unwrap();
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn packet_member_digests(root: &Path, receipt: &crate::campaign_document_packet::Receipt) -> Vec<String> {
    read_packet_documents(root, receipt).iter().map(|bytes| format!("{:x}", Sha256::digest(bytes))).collect()
}

fn assert_original_order_history(root: &Path, native: &NativeValue) -> DraftView {
    let binding: DraftBinding = serde_json::from_value(native["draft"]["binding"].clone()).unwrap();
    let draft = read_draft(root, ReadInput {
        context: binding.scope.context.clone(), draft_id: Some(binding.draft_id), review: None,
    }).unwrap().unwrap();
    assert_eq!(json!(draft), native["draft"]);
    let goal = serde_json::from_value(native["goal"].clone()).unwrap();
    let page = history(root, HistoryInput { goal_id: goal, review: draft.root.clone(), before: None }).unwrap();
    assert_eq!(json!(page), native["orderHistory"]);
    let orders = native["orders"].as_array().unwrap();
    assert_eq!(orders.len(), 3);
    for entry in orders {
        let saved: OrderSave = serde_json::from_value(entry["save"].clone()).unwrap();
        let checked = observe(root, &saved, None);
        assert_eq!(json!(checked), entry["check"]);
        assert_eq!(stage(root, saved.request.clone()).unwrap(), saved);
    }
    let issued: ExportInput = serde_json::from_value(native["olderFile"]["input"].clone()).unwrap();
    let unimported: ExportInput = serde_json::from_value(native["pendingFile"]["input"].clone()).unwrap();
    let older = check_file(root, issued.clone()).unwrap();
    assert_eq!(json!(older), native["olderFile"]["check"]);
    let FileClaim::Saved(old_version) = file_claim(root, &issued).unwrap() else { panic!("expected the earlier issued version"); };
    assert_eq!(json!(old_version), native["olderFile"]["saved"]["document"]);
    assert_ne!(issued.revision, draft.head.operation);
    assert_eq!(issued.revision, draft.previous.as_ref().unwrap().operation);
    assert_eq!(unimported.revision, draft.head.operation);
    assert!(matches!(file_claim(root, &unimported).unwrap(), FileClaim::Pending));
    let pending = check_file(root, unimported).unwrap();
    assert!(pending.document.is_none() && pending.origin.is_none());
    assert_eq!(json!(pending), native["pendingFile"]["check"]);
    let receipt: crate::campaign_document_packet::Receipt = serde_json::from_value(native["packet"].clone()).unwrap();
    let earlier = crate::campaign_document_packet::check(root, &receipt.operation).unwrap().unwrap();
    assert_eq!(earlier, receipt);
    assert_eq!(json!(packet_member_digests(root, &earlier)), native["packetDigests"]);
    let reviews = Reviews::default();
    for key in ["baselineCv", "letter"] {
        let expected = &native[key];
        let op: Operation = serde_json::from_value(expected["operation"].clone()).unwrap();
        let original = reviews.list_goal(root, goal, None, Some(op.operation_id)).unwrap();
        assert_eq!(original.reviews.len(), 1);
        assert_eq!(json!(original.reviews[0]), *expected);
        assert_eq!(json!(reviews.check(root, &op).unwrap().unwrap()), expected["document"]);
    }
    draft
}
