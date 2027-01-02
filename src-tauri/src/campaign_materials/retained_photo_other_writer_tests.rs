//! A two-column CV with a photo, reviewed and saved where the writer differs.
use super::*;
use crate::{
    campaign_materials::kept_word_files::write_as_another_system, career_documents::StoredDocument,
};

#[test]
fn a_reviewed_cv_with_a_photo_is_repeated_and_saved_where_the_writer_differs() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "equal");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = editor.open();
        let stage = editor.choose(&empty).unwrap();
        let cropped = editor
            .change(&empty, Uuid::new_v4(), use_stage(&stage, "crop"))
            .unwrap();
        let request = json!({"kind":"review","composition":input,"requestId":Uuid::new_v4(),
            "photo":{"generation":cropped["generation"],"choice":cropped["photo"]},
            "contentDigest":cropped["contentDigest"],"byteLength":cropped["byteLength"]});
        let first = apply(&reviews, root, &request).unwrap();
        let reviewed: Vec<u8> =
            rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
                .unwrap()
                .query_row("SELECT docx FROM graphical_cv_reviews", [], |row| {
                    row.get(0)
                })
                .unwrap();

        let _other = write_as_another_system();
        // The writer does give other bytes for the file with the photo.
        assert_ne!(editor.open()["contentDigest"], cropped["contentDigest"]);
        let again = apply(&reviews, root, &request).unwrap();
        assert!(again.operation == first.operation);
        let saved = apply(&reviews, root, &save_request(goal_id, &first.operation)).unwrap();
        let saved = serde_json::to_value(saved).unwrap();
        assert_eq!(saved["state"], "saved");
        let document: StoredDocument = serde_json::from_value(saved["document"].clone()).unwrap();
        let file = DocumentStore::new(root)
            .read_verified_members(&[DocumentMember {
                file_version_id: document.file_version_id,
                filename: document.filename,
                content_digest: document.content_digest,
            }])
            .unwrap();
        assert!(file[0].bytes == reviewed, "the reviewed file is saved");
    });
}

#[test]
fn a_changed_crop_stays_refused_where_the_writer_differs() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "equal");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = editor.open();
        let stage = editor.choose(&empty).unwrap();
        let cropped = editor
            .change(&empty, Uuid::new_v4(), use_stage(&stage, "crop"))
            .unwrap();
        let review = editor.review(&cropped).unwrap();

        let _other = write_as_another_system();
        let frame = editor
            .send(json!({"kind":"stage","source":"edit","generation":cropped["generation"]}))
            .unwrap();
        editor
            .change(&cropped, Uuid::new_v4(), use_stage(&frame, "fit"))
            .unwrap();
        assert!(apply(&reviews, root, &save_request(goal_id, &review.operation)).is_err());
        assert_eq!(file_count(root), 0);
    });
}
