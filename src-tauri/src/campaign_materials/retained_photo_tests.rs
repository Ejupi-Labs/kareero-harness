//! From an explicit local selection to the saved version of one CV.
use super::*;
use crate::campaign_materials::draft_order::retained_photo;
use cv_photo::{Asset, CaptureInfo, Dimensions, SourceKind};
use sha2::{Digest, Sha256};

struct Editor<'a> {
    reviews: &'a Reviews,
    root: &'a Path,
    document: &'a Value,
    id: Uuid,
}

impl Editor<'_> {
    fn request(&self, action: Value) -> Value {
        json!({"editorId":self.id,"composition":self.document,"action":action})
    }

    fn send(&self, action: Value) -> Result<Value, Error> {
        let input = retained_photo::Input::parse(&self.request(action))?;
        retained_photo::handle(self.reviews, self.root, input)
    }

    fn open(&self) -> Value {
        self.send(json!({"kind":"open"})).unwrap()
    }

    fn choose(&self, current: &Value) -> Result<Value, Error> {
        let input = retained_photo::Input::parse(&self.request(json!({
            "kind":"stage","source":"choose","generation":current["generation"]
        })))?;
        let ticket = retained_photo::begin_choice(self.reviews, self.root, input)?;
        retained_photo::finish_choice(self.reviews, self.root, ticket, Some(synthetic_asset()))
    }

    fn change(&self, current: &Value, id: Uuid, edit: Value) -> Result<Value, Error> {
        self.send(json!({"kind":"change","requestId":id,"generation":current["generation"],"change":edit}))
    }

    fn check(&self, current: &Value, id: Uuid) -> Result<Value, Error> {
        self.send(json!({"kind":"check","requestId":id,"generation":current["generation"]}))
    }

    fn review(&self, current: &Value) -> Result<native::GraphicalReview, Error> {
        let decision = if current["generation"].is_null() {
            json!("off")
        } else {
            json!({"generation":current["generation"],"choice":current["photo"]})
        };
        apply(
            self.reviews,
            self.root,
            &json!({
                "kind":"review","composition":self.document,"requestId":Uuid::new_v4(),
                "photo":decision,"contentDigest":current["contentDigest"],"byteLength":current["byteLength"]
            }),
        )
    }
}

fn synthetic_asset() -> Asset {
    let dimensions = Dimensions {
        width: 128,
        height: 96,
    };
    let mut rgb = Vec::new();
    for y in 0..96u8 {
        for x in 0..128u8 {
            rgb.extend_from_slice(&[x, y, 255 - x]);
        }
    }
    let info = CaptureInfo {
        source_kind: SourceKind::Png,
        source_bytes: 1700,
        source_sha256: Sha256::digest(b"synthetic-camera-annotation").into(),
        source_dimensions: dimensions,
        orientation: 1,
        oriented_dimensions: dimensions,
        rgb_sha256: Sha256::digest(&rgb).into(),
    };
    Asset::restore(info, rgb).unwrap()
}

fn use_stage(stage: &Value, mode: &str) -> Value {
    json!({"kind":"use","token":stage["token"],"mode":mode,"crop":{"x":7,"y":13,"side":72}})
}

#[test]
fn crop_memory_undo_and_identical_recapture_require_their_own_current_review() {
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
        let materials = root.join(crate::campaign_materials::FILE);
        let original = fs::read(&materials).unwrap();
        let empty = editor.open();
        assert_eq!(empty["outcome"], "ready");
        assert!(empty["generation"].is_null() && empty["photo"].is_null());
        let staged = editor.choose(&empty).unwrap();
        assert_eq!(staged["photo"]["mode"], "fit");
        assert_eq!(staged["photo"]["crop"], json!({"x":16,"y":0,"side":96}));
        assert!(!staged.to_string().contains("synthetic-camera-annotation"));
        editor
            .send(json!({"kind":"cancel","token":staged["token"]}))
            .unwrap();
        assert!(
            editor
                .change(&empty, Uuid::new_v4(), use_stage(&staged, "crop"))
                .is_err()
        );
        assert_eq!(fs::read(&materials).unwrap(), original);
        let old = editor.review(&empty).unwrap();
        let stage = editor.choose(&empty).unwrap();
        let request = Uuid::new_v4();
        let cropped = editor
            .change(&empty, request, use_stage(&stage, "crop"))
            .unwrap();
        assert_ne!(cropped["generation"], empty["generation"]);
        assert_eq!(cropped["photo"]["crop"], json!({"x":7,"y":13,"side":72}));
        assert_eq!(editor.check(&empty, request).unwrap(), cropped);
        assert!(editor.check(&cropped, request).is_err());
        assert!(apply(&reviews, root, &save_request(goal_id, &old.operation)).is_err());
        let crop_review = editor.review(&cropped).unwrap();
        let frame = editor
            .send(json!({"kind":"stage","source":"edit","generation":cropped["generation"]}))
            .unwrap();
        let fit = editor
            .change(&cropped, Uuid::new_v4(), use_stage(&frame, "fit"))
            .unwrap();
        assert_eq!(fit["photo"]["assetId"], cropped["photo"]["assetId"]);
        assert_eq!(fit["photo"]["crop"], cropped["photo"]["crop"]);
        assert!(
            apply(
                &reviews,
                root,
                &save_request(goal_id, &crop_review.operation)
            )
            .is_err()
        );
        let cold = Reviews::default();
        let reopened = Editor {
            reviews: &cold,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(reopened.open(), fit);
        let prior = reopened.review(&fit).unwrap();
        let off = reopened
            .change(&fit, Uuid::new_v4(), json!({"kind":"remove"}))
            .unwrap();
        assert!(off["photo"].is_null());
        assert_eq!(off["contentDigest"], empty["contentDigest"]);
        assert_eq!(off["canUndo"], true);
        assert!(
            editor
                .change(&fit, Uuid::new_v4(), json!({"kind":"remove"}))
                .is_err()
        );
        let restored = reopened
            .change(&off, Uuid::new_v4(), json!({"kind":"undo"}))
            .unwrap();
        assert_eq!(restored["photo"], fit["photo"]);
        assert_ne!(restored["generation"], fit["generation"]);
        assert!(apply(&cold, root, &save_request(goal_id, &prior.operation)).is_err());
        let prior = reopened.review(&restored).unwrap();
        let same_stage = reopened.choose(&restored).unwrap();
        let same = reopened
            .change(&restored, Uuid::new_v4(), use_stage(&same_stage, "fit"))
            .unwrap();
        assert_ne!(restored["photo"]["assetId"], same["photo"]["assetId"]);
        assert_ne!(restored["generation"], same["generation"]);
        assert_eq!(restored["contentDigest"], same["contentDigest"]);
        assert!(apply(&cold, root, &save_request(goal_id, &prior.operation)).is_err());
        assert_eq!(file_count(root), 0);
    });
}

#[test]
fn losing_retained_pixels_holds_new_files_and_preserves_a_completed_version() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        present_file(&reviews, root, export(&draft)).unwrap();
        let plain = save_file(&reviews, root, export(&draft)).unwrap();
        let plain_bytes = stored_bytes(root, &plain.document);
        let input = composition(&draft, "wider_left");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = editor.open();
        let offered = editor.choose(&empty).unwrap();
        let state = editor
            .change(&empty, Uuid::new_v4(), use_stage(&offered, "crop"))
            .unwrap();
        let ready = editor.review(&state).unwrap();
        let first = apply(&reviews, root, &save_request(goal_id, &ready.operation)).unwrap();
        let file = first.document.as_ref().unwrap();
        let bytes = stored_bytes(root, file);
        assert_ne!(bytes, plain_bytes);
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert_eq!(archive.len(), 6);
        let mut image = Vec::new();
        archive
            .by_name("word/media/cv-photo.png")
            .unwrap()
            .read_to_end(&mut image)
            .unwrap();
        let expected = synthetic_asset()
            .render(
                cv_photo::PhotoMode::Crop,
                cv_photo::Crop {
                    x: 7,
                    y: 13,
                    side: 72,
                },
            )
            .unwrap();
        assert_eq!(image, expected.png);
        let mut word = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut word)
            .unwrap();
        assert_eq!(word.matches("<w:drawing>").count(), 1);
        assert!(word.contains(r#"<wp:extent cx="1152000" cy="1152000"/>"#));
        let second = editor.review(&state).unwrap();
        let files = file_count(root);
        {
            let bound = store(root, true).unwrap().unwrap();
            assert_eq!(
                bound.db.execute("DELETE FROM cv_photo_assets", []).unwrap(),
                1
            );
        }
        let cold = Reviews::default();
        let reopened = Editor {
            reviews: &cold,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let held = reopened.open();
        assert_eq!(held["outcome"], "missing");
        assert_eq!(held["generation"], state["generation"]);
        assert!(reopened.review(&state).is_err());
        assert!(apply(&reviews, root, &save_request(goal_id, &second.operation)).is_err());
        assert_eq!(
            readback(root, goal_id, &ready.operation).document.as_ref(),
            Some(file)
        );
        assert_eq!(stored_bytes(root, file), bytes);
        assert_eq!(file_count(root), files);
        let off = reopened
            .change(&held, Uuid::new_v4(), json!({"kind":"clear"}))
            .unwrap();
        assert!(off["photo"].is_null());
        assert_eq!(off["canUndo"], false);
        assert_eq!(off["contentDigest"], empty["contentDigest"]);
        assert_eq!(stored_bytes(root, &plain.document), plain_bytes);
        assert!(reopened.review(&off).is_ok());
    });
}
