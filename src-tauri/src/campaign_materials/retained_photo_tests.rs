//! From an explicit local selection to the saved version of one CV.
use super::*;
use crate::{
    campaign_materials::{NarrativeChoice, draft_order::retained_photo},
    contact_details::{Details, DocumentDetails},
};
use cv_photo::{Asset, CaptureInfo, Dimensions, SourceKind};
use ordinary_store::pause::{self, Cut};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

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
        retained_photo::handle(
            self.reviews,
            self.root,
            input,
            self.reviews.photo_editor.page(),
        )
    }

    fn open(&self) -> Value {
        self.send(json!({"kind":"open"})).unwrap()
    }

    fn choose(&self, current: &Value) -> Result<Value, Error> {
        self.choose_asset(current, synthetic_asset())
    }

    fn choose_asset(&self, current: &Value, asset: Asset) -> Result<Value, Error> {
        let input = retained_photo::Input::parse(&self.request(json!({
            "kind":"stage","source":"choose","generation":current["generation"]
        })))?;
        let ticket = retained_photo::begin_choice(
            self.reviews,
            self.root,
            input,
            self.reviews.photo_editor.page(),
        )?;
        retained_photo::finish_choice(self.reviews, self.root, ticket, Some(asset))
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

#[path = "unsaved_review_tests.rs"]
mod unsaved_reviews;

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

/// A review from before a photo change saves nothing: its file has left the
/// store, and with that file put back it is still not current.
fn assert_saves_nothing(
    reviews: &Reviews,
    root: &Path,
    goal_id: Uuid,
    operation: &Operation,
    before: unsaved_reviews::Row,
) {
    let request = save_request(goal_id, operation);
    let answer = apply(reviews, root, &request).unwrap();
    assert_eq!(state(&answer), "file_not_kept");
    assert!(answer.document.is_none());
    unsaved_reviews::restore_files(root, &[before]);
    assert!(apply(reviews, root, &request).is_err());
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
        let before = unsaved_reviews::row(root, &old.operation);
        let stage = editor.choose(&empty).unwrap();
        let request = Uuid::new_v4();
        let cropped = editor
            .change(&empty, request, use_stage(&stage, "crop"))
            .unwrap();
        assert_ne!(cropped["generation"], empty["generation"]);
        assert_eq!(cropped["photo"]["crop"], json!({"x":7,"y":13,"side":72}));
        assert_eq!(editor.check(&empty, request).unwrap(), cropped);
        assert!(editor.check(&cropped, request).is_err());
        assert_saves_nothing(&reviews, root, goal_id, &old.operation, before);
        let crop_review = editor.review(&cropped).unwrap();
        let before = unsaved_reviews::row(root, &crop_review.operation);
        let frame = editor
            .send(json!({"kind":"stage","source":"edit","generation":cropped["generation"]}))
            .unwrap();
        let fit = editor
            .change(&cropped, Uuid::new_v4(), use_stage(&frame, "fit"))
            .unwrap();
        assert_eq!(fit["photo"]["assetId"], cropped["photo"]["assetId"]);
        assert_eq!(fit["photo"]["crop"], cropped["photo"]["crop"]);
        assert_saves_nothing(&reviews, root, goal_id, &crop_review.operation, before);
        let cold = Reviews::default();
        let reopened = Editor {
            reviews: &cold,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(reopened.open(), fit);
        let prior = reopened.review(&fit).unwrap();
        let before = unsaved_reviews::row(root, &prior.operation);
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
        assert_saves_nothing(&cold, root, goal_id, &prior.operation, before);
        let prior = reopened.review(&restored).unwrap();
        let before = unsaved_reviews::row(root, &prior.operation);
        let same_stage = reopened.choose(&restored).unwrap();
        let same = reopened
            .change(&restored, Uuid::new_v4(), use_stage(&same_stage, "fit"))
            .unwrap();
        assert_ne!(restored["photo"]["assetId"], same["photo"]["assetId"]);
        assert_ne!(restored["generation"], same["generation"]);
        assert_eq!(restored["contentDigest"], same["contentDigest"]);
        assert_saves_nothing(&cold, root, goal_id, &prior.operation, before);
        assert_eq!(file_count(root), 0);
    });
}

#[test]
fn an_old_photo_proposal_cannot_follow_another_edit_or_a_replaced_page() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "equal");
        let first = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = first.open();
        let stage = first.choose(&empty).unwrap();
        let other = Reviews::default();
        let second = Editor {
            reviews: &other,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(second.open(), empty);
        let choice = second.choose(&empty).unwrap();
        let next = second
            .change(&empty, Uuid::new_v4(), use_stage(&choice, "fit"))
            .unwrap();
        let before = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
        assert!(
            first
                .change(&next, Uuid::new_v4(), use_stage(&stage, "crop"))
                .is_err()
        );
        assert_eq!(
            fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
            before
        );
        first
            .send(json!({"kind":"cancel","token":stage["token"]}))
            .unwrap();
        assert_eq!(first.open(), next);
        let crop = first
            .send(json!({"kind":"stage","source":"edit","generation":next["generation"]}))
            .unwrap();
        let removed = second
            .change(&next, Uuid::new_v4(), json!({"kind":"remove"}))
            .unwrap();
        let restored = second
            .change(&removed, Uuid::new_v4(), json!({"kind":"undo"}))
            .unwrap();
        assert_eq!(restored["photo"], next["photo"]);
        assert!(
            first
                .change(&restored, Uuid::new_v4(), use_stage(&crop, "crop"))
                .is_err()
        );
        let old_page = reviews.photo_editor.page();
        let queued = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let open = retained_photo::Input::parse(&queued.request(json!({"kind":"open"}))).unwrap();
        reviews.photo_editor.page_replaced();
        assert!(
            first
                .change(&restored, Uuid::new_v4(), use_stage(&crop, "crop"))
                .is_err()
        );
        let visitor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(visitor.open(), restored);
        assert!(matches!(
            retained_photo::handle(&reviews, root, open, old_page),
            Err(Error::StaleParent)
        ));
        assert!(reviews.photo_editor.require_page(old_page).is_err());
        let choose = visitor
            .request(json!({"kind":"stage","source":"choose","generation":restored["generation"]}));
        let ticket = retained_photo::begin_choice(
            &reviews,
            root,
            retained_photo::Input::parse(&choose).unwrap(),
            reviews.photo_editor.page(),
        )
        .unwrap();
        assert!(ticket.current(&reviews, root));
        reviews.photo_editor.page_replaced();
        assert!(!ticket.current(&reviews, root));
        assert!(
            retained_photo::finish_choice(&reviews, root, ticket, Some(synthetic_asset())).is_err()
        );
        assert_eq!(second.open(), restored);
    });
}

#[test]
fn only_the_first_claimant_can_finish_a_photo_file_after_the_editable_asset_is_lost() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "wider_right");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = editor.open();
        let stage = editor.choose(&empty).unwrap();
        let selected = editor
            .change(&empty, Uuid::new_v4(), use_stage(&stage, "fit"))
            .unwrap();
        let reviewed = editor.review(&selected).unwrap();
        let operation = reviewed.operation;
        let before = file_count(root);
        let mut reached = false;
        let result = native::save_with_hook(&reviews, root, goal_id, operation.clone(), |point| {
            if point == native::SavePoint::AfterClaim {
                assert!(!reached);
                reached = true;
                {
                    let bound = store(root, true).unwrap().unwrap();
                    assert_eq!(
                        bound.db.execute("DELETE FROM cv_photo_assets", []).unwrap(),
                        1
                    );
                }
                let competing = apply(
                    &Reviews::default(),
                    root,
                    &save_request(goal_id, &operation),
                )
                .unwrap();
                assert_eq!(state(&competing), "save_pending");
                assert!(competing.document.is_none());
                assert_eq!(file_count(root), before);
            }
            Ok(())
        })
        .unwrap();
        assert!(reached);
        assert_eq!(state(&result), "saved");
        let file = result.document.as_ref().unwrap();
        assert_eq!(file.content_digest, selected["contentDigest"]);
        let content = stored_bytes(root, file);
        assert_eq!(content.len(), file.byte_length as usize);
        assert_eq!(file_count(root), before + 1);
        assert_eq!(editor.open()["outcome"], "missing");
        let saved = readback(root, goal_id, &operation);
        assert_eq!(saved.document.as_ref(), Some(file));
        assert_eq!(file_count(root), before + 1);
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

#[test]
fn saved_file_read_uses_embedded_fit_and_noncentral_crop_after_the_editable_photo_is_lost() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "wider_right");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let empty = editor.open();
        let old = editor.review(&empty).unwrap();
        let off = apply(&reviews, root, &save_request(goal_id, &old.operation)).unwrap();
        let dimensions = Dimensions {
            width: 1500,
            height: 900,
        };
        let mut pixels = Vec::new();
        for y in 0..dimensions.height {
            for x in 0..dimensions.width {
                pixels.extend_from_slice(&[(x / 8) as u8, (y / 4) as u8, ((x + y) / 11) as u8]);
            }
        }
        let asset = Asset::restore(
            CaptureInfo {
                source_kind: SourceKind::Png,
                source_bytes: 1700,
                source_sha256: Sha256::digest(b"synthetic camera data").into(),
                source_dimensions: dimensions,
                orientation: 1,
                oriented_dimensions: dimensions,
                rgb_sha256: Sha256::digest(&pixels).into(),
            },
            pixels,
        )
        .unwrap();
        let crop = json!({"x":311,"y":59,"side":800});
        let staged = editor.choose_asset(&empty, asset).unwrap();
        let fit_state = editor
            .change(
                &empty,
                Uuid::new_v4(),
                json!({"kind":"use","token":staged["token"],"mode":"fit","crop":crop}),
            )
            .unwrap();
        let fit_review = editor.review(&fit_state).unwrap();
        let fit = apply(
            &reviews,
            root,
            &save_request(goal_id, &fit_review.operation),
        )
        .unwrap();
        let frame = editor
            .send(json!({"kind":"stage","source":"edit","generation":fit_state["generation"]}))
            .unwrap();
        let crop_state = editor
            .change(
                &fit_state,
                Uuid::new_v4(),
                json!({"kind":"use","token":frame["token"],"mode":"crop","crop":crop}),
            )
            .unwrap();
        let crop_review = editor.review(&crop_state).unwrap();
        let cropped = apply(
            &reviews,
            root,
            &save_request(goal_id, &crop_review.operation),
        )
        .unwrap();
        let staged = editor.choose(&crop_state).unwrap();
        let small_state = editor
            .change(&crop_state, Uuid::new_v4(), use_stage(&staged, "crop"))
            .unwrap();
        let small_review = editor.review(&small_state).unwrap();
        let small = apply(
            &reviews,
            root,
            &save_request(goal_id, &small_review.operation),
        )
        .unwrap();
        {
            let bound = store(root, true).unwrap().unwrap();
            assert!(bound.db.execute("DELETE FROM cv_photo_assets", []).unwrap() >= 1);
        }
        assert_eq!(editor.open()["outcome"], "missing");
        let before = profile_contents(root);
        let off_file = off.document.as_ref().unwrap();
        let off_read = saved_read_request(goal_id, &off.operation, off_file);
        let original = read_saved(root, &off_read).unwrap();
        assert_eq!(original["previewPng"], Value::Null);
        assert_eq!(
            original["paragraphs"],
            json!(decoded_word_paragraphs(&stored_bytes(root, off_file)))
        );
        for (review, embedded_dimensions, preview_dimensions) in [
            (
                &fit,
                Dimensions {
                    width: 1200,
                    height: 720,
                },
                Dimensions {
                    width: 512,
                    height: 307,
                },
            ),
            (
                &cropped,
                Dimensions {
                    width: 800,
                    height: 800,
                },
                Dimensions {
                    width: 512,
                    height: 512,
                },
            ),
            (
                &small,
                Dimensions {
                    width: 72,
                    height: 72,
                },
                Dimensions {
                    width: 72,
                    height: 72,
                },
            ),
        ] {
            let file = review.document.as_ref().unwrap();
            let bytes = stored_bytes(root, file);
            let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
            let mut image = Vec::new();
            archive
                .by_name("word/media/cv-photo.png")
                .unwrap()
                .read_to_end(&mut image)
                .unwrap();
            let embedded = Asset::capture(&image).unwrap();
            assert_eq!(embedded.info().source_dimensions, embedded_dimensions);
            let expected = embedded
                .preview(cv_photo::PhotoMode::Fit, embedded.centered_crop())
                .unwrap();
            let request = saved_read_request(goal_id, &review.operation, file);
            let result = read_saved(root, &request).unwrap();
            let preview = STANDARD
                .decode(result["previewPng"].as_str().unwrap())
                .unwrap();
            assert_eq!(
                Asset::capture(&preview).unwrap().info().source_dimensions,
                preview_dimensions
            );
            assert_eq!(preview, expected.png);
            assert!(preview.len() <= 1024 * 1024);
            assert_eq!(
                result,
                json!({"goalId":goal_id,"operation":review.operation,"fileVersionId":file.file_version_id,
                "contentDigest":file.content_digest,"byteLength":file.byte_length,"paragraphs":decoded_word_paragraphs(&bytes),"previewPng":STANDARD.encode(preview)})
            );
            assert_eq!(read_saved(root, &request).unwrap(), result);
        }
        assert_eq!(profile_contents(root), before);
        let cropped_file = cropped.document.as_ref().unwrap();
        let mut damaged = stored_bytes(root, cropped_file);
        let offset = damaged
            .windows(8)
            .position(|part| part == b"\x89PNG\r\n\x1a\n")
            .unwrap();
        damaged[offset + 45] ^= 0x80;
        assert_eq!(
            Connection::open(root.join(crate::career_documents::FILE))
                .unwrap()
                .execute(
                    "UPDATE document_versions SET bytes=? WHERE version_id=?",
                    params![damaged, cropped_file.file_version_id]
                )
                .unwrap(),
            1
        );
        let after_damage = profile_contents(root);
        assert!(
            read_saved(
                root,
                &saved_read_request(goal_id, &cropped.operation, cropped_file)
            )
            .is_err()
        );
        assert_eq!(read_saved(root, &off_read).unwrap(), original);
        assert_eq!(profile_contents(root), after_damage);
    });
}

#[test]
fn history_opens_saved_files_reviewed_with_a_photo_and_after_removing_it() {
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
        let included = editor
            .change(&empty, Uuid::new_v4(), use_stage(&stage, "fit"))
            .unwrap();
        let with_photo = editor.review(&included).unwrap();
        let with_photo = apply(
            &reviews,
            root,
            &save_request(goal_id, &with_photo.operation),
        )
        .unwrap();
        let removed = editor
            .change(&included, Uuid::new_v4(), json!({"kind":"remove"}))
            .unwrap();
        let without = editor.review(&removed).unwrap();
        let without = apply(&reviews, root, &save_request(goal_id, &without.operation)).unwrap();
        let page = serde_json::to_value(
            Reviews::default()
                .mixed_catalogue(None, root, goal_id, None)
                .unwrap(),
        )
        .unwrap();
        for saved in [&with_photo, &without] {
            let row = page["reviews"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["review"]["operation"] == json!(saved.operation))
                .unwrap_or_else(|| panic!("saved review is not readable in History: {page}"));
            assert_eq!(row["state"], "graphical_cv");
            assert_eq!(row["review"], json!(saved));
        }
    });
}

/// A remount, restore or move gives the same profile new device and file numbers.
#[test]
fn saved_two_column_files_and_photo_edits_survive_a_copied_profile() {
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
        let included = editor
            .change(&empty, Uuid::new_v4(), use_stage(&stage, "fit"))
            .unwrap();
        let reviewed = editor.review(&included).unwrap();
        let saved = apply(&reviews, root, &save_request(goal_id, &reviewed.operation)).unwrap();
        let unsaved = editor.review(&included).unwrap();

        let copy = tempfile::tempdir().unwrap();
        for (path, contents) in profile_contents(root) {
            let target = copy.path().join(&path);
            match contents {
                Some(_) => {
                    fs::copy(root.join(path), target).unwrap();
                }
                None => fs::create_dir(target).unwrap(),
            }
        }
        let root = copy.path();

        let checked = readback(root, goal_id, &saved.operation);
        assert_eq!(json!(checked), json!(saved));
        assert_eq!(
            state(&readback(root, goal_id, &unsaved.operation)),
            "reviewed"
        );
        let file = saved.document.as_ref().unwrap();
        crate::campaign_materials::document_origin(
            root,
            &file.file_version_id,
            &file.content_digest,
        )
        .unwrap();
        read_saved(root, &saved_read_request(goal_id, &saved.operation, file)).unwrap();
        let cold = Reviews::default();
        let reopened = Editor {
            reviews: &cold,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(reopened.open(), included);
        let next = reopened.review(&included).unwrap();
        let next = apply(&cold, root, &save_request(goal_id, &next.operation)).unwrap();
        assert_eq!(state(&next), "saved");
        let removed = reopened
            .change(&included, Uuid::new_v4(), json!({"kind":"remove"}))
            .unwrap();
        let without = reopened.review(&removed).unwrap();
        let without = apply(&cold, root, &save_request(goal_id, &without.operation)).unwrap();
        assert_eq!(state(&without), "saved");
    });
}

fn details_block() -> DocumentDetails {
    DocumentDetails::of(&Details {
        name: Some("Zoë Placeholder-Åkesson".into()),
        email: Some("zoe@example.invalid".into()),
        phone: Some("+00 000 000 000".into()),
        place: Some("دبي".into()),
        lines: vec!["example.invalid/zoe & <zoe>".into(), "正體字".into()],
    })
    .unwrap()
}

/// A CV with details, chosen for a layout, with or without a narrative.
async fn cv_with_details(root: &Path, narrative: bool) -> DraftView {
    let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
    let mut request = material(
        &adoption,
        Kind::Cv,
        vec![
            fact(root, "Counted test cartons."),
            fact(root, "Printed destination labels."),
            fact(root, "Checked package weights."),
        ],
    );
    if narrative {
        let text = "Invented summary of work at a warehouse.";
        let documents = DocumentStore::new(root);
        let inspected =
            crate::career_documents::inspect("Summary.txt", text.as_bytes().to_vec()).unwrap();
        let saved = documents
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        request.narrative = Some(NarrativeChoice {
            file_version_id: saved.file_version_id,
            content_digest: saved.content_digest,
            excerpt: text.into(),
        });
    }
    let review = Reviews::default()
        .review_at_commit(root, request, Some(&details_block()), crate::campaign::now)
        .unwrap();
    selected(root, &review)
}

/// Each paragraph of the Word file: its own XML and its text.
fn written_paragraphs(bytes: &[u8]) -> Vec<(String, String)> {
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml.split("<w:p>")
        .skip(1)
        .map(|rest| {
            let paragraph = rest.split_once("</w:p>").unwrap().0;
            let text = paragraph
                .split_once(r#"<w:t xml:space="preserve">"#)
                .unwrap()
                .1
                .split_once("</w:t>")
                .unwrap()
                .0
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&");
            (paragraph.to_owned(), text)
        })
        .collect()
}

/// Saves this layout as reviewed and checks every reply and the file itself.
fn save_and_read_back(editor: &Editor<'_>, view: &DraftView, current: &Value, photo: bool) {
    let draft = &view.review.draft;
    let block = json!(details_block());
    let preview = layout_preview::preview(
        editor.root,
        layout_preview::Input::parse(editor.document).unwrap(),
    )
    .unwrap();
    assert_eq!(json!(preview)["contactDetails"], block);
    assert_eq!(json!(preview)["paragraphs"], json!(draft.paragraphs));
    let review = editor.review(current).unwrap();
    assert_eq!(json!(review)["contactDetails"], block);
    assert_eq!(json!(review)["paragraphs"], json!(draft.paragraphs));
    let goal_id = Uuid::parse_str(&draft.request.selection.goal_id).unwrap();
    let saved = apply(
        editor.reviews,
        editor.root,
        &save_request(goal_id, &review.operation),
    )
    .unwrap();
    assert_eq!(state(&saved), "saved");
    assert_eq!(
        json!(readback(editor.root, goal_id, &review.operation)),
        json!(saved)
    );
    let document = saved.document.unwrap();
    let input = native::Input::parse(&json!({
        "kind":"read_saved_file", "goalId":goal_id, "operation":review.operation,
        "fileVersionId":document.file_version_id, "contentDigest":document.content_digest,
        "byteLength":document.byte_length,
    }))
    .unwrap();
    let read = json!(
        native::handle(editor.reviews, editor.root, input)
            .unwrap()
            .unwrap()
    );
    let lines: Vec<_> = draft.paragraphs.iter().map(|p| p.text.clone()).collect();
    assert_eq!(read["paragraphs"], json!(lines));
    assert_eq!(read["contactDetails"], block);
    assert_eq!(read["previewPng"].is_string(), photo);

    // The details stand above the lines of the draft, each once, and the photo
    // and the column break stay on their own lines.
    let block = details_block();
    let details = block.details();
    let header: Vec<_> = [
        &details.name,
        &details.email,
        &details.phone,
        &details.place,
    ]
    .into_iter()
    .flatten()
    .chain(&details.lines)
    .cloned()
    .collect();
    let written = written_paragraphs(&stored_bytes(editor.root, &document));
    assert_eq!(
        written
            .iter()
            .map(|(_, text)| text.clone())
            .collect::<Vec<_>>(),
        header.iter().cloned().chain(lines).collect::<Vec<_>>()
    );
    let body_start = header.len()
        + draft
            .paragraphs
            .iter()
            .position(|p| {
                matches!(
                    p.provenance,
                    crate::campaign_materials::Provenance::Fact { .. }
                )
            })
            .unwrap();
    let holding = |part: &str| {
        written
            .iter()
            .enumerate()
            .filter_map(|(index, (xml, _))| xml.contains(part).then_some(index))
            .collect::<Vec<_>>()
    };
    assert_eq!(holding(r#"w:val="Title""#), [0]);
    assert_eq!(holding("<w:sectPr>"), [body_start - 1]);
    assert_eq!(holding(r#"<w:br w:type="column"/>"#), [body_start + 1]);
    assert_eq!(
        holding("<w:drawing>"),
        photo
            .then_some(body_start - 1)
            .into_iter()
            .collect::<Vec<_>>()
    );
    // In a document on the left only the Arabic place stands against its side.
    assert_eq!(holding("<w:bidi/>"), [3]);
    assert_eq!(holding(r#"<w:jc w:val="right"/>"#), [3]);
    assert_eq!(holding("<w:szCs "), (0..written.len()).collect::<Vec<_>>());
}

#[test]
fn a_two_column_cv_with_details_is_saved_and_read_back_in_every_layout() {
    tauri::async_runtime::block_on(async {
        for narrative in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let view = cv_with_details(root, narrative).await;
            let reviews = Reviews::default();
            for photo in [false, true] {
                for widths in ["equal", "wider_left", "wider_right"] {
                    let document = composition(&view, widths);
                    let editor = Editor {
                        reviews: &reviews,
                        root,
                        document: &document,
                        id: Uuid::new_v4(),
                    };
                    let mut current = editor.open();
                    if photo && current["photo"].is_null() {
                        let staged = editor.choose(&current).unwrap();
                        current = editor
                            .change(&current, Uuid::new_v4(), use_stage(&staged, "fit"))
                            .unwrap();
                    }
                    assert_eq!(current["photo"].is_null(), !photo);
                    save_and_read_back(&editor, &view, &current, photo);
                }
            }
        }
    });
}

/// A large picture made of one phrase, so that a piece of its pixels left in a
/// store can be told from every other picture. A saved file compresses it.
fn marked_asset(marker: &[u8], side: u32) -> Asset {
    let dimensions = Dimensions {
        width: side,
        height: side,
    };
    let rgb: Vec<u8> = marker
        .iter()
        .copied()
        .cycle()
        .take(side as usize * side as usize * 3)
        .collect();
    let info = CaptureInfo {
        source_kind: SourceKind::Png,
        source_bytes: 1700,
        source_sha256: Sha256::digest(marker).into(),
        source_dimensions: dimensions,
        orientation: 1,
        oriented_dimensions: dimensions,
        rgb_sha256: Sha256::digest(&rgb).into(),
    };
    Asset::restore(info, rgb).unwrap()
}

const FIRST_PICTURE: &[u8] = b"first invented picture. ";
const SECOND_PICTURE: &[u8] = b"second invented picture. ";
const THIRD_PICTURE: &[u8] = b"third invented picture. ";

fn holds_pixels(root: &Path, marker: &[u8]) -> bool {
    assert!(
        !root
            .join(format!("{}-journal", crate::campaign_materials::FILE))
            .exists()
    );
    fs::read(root.join(crate::campaign_materials::FILE))
        .unwrap()
        .windows(marker.len())
        .any(|found| found == marker)
}

/// The identities of every picture which the store holds.
fn kept_pictures(root: &Path) -> std::collections::BTreeSet<String> {
    read(root, |db| {
        let mut rows = db
            .prepare("SELECT asset FROM cv_photo_assets")
            .map_err(|_| Error::StoreUnavailable)?;
        let found = rows
            .query_map([], |row| row.get(0))
            .and_then(|rows| rows.collect())
            .map_err(|_| Error::StoreUnavailable)?;
        Ok(found)
    })
    .unwrap()
    .unwrap()
}

fn identities<const N: usize>(states: [&Value; N]) -> std::collections::BTreeSet<String> {
    states
        .map(|state| state["photo"]["assetId"].as_str().unwrap().to_owned())
        .into()
}

fn confirm(editor: &Editor, current: &Value, marker: &[u8]) -> Value {
    let stage = editor
        .choose_asset(current, marked_asset(marker, 512))
        .unwrap();
    editor
        .change(current, Uuid::new_v4(), use_stage(&stage, "fit"))
        .unwrap()
}

#[test]
fn a_photo_change_leaves_only_the_choice_and_the_picture_which_undo_returns_to() {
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
        let other_adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let other_reviews = Reviews::default();
        let other_draft = selected(
            root,
            &reviewed_synthetic_cv(root, &other_adoption, &other_reviews),
        );
        let other_input = composition(&other_draft, "equal");
        let other = Editor {
            reviews: &other_reviews,
            root,
            document: &other_input,
            id: Uuid::new_v4(),
        };
        let untouched = confirm(&other, &other.open(), b"another CV keeps this. ");

        let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let reviewed = editor.review(&first).unwrap();
        let saved = apply(&reviews, root, &save_request(goal_id, &reviewed.operation)).unwrap();
        let file = saved.document.as_ref().unwrap();
        let bytes = stored_bytes(root, file);
        let second = confirm(&editor, &first, SECOND_PICTURE);
        assert_eq!(
            kept_pictures(root),
            identities([&untouched, &first, &second])
        );
        assert!(holds_pixels(root, FIRST_PICTURE));
        let third = confirm(&editor, &second, THIRD_PICTURE);
        assert_eq!(
            kept_pictures(root),
            identities([&untouched, &second, &third])
        );
        assert!(!holds_pixels(root, FIRST_PICTURE));
        assert!(holds_pixels(root, SECOND_PICTURE));

        // The file made with the first picture is a copy of its own.
        assert_eq!(stored_bytes(root, file), bytes);
        assert_eq!(
            readback(root, goal_id, &reviewed.operation)
                .document
                .as_ref(),
            Some(file)
        );

        let back = editor
            .change(&third, Uuid::new_v4(), json!({"kind":"undo"}))
            .unwrap();
        assert_eq!(back["photo"], second["photo"]);
        assert_eq!(kept_pictures(root), identities([&untouched, &second]));
        assert!(!holds_pixels(root, THIRD_PICTURE));

        // A new crop uses the same picture, also after a replacement.
        let third = confirm(&editor, &back, THIRD_PICTURE);
        let frame = editor
            .send(json!({"kind":"stage","source":"edit","generation":third["generation"]}))
            .unwrap();
        let cropped = editor
            .change(&third, Uuid::new_v4(), use_stage(&frame, "crop"))
            .unwrap();
        assert_eq!(kept_pictures(root), identities([&untouched, &cropped]));
        assert!(!holds_pixels(root, SECOND_PICTURE));

        // A removed picture stays for Undo, and another choice deletes it.
        let removed = editor
            .change(&cropped, Uuid::new_v4(), json!({"kind":"remove"}))
            .unwrap();
        assert_eq!(removed["canUndo"], true);
        assert_eq!(kept_pictures(root), identities([&untouched, &cropped]));
        let chosen = confirm(&editor, &removed, FIRST_PICTURE);
        assert_eq!(kept_pictures(root), identities([&untouched, &chosen]));
        assert!(!holds_pixels(root, THIRD_PICTURE));
        assert_eq!(other.open(), untouched);
    });
}

const STOPPED_ROOT: &str = "KAREERO_TEST_PHOTO_CHANGE_ROOT";
const STOPPED_AT: &str = "KAREERO_TEST_PHOTO_CHANGE_STOP";
const STOPPED_DOCUMENT: &str = "stopped-photo-document.json";
const STOPPED_SIGNAL: &str = "stopped-photo-change";

/// The photo change which the test below kills.
#[test]
fn stopped_photo_change_child() {
    let Some(root) = std::env::var_os(STOPPED_ROOT).map(std::path::PathBuf::from) else {
        return;
    };
    let stop = std::env::var(STOPPED_AT).unwrap();
    let document: Value =
        serde_json::from_slice(&fs::read(root.join(STOPPED_DOCUMENT)).unwrap()).unwrap();
    let reviews = Reviews::default();
    let editor = Editor {
        reviews: &reviews,
        root: &root,
        document: &document,
        id: Uuid::new_v4(),
    };
    let current = editor.open();
    let stage = editor
        .choose_asset(&current, marked_asset(THIRD_PICTURE, 512))
        .unwrap();
    let signal = root.join(STOPPED_SIGNAL);
    if stop == "refused" {
        pause::refuse_the_next_sync(crate::campaign_materials::FILE);
        assert!(
            editor
                .change(&current, Uuid::new_v4(), use_stage(&stage, "fit"))
                .is_err()
        );
        // Nothing of the refused picture stays, already in this run.
        assert!(!holds_pixels(&root, THIRD_PICTURE));
        assert_eq!(editor.open(), current);
        fs::write(signal, b"refused").unwrap();
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    if let Some(cut) = Cut::BOTH.into_iter().find(|cut| cut.name() == stop) {
        pause::arm(crate::campaign_materials::FILE, cut, &signal);
    }
    editor
        .change(&current, Uuid::new_v4(), use_stage(&stage, "fit"))
        .unwrap();
    assert_eq!(stop, "saved", "the save was not held");
    fs::write(signal, b"saved").unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

fn kill_a_photo_change(root: &Path, stop: &str) {
    let signal = root.join(STOPPED_SIGNAL);
    let _ = fs::remove_file(&signal);
    let test = format!(
        "{}::stopped_photo_change_child",
        module_path!().split_once("::").unwrap().1
    );
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &test, "--nocapture"])
        .env(STOPPED_ROOT, root)
        .env(STOPPED_AT, stop)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !signal.exists() && Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(signal.exists(), "the change did not reach {stop}");
}

#[test]
fn a_killed_photo_change_leaves_one_choice_with_its_undo() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = composition(&draft, "equal");
        fs::write(
            root.join(STOPPED_DOCUMENT),
            serde_json::to_vec(&input).unwrap(),
        )
        .unwrap();
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let mut first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let mut second = confirm(&editor, &first, SECOND_PICTURE);

        for stop in Cut::BOTH.map(Cut::name).into_iter().chain(["saved"]) {
            kill_a_photo_change(root, stop);
            let cold = Reviews::default();
            let reopened = Editor {
                reviews: &cold,
                root,
                document: &input,
                id: Uuid::new_v4(),
            };
            let found = reopened.open();
            let kept = kept_pictures(root);
            let back = reopened
                .change(&found, Uuid::new_v4(), json!({"kind":"undo"}))
                .unwrap();
            if stop == "saved" {
                assert_eq!(kept, identities([&second, &found]), "{stop}");
                assert_ne!(found["photo"], second["photo"], "{stop}");
                assert_eq!(back["photo"], second["photo"], "{stop}");
            } else {
                assert_eq!(found, second, "{stop}");
                assert_eq!(kept, identities([&first, &second]), "{stop}");
                assert_eq!(back["photo"], first["photo"], "{stop}");
                // Undo deleted the second picture: replace again for the next stop.
                second = confirm(&reopened, &back, SECOND_PICTURE);
                first = back;
            }
        }
    });
}

#[test]
fn nothing_of_a_chosen_picture_stays_after_a_stop_or_a_refusal_which_saved_none_of_it() {
    tauri::async_runtime::block_on(async {
        // "first" is the first photo change of a store which has unused pages already.
        for (stop, first_change) in [
            (Cut::Pages.name(), false),
            ("refused", false),
            (Cut::Pages.name(), true),
            ("refused", true),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
            let reviews = Reviews::default();
            let draft = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let input = composition(&draft, "equal");
            fs::write(
                root.join(STOPPED_DOCUMENT),
                serde_json::to_vec(&input).unwrap(),
            )
            .unwrap();
            let editor = Editor {
                reviews: &reviews,
                root,
                document: &input,
                id: Uuid::new_v4(),
            };
            let before = if first_change {
                leave_unused_pages(root, b"nothing. ", 2 * 1024 * 1024, true);
                editor.open()
            } else {
                // Undo deletes the second picture and leaves its pages unused.
                let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
                let second = confirm(&editor, &first, SECOND_PICTURE);
                editor
                    .change(&second, Uuid::new_v4(), json!({"kind":"undo"}))
                    .unwrap()
            };
            kill_a_photo_change(root, stop);
            // The next start ends the stopped save and fills what it left.
            retained_photo::clear_leftovers(&Reviews::default(), root);
            assert!(
                !holds_pixels(root, THIRD_PICTURE),
                "{stop}, first change {first_change}"
            );
            let reopened = Editor {
                reviews: &Reviews::default(),
                root,
                document: &input,
                id: Uuid::new_v4(),
            };
            assert_eq!(reopened.open(), before);
            let clean = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
            retained_photo::clear_leftovers(&Reviews::default(), root);
            assert_eq!(
                fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
                clean,
                "a start with nothing to fill writes nothing"
            );
        }
    });
}

/// Pages which no table uses, holding `marker`, as a store keeps them after
/// rows were deleted. With `zeroed` they hold zeros, as this version leaves them.
fn leave_unused_pages(root: &Path, marker: &[u8], length: usize, zeroed: bool) {
    let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    db.pragma_update(None, "secure_delete", if zeroed { "ON" } else { "OFF" })
        .unwrap();
    let content: Vec<u8> = marker.iter().copied().cycle().take(length).collect();
    db.execute_batch("CREATE TABLE unused_pages(content BLOB)")
        .unwrap();
    db.execute("INSERT INTO unused_pages VALUES(?1)", [content])
        .unwrap();
    db.execute_batch("DROP TABLE unused_pages").unwrap();
}

#[test]
fn many_unused_pages_are_filled_in_several_saves_and_the_filling_leaves_again() {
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
        let current = confirm(&editor, &editor.open(), FIRST_PICTURE);
        leave_unused_pages(root, b"never saved. ", 20 * 1024 * 1024, false);
        // A filling which was stopped left a row.
        let bound = store(root, true).unwrap().unwrap();
        bound
            .db
            .execute(
                "INSERT INTO cv_photo_assets(asset,draft,rgb) VALUES(?1,'blank',zeroblob(9000))",
                [Uuid::new_v4().to_string()],
            )
            .unwrap();
        drop(bound);
        assert!(holds_pixels(root, b"never saved. "));
        let size = fs::metadata(root.join(crate::campaign_materials::FILE))
            .unwrap()
            .len();
        let before = saves(root);
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert!(!holds_pixels(root, b"never saved. "));
        // Three portions, and one save for each of the rows which then leave.
        assert!(saves(root) >= before + 6);
        assert_eq!(kept_pictures(root).len(), 1);
        assert!(
            fs::metadata(root.join(crate::campaign_materials::FILE))
                .unwrap()
                .len()
                < size + 64 * 1024,
            "the filling uses the unused pages"
        );
        assert_eq!(editor.open(), current);
    });
}

/// The rows which a filling added and did not take out again.
fn rows_of_zeros(root: &Path) -> u32 {
    let db = rusqlite::Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    db.query_row(
        "SELECT count(*) FROM cv_photo_assets WHERE draft='blank'",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[test]
fn a_start_takes_out_the_rows_of_a_stopped_filling_when_nothing_else_is_left_to_fill() {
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
        let current = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let bound = store(root, true).unwrap().unwrap();
        bound
            .db
            .execute(
                "INSERT INTO cv_photo_assets(asset,draft,rgb) VALUES(?1,'blank',zeroblob(9000))",
                [Uuid::new_v4().to_string()],
            )
            .unwrap();
        drop(bound);
        assert_eq!(rows_of_zeros(root), 1);
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(rows_of_zeros(root), 0);
        assert_eq!(kept_pictures(root).len(), 1);
        assert_eq!(editor.open(), current);
    });
}

#[test]
fn a_filling_takes_small_portions_with_little_room_and_waits_without_room() {
    const MB: u64 = 1024 * 1024;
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
        confirm(&editor, &editor.open(), FIRST_PICTURE);
        leave_unused_pages(root, b"never saved. ", 4 * 1024 * 1024, false);
        let start = || retained_photo::clear_leftovers(&Reviews::default(), root);

        // Less than twice the small portion: nothing is added.
        retained_photo::answer_free_room(&[2 * MB - 1]);
        let before = saves(root);
        start();
        assert_eq!(saves(root), before);
        assert_eq!(rows_of_zeros(root), 0);
        assert!(holds_pixels(root, b"never saved. "));

        // The room ends after one portion, which leaves again.
        retained_photo::answer_free_room(&[2 * MB, 0]);
        start();
        assert_eq!(saves(root), before + 2);
        assert_eq!(rows_of_zeros(root), 0);
        assert!(holds_pixels(root, b"never saved. "));

        retained_photo::answer_free_room(&[3 * MB]);
        let before = saves(root);
        start();
        // At least three portions of 1 MB, and one save for each row which leaves.
        assert!(saves(root) >= before + 6);
        assert_eq!(rows_of_zeros(root), 0);
        assert!(!holds_pixels(root, b"never saved. "));
        retained_photo::answer_free_room(&[]);
    });
}

#[test]
fn a_filling_which_had_to_wait_follows_the_next_change() {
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
        let current = confirm(&editor, &editor.open(), FIRST_PICTURE);
        leave_unused_pages(root, b"never saved. ", 4 * 1024 * 1024, false);
        retained_photo::answer_free_room(&[0]);
        // A change which names an edit that does not exist is refused.
        let unknown = json!({"generation":Uuid::new_v4()});
        assert!(
            editor
                .change(&unknown, Uuid::new_v4(), json!({"kind":"remove"}))
                .is_err()
        );
        assert!(holds_pixels(root, b"never saved. "));
        retained_photo::answer_free_room(&[]);
        remove(&editor, &current);
        assert!(!holds_pixels(root, b"never saved. "));
        assert_eq!(rows_of_zeros(root), 0);
    });
}

#[test]
fn a_photo_change_leaves_the_older_pictures_of_an_earlier_version_to_the_clean_up() {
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
        let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        leave_behind(root, &first, b"an older picture. ");
        leave_behind(root, &first, b"the oldest picture. ");
        let second = confirm(&editor, &first, SECOND_PICTURE);
        let third = confirm(&editor, &second, THIRD_PICTURE);
        assert!(!holds_pixels(root, FIRST_PICTURE));
        assert_eq!(kept_pictures(root).len(), 4);
        assert!(holds_pixels(root, b"an older picture. "));
        assert!(holds_pixels(root, b"the oldest picture. "));
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(kept_pictures(root), identities([&second, &third]));
    });
}

#[test]
fn a_cv_with_contact_details_keeps_only_what_undo_can_show() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = cv_with_details(root, false).await;
        let reviews = Reviews::default();
        let input = composition(&view, "equal");
        let editor = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let second = confirm(&editor, &first, SECOND_PICTURE);
        let third = confirm(&editor, &second, THIRD_PICTURE);
        assert_eq!(kept_pictures(root), identities([&second, &third]));
        assert!(!holds_pixels(root, FIRST_PICTURE));
        let review = editor.review(&third).unwrap();
        assert_eq!(json!(review)["contactDetails"], json!(details_block()));
        let removed = remove(&editor, &third);
        finish(&editor, &removed).unwrap();
        assert!(kept_pictures(root).is_empty());
        assert!(!holds_pixels(root, SECOND_PICTURE));
        assert!(!holds_pixels(root, THIRD_PICTURE));
    });
}

fn finish(editor: &Editor<'_>, removed: &Value) -> Result<Value, Error> {
    editor.send(json!({"kind":"finish","generation":removed["generation"]}))
}

fn remove(editor: &Editor<'_>, current: &Value) -> Value {
    editor
        .change(current, Uuid::new_v4(), json!({"kind":"remove"}))
        .unwrap()
}

/// A picture of the same CV as `beside` which no edit can read again, as
/// earlier versions kept every confirmed picture.
fn leave_behind(root: &Path, beside: &Value, marker: &[u8]) {
    let bound = store(root, true).unwrap().unwrap();
    let pixels = marked_asset(marker, 512);
    let added = bound
        .db
        .execute(
            "INSERT INTO cv_photo_assets(asset,draft,rgb)
             SELECT ?1,draft,?2 FROM cv_photo_assets WHERE asset=?3",
            rusqlite::params![
                Uuid::new_v4().to_string(),
                pixels.rgb(),
                beside["photo"]["assetId"].as_str().unwrap()
            ],
        )
        .unwrap();
    assert_eq!(added, 1);
}

/// SQLite counts each save which changed the file in its header.
fn saves(root: &Path) -> u32 {
    let file = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
    u32::from_be_bytes(file[24..28].try_into().unwrap())
}

#[test]
fn leaving_after_a_removal_deletes_what_was_kept_for_it() {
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
        let other_adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let other_reviews = Reviews::default();
        let other_draft = selected(
            root,
            &reviewed_synthetic_cv(root, &other_adoption, &other_reviews),
        );
        let other_input = composition(&other_draft, "equal");
        let other = Editor {
            reviews: &other_reviews,
            root,
            document: &other_input,
            id: Uuid::new_v4(),
        };
        let untouched = remove(&other, &confirm(&other, &other.open(), b"another CV. "));

        let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let reviewed = editor.review(&first).unwrap();
        let saved = apply(&reviews, root, &save_request(goal_id, &reviewed.operation)).unwrap();
        let file = saved.document.as_ref().unwrap();
        let bytes = stored_bytes(root, file);
        let removed = remove(&editor, &first);
        let all = kept_pictures(root);
        assert_eq!(all.len(), 2);

        // Undo answers a removal: nothing is left to finish for it.
        let back = editor
            .change(&removed, Uuid::new_v4(), json!({"kind":"undo"}))
            .unwrap();
        finish(&editor, &removed).unwrap();
        finish(&editor, &back).unwrap();
        assert_eq!(editor.open(), back);
        assert_eq!(kept_pictures(root), all);

        // Someone who has come back to the CV keeps the picture.
        let removed = remove(&editor, &back);
        let returned = Editor {
            reviews: &reviews,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        assert_eq!(returned.open(), removed);
        finish(&editor, &removed).unwrap();
        assert_eq!(kept_pictures(root), all);

        // The next start keeps what Undo returns to, without a time limit.
        let before = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(
            fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
            before
        );

        // No editor is needed, as the page has closed it.
        let cold = Reviews::default();
        let left = Editor {
            reviews: &cold,
            root,
            document: &input,
            id: Uuid::new_v4(),
        };
        finish(&left, &removed).unwrap();
        assert_eq!(kept_pictures(root).len(), 1);
        assert!(!holds_pixels(root, FIRST_PICTURE));
        assert!(holds_pixels(root, b"another CV. "));
        let found = returned.open();
        assert_eq!(found["canUndo"], false);
        assert!(found["photo"].is_null());
        assert_eq!(found["generation"], removed["generation"]);
        assert!(
            returned
                .change(&found, Uuid::new_v4(), json!({"kind":"undo"}))
                .is_err()
        );
        assert_eq!(other.open(), untouched);
        assert_eq!(stored_bytes(root, file), bytes);
        let after = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
        finish(&left, &removed).unwrap();
        assert_eq!(
            fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
            after
        );
        // The store takes the next choice.
        let chosen = confirm(&returned, &found, SECOND_PICTURE);
        assert_eq!(returned.open(), chosen);
    });
}

#[test]
fn pictures_which_earlier_versions_left_are_deleted_one_for_each_save() {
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
        let other_adoption = draft_order_fixture::current_campaign(root, goal(root), "43").await;
        let other_reviews = Reviews::default();
        let other_draft = selected(
            root,
            &reviewed_synthetic_cv(root, &other_adoption, &other_reviews),
        );
        let other_input = composition(&other_draft, "equal");
        let other = Editor {
            reviews: &other_reviews,
            root,
            document: &other_input,
            id: Uuid::new_v4(),
        };
        // One CV shows a picture with its Undo, the other has removed one.
        let first = confirm(&editor, &editor.open(), FIRST_PICTURE);
        let second = confirm(&editor, &first, SECOND_PICTURE);
        let chosen = confirm(&other, &other.open(), THIRD_PICTURE);
        let removed = remove(&other, &chosen);
        let readable = kept_pictures(root);
        assert_eq!(readable.len(), 3);
        leave_behind(root, &second, b"an older picture. ");
        leave_behind(root, &second, b"the oldest picture. ");
        leave_behind(root, &chosen, b"an older picture of another CV. ");

        // The first CV is open, so only the other one is cleared.
        let before = saves(root);
        retained_photo::clear_leftovers(&reviews, root);
        assert_eq!(saves(root), before + 1);
        assert_eq!(kept_pictures(root).len(), 5);
        assert!(!holds_pixels(root, b"an older picture of another CV. "));
        assert!(holds_pixels(root, b"an older picture. "));

        // A later start deletes the rest, each picture in a save of its own.
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(saves(root), before + 3);
        assert_eq!(kept_pictures(root), readable);
        assert!(!holds_pixels(root, b"an older picture. "));
        assert!(!holds_pixels(root, b"the oldest picture. "));
        assert_eq!(editor.open(), second);
        assert_eq!(other.open(), removed);
        assert_eq!(removed["canUndo"], true);
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(saves(root), before + 3);

        // A CV whose record cannot be read keeps everything.
        leave_behind(root, &second, b"an older picture. ");
        let damaged = {
            let bound = store(root, true).unwrap().unwrap();
            bound
                .db
                .execute(
                    "UPDATE cv_photo_heads SET digest=?1 WHERE draft=
                     (SELECT draft FROM cv_photo_assets WHERE asset=?2)",
                    rusqlite::params!["0".repeat(64), second["photo"]["assetId"].as_str()],
                )
                .unwrap()
        };
        assert_eq!(damaged, 1);
        let before = fs::read(root.join(crate::campaign_materials::FILE)).unwrap();
        retained_photo::clear_leftovers(&Reviews::default(), root);
        assert_eq!(
            fs::read(root.join(crate::campaign_materials::FILE)).unwrap(),
            before
        );
    });
}

#[test]
fn another_connection_can_save_while_leftover_pictures_are_deleted() {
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
        let current = confirm(&editor, &editor.open(), FIRST_PICTURE);
        for _ in 0..4 {
            leave_behind(root, &current, b"an older picture. ");
        }
        let done = std::sync::atomic::AtomicBool::new(false);
        let path = root.join(crate::campaign_materials::FILE);
        std::thread::scope(|scope| {
            let other = scope.spawn(|| {
                let db = rusqlite::Connection::open(&path).unwrap();
                db.busy_timeout(Duration::from_millis(500)).unwrap();
                let mut saved = 0;
                while !done.load(std::sync::atomic::Ordering::Acquire) {
                    db.execute("UPDATE cv_photo_heads SET ordinal=ordinal", [])
                        .unwrap();
                    saved += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                saved
            });
            let started = Instant::now();
            retained_photo::clear_leftovers(&Reviews::default(), root);
            let took = started.elapsed();
            // End the other thread before anything can fail: the scope waits for it.
            done.store(true, std::sync::atomic::Ordering::Release);
            let saved = other.join().unwrap();
            // The other connection gets its turn after each picture.
            assert!(took >= Duration::from_millis(4 * 150));
            assert!(saved > 1);
        });
        assert_eq!(kept_pictures(root).len(), 1);
        assert_eq!(editor.open(), current);
    });
}

#[test]
fn someone_who_comes_back_during_a_finished_removal_keeps_what_undo_returns_to() {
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
        let removed = remove(&editor, &confirm(&editor, &editor.open(), FIRST_PICTURE));
        // A removal made by an earlier version has more than one picture to delete.
        let bound = store(root, true).unwrap().unwrap();
        for _ in 0..4 {
            let added = bound
                .db
                .execute(
                    "INSERT INTO cv_photo_assets(asset,draft,rgb)
                     SELECT ?1,draft,rgb FROM cv_photo_assets LIMIT 1",
                    [Uuid::new_v4().to_string()],
                )
                .unwrap();
            assert_eq!(added, 1);
        }
        drop(bound);
        std::thread::scope(|scope| {
            let leaving = scope.spawn(|| finish(&editor, &removed).unwrap());
            let deadline = Instant::now() + Duration::from_secs(60);
            while kept_pictures(root).len() == 5 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            let returned = Editor {
                reviews: &reviews,
                root,
                document: &input,
                id: Uuid::new_v4(),
            };
            assert_eq!(returned.open(), removed);
            leaving.join().unwrap();
            let back = returned
                .change(&removed, Uuid::new_v4(), json!({"kind":"undo"}))
                .unwrap();
            assert!(!back["photo"].is_null());
        });
    });
}

#[cfg(target_os = "linux")]
const STARTED_LEFTOVERS: &str = "KAREERO_TEST_PHOTO_START_UP_PICTURES";

/// The application start-up which the test below runs in a home of its own.
#[cfg(target_os = "linux")]
#[test]
fn start_up_with_leftover_pictures_child() {
    use tauri::Manager;
    let Ok(expected) = std::env::var(STARTED_LEFTOVERS) else {
        return;
    };
    let expected: i64 = expected.parse().unwrap();
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().identifier = "com.ejupilabs.kareero".into();
    let mut app = tauri::test::mock_builder()
        .manage(std::sync::Arc::new(Reviews::default()))
        .build(context)
        .unwrap();
    crate::set_up(&mut app).unwrap();
    let folder = app.path().app_local_data_dir().unwrap();
    assert!(folder.starts_with(std::env::var_os("HOME").unwrap()));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let kept = read(&folder, |db| {
            db.query_row("SELECT count(*) FROM cv_photo_assets", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|_| Error::StoreUnavailable)
        });
        if matches!(kept, Ok(Some(count)) if count == expected) {
            break;
        }
        assert!(Instant::now() < deadline, "nothing cleared the leftovers");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_application_start_up_deletes_leftover_pictures() {
    tauri::async_runtime::block_on(async {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("data").join("com.ejupilabs.kareero");
        fs::create_dir_all(&root).unwrap();
        let root = root.as_path();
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
        let current = confirm(&editor, &editor.open(), FIRST_PICTURE);
        leave_behind(root, &current, b"an older picture. ");

        let test = format!(
            "{}::start_up_with_leftover_pictures_child",
            module_path!().split_once("::").unwrap().1
        );
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test, "--nocapture"])
            .env(STARTED_LEFTOVERS, "1")
            .env("HOME", home.path())
            .env("XDG_DATA_HOME", home.path().join("data"))
            .env("XDG_CONFIG_HOME", home.path().join("config"))
            .env("XDG_CACHE_HOME", home.path().join("cache"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(kept_pictures(root), identities([&current]));
    });
}

const CONTRACT: &str =
    include_str!("../../../specs/compose-graphical-cv-variant/contracts/save-two-column-cv.md");

/// The blocks of markup under "Exact markup", in the order of the contract.
fn contract_markup() -> Vec<Vec<&'static str>> {
    let section = CONTRACT.split_once("### Exact markup").unwrap().1;
    let section = section.split_once("\n## ").map_or(section, |parts| parts.0);
    let mut blocks = Vec::new();
    let mut open: Option<Vec<&str>> = None;
    for line in section.lines() {
        match open.as_mut() {
            Some(_) if line == "```" => blocks.push(open.take().unwrap()),
            Some(block) => block.push(line),
            None if line == "```xml" => open = Some(Vec::new()),
            None => {}
        }
    }
    blocks
}

/// The markup of the contract with only the marks which `written` has.
fn with_the_marks_of(template: &str, written: &str) -> String {
    let mut markup = template.to_owned();
    for (mark, held) in [
        ("<w:bidi/>", written.contains("<w:bidi/>")),
        ("<w:rtl/>", written.contains("<w:bidi/>")),
        (
            r#"<w:jc w:val="right"/>"#,
            written.contains(r#"<w:jc w:val="right"/>"#),
        ),
    ] {
        if !held {
            markup = markup.replace(mark, "");
        }
    }
    markup
}

/// Requires the whole document part to be what the contract gives, and tells
/// which kinds of markup it holds.
fn follows_the_contract(bytes: &[u8]) -> std::collections::BTreeSet<&'static str> {
    let blocks = contract_markup();
    let [start, name, line, job, closing, break_line, photo, section] = blocks.as_slice() else {
        panic!("the contract gives {} blocks of markup", blocks.len());
    };
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let mut held = std::collections::BTreeSet::new();
    let mut rest = xml.strip_prefix(start[0]).expect("the start of the part");
    while rest.starts_with("<w:p>") {
        let end = rest.find("</w:p>").unwrap() + "</w:p>".len();
        let (paragraph, after) = rest.split_at(end);
        rest = after;
        let mut paragraph = paragraph.to_owned();
        if let Some(from) = paragraph.find("<w:r><w:br/><w:drawing>") {
            let size = |name: &str| {
                let value = paragraph.split_once("<wp:extent ").unwrap().1;
                let value = value.split_once(name).unwrap().1;
                value.split_once('"').unwrap().0.to_owned()
            };
            let picture = photo[0]
                .replace("{width}", &size(r#"cx=""#))
                .replace("{height}", &size(r#"cy=""#));
            let to = paragraph.len() - "</w:p>".len();
            assert_eq!(paragraph[from..to], picture, "the photo");
            paragraph.replace_range(from..to, "");
            held.insert("photo");
        }
        let text = paragraph
            .split_once(r#"<w:t xml:space="preserve">"#)
            .unwrap()
            .1
            .split_once("</w:t>")
            .unwrap()
            .0;
        let kinds: Vec<_> = [
            ("name", name[0]),
            ("line", line[0]),
            ("job title", job[0]),
            ("closing job title", closing[0]),
            ("closing narrative", closing[1]),
            ("column break", break_line[0]),
        ]
        .into_iter()
        .filter(|(_, template)| {
            with_the_marks_of(template, &paragraph).replace('…', text) == paragraph
        })
        .map(|(kind, _)| kind)
        .collect();
        assert_eq!(kinds.len(), 1, "a paragraph of the file, {kinds:?}");
        held.insert(kinds[0]);
    }
    let width = |after: &str| {
        let value = rest.split_once(after).unwrap().1;
        value.split_once('"').unwrap().0
    };
    let left = width(r#"<w:col w:w=""#);
    let right = width(r#"w:space="360"/><w:col w:w=""#);
    assert!(
        [("4333", "4333"), ("5070", "3596"), ("3596", "5070")].contains(&(left, right)),
        "the widths"
    );
    let columns = section[0].replace("{left}", left).replace("{right}", right);
    let columns = with_the_marks_of(&columns, rest);
    assert_eq!(rest, format!("{columns}</w:body></w:document>"));
    held
}

#[test]
fn a_two_column_cv_with_details_is_written_as_the_contract_gives_it() {
    use crate::{
        campaign_materials::kept_word_files::as_written_here,
        packet_export::graphical_cv::{ColumnWidths, compose_retained},
    };

    let on_the_right =
        include_bytes!("plain_cv_comparison_tests/saved_word_files/contact-cv-two-column.docx");
    let on_the_left = include_bytes!(
        "plain_cv_comparison_tests/saved_word_files/contact-cv-two-column-narrative.docx"
    );
    let mut held = follows_the_contract(on_the_right);
    held.append(&mut follows_the_contract(on_the_left));
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let view = cv_with_details(directory.path(), true).await;
        let draft = &view.review.draft;
        let second = Some(&draft.request.facts[1]);
        let written = compose_retained(draft, ColumnWidths::Equal, second, None).unwrap();
        if let Some(folder) = std::env::var_os("KAREERO_CONTACT_DETAILS_OUTPUT") {
            let name = "contact-cv-two-column-narrative.docx";
            std::fs::write(Path::new(&folder).join(name), &written).unwrap();
        }
        // Block version 1 is written this way forever.
        assert_eq!(written, as_written_here(on_the_left));
        let asset = synthetic_asset();
        let picture = asset
            .render(cv_photo::PhotoMode::Fit, asset.centered_crop())
            .unwrap();
        for widths in [
            ColumnWidths::Equal,
            ColumnWidths::WiderLeft,
            ColumnWidths::WiderRight,
        ] {
            let bytes = compose_retained(draft, widths, second, Some(&picture)).unwrap();
            held.append(&mut follows_the_contract(&bytes));
        }
    });
    // No markup of the contract is left unread.
    assert_eq!(
        held.into_iter().collect::<Vec<_>>(),
        [
            "closing job title",
            "closing narrative",
            "column break",
            "job title",
            "line",
            "name",
            "photo",
        ]
    );
}
