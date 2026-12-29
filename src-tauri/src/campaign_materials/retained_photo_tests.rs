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
