//! Read an exact retained Cover letter without accepting a selection or writing a draft.
use super::{
    Draft, Error, Kind, Operation, Review, State, Stored, filename, materialize_from_source,
    prepared_letter::OriginalAccess, review_state,
};
use crate::{
    campaign,
    campaign_document_packet::with_draft_source,
    career_documents::{
        DocumentFormat, DocumentStore, GeneratedFileBinding, GeneratedFileCustody,
        RecordedFileUnavailable, StoredDocument,
    },
    vacancy_assessment::{Selection, matching::ObservationVersion},
};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Vacancy {
    Campaign { campaign_id: Uuid },
    Panta { panta_context_id: Uuid },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActiveAnchor {
    pub vacancy: Vacancy,
    pub assessment: Uuid,
    #[serde(deserialize_with = "complete_selection")]
    pub selection: Selection,
    pub original: Operation,
}

fn complete_selection<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Selection, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct CompleteSelection {
        goal_id: String,
        vacancy_id: String,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        posting_index: Option<usize>,
        revision: String,
    }

    let selection = CompleteSelection::deserialize(deserializer)?;
    Ok(Selection {
        goal_id: selection.goal_id,
        vacancy_id: selection.vacancy_id,
        posting_index: selection.posting_index,
        revision: selection.revision,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HistoryAnchor {
    pub goal: Uuid,
    pub original: Operation,
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum OriginalLetter {
    Editable {
        original: Box<Review>,
        #[serde(skip_serializing_if = "Option::is_none")]
        draft_revision: Option<Box<super::letter_draft::Revision>>,
    },
    Held {
        original: Box<Review>,
        reason: Error,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum LetterFileCustody {
    Verified,
    Pending,
    Unavailable {
        recorded_file: StoredDocument,
        reason: RecordedFileUnavailable,
    },
    Unconfirmed,
}

fn original_review(root: &Path, operation: Operation, stored: Stored) -> Review {
    if !stored.save_attempted {
        return review_state(operation, stored, None);
    }
    let custody = DocumentStore::new(root).read_generated_file(GeneratedFileBinding {
        format: DocumentFormat::Word,
        operation: &operation.operation_id.to_string(),
        review_digest: &operation.review_digest,
        token: &stored.token,
        filename: filename(&stored.draft.request.kind),
        content_digest: &stored.digest,
        bytes: &stored.bytes,
    });
    let (state, document, file_custody) = match custody {
        Ok(GeneratedFileCustody::Pending) => (State::SavePending, None, LetterFileCustody::Pending),
        Ok(GeneratedFileCustody::Verified(file)) => {
            (State::Saved, Some(file), LetterFileCustody::Verified)
        }
        Ok(GeneratedFileCustody::Unavailable(recorded_file, reason)) => (
            State::FileUnavailable,
            None,
            LetterFileCustody::Unavailable {
                recorded_file,
                reason,
            },
        ),
        Err(_) => (State::FileUnconfirmed, None, LetterFileCustody::Unconfirmed),
    };
    let mut review = review_state(operation, stored, document);
    review.state = state;
    review.letter_file_custody = Some(file_custody);
    review
}

impl ActiveAnchor {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.original
    }

    pub(super) fn matches(&self, retained: &Draft) -> bool {
        let current = &retained.request;
        if current.assessment_id != self.assessment || current.selection != self.selection {
            return false;
        }
        match self.vacancy {
            Vacancy::Campaign { campaign_id } => {
                current.campaign_id == Some(campaign_id) && current.panta_context_id.is_none()
            }
            Vacancy::Panta { panta_context_id } => {
                current.panta_context_id == Some(panta_context_id) && current.campaign_id.is_none()
            }
        }
    }
}

impl HistoryAnchor {
    pub(crate) fn original_operation(&self) -> &Operation {
        &self.original
    }
}

pub(super) fn with_current<T>(
    root: &Path,
    retained: &Draft,
    action: impl FnOnce(i64) -> Result<T, Error>,
) -> Result<T, Error> {
    let publication: ObservationVersion = serde_json::from_value(
        retained
            .eligibility
            .get("observationRevision")
            .ok_or(Error::StoreUnavailable)?
            .clone(),
    )
    .map_err(|_| Error::StoreUnavailable)?;
    let request = &retained.request;
    with_draft_source(
        root,
        request.scope()?,
        request.assessment_id,
        &request.selection,
        &publication,
        |eligibility, source, facts, expires_at| {
            let current = materialize_from_source(
                root,
                request,
                eligibility,
                facts,
                Error::StaleEvidence,
                || Ok(source),
                retained.contact_details.as_ref(),
            )?;
            if &current != retained || expires_at <= campaign::now() {
                return Err(Error::StaleEvidence);
            }
            action(expires_at)
        },
    )
}

/// Used by both the direct shortlist and Agent. A matching original may be
/// shown held when current evidence changes. A crossed request cannot read it.
#[cfg(test)]
pub(crate) fn read_active(root: &Path, anchor: ActiveAnchor) -> Result<OriginalLetter, Error> {
    read_active_with_access(root, anchor, OriginalAccess::plain())
}

pub(crate) fn read_active_with_access(
    root: &Path,
    anchor: ActiveAnchor,
    access: OriginalAccess<'_>,
) -> Result<OriginalLetter, Error> {
    let retained = access
        .lookup(root, &anchor.original)?
        .ok_or(Error::ReviewUnavailable)?;
    if retained.draft.request.kind != Kind::Letter || !anchor.matches(&retained.draft) {
        return Err(Error::ReviewUnavailable);
    }
    let authority = with_current(root, &retained.draft, |_| {
        super::letter_draft::head_with_access(root, &anchor.original, access)
    });
    let original = Box::new(review_with_access(root, anchor.original, retained, access)?);
    Ok(match authority {
        Ok(draft_revision) => OriginalLetter::Editable {
            original,
            draft_revision: draft_revision.map(Box::new),
        },
        Err(reason) => OriginalLetter::Held { original, reason },
    })
}

/// History resolves this operation within its original goal without using
/// current eligibility or offering authority to write.
#[cfg(test)]
pub(crate) fn read_history(root: &Path, anchor: HistoryAnchor) -> Result<Review, Error> {
    read_history_with_access(root, anchor, OriginalAccess::plain())
}

pub(crate) fn read_history_with_access(
    root: &Path,
    anchor: HistoryAnchor,
    access: OriginalAccess<'_>,
) -> Result<Review, Error> {
    let retained = access
        .lookup(root, &anchor.original)?
        .ok_or(Error::ReviewUnavailable)?;
    if retained.draft.request.kind != Kind::Letter
        || retained.draft.request.selection.goal_id != anchor.goal.to_string()
    {
        return Err(Error::ReviewUnavailable);
    }
    review_with_access(root, anchor.original, retained, access)
}

fn review_with_access(
    root: &Path,
    operation: Operation,
    retained: Stored,
    access: OriginalAccess<'_>,
) -> Result<Review, Error> {
    let review = original_review(root, operation, retained);
    // Current vacancy evidence can cease to authorize an edit. Losing the
    // original applicant's custody cannot authorize even a held preview.
    let current = access
        .lookup(root, &review.operation)?
        .ok_or(Error::ReviewUnavailable)?;
    if current.draft != review.draft || current.local_letter != review.local_letter {
        return Err(Error::ReviewUnavailable);
    }
    access.recheck()?;
    Ok(review)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        campaign::draft_order_fixture,
        campaign_document_packet::Scope,
        campaign_materials::{FactChoice, NarrativeChoice, Request, Reviews},
        career_documents::{DocumentStore, inspect},
        goal_store::GoalStore,
        goals::CreateGoalInput,
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult},
    };
    use std::{collections::BTreeMap, fs};

    pub(in crate::campaign_materials) fn store_bytes(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().into_string().unwrap(),
                    fs::read(entry.path()).unwrap(),
                )
            })
            .collect()
    }

    pub(in crate::campaign_materials) struct LetterFixture {
        goal: Uuid,
        other_goal: Uuid,
        pub(in crate::campaign_materials) scope: Scope,
        pub(in crate::campaign_materials) request: Request,
        pub(in crate::campaign_materials) originals: [(Operation, StoredDocument); 2],
        pub(in crate::campaign_materials) cv: Operation,
    }

    pub(in crate::campaign_materials) async fn letter_fixture(
        root: &Path,
        panta: bool,
    ) -> LetterFixture {
        let goal = Uuid::new_v4();
        let other_goal = Uuid::new_v4();
        for id in [goal, other_goal] {
            GoalStore::new(root)
                .create_goal(CreateGoalInput {
                    id: id.to_string(),
                    title: "Synthetic warehouse goal".into(),
                    aim: None,
                })
                .unwrap();
        }
        let facts = ProfileFactStore::new(root);
        let ConfirmationResult::Committed { current_fact, .. } = facts
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: "Inspected incoming goods.".into(),
                source: "Synthetic work log".into(),
            })
            .unwrap()
        else {
            panic!("expected a confirmed fact");
        };
        let excerpt = "I reconciled the day’s deliveries.";
        let input = inspect("work-log.txt", excerpt.as_bytes().to_vec()).unwrap();
        let file = DocumentStore::new(root)
            .import(
                &input,
                &input.metadata().token,
                &input.metadata().content_digest,
                "narrative",
                None,
                &Uuid::new_v4().to_string(),
            )
            .unwrap();
        let adoption = if panta {
            draft_order_fixture::retained_panta(root, goal).await
        } else {
            draft_order_fixture::assessment_only(root, goal, "484801").await
        };
        let (campaign_id, panta_context_id) = match adoption.scope {
            Scope::Campaign(id) => (Some(id), None),
            Scope::Panta { context, .. } => (None, Some(context)),
        };
        let request = Request {
            operation_id: None,
            campaign_id,
            panta_context_id,
            assessment_id: adoption.assessment,
            selection: adoption.selection,
            kind: Kind::Letter,
            language: "en".into(),
            facts: vec![FactChoice {
                id: current_fact.id,
                revision: current_fact.revision,
                wording: current_fact.contribution,
            }],
            narrative: Some(NarrativeChoice {
                file_version_id: file.file_version_id,
                content_digest: file.content_digest,
                excerpt: excerpt.into(),
            }),
        };
        let reviews = Reviews::default();
        let save_review = |id| {
            let mut request = request.clone();
            request.operation_id = Some(id);
            let reviewed = reviews.review(root, request).unwrap();
            reviews.present(root, &reviewed.operation).unwrap();
            let file = reviews.save(root, &reviewed.operation).unwrap();
            (reviewed.operation, file)
        };
        let (first, first_file) = save_review(Uuid::new_v4());
        let (second, second_file) = save_review(Uuid::new_v4());
        assert_ne!(first, second);
        assert_ne!(first_file.file_version_id, second_file.file_version_id);
        assert_eq!(first_file.content_digest, second_file.content_digest);
        let mut cv_request = request.clone();
        cv_request.kind = Kind::Cv;
        cv_request.operation_id = Some(Uuid::new_v4());
        let cv = reviews.review(root, cv_request).unwrap().operation;
        LetterFixture {
            goal,
            other_goal,
            scope: adoption.scope,
            request,
            originals: [(first, first_file), (second, second_file)],
            cv,
        }
    }

    async fn assert_exact_letter_read(panta: bool) {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let LetterFixture {
            goal,
            other_goal,
            scope,
            request,
            originals: [(first, first_file), (second, second_file)],
            cv,
        } = letter_fixture(root, panta).await;
        let active = |original| ActiveAnchor {
            vacancy: match scope {
                Scope::Campaign(campaign_id) => Vacancy::Campaign { campaign_id },
                Scope::Panta { context, .. } => Vacancy::Panta {
                    panta_context_id: context,
                },
            },
            assessment: request.assessment_id,
            selection: request.selection.clone(),
            original,
        };
        let before = store_bytes(root);
        for (original, file) in [(first.clone(), first_file.clone()), (second, second_file)] {
            let result = read_active(root, active(original.clone())).unwrap();
            let OriginalLetter::Editable {
                original: review, ..
            } = result
            else {
                panic!("expected a currently eligible letter");
            };
            assert_eq!(review.operation, original);
            assert_eq!(review.document, Some(file.clone()));
            let review = read_history(
                root,
                HistoryAnchor {
                    goal,
                    original: original.clone(),
                },
            )
            .unwrap();
            assert_eq!(review.operation, original);
            assert_eq!(review.document, Some(file));
        }
        let mut wrong_selection = active(first.clone());
        wrong_selection.selection.revision = "f".repeat(64);
        assert_eq!(
            read_active(root, wrong_selection).err(),
            Some(Error::ReviewUnavailable)
        );
        let mut wrong_assessment = active(first.clone());
        wrong_assessment.assessment = Uuid::new_v4();
        assert_eq!(
            read_active(root, wrong_assessment).err(),
            Some(Error::ReviewUnavailable)
        );
        assert_eq!(
            read_active(root, active(cv.clone())).err(),
            Some(Error::ReviewUnavailable)
        );
        assert_eq!(
            read_history(root, HistoryAnchor { goal, original: cv }).err(),
            Some(Error::ReviewUnavailable)
        );
        assert_eq!(
            read_history(
                root,
                HistoryAnchor {
                    goal: other_goal,
                    original: first.clone(),
                },
            )
            .err(),
            Some(Error::ReviewUnavailable)
        );
        assert_eq!(store_bytes(root), before);

        let vacancy = root.join("goal-vacancies.sqlite3");
        fs::rename(&vacancy, root.join("retained-vacancies.sqlite3")).unwrap();
        let before = store_bytes(root);
        let OriginalLetter::Held { original, .. } =
            read_active(root, active(first.clone())).unwrap()
        else {
            panic!("expected the exact original to remain readable without active authority");
        };
        assert_eq!(original.operation, first);
        assert_eq!(original.document, Some(first_file));
        assert!(!vacancy.exists());
        assert_eq!(store_bytes(root), before);
    }

    #[test]
    fn campaign_and_panta_rejoin_exact_letters_and_hold_crossed_current_authority() {
        tauri::async_runtime::block_on(async {
            assert_exact_letter_read(false).await;
            assert_exact_letter_read(true).await;
        });
    }

    #[cfg(target_os = "linux")]
    mod renderer_invocation {
        use super::*;
        use crate::{campaign_materials::lookup, campaign_materials_commands};
        use serde_json::{Value, json};
        use std::{env, process::Command, sync::Arc};
        use tauri::{
            Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
            ipc::{CallbackFn, InvokeBody},
            test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
            webview::InvokeRequest,
        };

        const CHILD_SCOPE: &str = "KAREERO_STANDALONE_LETTER_TEST_SCOPE";
        const ACTIVE: &str = "read_campaign_standalone_letter";
        const HISTORY: &str = "list_campaign_materials";

        fn invoke(
            window: &WebviewWindow<MockRuntime>,
            url: &str,
            command: &str,
            input: Value,
        ) -> Result<Value, Value> {
            get_ipc_response(
                window,
                InvokeRequest {
                    cmd: command.into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: url.parse().unwrap(),
                    body: InvokeBody::Json(json!({ "input": input })),
                    headers: Default::default(),
                    invoke_key: INVOKE_KEY.into(),
                },
            )
            .map(|body| body.deserialize::<Value>().unwrap())
        }

        #[test]
        fn bundled_letter_command_preserves_typed_original_and_passive_history() {
            let Ok(scope) = env::var(CHILD_SCOPE) else {
                let full_name = concat!(
                    module_path!(),
                    "::bundled_letter_command_preserves_typed_original_and_passive_history"
                );
                let (_, test_name) = full_name.split_once("::").unwrap();
                for scope in ["campaign", "panta"] {
                    let profile = tempfile::tempdir().unwrap();
                    let result = Command::new(env::current_exe().unwrap())
                        .args(["--exact", test_name, "--nocapture"])
                        .env(CHILD_SCOPE, scope)
                        .env("XDG_DATA_HOME", profile.path())
                        .output()
                        .unwrap();
                    assert!(
                        result.status.success(),
                        "{scope}: {}\n{}",
                        String::from_utf8_lossy(&result.stdout),
                        String::from_utf8_lossy(&result.stderr),
                    );
                    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
                    println!("{scope}: {}", String::from_utf8_lossy(&result.stdout));
                }
                return;
            };
            assert!(matches!(scope.as_str(), "campaign" | "panta"));
            let app = mock_builder()
                .manage(Arc::new(Reviews::default()))
                .invoke_handler(tauri::generate_handler![
                    campaign_materials_commands::read_campaign_standalone_letter,
                    campaign_materials_commands::save_campaign_letter_draft,
                    campaign_materials_commands::read_campaign_letter_file_view,
                    campaign_materials_commands::retire_campaign_letter_file_review,
                    campaign_materials_commands::review_campaign_letter_file,
                    campaign_materials_commands::save_campaign_letter_file,
                    campaign_materials_commands::continue_campaign_letter_file_save,
                    campaign_materials_commands::check_campaign_letter_file_save,
                    campaign_materials_commands::finish_campaign_letter_file_save,
                    campaign_materials_commands::list_campaign_materials,
                ])
                .build(tauri::generate_context!())
                .unwrap();
            let root = app.path().app_local_data_dir().unwrap();
            let webview_data = root.parent().unwrap().join("synthetic-webview-data");
            let main =
                WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
                    .data_directory(webview_data.clone())
                    .build()
                    .unwrap();
            let other =
                WebviewWindowBuilder::new(&app, "other", WebviewUrl::App("index.html".into()))
                    .data_directory(webview_data)
                    .build()
                    .unwrap();
            assert_eq!(
                root,
                std::path::PathBuf::from(env::var_os("XDG_DATA_HOME").unwrap())
                    .join(&app.config().identifier)
            );
            let read = |command, input| invoke(&main, "tauri://localhost", command, input);
            let vacancy = |id| {
                if scope == "campaign" {
                    json!({ "kind": "campaign", "campaignId": id })
                } else {
                    json!({ "kind": "panta", "pantaContextId": id })
                }
            };
            let absent = json!({
                "vacancy": vacancy(Uuid::new_v4()), "assessment": Uuid::new_v4(),
                "selection": { "goalId": Uuid::new_v4(), "vacancyId": "absent", "postingIndex": null, "revision": "a".repeat(64) },
                "original": { "operationId": Uuid::new_v4(), "reviewDigest": "b".repeat(64) },
            });
            assert_eq!(read(ACTIVE, absent), Err(json!("review_unavailable")));
            assert!(!root.exists());

            fs::create_dir(&root).unwrap();
            let fixture = tauri::async_runtime::block_on(letter_fixture(&root, scope == "panta"));
            let before = store_bytes(&root);
            let context_id = match fixture.scope {
                Scope::Campaign(id) | Scope::Panta { context: id, .. } => id,
            };
            let active = |original: &Operation| {
                json!({
                    "vacancy": vacancy(context_id), "assessment": fixture.request.assessment_id,
                    "selection": fixture.request.selection, "original": original,
                })
            };
            let history = |goal: Uuid, original: &Operation| json!({ "goalId": goal, "before": null, "operationId": original.operation_id });
            for (original, file) in &fixture.originals {
                let result = read(ACTIVE, active(original)).unwrap();
                assert_eq!(result["status"], "editable");
                assert_eq!(result["original"]["operation"], json!(original));
                assert_eq!(result["original"]["document"], json!(file));
                let result = read(HISTORY, history(fixture.goal, original)).unwrap();
                assert_eq!(result["reviews"][0]["operation"], json!(original));
                assert_eq!(result["reviews"][0]["document"], json!(file));
            }
            let (original, file) = &fixture.originals[0];
            assert_eq!(
                read(ACTIVE, active(&fixture.cv)),
                Err(json!("review_unavailable"))
            );
            let mut crossed = active(original);
            crossed["selection"]["goalId"] = json!(fixture.other_goal);
            assert_eq!(read(ACTIVE, crossed), Err(json!("review_unavailable")));
            let mut crossed = active(original);
            crossed["assessment"] = json!(Uuid::new_v4());
            assert_eq!(read(ACTIVE, crossed), Err(json!("review_unavailable")));
            let mut crossed = active(original);
            crossed["vacancy"] = vacancy(Uuid::new_v4());
            assert_eq!(read(ACTIVE, crossed), Err(json!("review_unavailable")));
            let mut crossed = active(original);
            crossed["original"]["reviewDigest"] = json!("c".repeat(64));
            assert_eq!(read(ACTIVE, crossed), Err(json!("review_unavailable")));
            assert_eq!(
                read(HISTORY, history(fixture.other_goal, original)).unwrap()["reviews"],
                json!([]),
            );
            for field in ["/vacancy", "/selection", "/original"] {
                let mut invalid = active(original);
                invalid.pointer_mut(field).unwrap()["appDataRoot"] = json!("/foreign");
                assert!(read(ACTIVE, invalid).is_err());
            }
            let mut invalid = active(original);
            invalid["appDataRoot"] = json!("/foreign");
            assert!(read(ACTIVE, invalid).is_err());
            let mut invalid = active(original);
            invalid["selection"]
                .as_object_mut()
                .unwrap()
                .remove("postingIndex");
            assert!(read(ACTIVE, invalid).is_err());
            assert!(invoke(&other, "tauri://localhost", ACTIVE, active(original)).is_err());
            assert!(invoke(&main, "https://example.invalid", ACTIVE, active(original)).is_err());
            assert_eq!(store_bytes(&root), before);

            const SAVE_DRAFT: &str = "save_campaign_letter_draft";
            let request_id = Uuid::new_v4();
            let draft_input = json!({
                "anchor": active(original), "requestId": request_id, "expectedParent": null,
                "wording": {"opening": "My original application.", "motivation": "Kept spacing.\nA second line.", "closing": ""},
            });
            assert!(invoke(&other, "tauri://localhost", SAVE_DRAFT, draft_input.clone()).is_err());
            assert!(
                invoke(
                    &main,
                    "https://example.invalid",
                    SAVE_DRAFT,
                    draft_input.clone()
                )
                .is_err()
            );
            let mut closed = draft_input.clone();
            closed["anchor"]["appDataRoot"] = json!("/foreign");
            assert!(read(SAVE_DRAFT, closed).is_err());
            let mut closed = draft_input.clone();
            closed.as_object_mut().unwrap().remove("expectedParent");
            assert!(read(SAVE_DRAFT, closed).is_err());
            let mut crossed = draft_input.clone();
            crossed["anchor"]["assessment"] = json!(Uuid::new_v4());
            assert_eq!(read(SAVE_DRAFT, crossed), Err(json!("review_unavailable")));
            assert_eq!(store_bytes(&root), before);
            let saved = read(SAVE_DRAFT, draft_input.clone()).unwrap();
            assert_eq!(saved["requestId"], json!(request_id));
            assert_eq!(saved["original"], json!(original));
            assert_eq!(saved["outcome"]["status"], "saved");
            assert_eq!(
                saved["outcome"]["revision"]["wording"],
                draft_input["wording"]
            );
            let after_save = store_bytes(&root);
            assert_eq!(
                after_save["career-documents.sqlite3"],
                before["career-documents.sqlite3"]
            );
            let readback = read(ACTIVE, active(original)).unwrap();
            assert_eq!(readback["draftRevision"], saved["outcome"]["revision"]);
            assert_eq!(readback["original"]["document"], json!(file));
            assert_eq!(read(SAVE_DRAFT, draft_input).unwrap(), saved);
            assert_eq!(store_bytes(&root), after_save);

            const REVIEW_FILE: &str = "review_campaign_letter_file";
            let file_review = json!({ "anchor": active(original), "revisionId": saved["outcome"]["revision"]["id"] });
            assert!(
                invoke(
                    &other,
                    "tauri://localhost",
                    REVIEW_FILE,
                    file_review.clone()
                )
                .is_err()
            );
            assert!(
                invoke(
                    &main,
                    "https://example.invalid",
                    REVIEW_FILE,
                    file_review.clone()
                )
                .is_err()
            );
            let document_review = read(REVIEW_FILE, file_review.clone()).unwrap();
            assert_eq!(document_review["status"], "current");
            assert_eq!(document_review["canSave"], false);
            assert_eq!(
                document_review["file"]["contents"]["revision"],
                saved["outcome"]["revision"]
            );
            assert_eq!(document_review["file"]["input"], file_review);
            assert_eq!(store_bytes(&root), after_save);

            let file_request = json!({ "review": file_review, "requestId": Uuid::new_v4(),
                "reviewDigest": document_review["file"]["reviewDigest"] });
            for command in [
                "save_campaign_letter_file",
                "check_campaign_letter_file_save",
                "finish_campaign_letter_file_save",
            ] {
                assert!(
                    invoke(&other, "tauri://localhost", command, file_request.clone()).is_err()
                );
                assert!(
                    invoke(
                        &main,
                        "https://example.invalid",
                        command,
                        file_request.clone()
                    )
                    .is_err()
                );
            }
            assert_eq!(
                read("check_campaign_letter_file_save", file_request.clone()).unwrap()["status"],
                "not_observed"
            );
            assert!(read("finish_campaign_letter_file_save", file_request.clone()).is_err());
            assert_eq!(store_bytes(&root), after_save);
            // The ordinary harness has no selected applicant/file presentation.
            // Replaying the same logical input must not create the first claim.
            let held_save = read("save_campaign_letter_file", file_request.clone()).unwrap();
            assert_eq!(held_save["status"], "held");
            assert_eq!(held_save["file"], document_review["file"]);
            assert_eq!(
                read("check_campaign_letter_file_save", file_request.clone()).unwrap()["status"],
                "not_observed"
            );
            assert_eq!(store_bytes(&root), after_save);

            let vacancy_path = root.join("goal-vacancies.sqlite3");
            fs::rename(&vacancy_path, root.join("retained-vacancies.sqlite3")).unwrap();
            let held_before = store_bytes(&root);
            let held = read(ACTIVE, active(original)).unwrap();
            assert_eq!(held["status"], "held");
            assert_eq!(held["original"]["operation"], json!(original));
            assert_eq!(held["original"]["document"], json!(file));
            assert!(held["reason"].is_string());
            let result = read(HISTORY, history(fixture.goal, original)).unwrap();
            assert_eq!(result["reviews"][0]["document"], json!(file));
            assert!(!vacancy_path.exists());
            assert_eq!(
                read(REVIEW_FILE, file_review).unwrap(),
                json!({ "status": "held", "file": document_review["file"] })
            );
            assert_eq!(store_bytes(&root), held_before);
        }

        mod cold_custody {
            use super::*;
            use std::{
                process::Stdio,
                time::{Duration, Instant},
            };

            const CHILD_CASE: &str = "KAREERO_STANDALONE_LETTER_COLD_CASE";
            const PROFILE: &str = "com.ejupilabs.kareero";
            const DOCUMENTS: &str = "career-documents.sqlite3";

            fn subprocess(profile: &Path, case: &Value) -> Command {
                let full_name = concat!(
                    module_path!(),
                    "::cold_letter_custody_preserves_the_original_binding"
                );
                let (_, test_name) = full_name.split_once("::").unwrap();
                let mut command = Command::new(env::current_exe().unwrap());
                command
                    .args(["--exact", test_name, "--nocapture"])
                    .env(CHILD_CASE, case.to_string())
                    .env("XDG_DATA_HOME", profile);
                command
            }

            fn interrupt_original_save(profile: &Path, operation: &Operation) {
                let root = profile.join(PROFILE);
                let point = "after-legacy-file-marker";
                let ready = root.join(format!("{point}.ready"));
                let mut child = subprocess(profile, &json!({ "save": operation }))
                    .env("KAREERO_CAMPAIGN_ORDER_TEST_ROOT", &root)
                    .env("KAREERO_CAMPAIGN_ORDER_TEST_BARRIER", point)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap();
                let deadline = Instant::now() + Duration::from_secs(8);
                while !ready.exists() && Instant::now() < deadline {
                    if child.try_wait().unwrap().is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let entered = ready.is_file();
                if child.try_wait().unwrap().is_none() {
                    child.kill().unwrap();
                }
                let result = child.wait_with_output().unwrap();
                assert!(entered, "Save did not reach its marker: {:?}", result);
                fs::remove_file(ready).unwrap();
                assert!(lookup(&root, operation).unwrap().unwrap().save_attempted);
                assert!(
                    Reviews::default()
                        .check(&root, operation)
                        .unwrap()
                        .is_none()
                );
            }

            fn cold_read(profile: &Path, case: Value) {
                let root = profile.join(PROFILE);
                if let Some(operation) = case.get("save") {
                    let operation: Operation = serde_json::from_value(operation.clone()).unwrap();
                    let reviews = Reviews::default();
                    reviews.present(&root, &operation).unwrap();
                    let result = reviews.save(&root, &operation);
                    panic!("Expected interruption at the original Save marker, got {result:?}");
                }
                let before = store_bytes(&root);
                let reviews = Arc::new(Reviews::default());
                let app = mock_builder()
                    .manage(reviews.clone())
                    .invoke_handler(tauri::generate_handler![
                        campaign_materials_commands::read_campaign_standalone_letter,
                        campaign_materials_commands::list_campaign_materials,
                    ])
                    .build(tauri::generate_context!())
                    .unwrap();
                assert_eq!(app.path().app_local_data_dir().unwrap(), root);
                let main =
                    WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
                        .data_directory(profile.join("synthetic-webview-data"))
                        .build()
                        .unwrap();
                let read = |command, request| invoke(&main, "tauri://localhost", command, request);
                let active = case["active"].clone();
                let goal = active["selection"]["goalId"].clone();
                let original = active["original"].clone();
                let observed = read(ACTIVE, active.clone()).unwrap();
                assert_eq!(observed["status"], case["authority"]);
                let review = &observed["original"];
                assert_eq!(review["operation"], original);
                assert_eq!(review["state"], case["state"]);
                assert_eq!(review["letterFileCustody"], case["custody"]);
                assert_eq!(review["document"], case["document"]);
                let history = read(
                    HISTORY,
                    json!({ "goalId": goal, "before": null, "originalLetter": original }),
                )
                .unwrap();
                assert_eq!(history["reviews"], json!([review]));
                assert!(history["nextBefore"].is_null());

                let legacy = read(
                    HISTORY,
                    json!({
                        "goalId": goal, "before": null, "operationId": original["operationId"]
                    }),
                )
                .unwrap();
                assert!(legacy["reviews"][0].get("letterFileCustody").is_none());
                if case["state"] == "file_unavailable" || case["state"] == "file_unconfirmed" {
                    assert_eq!(legacy["reviews"][0]["state"], "save_pending");
                    assert!(legacy["reviews"][0]["document"].is_null());
                }
                let mut crossed = active;
                crossed["selection"]["goalId"] = case["otherGoal"].clone();
                assert_eq!(read(ACTIVE, crossed), Err(json!("review_unavailable")));
                assert_eq!(
                    read(
                        HISTORY,
                        json!({ "goalId": case["otherGoal"], "before": null, "originalLetter": original })
                    ),
                    Err(json!("review_unavailable"))
                );
                assert_eq!(
                    read(
                        HISTORY,
                        json!({
                            "goalId": goal, "before": null, "originalLetter": original, "operationId": original["operationId"]
                        })
                    ),
                    Err(json!("review_unavailable"))
                );
                assert!(reviews.presented.lock().unwrap().is_empty());
                assert_eq!(store_bytes(&root), before);
            }

            #[test]
            fn cold_letter_custody_preserves_the_original_binding() {
                if let Ok(case) = env::var(CHILD_CASE) {
                    let profile = std::path::PathBuf::from(env::var_os("XDG_DATA_HOME").unwrap());
                    cold_read(&profile, serde_json::from_str(&case).unwrap());
                    return;
                }
                for panta in [false, true] {
                    let profile = tempfile::tempdir().unwrap();
                    let root = profile.path().join(PROFILE);
                    fs::create_dir(&root).unwrap();
                    let fixture = tauri::async_runtime::block_on(letter_fixture(&root, panta));
                    let mut request = fixture.request.clone();
                    request.operation_id = Some(Uuid::new_v4());
                    let pending = Reviews::default().review(&root, request).unwrap().operation;
                    interrupt_original_save(profile.path(), &pending);
                    let (_, first_file) = &fixture.originals[0];
                    let (_, duplicate_file) = &fixture.originals[1];
                    assert_eq!(
                        duplicate_file.duplicate_of.as_deref(),
                        Some(first_file.file_version_id.as_str())
                    );
                    let vacancy = match fixture.scope {
                        Scope::Campaign(id) => json!({ "kind": "campaign", "campaignId": id }),
                        Scope::Panta { context, .. } => {
                            json!({ "kind": "panta", "pantaContextId": context })
                        }
                    };
                    for case in [
                        "verified",
                        "verified_duplicate",
                        "corrupt_duplicate_peer",
                        "missing_duplicate_bytes",
                        "pending",
                        "missing_bytes",
                        "truncated_bytes",
                        "changed_bytes",
                        "orphan_origin",
                        "missing_origin",
                        "conflicting_origin",
                        "conflicting_metadata",
                        "missing_store",
                        "source_loss",
                    ] {
                        let (original, file) = if matches!(
                            case,
                            "verified_duplicate"
                                | "corrupt_duplicate_peer"
                                | "missing_duplicate_bytes"
                        ) {
                            &fixture.originals[1]
                        } else {
                            &fixture.originals[0]
                        };
                        let cold = tempfile::tempdir().unwrap();
                        let cold_root = cold.path().join(PROFILE);
                        fs::create_dir(&cold_root).unwrap();
                        for name in store_bytes(&root).keys() {
                            fs::copy(root.join(name), cold_root.join(name)).unwrap();
                        }
                        let db_path = cold_root.join(DOCUMENTS);
                        if case == "missing_store" {
                            fs::remove_file(&db_path).unwrap();
                        } else if case == "source_loss" {
                            fs::remove_file(cold_root.join("goal-vacancies.sqlite3")).unwrap();
                        } else {
                            let change = match case {
                                "missing_bytes" | "missing_duplicate_bytes" => {
                                    "UPDATE document_versions SET bytes=X'' WHERE version_id=?"
                                }
                                "truncated_bytes" => {
                                    "UPDATE document_versions SET bytes=substr(bytes,1,length(bytes)-1) WHERE version_id=?"
                                }
                                "changed_bytes" | "corrupt_duplicate_peer" => {
                                    "UPDATE document_versions SET bytes=zeroblob(byte_length) WHERE version_id=?"
                                }
                                "orphan_origin" => {
                                    "DELETE FROM document_versions WHERE version_id=?"
                                }
                                "missing_origin" => {
                                    "DELETE FROM document_origins WHERE version_id=?"
                                }
                                "conflicting_origin" => {
                                    "UPDATE document_origins SET review_digest=printf('%064d',0) WHERE version_id=?"
                                }
                                "conflicting_metadata" => {
                                    "UPDATE document_versions SET byte_length=byte_length+1 WHERE version_id=?"
                                }
                                _ => "",
                            };
                            if !change.is_empty() {
                                let db = rusqlite::Connection::open(&db_path).unwrap();
                                let changed_file = if case == "corrupt_duplicate_peer" {
                                    first_file
                                } else {
                                    file
                                };
                                assert_eq!(
                                    db.execute(change, [&changed_file.file_version_id]).unwrap(),
                                    1
                                );
                            }
                        }
                        let (state, custody, document) = match case {
                            "verified" | "verified_duplicate" | "source_loss" => {
                                ("saved", json!({ "status": "verified" }), json!(file))
                            }
                            "pending" => {
                                ("save_pending", json!({ "status": "pending" }), Value::Null)
                            }
                            "missing_bytes"
                            | "missing_duplicate_bytes"
                            | "truncated_bytes"
                            | "changed_bytes" => {
                                let reason = match case {
                                    "missing_bytes" | "missing_duplicate_bytes" => "missing_bytes",
                                    "truncated_bytes" => "length_mismatch",
                                    _ => "digest_mismatch",
                                };
                                let mut recorded_file = file.clone();
                                recorded_file.duplicate_of = None;
                                (
                                    "file_unavailable",
                                    json!({ "status": "unavailable", "reason": reason, "recordedFile": recorded_file }),
                                    Value::Null,
                                )
                            }
                            _ => (
                                "file_unconfirmed",
                                json!({ "status": "unconfirmed" }),
                                Value::Null,
                            ),
                        };
                        let payload = json!({
                            "active": {
                                "vacancy": vacancy, "assessment": fixture.request.assessment_id,
                                "selection": fixture.request.selection, "original": if case == "pending" { &pending } else { original },
                            },
                            "otherGoal": fixture.other_goal,
                            "authority": if matches!(case, "source_loss" | "missing_store") { "held" } else { "editable" },
                            "state": state, "custody": custody, "document": document,
                        });
                        let result = subprocess(cold.path(), &payload).output().unwrap();
                        assert!(result.status.success(), "{panta} {case}: {:?}", result);
                        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
                        println!(
                            "{} {case}: exact active and History passed",
                            if panta { "Panta" } else { "Campaign" }
                        );
                    }
                }
            }
        }
    }
}
