use super::application_ways::{Gmail, Listed};
use super::delivery::{Account, Envelope, Lookup, MailResult};
use super::*;
mod application_ways;
mod captured_packet_attachments;
mod contact_details_requests;
mod employer_replies;
mod employer_reply_journey;
mod excluded_employers;
#[cfg(target_os = "linux")]
mod expiring_batch_transport;
#[path = "network_mail_journey.rs"]
mod network_mail_journey;
mod saved_answers;
mod saved_manual_listings;
mod stopped_history;
use crate::{
    application_packet::PacketReviews,
    goal_store::GoalStore,
    goals::CreateGoalInput,
    lock_release::wait_for_lock_release,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, ProfileFact, normalize},
    vacancies::{Lead, SavedVacancy, Source},
    vacancy_store::VacancyStore,
};
#[cfg(target_os = "linux")]
pub(crate) use employer_reply_journey::{
    expected_campaign_responses, record_original_campaign_responses,
};
pub(crate) use network_mail_journey::submit_mail as network_mail_attempt;
pub(crate) use network_mail_journey::{saved_mail_applications, submit_observed_mail};
pub(crate) use saved_answers::save_elsewhere;
use serde_json::value::to_raw_value;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicUsize, Ordering},
};
pub(crate) use stopped_history::leave_a_stopped_save;
pub(crate) use stopped_history::{before_submission, provider_reached};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const FIRST: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const SECOND: &str = "8be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";

/// A finished turn has dropped its lease, so the next one can take it.
fn wait_for_turn_release(root: &Path, goal: &str) {
    let lease = root.join(format!("goal-agent-turn-{goal}.lock"));
    // The goal's first turn creates it.
    if lease.exists() {
        wait_for_lock_release(&lease);
    }
}

struct Fixture(tempfile::TempDir);
impl Fixture {
    fn new() -> Self {
        Self::with_root(tempfile::tempdir().unwrap())
    }
    fn with_root(root: tempfile::TempDir) -> Self {
        let fixture = Self(root);
        for id in [FIRST, SECOND] {
            GoalStore::new(fixture.root())
                .create_goal(CreateGoalInput {
                    id: id.into(),
                    title: "Synthetic coastal goal".into(),
                    aim: None,
                })
                .unwrap();
        }
        fixture
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn session(&self, goal: &str) -> Session {
        Store::new(self.root()).read(goal).unwrap()
    }
    fn update(&self, goal: &str, action: UpdateAction) -> Session {
        update(
            self.root(),
            &FakeMail::default(),
            UpdateInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: self.session(goal).revision,
                action,
            },
        )
        .unwrap()
    }
    fn vacancy(&self, goal: &str, posting: &str) -> SavedVacancy {
        self.vacancy_with_sources(goal, posting, Vec::new())
    }
    fn vacancy_with_sources(
        &self,
        goal: &str,
        posting: &str,
        sources: Vec<Source>,
    ) -> SavedVacancy {
        let lead = Lead {
            listing_id: posting.into(),
            title: "Coastal research assistant".into(),
            employer: Some("Example laboratory".into()),
            location_class: "physical_ch".into(),
            location_text: None,
            employment_type: None,
            job_url: None,
            job_open_key: None,
            active_in_index: Some(true),
            sources,
            matched_location: None,
            countries: Vec::new(),
        };
        VacancyStore::new(self.root())
            .observe(goal, &lead, OffsetDateTime::now_utc(), true)
            .unwrap()
            .unwrap()
    }
    fn fact(&self, previous: Option<&ProfileFact>, contribution: &str) -> ProfileFact {
        let request = normalize(ConfirmationInput {
            request_id: new_id(),
            fact_id: previous.map(|fact| fact.id.clone()),
            expected_revision: previous.map(|fact| fact.revision.clone()),
            kind: "project".into(),
            contribution: contribution.into(),
            source: "Synthetic research record".into(),
        })
        .unwrap();
        match ProfileFactStore::new(self.root()).confirm(request).unwrap() {
            ConfirmationResult::Committed { current_fact, .. } => current_fact,
            _ => panic!("expected a persisted fact"),
        }
    }
    fn review(&self, goal: &str, posting: &str) -> Application {
        self.review_with(
            goal,
            posting,
            &FakeMail::default(),
            "synthetic-account",
            "original-generation",
        )
    }
    fn review_with(
        &self,
        goal: &str,
        posting: &str,
        mail: &impl Mail,
        account_id: &str,
        account_generation: &str,
    ) -> Application {
        let vacancy = self.vacancy(goal, posting);
        let session = self.update(
            goal,
            UpdateAction::PrepareMaterials {
                vacancy_id: vacancy.vacancy_id.clone(),
            },
        );
        let mut draft = session.packet.unwrap().draft.unwrap();
        draft.name = "Synthetic Applicant".into();
        draft.contact = "candidate@example.invalid".into();
        draft.narrative = "I would like to contribute to the research work.".into();
        draft.narrative_approved = true;
        let packets = PacketReviews::default();
        let operation = packets
            .preview(self.root(), draft)
            .unwrap()
            .operation
            .unwrap();
        packets.save(self.root(), operation.clone()).unwrap();
        self.update(
            goal,
            UpdateAction::UseReviewedPacket {
                vacancy_id: vacancy.vacancy_id,
                packet_operation_id: operation.operation_id,
            },
        );
        let mut session = update(
            self.root(),
            mail,
            UpdateInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: self.session(goal).revision,
                action: UpdateAction::ReviewApplication {
                    account_id: account_id.into(),
                    account_generation: account_generation.into(),
                    recipient: "hiring@example.invalid".into(),
                    subject: "Research application".into(),
                    body: "Please find my materials attached.".into(),
                    campaign_packet: None,
                    panta_packet: None,
                },
            },
        )
        .unwrap();
        session.applications.pop().unwrap()
    }
    fn approve(&self, goal: &str, app: Application) -> SendInput {
        let session = self.update(
            goal,
            UpdateAction::ApproveApplication {
                application_id: app.id.clone(),
                review_digest: app.review_digest,
            },
        );
        let approved = session.applications.last().unwrap();
        SendInput {
            goal_id: goal.into(),
            request_id: new_id(),
            expected_revision: session.revision,
            application_id: app.id,
            mandate_id: approved.mandate_id.clone().unwrap(),
        }
    }
}

#[derive(Default)]
struct FakeMail {
    accounts: AtomicUsize,
    sends: AtomicUsize,
    response: Mutex<Option<MailResult>>,
    checked: Mutex<Option<MailResult>>,
    envelopes: Mutex<Vec<Envelope>>,
    /// Another process starts to save this profile as Gmail answers.
    saved_elsewhere_at_answer: Option<std::path::PathBuf>,
}
impl Mail for FakeMail {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.accounts.fetch_add(1, Ordering::SeqCst);
        if id != "synthetic-account" || generation != "original-generation" {
            return Err(AgentError::new("account_unavailable"));
        }
        Ok(Account {
            id: id.into(),
            label: "Sender example".into(),
            generation: "original-generation".into(),
            sender_key: "synthetic-sender".into(),
        })
    }
    async fn send(&self, message: Envelope) -> MailResult {
        assert_eq!(message.account.id, "synthetic-account");
        assert_eq!(
            message.message_id,
            format!("<{}@application.kareero.local>", message.attempt_id)
        );
        assert_eq!(message.recipient, "hiring@example.invalid");
        assert_eq!(message.subject, "Research application");
        assert_eq!(message.body, "Please find my materials attached.");
        assert_eq!(
            message
                .attachments
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>(),
            ["CV.docx", "Cover letter.docx"]
        );
        assert!(
            message
                .attachments
                .iter()
                .all(|file| file.bytes.starts_with(b"PK"))
        );
        self.envelopes.lock().unwrap().push(message);
        self.sends.fetch_add(1, Ordering::SeqCst);
        if let Some(root) = &self.saved_elsewhere_at_answer {
            save_elsewhere(root);
        }
        self.response
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| MailResult::Sent("synthetic-provider-receipt".into()))
    }
    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        assert_eq!(lookup.account.id, "synthetic-account");
        assert_eq!(
            lookup.message_id,
            self.envelopes.lock().unwrap()[0].message_id
        );
        assert_eq!(
            lookup.attempt_id,
            self.envelopes.lock().unwrap()[0].attempt_id
        );
        self.checked
            .lock()
            .unwrap()
            .take()
            .unwrap_or(MailResult::Uncertain)
    }
}

#[test]
fn one_goal_reopens_and_stale_or_conflicting_input_cannot_replace_it() {
    let f = Fixture::new();
    let mail = FakeMail::default();
    let mut request = UpdateInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: 0,
        action: UpdateAction::SaveContext {
            note: "Check the coastal listing.".into(),
        },
    };
    assert_eq!(
        update(
            f.root(),
            &mail,
            serde_json::from_value(serde_json::to_value(&request).unwrap()).unwrap()
        )
        .unwrap()
        .revision,
        1
    );
    assert_eq!(
        update(
            f.root(),
            &mail,
            serde_json::from_value(serde_json::to_value(&request).unwrap()).unwrap()
        )
        .unwrap()
        .revision,
        1
    );
    request.action = UpdateAction::SaveContext {
        note: "Do not save this.".into(),
    };
    assert_eq!(
        update(
            f.root(),
            &mail,
            serde_json::from_value(serde_json::to_value(&request).unwrap()).unwrap()
        )
        .unwrap_err()
        .code,
        "request_conflict"
    );
    request.request_id = new_id();
    assert_eq!(
        update(f.root(), &mail, request).unwrap_err(),
        AgentError::stale(1)
    );
    assert_eq!(f.session(FIRST).context.note, "Check the coastal listing.");
    assert_eq!(f.session(SECOND).revision, 0);
}

#[test]
fn packet_fact_revision_is_rechecked_before_mail_claim() {
    let f = Fixture::new();
    let fact = f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let send = f.approve(FIRST, app);
    let mail = FakeMail::default();
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
    f.fact(
        Some(&fact),
        "Mapped coastal plants and checked the observations twice.",
    );
    let err = tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        &mail,
        send,
    ))
    .unwrap_err();
    assert_eq!(err.code, "stale_fact");
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
}

#[test]
fn search_misses_and_material_preparation_preserve_the_selected_reviewed_packet() {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let vacancy = app.review.vacancy_id.clone();
    let selected = f.update(
        FIRST,
        UpdateAction::SearchSavedVacancies {
            terms: "volcanology".into(),
        },
    );
    assert!(selected.vacancies.is_empty());
    assert_eq!(
        selected.context.selected_vacancy.as_ref().unwrap().id,
        vacancy
    );
    assert_eq!(
        selected.packet.unwrap().operation_id.as_deref(),
        Some(app.review.packet_operation_id.as_str())
    );
    let prepared = f.update(
        FIRST,
        UpdateAction::PrepareMaterials {
            vacancy_id: vacancy,
        },
    );
    let packet = prepared.packet.unwrap();
    assert_eq!(
        packet.operation_id.as_deref(),
        Some(app.review.packet_operation_id.as_str())
    );
    assert!(packet.draft.is_none());
}

#[test]
fn lost_response_remains_uncertain_and_replay_or_another_goal_cannot_send() {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let id = app.id.clone();
    let send = f.approve(FIRST, app);
    let saved = serde_json::to_value(&send).unwrap();
    let mail = FakeMail::default();
    *mail.response.lock().unwrap() = Some(MailResult::Uncertain);
    tauri::async_runtime::block_on(async {
        let first = delivery::send(f.root(), &LiveOperations::default(), &mail, send)
            .await
            .unwrap();
        assert_eq!(first.applications[0].status, DeliveryStatus::Uncertain);
        let replay = delivery::send(
            f.root(),
            &LiveOperations::default(),
            &mail,
            serde_json::from_value(saved).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(replay.revision, first.revision);
        let other = f.review(SECOND, "example/coast");
        let retry = f.approve(SECOND, other);
        assert_eq!(
            delivery::send(f.root(), &LiveOperations::default(), &mail, retry)
                .await
                .unwrap_err()
                .code,
            "duplicate_application"
        );
        let read = |revision| ReconcileInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: revision,
            application_id: id.clone(),
        };
        let still_uncertain = delivery::reconcile(
            f.root(),
            &LiveOperations::default(),
            &mail,
            read(first.revision),
        )
        .await
        .unwrap();
        assert_eq!(
            still_uncertain.applications[0].status,
            DeliveryStatus::Uncertain
        );
        *mail.checked.lock().unwrap() = Some(MailResult::Sent("resolved-synthetic-receipt".into()));
        let confirmed = delivery::reconcile(
            f.root(),
            &LiveOperations::default(),
            &mail,
            read(still_uncertain.revision),
        )
        .await
        .unwrap();
        assert_eq!(confirmed.applications[0].status, DeliveryStatus::Sent);
        let follow = f.update(
            FIRST,
            UpdateAction::SaveFollowup {
                application_id: id,
                note: "Synthetic reply recorded.".into(),
                reminder_on: Some("2026-12-10".into()),
            },
        );
        assert_eq!(
            follow.applications[0].followup.as_ref().unwrap().note,
            "Synthetic reply recorded."
        );
        assert_eq!(
            f.session(FIRST).applications[0]
                .receipt
                .as_ref()
                .unwrap()
                .provider_ref,
            "resolved-synthetic-receipt"
        );
    });
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn combined_mandate_records_the_list_and_stops_before_the_next_uncertain_item() {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let reviews = [
        f.review(FIRST, "example/coast"),
        f.review(FIRST, "example/river"),
    ];
    let mail = FakeMail::default();
    *mail.response.lock().unwrap() = Some(MailResult::Uncertain);
    let input = BatchInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: f.session(FIRST).revision,
        applications: reviews
            .into_iter()
            .map(|app| BatchItem {
                application_id: app.id,
                review_digest: app.review_digest,
            })
            .collect(),
        expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(2))
            .format(&Rfc3339)
            .unwrap(),
    };
    let saved = serde_json::to_value(&input).unwrap();
    tauri::async_runtime::block_on(async {
        let session = delivery::batch(f.root(), &LiveOperations::default(), &mail, input)
            .await
            .unwrap();
        assert_eq!(session.batches[0].status, BatchStatus::Uncertain);
        assert_eq!(session.applications[0].status, DeliveryStatus::Uncertain);
        assert_eq!(session.applications[1].status, DeliveryStatus::Revoked);
        assert_eq!(
            delivery::batch(
                f.root(),
                &LiveOperations::default(),
                &mail,
                serde_json::from_value(saved).unwrap()
            )
            .await
            .unwrap()
            .revision,
            session.revision
        );
    });
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn a_list_which_handed_one_application_over_never_answers_with_a_refusal() {
    // Another operation holds one item of the list.
    for (held, code, sends) in [
        (0, "operation_in_progress", 0),
        (1, "write_outcome_unknown", 1),
    ] {
        let f = Fixture::new();
        f.fact(
            None,
            "Mapped coastal plants and documented the observations.",
        );
        let reviews = [
            f.review(FIRST, "example/coast"),
            f.review(FIRST, "example/river"),
        ];
        let mail = FakeMail::default();
        let input = BatchInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: f.session(FIRST).revision,
            applications: reviews
                .iter()
                .map(|app| BatchItem {
                    application_id: app.id.clone(),
                    review_digest: app.review_digest.clone(),
                })
                .collect(),
            expires_at: (OffsetDateTime::now_utc() + time::Duration::minutes(2))
                .format(&Rfc3339)
                .unwrap(),
        };
        let live = LiveOperations::default();
        let _other = live.claim(&reviews[held].id).unwrap();
        let error = tauri::async_runtime::block_on(delivery::batch(f.root(), &live, &mail, input))
            .unwrap_err();
        assert_eq!(error.code, code, "item {held}");
        assert_eq!(mail.sends.load(Ordering::SeqCst), sends, "item {held}");
    }
}

struct FakeModel {
    replies: Mutex<VecDeque<std::result::Result<ModelReply, ModelFailure>>>,
    calls: Mutex<Vec<ModelRequest>>,
}
impl Model for FakeModel {
    fn check(&self, _: &str, id: &str, generation: &str) -> Result<()> {
        if (id, generation) == ("synthetic-model", "original-generation") {
            Ok(())
        } else {
            Err(AgentError::new("model_changed"))
        }
    }
    async fn complete(
        &self,
        request: ModelRequest,
    ) -> std::result::Result<ModelReply, ModelFailure> {
        self.calls.lock().unwrap().push(request);
        self.replies.lock().unwrap().pop_front().unwrap()
    }
}

fn local_turn_response(contents: &[(&str, &str)]) -> (Session, Vec<serde_json::Value>) {
    let f = Fixture::new();
    f.vacancy(FIRST, "example/coast");
    local_turn_response_in(&f, contents, None)
}

fn local_turn_response_in(
    f: &Fixture,
    contents: &[(&str, &str)],
    saved_vacancy_search: Option<SavedVacancySearch>,
) -> (Session, Vec<serde_json::Value>) {
    use crate::model_proposal_tests::{metadata, serve};
    use serde_json::json;

    let mut replies = metadata("selected");
    for (finish, content) in contents {
        replies.extend(metadata("selected"));
        replies.push((
            "/v1/chat/completions?autoload=false",
            json!({"model":"selected","choices":[{"finish_reason":finish,
                "message":{"role":"assistant","content":content}}]}),
        ));
    }
    let (port, server) = serve(replies);
    let session = tauri::async_runtime::block_on(async {
        let model = ModelServer::new(port).unwrap().inspect().await.unwrap();
        let model_id = model.identity.clone();
        model_proposals::store_choice(f.root(), FIRST, model).unwrap();
        let (_, generation) = model_proposals::preference_selection(f.root(), FIRST)
            .unwrap()
            .unwrap();
        wait_for_turn_release(f.root(), FIRST);
        turns::run(
            f.root(),
            &LiveOperations::default(),
            &LocalModelAdapter {
                root: f.root(),
                goal: FIRST,
            },
            RunTurnInput {
                goal_id: FIRST.into(),
                request_id: new_id(),
                expected_revision: f.session(FIRST).revision,
                model_id,
                connection_generation: generation,
                instruction: "Find the saved coastal vacancy.".into(),
                context_scope: ContextScope {
                    include_session_note: false,
                    include_selected_vacancy: false,
                },
                saved_vacancy_search,
            },
        )
        .await
        .unwrap()
    });
    assert_eq!(f.session(FIRST).turns[0].id, session.turns[0].id);
    (session, server.join().unwrap())
}

#[test]
fn reviewed_search_records_real_matches_before_reply_only_generation() {
    let f = Fixture::new();
    let expected = f.vacancy(FIRST, "example/coast");
    let unrelated = f.vacancy(SECOND, "example/other-goal");
    f.fact(
        None,
        "Private synthetic fact absent from the model request.",
    );
    let (session, wire) = local_turn_response_in(
        &f,
        &[(
            "stop",
            r#"{"reply":"One saved vacancy: Coastal research assistant."}"#,
        )],
        Some(SavedVacancySearch {
            terms: "coastal".into(),
        }),
    );
    let turn = &session.turns[0];
    assert_eq!(turn.status, TurnStatus::Complete);
    assert_eq!((turn.model_calls, turn.tool_calls), (1, 1));
    assert_eq!(session.vacancies.len(), 1);
    assert_eq!(session.vacancies[0].id, expected.vacancy_id);
    assert_eq!(f.session(SECOND).revision, 0);
    assert_eq!(turn.entries[1].kind, "tool_result");
    assert_eq!(turn.entries[2].kind, "reply");
    let result = turn.entries[1].result.as_ref().unwrap();
    assert_eq!(result["terms"], "coastal");
    assert_eq!(result["matchCount"], 1);
    assert_eq!(result["matchesMayBeLimited"], false);
    assert_eq!(result["vacancies"][0]["id"], expected.vacancy_id);
    assert_eq!(wire.len(), 1);
    assert_eq!(
        wire[0]["response_format"]["json_schema"]["name"],
        "goal_agent_final_reply"
    );
    let question = format!("\n{}", crate::model_transport::AGENT_FINAL_QUESTION);
    let data = wire[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .strip_suffix(&question)
        .unwrap();
    let data: serde_json::Value = serde_json::from_str(data).unwrap();
    assert_eq!(&data["results"][0], result);
    assert!(data.get("context").is_none());
    assert!(!data.to_string().contains(&unrelated.vacancy_id));
    assert!(!data.to_string().contains("Private synthetic fact"));
    assert_eq!(
        f.session(FIRST).turns[0].entries[1].result.as_ref(),
        Some(result)
    );
}

#[test]
fn reviewed_search_keeps_an_empty_result_even_when_model_output_is_refused() {
    let f = Fixture::new();
    f.vacancy(FIRST, "example/coast");
    let (session, _) = local_turn_response_in(
        &f,
        &[("stop", r#"{"reply":"I found 1000 vacancies.","tools":[]}"#)],
        Some(SavedVacancySearch {
            terms: "no match".into(),
        }),
    );
    let turn = &session.turns[0];
    assert_eq!(turn.status, TurnStatus::ModelOutputInvalid);
    assert_eq!((turn.model_calls, turn.tool_calls), (1, 1));
    assert_eq!(turn.entries[1].result.as_ref().unwrap()["matchCount"], 0);
    assert!(session.vacancies.is_empty());
    assert!(turn.entries.iter().all(|entry| entry.kind != "reply"));
}

#[test]
fn refused_reviewed_search_persists_without_a_model_call_or_replay() {
    let f = Fixture::new();
    let vacant_store = f.root().join("goal-vacancies.sqlite3");
    std::fs::write(&vacant_store, b"invalid synthetic vacancy database").unwrap();
    let input = serde_json::json!({
        "goalId": FIRST, "requestId": new_id(), "expectedRevision": 0,
        "modelId": "synthetic-model", "connectionGeneration": "original-generation",
        "instruction": "Find saved vacancies.",
        "contextScope": {"includeSessionNote":false,"includeSelectedVacancy":false},
        "savedVacancySearch": {"terms":"coastal"},
    });
    let model = FakeModel {
        replies: Mutex::default(),
        calls: Mutex::default(),
    };
    let live = LiveOperations::default();
    tauri::async_runtime::block_on(async {
        let run = |value| {
            turns::run(
                f.root(),
                &live,
                &model,
                serde_json::from_value(value).unwrap(),
            )
        };
        let failed = run(input.clone()).await.unwrap();
        let turn = &failed.turns[0];
        assert_eq!(turn.status, TurnStatus::ToolUnavailable);
        assert_eq!((turn.model_calls, turn.tool_calls), (0, 1));
        assert_eq!(turn.entries[1].kind, "tool_refused");
        std::fs::remove_file(vacant_store).unwrap();
        f.vacancy(FIRST, "example/coast");
        let replay = run(input.clone()).await.unwrap();
        assert_eq!(replay.revision, failed.revision);
        assert!(replay.vacancies.is_empty());
        let mut changed = input;
        changed["savedVacancySearch"]["terms"] = serde_json::json!("");
        assert_eq!(run(changed).await.unwrap_err().code, "request_conflict");
    });
    assert!(model.calls.lock().unwrap().is_empty());
}

#[test]
fn reviewed_search_resume_uses_the_recorded_result_after_the_source_changes() {
    let f = Fixture::new();
    let vacancy = f.vacancy(FIRST, "example/coast");
    let input = RunTurnInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: 0,
        model_id: "synthetic-model".into(),
        connection_generation: "original-generation".into(),
        instruction: "Show the saved coastal vacancy.".into(),
        context_scope: ContextScope {
            include_session_note: false,
            include_selected_vacancy: false,
        },
        saved_vacancy_search: Some(SavedVacancySearch {
            terms: "coastal".into(),
        }),
    };
    let model = FakeModel {
        replies: Mutex::new(VecDeque::from([
            Err(ModelFailure::Disconnected),
            Ok(ModelReply {
                reply: "One saved vacancy: Coastal research assistant.".into(),
                tools: Vec::new(),
            }),
        ])),
        calls: Mutex::default(),
    };
    let live = LiveOperations::default();
    tauri::async_runtime::block_on(async {
        let session = turns::run(f.root(), &live, &model, input).await.unwrap();
        let turn = &session.turns[0];
        assert_eq!(turn.status, TurnStatus::Disconnected);
        assert_eq!(turn.tool_calls, 1);
        assert_eq!(
            turn.entries[1].result.as_ref().unwrap()["vacancies"][0]["id"],
            vacancy.vacancy_id
        );
        std::fs::write(
            f.root().join("goal-vacancies.sqlite3"),
            b"invalid synthetic vacancy database",
        )
        .unwrap();
        wait_for_turn_release(f.root(), FIRST);
        let resumed = turns::control(
            f.root(),
            &live,
            &model,
            ControlTurnInput {
                goal_id: FIRST.into(),
                request_id: new_id(),
                expected_revision: session.revision,
                turn_id: turn.id.clone(),
                action: TurnAction::Resume,
            },
        )
        .await
        .unwrap();
        let resumed = &resumed.turns[0];
        assert_eq!(resumed.status, TurnStatus::Complete);
        assert_eq!((resumed.model_calls, resumed.tool_calls), (2, 1));
        assert_eq!(resumed.entries[1].result, turn.entries[1].result);
    });
    let calls = model.calls.lock().unwrap();
    assert!(
        calls
            .iter()
            .all(|call| call.reply_only && call.reviewed_search)
    );
    assert_eq!(calls[0].context, calls[1].context);
}

#[test]
fn local_turn_requires_the_structured_wire_contract_and_refuses_duplicate_tool_fields() {
    let (session, wire) = local_turn_response(&[
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"wrong","terms":"coastal"},{"kind":"search_saved_vacancies","terms":"coastal"},{"kind":"search_saved_vacancies","terms":"coastal"}]}"#,
        ),
        ("stop", r#"{"reply":"I found one saved vacancy."}"#),
    ]);
    let turn = &session.turns[0];
    assert_eq!(turn.status, TurnStatus::Complete);
    assert_eq!(turn.model_calls, 2);
    assert_eq!(turn.tool_calls, 2);
    assert_eq!(
        turn.entries
            .iter()
            .filter(|e| e.kind == "tool_result")
            .count(),
        1
    );
    assert_eq!(
        turn.entries
            .iter()
            .filter(|e| e.kind == "tool_refused")
            .count(),
        2
    );
    assert_eq!(wire[0]["response_format"]["type"], "json_schema");
    assert_eq!(
        wire[0]["response_format"]["json_schema"]["schema"]["additionalProperties"],
        false
    );
    let model_input = wire[1]["messages"][1]["content"].as_str().unwrap();
    assert!(model_input.contains("Coastal research assistant"));
    assert!(model_input.contains("\"matchCount\":1"));
    assert_eq!(
        wire[1]["response_format"]["json_schema"]["name"],
        "goal_agent_final_reply"
    );
    assert!(
        wire[1]["response_format"]["json_schema"]["schema"]["properties"]
            .get("tools")
            .is_none()
    );
}

#[test]
fn local_turn_persists_invalid_output_without_provider_text_or_a_tool() {
    for (finish, content) in [
        (
            "stop",
            r#"{"instruction":"SYNTHETIC_UNEXPECTED_OUTPUT","context":{}}"#,
        ),
        (
            "length",
            r#"{"reply":"SYNTHETIC_UNEXPECTED_OUTPUT","tools":[]}"#,
        ),
    ] {
        let (session, _) = local_turn_response(&[(finish, content)]);
        let turn = &session.turns[0];
        assert_eq!(
            serde_json::to_value(turn.status).unwrap(),
            "model_output_invalid"
        );
        assert_eq!((turn.model_calls, turn.tool_calls), (1, 0));
        assert!(
            !serde_json::to_string(turn)
                .unwrap()
                .contains("SYNTHETIC_UNEXPECTED_OUTPUT")
        );
    }
}

#[test]
fn final_local_reply_cannot_run_a_tool_or_replace_the_observed_result() {
    let (session, _) = local_turn_response(&[
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"coastal"},{"kind":"search_saved_vacancies","terms":"coastal"}]}"#,
        ),
        (
            "stop",
            r#"{"reply":"I found one saved vacancy.","tools":[{"kind":"search_saved_vacancies","terms":"different"}]}"#,
        ),
    ]);
    let turn = &session.turns[0];
    assert_eq!(turn.status, TurnStatus::ModelOutputInvalid);
    assert_eq!((turn.model_calls, turn.tool_calls), (2, 1));
    assert_eq!(session.vacancies.len(), 1);
    assert!(turn.entries.iter().any(|entry| entry.kind == "tool_result"));
}

#[test]
fn a_model_cannot_supply_a_persons_confirmed_transcription() {
    let f = Fixture::new();
    let source = Source {
        posting_id: Some("fixture-posting".into()),
        source_id: Some("fixture-source".into()),
        source_name: Some("Example laboratory".into()),
        source_kind: None,
        source_url: Some("https://example.invalid/research".into()),
        open_key: None,
        link_status: "https".into(),
        availability: "unknown".into(),
        freshness: None,
        observed_open_at: None,
        verified_open_at: None,
        last_seen_at: None,
        published_at: None,
        active: None,
        source_enabled: None,
    };
    let vacancy = f.vacancy_with_sources(FIRST, "example/coast", vec![source]);
    let mut session = f.session(FIRST);
    let forged = serde_json::json!({"kind":"assess_vacancy","vacancyId":vacancy.vacancy_id,
        "criteria":{"placement":{"wanted":"internship","evidence":{"kind":"quote",
            "quote":"The employer offers a paid summer internship", "value":"internship"}}}});
    let claimed = serde_json::from_value(forged)
        .ok()
        .and_then(|proposal| tools::run_proposal(f.root(), &mut session, proposal).ok());
    assert!(
        claimed.is_none(),
        "model's unsupported evidence was classified: {claimed:?}"
    );
    assert!(session.assessment.is_none());

    let legitimate = serde_json::from_value(
        serde_json::json!({"kind":"assess_vacancy","vacancyId":vacancy.vacancy_id}),
    )
    .unwrap();
    tools::run_proposal(f.root(), &mut session, legitimate).unwrap();
    let assessment = session.assessment.unwrap();
    assert!(assessment.needs_review);
    assert!(assessment.findings.is_empty());
}

#[test]
fn model_prose_cannot_change_observed_vacancy_results() {
    let invented = "There are 1000 saved vacancies.";
    let response = serde_json::json!({"reply":invented,"tools":[{"kind":"search_saved_vacancies","terms":"coastal"}]}).to_string();
    let (session, _) = local_turn_response(&[
        ("stop", &response),
        ("stop", r#"{"reply":"The search is complete.","tools":[]}"#),
    ]);
    let turn = &session.turns[0];
    assert_eq!(session.vacancies.len(), 1);
    let reply = turn.entries.iter().find(|e| e.text == invented).unwrap();
    assert_eq!(reply.kind, "reply");
    assert!(reply.result.is_none());
    let result = turn
        .entries
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap()
        .result
        .as_ref()
        .unwrap();
    assert_eq!(result["vacancies"].as_array().unwrap().len(), 1);
    assert_eq!(
        result["vacancies"][0]["title"],
        "Coastal research assistant"
    );
    assert!(session.applications.is_empty());
}

#[test]
fn the_last_model_round_is_reserved_for_a_reply() {
    let (session, wire) = local_turn_response(&[
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"coastal"}]}"#,
        ),
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"research"}]}"#,
        ),
        (
            "stop",
            r#"{"reply":"","tools":[{"kind":"search_saved_vacancies","terms":"assistant"}]}"#,
        ),
        ("stop", r#"{"reply":"I found one saved vacancy."}"#),
    ]);
    let turn = &session.turns[0];
    assert_eq!(turn.status, TurnStatus::Complete);
    assert_eq!((turn.model_calls, turn.tool_calls), (4, 3));
    assert!(
        wire[..3]
            .iter()
            .all(|request| request["response_format"]["json_schema"]["name"] == "goal_agent_reply")
    );
    assert_eq!(
        wire[3]["response_format"]["json_schema"]["name"],
        "goal_agent_final_reply"
    );
    assert_eq!(
        turn.entries.last().unwrap().text,
        "I found one saved vacancy."
    );
}

#[test]
fn a_turn_reports_allowed_and_refused_tools_and_resumes_after_disconnect() {
    let f = Fixture::new();
    f.vacancy(FIRST, "example/coast");
    let model = FakeModel {
        replies: Mutex::new(VecDeque::from([
            Ok(ModelReply {
                reply: "I will look in the saved vacancies.".into(),
                tools: vec![
                    to_raw_value(&serde_json::json!({"kind":"search_saved_vacancies","terms":"coastal"})).unwrap(),
                    to_raw_value(&serde_json::json!({"kind":"send_mail","recipient":"somebody@example.invalid"})).unwrap(),
                ],
            }),
            Err(ModelFailure::Disconnected),
            Ok(ModelReply {
                reply: "Check the same result.".into(),
                tools: vec![
                    to_raw_value(&serde_json::json!({"kind":"search_saved_vacancies","terms":"coastal"})).unwrap(),
                ],
            }),
            Ok(ModelReply {
                reply: "I found one saved vacancy.".into(),
                tools: Vec::new(),
            }),
        ])),
        calls: Mutex::new(Vec::new()),
    };
    let request = RunTurnInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: 0,
        model_id: "synthetic-model".into(),
        connection_generation: "original-generation".into(),
        instruction: "Find the saved research role.".into(),
        context_scope: ContextScope {
            include_session_note: false,
            include_selected_vacancy: false,
        },
        saved_vacancy_search: None,
    };
    tauri::async_runtime::block_on(async {
        let started = turns::run(f.root(), &LiveOperations::default(), &model, request)
            .await
            .unwrap();
        let turn = &started.turns[0];
        assert_eq!(turn.status, TurnStatus::Disconnected);
        assert_eq!((turn.model_calls, turn.tool_calls), (2, 2));
        assert_eq!(started.vacancies.len(), 1);
        let input = ControlTurnInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: f.session(FIRST).revision,
            turn_id: turn.id.clone(),
            action: TurnAction::Resume,
        };
        wait_for_turn_release(f.root(), FIRST);
        let resumed = turns::control(f.root(), &LiveOperations::default(), &model, input)
            .await
            .unwrap();
        assert_eq!(resumed.turns[0].status, TurnStatus::Complete);
        assert_eq!(
            (resumed.turns[0].model_calls, resumed.turns[0].tool_calls),
            (4, 2)
        );
    });
    let calls = model.calls.lock().unwrap();
    assert!(calls[1].context.contains("Coastal research assistant"));
    assert!(calls[1].context.contains("tool_not_allowed"));
    assert!(!calls[1].context.contains("somebody@example.invalid"));
    assert_eq!(calls[2].max_output_tokens, 1024);
    assert!(calls[3].reply_only);
    assert!(calls[3].context.contains("Coastal research assistant"));
    assert!(f.session(SECOND).turns.is_empty());
}

#[test]
fn repeated_tools_reuse_saved_work_and_offer_no_more_tool_admission() {
    let f = Fixture::new();
    let make = |generation: &str| RunTurnInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: 0,
        model_id: "synthetic-model".into(),
        connection_generation: generation.into(),
        instruction: "Check the saved vacancies.".into(),
        context_scope: ContextScope {
            include_session_note: true,
            include_selected_vacancy: false,
        },
        saved_vacancy_search: None,
    };
    let model = FakeModel {
        replies: Mutex::new(
            (0..3)
                .map(|_| {
                    Ok(ModelReply {
                        reply: "One more local check.".into(),
                        tools: vec![
                            to_raw_value(&serde_json::json!({"kind":"search_saved_vacancies","terms":"coastal"})).unwrap(),
                        ],
                    })
                })
                .collect(),
        ),
        calls: Mutex::new(Vec::new()),
    };
    tauri::async_runtime::block_on(async {
        assert_eq!(
            turns::run(
                f.root(),
                &LiveOperations::default(),
                &model,
                make("changed-generation")
            )
            .await
            .unwrap_err()
            .code,
            "model_changed"
        );
        assert_eq!(f.session(FIRST).revision, 0);
        let session = turns::run(
            f.root(),
            &LiveOperations::default(),
            &model,
            make("original-generation"),
        )
        .await
        .unwrap();
        let turn = &session.turns[0];
        assert_eq!(turn.status, TurnStatus::ModelOutputInvalid);
        assert_eq!((turn.model_calls, turn.tool_calls), (3, 1));
        assert_eq!(turn.completed_tools.len(), 1);
        assert_eq!(
            turn.entries
                .iter()
                .filter(|e| e.kind == "tool_result")
                .count(),
            1
        );
        assert_eq!(
            turn.entries
                .iter()
                .filter(|e| e
                    .result
                    .as_ref()
                    .is_some_and(|v| v["code"] == "tool_already_completed"))
                .count(),
            1
        );
        let render = snapshot(f.session(FIRST), f.root(), &LiveOperations::default());
        assert!(
            serde_json::to_value(render).unwrap()["turns"][0]
                .get("completedTools")
                .is_none()
        );
        let resume = ControlTurnInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: session.revision,
            turn_id: turn.id.clone(),
            action: TurnAction::Resume,
        };
        wait_for_turn_release(f.root(), FIRST);
        assert_eq!(
            turns::control(f.root(), &LiveOperations::default(), &model, resume)
                .await
                .unwrap_err()
                .code,
            "turn_not_resumable"
        );
    });
    let calls = model.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(calls[2].reply_only);
}

#[test]
fn independent_native_owners_cannot_hold_the_same_goal_turn_lease() {
    let f = Fixture::new();
    let store = Store::new(f.root());
    assert!(store.turn_lease(FIRST, false).unwrap().is_none());
    let lease = store.turn_lease(FIRST, true).unwrap().unwrap();
    assert!(matches!(
        Store::new(f.root()).turn_lease(FIRST, true),
        Err(error) if error.code == "turn_in_progress"
    ));
    assert!(
        Store::new(f.root())
            .turn_lease(SECOND, true)
            .unwrap()
            .is_some()
    );
    drop(lease);
    wait_for_turn_release(f.root(), FIRST);
    assert!(
        Store::new(f.root())
            .turn_lease(FIRST, false)
            .unwrap()
            .is_some()
    );
}

#[test]
fn rejection_before_submission_requires_a_fresh_review_and_mandate() {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let send = f.approve(FIRST, app);
    let mail = FakeMail::default();
    *mail.response.lock().unwrap() = Some(MailResult::NotSent);
    tauri::async_runtime::block_on(async {
        let incoming = serde_json::to_value(&send).unwrap();
        let session = delivery::send(f.root(), &LiveOperations::default(), &mail, send)
            .await
            .unwrap();
        assert_eq!(session.applications[0].status, DeliveryStatus::NotSent);
        let mut retry: SendInput = serde_json::from_value(incoming).unwrap();
        retry.request_id = new_id();
        retry.expected_revision = session.revision;
        assert_eq!(
            delivery::send(f.root(), &LiveOperations::default(), &mail, retry)
                .await
                .unwrap_err()
                .code,
            "mandate_unavailable"
        );
        let app = f.review(SECOND, "example/coast");
        let session = delivery::send(
            f.root(),
            &LiveOperations::default(),
            &mail,
            f.approve(SECOND, app),
        )
        .await
        .unwrap();
        assert_eq!(session.applications[0].status, DeliveryStatus::Sent);
    });
    assert_eq!(mail.sends.load(Ordering::SeqCst), 2);
}

struct InterruptedMail {
    admitted: AtomicUsize,
    fixture: FakeMail,
}
impl Mail for InterruptedMail {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.fixture.account(id, generation)
    }
    async fn send(&self, _: Envelope) -> MailResult {
        self.admitted.fetch_add(1, Ordering::SeqCst);
        std::future::pending().await
    }
    async fn reconcile(&self, _: Lookup) -> MailResult {
        MailResult::Uncertain
    }
}

#[test]
fn dropping_a_claimed_send_preserves_uncertainty_without_another_attempt() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let input = f.approve(FIRST, app);
    let replay = serde_json::to_value(&input).unwrap();
    let mail = InterruptedMail {
        admitted: AtomicUsize::new(0),
        fixture: FakeMail::default(),
    };
    let live = LiveOperations::default();
    tauri::async_runtime::block_on(async {
        let mut operation = Box::pin(delivery::send(f.root(), &live, &mail, input));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            operation.as_mut().poll(&mut context),
            Poll::Pending
        ));
        assert_eq!(mail.admitted.load(Ordering::SeqCst), 1);
        drop(operation);
        let persisted = f.session(FIRST);
        assert_eq!(persisted.applications[0].status, DeliveryStatus::Uncertain);
        assert_eq!(
            delivery::send(
                f.root(),
                &LiveOperations::default(),
                &mail,
                serde_json::from_value(replay).unwrap()
            )
            .await
            .unwrap()
            .revision,
            persisted.revision
        );
    });
    assert_eq!(mail.admitted.load(Ordering::SeqCst), 1);
}

struct PausedModel {
    calls: AtomicUsize,
    release: std::sync::atomic::AtomicBool,
}
impl Model for PausedModel {
    fn check(&self, _: &str, _: &str, _: &str) -> Result<()> {
        Ok(())
    }
    async fn complete(&self, _: ModelRequest) -> std::result::Result<ModelReply, ModelFailure> {
        use std::{future::poll_fn, task::Poll};
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            poll_fn(|_| {
                if self.release.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            })
            .await;
            return Ok(ModelReply {
                reply: "Late reply after stop".into(),
                tools: vec![
                    to_raw_value(
                        &serde_json::json!({"kind":"search_saved_vacancies","terms":"coastal"}),
                    )
                    .unwrap(),
                ],
            });
        }
        Ok(ModelReply {
            reply: "Explicitly resumed".into(),
            tools: Vec::new(),
        })
    }
}

#[test]
fn stop_discards_a_late_model_reply_and_resume_spends_the_remaining_budget() {
    use std::{
        future::Future,
        task::{Context, Poll, Waker},
    };
    let f = Fixture::new();
    f.vacancy(FIRST, "example/coast");
    let model = PausedModel {
        calls: AtomicUsize::new(0),
        release: false.into(),
    };
    let live = LiveOperations::default();
    let turn = new_id();
    let input = RunTurnInput {
        goal_id: FIRST.into(),
        request_id: turn.clone(),
        expected_revision: 0,
        model_id: "synthetic-model".into(),
        connection_generation: "generation".into(),
        instruction: "Check the saved listing.".into(),
        context_scope: ContextScope {
            include_session_note: false,
            include_selected_vacancy: false,
        },
        saved_vacancy_search: None,
    };
    tauri::async_runtime::block_on(async {
        let mut active = Box::pin(turns::run(f.root(), &live, &model, input));
        assert!(matches!(
            active
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));
        let request = |action| ControlTurnInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: f.session(FIRST).revision,
            turn_id: turn.clone(),
            action,
        };
        let stopped = turns::control(f.root(), &live, &model, request(TurnAction::Stop))
            .await
            .unwrap();
        assert_eq!(stopped.turns[0].status, TurnStatus::Stopped);
        model.release.store(true, Ordering::SeqCst);
        let late = active.await.unwrap();
        assert!(late.vacancies.is_empty());
        assert!(
            late.turns[0]
                .entries
                .iter()
                .all(|entry| entry.text != "Late reply after stop")
        );
        wait_for_turn_release(f.root(), FIRST);
        let resumed = turns::control(f.root(), &live, &model, request(TurnAction::Resume))
            .await
            .unwrap();
        assert_eq!(resumed.turns[0].id, turn);
        assert_eq!(resumed.turns[0].status, TurnStatus::Complete);
        assert_eq!(
            (resumed.turns[0].model_calls, resumed.turns[0].tool_calls),
            (2, 0)
        );
    });
}

#[test]
fn configured_choices_return_exact_generations_and_keep_vault_references_native() {
    use provider_connections::{
        config::{ProviderConnection, ProviderRoute, ProviderStore},
        gmail::GmailAccount,
        vault::SecretRef,
    };
    let f = Fixture::new();
    assert_eq!(
        serde_json::to_value(Connections::new(f.root(), FIRST).choices().unwrap()).unwrap(),
        serde_json::json!({"models":[],"accounts":[]})
    );
    let path = f.root().join(crate::provider_connection_commands::CATALOG);
    assert!(!path.exists());
    let mut store = ProviderStore::open(&path).unwrap();
    let model = ProviderConnection {
        id: uuid::Uuid::new_v4(),
        generation: uuid::Uuid::new_v4(),
        route: ProviderRoute::LocalServer {
            port: 8019,
            model: "fixture-model".into(),
        },
    };
    store.save(&model, None).unwrap();
    let copilot = ProviderConnection {
        id: uuid::Uuid::new_v4(),
        generation: uuid::Uuid::new_v4(),
        route: ProviderRoute::CopilotSubscription {
            executable: f.root().join("copilot.exe"),
            model: "synthetic-subscription-model".into(),
        },
    };
    store.save(&copilot, None).unwrap();
    let native_secret = SecretRef::fresh();
    let account = GmailAccount {
        id: uuid::Uuid::new_v4(),
        generation: uuid::Uuid::new_v4(),
        google_subject: "synthetic-owner".into(),
        label: "candidate@example.invalid".into(),
        client_id: "synthetic.apps.googleusercontent.com".into(),
        client_secret: None,
        refresh_token: native_secret.clone(),
    };
    store.save_gmail(&account, None).unwrap();
    let value = serde_json::to_value(Connections::new(f.root(), FIRST).choices().unwrap()).unwrap();
    let choice = |model: &ProviderConnection| {
        value["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == model.id.to_string())
    };
    let local = choice(&model).unwrap();
    assert_eq!(local["generation"], model.generation.to_string());
    assert_eq!(local["destination"], "127.0.0.1:8019");
    let subscription = ProviderStore::read_snapshot(&path)
        .unwrap()
        .into_iter()
        .find(|row| row.id == copilot.id)
        .unwrap();
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert!(provider_connections::copilot::platform_supported());
    if provider_connections::copilot::platform_supported() {
        let selected = choice(&copilot).unwrap();
        assert_eq!(subscription.state, "authorizationRequired");
        assert_eq!(selected["generation"], copilot.generation.to_string());
        assert_eq!(selected["destination"], "GitHub Copilot at github.com");
        assert_eq!(selected["local"], false);
    } else {
        assert_eq!(subscription.state, "unsupported");
        assert!(choice(&copilot).is_none());
    }
    assert_eq!(
        value["accounts"][0]["generation"],
        account.generation.to_string()
    );
    assert!(!value.to_string().contains(&native_secret.id()));
    assert!(!value.to_string().contains(&account.google_subject));
    assert!(!value.to_string().contains("copilot.exe"));

    drop(store);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE used_generations; PRAGMA user_version=1;")
        .unwrap();
    assert_eq!(ProviderStore::read_snapshot(&path).unwrap().len(), 3);
    assert_eq!(
        serde_json::to_value(Connections::new(f.root(), FIRST).choices().unwrap()).unwrap(),
        serde_json::json!({"models":[],"accounts":[]})
    );
}

struct DisconnectingLocalModel<'a>(LocalModelAdapter<'a>);
impl Model for DisconnectingLocalModel<'_> {
    fn check(&self, goal: &str, id: &str, generation: &str) -> Result<()> {
        self.0.check(goal, id, generation)
    }
    async fn complete(&self, _: ModelRequest) -> std::result::Result<ModelReply, ModelFailure> {
        Err(ModelFailure::Disconnected)
    }
}

#[test]
fn selecting_a_then_b_then_a_cannot_reactivate_an_old_start_or_resume_consent() {
    let f = Fixture::new();
    let model_a = LocalModel {
        port: 8019,
        name: "synthetic A".into(),
        identity: "a".repeat(64),
    };
    let model_b = LocalModel {
        port: 8020,
        name: "synthetic B".into(),
        identity: "b".repeat(64),
    };
    let preference = f.root().join(format!("model-choice-{FIRST}.json"));
    std::fs::write(
        &preference,
        serde_json::to_vec(&serde_json::json!({"version":1,"goalId":FIRST,"model":model_a}))
            .unwrap(),
    )
    .unwrap();
    let local = LocalModelAdapter {
        root: f.root(),
        goal: FIRST,
    };
    let legacy = model_proposals::preference_selection(f.root(), FIRST)
        .unwrap()
        .unwrap()
        .1;
    assert_eq!(
        local.selection(&model_a.identity, &legacy).unwrap(),
        model_a
    );
    model_proposals::store_choice(f.root(), FIRST, model_a.clone()).unwrap();
    let consent = model_proposals::preference_selection(f.root(), FIRST)
        .unwrap()
        .unwrap()
        .1;
    assert_eq!(
        local.selection(&model_a.identity, &consent).unwrap(),
        model_a
    );
    let start = |revision, generation: &str| RunTurnInput {
        goal_id: FIRST.into(),
        request_id: new_id(),
        expected_revision: revision,
        model_id: model_a.identity.clone(),
        connection_generation: generation.into(),
        instruction: "Check the saved listing.".into(),
        context_scope: ContextScope {
            include_session_note: false,
            include_selected_vacancy: false,
        },
        saved_vacancy_search: None,
    };
    let live = LiveOperations::default();
    tauri::async_runtime::block_on(async {
        let started = turns::run(
            f.root(),
            &live,
            &DisconnectingLocalModel(local),
            start(0, &consent),
        )
        .await
        .unwrap();
        let local = LocalModelAdapter {
            root: f.root(),
            goal: FIRST,
        };
        assert_eq!(started.turns[0].status, TurnStatus::Disconnected);
        model_proposals::store_choice(f.root(), FIRST, model_b).unwrap();
        model_proposals::store_choice(f.root(), FIRST, model_a.clone()).unwrap();
        let fresh = model_proposals::preference_selection(f.root(), FIRST)
            .unwrap()
            .unwrap()
            .1;
        assert_ne!(fresh, consent);
        assert_eq!(local.selection(&model_a.identity, &fresh).unwrap(), model_a);
        wait_for_turn_release(f.root(), FIRST);
        assert_eq!(
            turns::run(f.root(), &live, &local, start(started.revision, &consent))
                .await
                .unwrap_err()
                .code,
            "model_changed"
        );
        let resume = ControlTurnInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: started.revision,
            turn_id: started.turns[0].id.clone(),
            action: TurnAction::Resume,
        };
        wait_for_turn_release(f.root(), FIRST);
        assert_eq!(
            turns::control(f.root(), &live, &local, resume)
                .await
                .unwrap_err()
                .code,
            "model_changed"
        );
        assert_eq!(
            local
                .selection(&model_a.identity, &legacy)
                .unwrap_err()
                .code,
            "model_changed"
        );
        assert_eq!(f.session(FIRST).turns[0].model_calls, 1);
    });
}

struct CampaignMailFixture {
    sent: Mutex<Vec<Envelope>>,
    lost: bool,
}

impl Mail for CampaignMailFixture {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        FakeMail::default().account(id, generation)
    }

    async fn send(&self, envelope: Envelope) -> MailResult {
        self.sent.lock().unwrap().push(envelope);
        if self.lost {
            MailResult::Uncertain
        } else {
            MailResult::Sent("synthetic-campaign-receipt".into())
        }
    }

    async fn reconcile(&self, _: Lookup) -> MailResult {
        MailResult::Uncertain
    }
}

/// The posting a returning person checks again before sending, when the
/// journey has one.
type Returning<'a> = Option<&'a dyn Fn() -> provider_connections::greenhouse::PostingObservation>;

pub(crate) async fn exercise_campaign_gmail(
    root: &Path,
    goal: &str,
    binding: CampaignMailPacket,
    source: &crate::vacancy_assessment::EvidenceSource,
    letter_version: &str,
    documents: [&[u8]; 2],
    (lost, returning): (bool, Returning<'_>),
) {
    exercise_scoped_gmail(
        root,
        goal,
        MailPacketBinding::Campaign(binding),
        source,
        (letter_version, "letter.docx"),
        documents,
        (lost, returning),
    )
    .await;
}

/// Stop after the real durable reservation, before the transport is entered.
#[cfg(target_os = "linux")]
pub(crate) fn retain_campaign_email_claim(
    root: &Path,
    goal: &str,
    packet: CampaignMailPacket,
) -> uuid::Uuid {
    approve_synthetic_campaign_packet(
        root,
        goal,
        packet.campaign_id,
        packet.assessment_id,
        packet.operation,
    );
    let store = Store::new(root);
    let approved = store.read(goal).unwrap();
    let [original] = approved.applications.as_slice() else {
        panic!("one reviewed application")
    };
    let request = SendInput {
        goal_id: goal.into(),
        request_id: new_id(),
        expected_revision: approved.revision,
        application_id: original.id.clone(),
        mandate_id: original.mandate_id.clone().unwrap(),
    };
    let mail = CampaignMailFixture {
        sent: Mutex::default(),
        lost: false,
    };
    let claimed = tauri::async_runtime::block_on(delivery::send_at_boundary(
        root,
        &LiveOperations::default(),
        &mail,
        request,
        delivery::SendBoundary::BeforeDispatch,
    ))
    .unwrap();
    assert!(mail.sent.lock().unwrap().is_empty());
    let [record] = claimed.applications.as_slice() else {
        panic!("one original application")
    };
    assert_eq!(record.id, original.id);
    assert_eq!(record.review_digest, original.review_digest);
    assert_eq!(record.status, DeliveryStatus::Uncertain);
    assert!(record.receipt.is_none());
    let attempt = record.attempt_id.as_deref().unwrap();
    let persisted = store.read(goal).unwrap();
    let [saved] = persisted.applications.as_slice() else {
        panic!("a single retained claim")
    };
    assert_eq!(saved.attempt_id.as_deref(), Some(attempt));
    assert_eq!(saved.status, DeliveryStatus::Uncertain);
    assert!(saved.receipt.is_none());
    uuid::Uuid::parse_str(attempt).unwrap()
}

#[cfg(target_os = "linux")]
struct VerifiedCampaignMailFixture {
    mail: CampaignMailFixture,
    verified: Mutex<Option<Account>>,
}

#[cfg(target_os = "linux")]
impl Mail for VerifiedCampaignMailFixture {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.mail.account(id, generation)
    }

    async fn verify(&self, account: &Account) -> Result<()> {
        let checked = self.account(&account.id, &account.generation)?;
        assert!(&checked == account);
        assert!(self.verified.lock().unwrap().replace(checked).is_none());
        Ok(())
    }

    async fn send(&self, envelope: Envelope) -> MailResult {
        assert!(self.verified.lock().unwrap().take().as_ref() == Some(&envelope.account));
        self.mail.send(envelope).await
    }

    async fn reconcile(&self, _: Lookup) -> MailResult {
        panic!("this acceptance fixture must not reconcile")
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn settle_synthetic_campaign_packet(
    root: &Path,
    goal: &str,
    packet: CampaignMailPacket,
) -> uuid::Uuid {
    use sha2::{Digest, Sha256};
    approve_synthetic_campaign_packet(
        root,
        goal,
        packet.campaign_id,
        packet.assessment_id,
        packet.operation,
    );
    let store = Store::new(root);
    let approved = store.read(goal).expect("retained review approval");
    let [original] = approved.applications.as_slice() else {
        panic!("one approved original application")
    };
    assert!(original.status == DeliveryStatus::Approved && original.attempt_id.is_none());
    let request = SendInput {
        goal_id: goal.into(),
        request_id: new_id(),
        expected_revision: approved.revision,
        application_id: original.id.clone(),
        mandate_id: original.mandate_id.clone().unwrap(),
    };
    let mail = VerifiedCampaignMailFixture {
        mail: CampaignMailFixture {
            sent: Mutex::default(),
            lost: false,
        },
        verified: Mutex::default(),
    };
    let sent = tauri::async_runtime::block_on(delivery::send(
        root,
        &LiveOperations::default(),
        &mail,
        request,
    ))
    .expect("native Campaign settlement");
    let [record] = sent.applications.as_slice() else {
        panic!("one settled original application")
    };
    assert!(
        record.id == original.id
            && record.review == original.review
            && record.review_digest == original.review_digest
            && record.status == DeliveryStatus::Sent
            && record.expiry_before_handoff.is_none()
    );
    let receipt = record.receipt.as_ref().expect("native acceptance receipt");
    let attempt = record.attempt_id.as_deref().expect("original attempt");
    let id = uuid::Uuid::parse_str(attempt).expect("native attempt UUID");
    assert!(!id.is_nil() && id.to_string() == attempt && receipt.attempt_id == attempt);
    assert!(receipt.provider_ref == "synthetic-campaign-receipt");
    assert!(
        OffsetDateTime::parse(&receipt.settled_at, &Rfc3339).is_ok_and(|at| {
            at.offset() == time::UtcOffset::UTC
                && at.format(&Rfc3339).ok().as_deref() == Some(receipt.settled_at.as_str())
        })
    );
    assert!(mail.verified.lock().unwrap().is_none());
    let messages = mail.mail.sent.lock().unwrap();
    let [message] = messages.as_slice() else {
        panic!("exactly one verified synthetic send")
    };
    assert!(
        message.attempt_id == attempt
            && message.message_id == delivery::message_id(attempt)
            && message.recipient == "hiring@example.invalid"
            && message.subject == "Application for the synthetic vacancy"
            && message.body == "Please find both reviewed documents."
    );
    assert!(
        message.attachments.len() == 2
            && original.review.attachments.len() == 2
            && message
                .attachments
                .iter()
                .zip(&original.review.attachments)
                .all(|(sent, reviewed)| {
                    sent.name == reviewed.name
                        && sent.bytes.len() == reviewed.bytes
                        && format!("{:x}", Sha256::digest(&sent.bytes)) == reviewed.sha256
                })
    );
    let saved = store.read(goal).expect("reopen the settled original");
    assert!(
        serde_json::to_value(&saved.applications).unwrap()
            == serde_json::to_value(&sent.applications).unwrap()
    );
    let source = &original.review.campaign_mail.as_ref().unwrap().source_url;
    assert!(source == "https://boards.greenhouse.io/synthetic/jobs/42");
    let url_key = format!("{:x}", Sha256::digest(source.as_bytes()));
    let delivery_key = delivery::delivery_key(&original.review).unwrap();
    let reservations = store
        .read_history(|db| {
            db.query_row(
                "SELECT EXISTS(SELECT 1 FROM delivery_claims
                               WHERE goal_id=?1 AND attempt_id=?2 AND delivery_key=?3),
                        EXISTS(SELECT 1 FROM submission_sources
                               WHERE goal=?1 AND attempt=?2 AND channel='mail'
                               AND settled=1 AND posting_key=?4 AND url_key=?5)",
                rusqlite::params![
                    goal,
                    attempt,
                    &delivery_key,
                    &original.review.posting_identity,
                    &url_key
                ],
                |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
            )
            .map_err(Into::into)
        })
        .expect("read native reservations");
    assert!(reservations == Some((true, true)));
    id
}

pub(crate) fn approve_synthetic_campaign_packet(
    root: &Path,
    goal: &str,
    campaign_id: uuid::Uuid,
    assessment_id: uuid::Uuid,
    operation: crate::campaign_document_packet::Operation,
) -> serde_json::Value {
    let store = Store::new(root);
    let mail = CampaignMailFixture {
        sent: Mutex::default(),
        lost: false,
    };
    let apply = |action| {
        update(
            root,
            &mail,
            UpdateInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: store.read(goal).unwrap().revision,
                action,
            },
        )
        .unwrap()
    };
    let binding = CampaignMailPacket {
        campaign_id,
        assessment_id,
        operation,
    };
    let reviewed = apply(UpdateAction::ReviewApplication {
        account_id: "synthetic-account".into(),
        account_generation: "original-generation".into(),
        recipient: "hiring@example.invalid".into(),
        subject: "Application for the synthetic vacancy".into(),
        body: "Please find both reviewed documents.".into(),
        campaign_packet: Some(Box::new(binding.clone())),
        panta_packet: None,
    });
    let application = reviewed.applications.last().unwrap();
    assert_eq!(
        application.review.campaign_mail.as_ref().unwrap().packet,
        MailPacketBinding::Campaign(binding)
    );
    assert_eq!(application.review.attachments.len(), 2);
    apply(UpdateAction::ApproveApplication {
        application_id: application.id.clone(),
        review_digest: application.review_digest.clone(),
    });
    assert!(mail.sent.lock().unwrap().is_empty());
    read_synthetic_campaign_consent(root, goal)
}

pub(crate) fn assert_synthetic_approval_holds_equal_byte_authored_file(
    root: &Path,
    goal: &str,
    campaign_id: uuid::Uuid,
    assessment_id: uuid::Uuid,
    earlier: crate::campaign_document_packet::Operation,
    substituted: crate::campaign_document_packet::Operation,
) {
    let original =
        approve_synthetic_campaign_packet(root, goal, campaign_id, assessment_id, earlier.clone());
    let store = Store::new(root);
    let mail = CampaignMailFixture {
        sent: Mutex::default(),
        lost: false,
    };
    let apply = |action| {
        update(
            root,
            &mail,
            UpdateInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: store.read(goal).unwrap().revision,
                action,
            },
        )
    };
    let reviewed = apply(UpdateAction::ReviewApplication {
        account_id: "synthetic-account".into(),
        account_generation: "original-generation".into(),
        recipient: "hiring@example.invalid".into(),
        subject: "Application for the synthetic vacancy".into(),
        body: "Please find both reviewed documents.".into(),
        campaign_packet: Some(Box::new(CampaignMailPacket {
            campaign_id,
            assessment_id,
            operation: earlier,
        })),
        panta_packet: None,
    })
    .unwrap();
    let pending = reviewed.applications.last().unwrap().id.clone();

    // The test starts the real approval from an otherwise valid retained review.
    // The only changed material is an equal-byte CV with another Generated origin.
    let (_, review_digest) = store
        .checkpoint(goal, |_, session| {
            let app = session.application(&pending)?;
            app.review.campaign_mail.as_mut().unwrap().packet =
                MailPacketBinding::Campaign(CampaignMailPacket {
                    campaign_id,
                    assessment_id,
                    operation: substituted.clone(),
                });
            app.review.packet_operation_id = substituted.packet_version_id.to_string();
            app.review_digest = store::sha_hex(&serde_json::to_vec(&app.review).unwrap());
            Ok(app.review_digest.clone())
        })
        .unwrap();
    let before = std::fs::read(root.join("goal-agent.sqlite3")).unwrap();
    let result = apply(UpdateAction::ApproveApplication {
        application_id: pending,
        review_digest,
    });
    let Err(error) = result else {
        panic!("authored origin must hold a fresh approval");
    };
    assert_eq!(error.code, "stale_packet");
    assert_eq!(
        std::fs::read(root.join("goal-agent.sqlite3")).unwrap(),
        before
    );
    let session = store.read(goal).unwrap();
    assert_eq!(
        serde_json::to_value(&session.applications[0]).unwrap(),
        original
    );
    assert_eq!(session.applications[1].status, DeliveryStatus::Review);
    assert!(session.applications[1].mandate_id.is_none());
    assert!(mail.sent.lock().unwrap().is_empty());
}

/// Every file of a data folder, to show that a read writes nothing.
pub(crate) fn saved_files(
    root: &Path,
) -> std::collections::BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
    captured_packet_attachments::stored_tree(root)
}

pub(crate) fn read_synthetic_campaign_consent(root: &Path, goal: &str) -> serde_json::Value {
    // The writer before this read may have held the whole folder.
    wait_for_lock_release(root);
    let session = Store::new(root).read(goal).unwrap();
    let [application] = session.applications.as_slice() else {
        panic!("expected exactly one original approval");
    };
    assert_eq!(application.status, DeliveryStatus::Approved);
    assert!(application.mandate_id.is_some());
    assert!(application.receipt.is_none() && application.attempt_id.is_none());
    assert!(session.batches.is_empty() && session.turns.is_empty());
    serde_json::to_value(application).unwrap()
}

pub(crate) async fn exercise_panta_gmail(
    root: &Path,
    goal: &str,
    binding: PantaMailPacket,
    source: &crate::vacancy_assessment::EvidenceSource,
    letter_version: &str,
    documents: [&[u8]; 2],
    lost: bool,
) {
    exercise_scoped_gmail(
        root,
        goal,
        MailPacketBinding::Panta(binding),
        source,
        (letter_version, "Cover letter.docx"),
        documents,
        (lost, None),
    )
    .await;
}

async fn exercise_scoped_gmail(
    root: &Path,
    goal: &str,
    binding: MailPacketBinding,
    source: &crate::vacancy_assessment::EvidenceSource,
    (letter_version, letter_filename): (&str, &str),
    documents: [&[u8]; 2],
    (lost, returning): (bool, Returning<'_>),
) {
    use crate::campaign::source_check;
    let store = Store::new(root);
    let checked = match &binding {
        MailPacketBinding::Campaign(packet) => returning.map(|_| packet.clone()),
        MailPacketBinding::Panta(_) => None,
    };
    let check = |listed: bool| {
        let packet = checked.clone().unwrap();
        let answer = if listed {
            let source = returning.unwrap()();
            source_check::Reread::Answered(Box::new(crate::campaign::RouteOutcome::Greenhouse(
                provider_connections::greenhouse::VerifyOutcome::Verified(Box::new(source)),
            )))
        } else {
            source_check::Reread::Gone
        };
        async move {
            source_check::check(
                root,
                packet.campaign_id,
                packet.assessment_id,
                crate::campaign::now,
                |_| std::future::ready(answer),
            )
            .await
            .unwrap()
        }
    };
    let mail = CampaignMailFixture {
        sent: Mutex::default(),
        lost,
    };
    let live = LiveOperations::default();
    // The ways the saved documents of this job have, read without sending.
    let ways = || {
        use super::application_ways::{Browser, Portal, Posting, SavedPacket, describe};
        let operation = match &binding {
            MailPacketBinding::Campaign(packet) => packet.operation.clone(),
            MailPacketBinding::Panta(packet) => packet.operation.clone(),
        };
        let before = saved_files(root);
        let ways = describe(root, &SavedPacket::Documents { operation }, || {
            Browser::Unsupported
        })
        .unwrap();
        assert!(saved_files(root) == before, "the read changed a saved file");
        assert!(ways.test_portal.state == Portal::NotOffered);
        assert!(matches!(ways.posting, Posting::Ready { .. }));
        assert!(ways.earlier.complete);
        ways
    };
    let ready = |gmail: &Gmail| match gmail {
        Gmail::Ready { address } => address == "hiring@example.invalid",
        _ => false,
    };
    let apply = |action| {
        let input = UpdateInput {
            goal_id: goal.into(),
            request_id: new_id(),
            expected_revision: store.read(goal).unwrap().revision,
            action,
        };
        // Exercise the same wire and application entry as the desktop command.
        let input = serde_json::from_slice(&serde_json::to_vec(&input).unwrap()).unwrap();
        update(root, &mail, input)
    };
    let review = |packet: MailPacketBinding, recipient: &str| {
        let (campaign_packet, panta_packet) = match packet {
            MailPacketBinding::Campaign(value) => (Some(Box::new(value)), None),
            MailPacketBinding::Panta(value) => (None, Some(Box::new(value))),
        };
        apply(UpdateAction::ReviewApplication {
            account_id: "synthetic-account".into(),
            account_generation: "original-generation".into(),
            recipient: recipient.into(),
            subject: "Application for the synthetic vacancy".into(),
            body: "Please find both reviewed documents.".into(),
            campaign_packet,
            panta_packet,
        })
    };
    let reviewed_application = || {
        let session = review(binding.clone(), "hiring@example.invalid").unwrap();
        let app = session.applications.last().unwrap();
        let reviewed = app.review.campaign_mail.as_ref().unwrap();
        assert_eq!(reviewed.packet, binding);
        assert!(reviewed.excerpt.contains("hiring@example.invalid"));
        assert_eq!(app.review.attachments.len(), 2);
        for (index, attachment) in app.review.attachments.iter().enumerate() {
            assert_eq!(attachment.sha256, store::sha_hex(documents[index]));
        }
        app.clone()
    };
    let approve = |app: &Application| {
        apply(UpdateAction::ApproveApplication {
            application_id: app.id.clone(),
            review_digest: app.review_digest.clone(),
        })
    };
    let approved_send = |session: Session| {
        let approved = session.applications.last().unwrap();
        SendInput {
            goal_id: goal.into(),
            request_id: new_id(),
            expected_revision: session.revision,
            application_id: approved.id.clone(),
            mandate_id: approved.mandate_id.clone().unwrap(),
        }
    };
    let approval = || {
        let app = reviewed_application();
        approved_send(approve(&app).unwrap())
    };
    if returning.is_some() {
        assert_eq!(
            review(binding.clone(), "hiring@example.invalid")
                .err()
                .unwrap()
                .code,
            "vacancy_check_needed"
        );
        assert!(ways().gmail == Gmail::VacancyCheckNeeded);
        assert_eq!(check(true).await["result"], "unchanged");
    }
    let open = ways();
    assert!(ready(&open.gmail) && open.earlier.applications.is_empty());
    assert_eq!(
        review(binding.clone(), "other@example.invalid")
            .err()
            .unwrap()
            .code,
        "application_email_unverified"
    );
    let mut stale = binding.clone();
    match &mut stale {
        MailPacketBinding::Campaign(packet) => packet.operation.review_digest = "0".repeat(64),
        MailPacketBinding::Panta(packet) => packet.operation.review_digest = "0".repeat(64),
    };
    assert_eq!(
        review(stale, "hiring@example.invalid").err().unwrap().code,
        "stale_packet"
    );
    let send = {
        let app = reviewed_application();
        if returning.is_some() {
            // The posting closes between the review and the approval. With the
            // employer excluded as well, that is the reason named.
            assert_eq!(check(false).await["result"], "closed");
            assert!(ways().gmail == Gmail::VacancyClosed);
            let owner = uuid::Uuid::parse_str(goal).unwrap();
            let excluded = exclude_employer_of(root, owner, &source.vacancy_id);
            assert_eq!(approve(&app).err().unwrap().code, "employer_excluded");
            allow_employer_again(root, owner, excluded);
            assert_eq!(approve(&app).err().unwrap().code, "vacancy_closed");
            assert_eq!(check(true).await["result"], "unchanged");
        }
        approved_send(approve(&app).unwrap())
    };
    assert!(mail.sent.lock().unwrap().is_empty());
    let send_wire = serde_json::to_string(&send).unwrap();
    if returning.is_some() {
        // The posting closes between the approval and the send.
        assert_eq!(check(false).await["result"], "closed");
        let refused = delivery::send(
            root,
            &live,
            &mail,
            serde_json::from_str(&send_wire).unwrap(),
        )
        .await;
        assert_eq!(refused.err().unwrap().code, "vacancy_closed");
        assert!(mail.sent.lock().unwrap().is_empty());
        // With the employer excluded as well, that is the reason named, and a
        // check which finds the posting unchanged lifts no exclusion.
        let owner = uuid::Uuid::parse_str(goal).unwrap();
        let excluded = exclude_employer_of(root, owner, &source.vacancy_id);
        for listed_again in [false, true] {
            if listed_again {
                assert_eq!(check(true).await["result"], "unchanged");
            }
            let refused = delivery::send(
                root,
                &live,
                &mail,
                serde_json::from_str(&send_wire).unwrap(),
            )
            .await;
            assert_eq!(refused.err().unwrap().code, "employer_excluded");
            assert_eq!(
                review(binding.clone(), "hiring@example.invalid")
                    .err()
                    .unwrap()
                    .code,
                "employer_excluded"
            );
        }
        assert!(mail.sent.lock().unwrap().is_empty());
        allow_employer_again(root, owner, excluded);
    }
    let saved = delivery::send(
        root,
        &live,
        &mail,
        serde_json::from_str(&send_wire).unwrap(),
    )
    .await
    .unwrap();
    assert!(matches!(
        ways().earlier.applications.as_slice(),
        [Listed::GoalApplications(sent)] if sent.goal_id == goal && sent.confirmed != lost
    ));
    let app = saved.applications.last().unwrap();
    assert_eq!(
        app.status,
        if lost {
            DeliveryStatus::Uncertain
        } else {
            DeliveryStatus::Sent
        }
    );
    if lost {
        assert!(app.receipt.is_none());
    } else {
        assert_eq!(
            app.receipt.as_ref().unwrap().provider_ref,
            "synthetic-campaign-receipt"
        );
    }
    {
        let messages = mail.sent.lock().unwrap();
        let [message] = messages.as_slice() else {
            panic!("expected exactly one message");
        };
        assert_eq!(message.account.id, "synthetic-account");
        assert_eq!(message.account.generation, "original-generation");
        assert_eq!(message.recipient, "hiring@example.invalid");
        let files = message
            .attachments
            .iter()
            .map(|file| (file.name.as_str(), file.content_type, file.bytes.as_slice()))
            .collect::<Vec<_>>();
        assert_eq!(
            files,
            [
                ("synthetic.pdf", "application/pdf", documents[0]),
                (
                    letter_filename,
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                    documents[1]
                ),
            ]
        );
    }
    if returning.is_some() {
        // The same request again answers with the recorded outcome.
        delivery::send(
            root,
            &live,
            &mail,
            serde_json::from_str(&send_wire).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(mail.sent.lock().unwrap().len(), 1);
    }
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "goal_agent::tests::reviewed_campaign_gmail_readback_child",
        ])
        .env("KAREERO_SYNTHETIC_GMAIL_ROOT", root)
        .env("KAREERO_SYNTHETIC_GMAIL_GOAL", goal)
        .env(
            "KAREERO_SYNTHETIC_GMAIL_ATTEMPT",
            app.attempt_id.as_deref().unwrap(),
        )
        .env(
            "KAREERO_SYNTHETIC_GMAIL_LOST",
            if lost { "yes" } else { "no" },
        )
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "cold readback failed: {}",
        String::from_utf8_lossy(&child.stdout)
    );
    assert!(String::from_utf8_lossy(&child.stdout).contains("1 passed"));
    let fresh = Store::new(root).read(goal).unwrap();
    assert_eq!(fresh.applications[0].attempt_id, app.attempt_id);
    assert_eq!(fresh.applications[0].status, app.status);
    if lost {
        let checked = delivery::reconcile(
            root,
            &live,
            &mail,
            ReconcileInput {
                goal_id: goal.into(),
                request_id: new_id(),
                expected_revision: fresh.revision,
                application_id: app.id.clone(),
            },
        )
        .await
        .unwrap();
        assert_eq!(checked.applications[0].status, DeliveryStatus::Uncertain);
    }
    let replayed = delivery::send(root, &LiveOperations::default(), &mail, send)
        .await
        .unwrap();
    assert_eq!(replayed.applications[0].attempt_id, app.attempt_id);
    assert_eq!(mail.sent.lock().unwrap().len(), 1);
    let mut other_goal = source.clone();
    other_goal.goal_id = new_id();
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: other_goal.goal_id.clone(),
            title: "Another synthetic goal".into(),
            aim: None,
        })
        .unwrap();
    assert_eq!(
        history::claim_portal(root, &other_goal, &new_id())
            .err()
            .unwrap()
            .code,
        "duplicate_application"
    );
    let duplicate = approval();
    assert_eq!(
        delivery::send(root, &live, &mail, duplicate)
            .await
            .err()
            .unwrap()
            .code,
        "duplicate_application"
    );
    let original = approval();
    let db = rusqlite::Connection::open(root.join("career-documents.sqlite3")).unwrap();
    db.execute(
        "UPDATE document_versions SET bytes=?1 WHERE version_id=?2",
        rusqlite::params![b"bad document".as_slice(), letter_version],
    )
    .unwrap();
    drop(db);
    assert_eq!(
        delivery::send(root, &live, &mail, original)
            .await
            .err()
            .unwrap()
            .code,
        "stale_packet"
    );
    assert_eq!(mail.sent.lock().unwrap().len(), 1);
}

#[test]
fn reviewed_campaign_gmail_readback_child() {
    let Some(root) = std::env::var_os("KAREERO_SYNTHETIC_GMAIL_ROOT") else {
        return;
    };
    let goal = std::env::var("KAREERO_SYNTHETIC_GMAIL_GOAL").unwrap();
    let attempt = std::env::var("KAREERO_SYNTHETIC_GMAIL_ATTEMPT").unwrap();
    let lost = std::env::var("KAREERO_SYNTHETIC_GMAIL_LOST").unwrap() == "yes";
    let saved = Store::new(Path::new(&root)).read(&goal).unwrap();
    let [app] = saved.applications.as_slice() else {
        panic!("expected exactly one application");
    };
    assert_eq!(app.attempt_id.as_deref(), Some(attempt.as_str()));
    assert_eq!(
        app.status,
        if lost {
            DeliveryStatus::Uncertain
        } else {
            DeliveryStatus::Sent
        }
    );
    if lost {
        assert!(app.receipt.is_none());
    } else {
        let receipt = app.receipt.as_ref().unwrap();
        assert_eq!(receipt.attempt_id, attempt);
        assert_eq!(receipt.provider_ref, "synthetic-campaign-receipt");
    }
}

/// `posting_closed` saves what a later vacancy check found: closed, or listed
/// unchanged again.
pub(crate) fn exercise_companion_claim(
    root: &Path,
    binding: companion_application::Binding,
    posting_closed: &dyn Fn(bool),
) {
    use super::application_ways::{Browser, Form};
    use super::companion_delivery::{ReviewedDocument, role_name};
    use companion_application::{ConfirmedEvidence, RequestBinding, State};
    use uuid::Uuid;
    let goal = binding.reference.goal_id.to_string();
    let review_digest = binding.digest().unwrap();
    let (reviewed_packet, _) = binding.materials(root).unwrap();
    let documents: Vec<_> = reviewed_packet
        .members()
        .iter()
        .map(|member| ReviewedDocument {
            control_id: "cv".into(),
            role: role_name(&member.role).into(),
            file_version_id: member.file_version_id.clone(),
            filename: member.filename.clone(),
            content_digest: member.content_digest.clone(),
        })
        .collect();
    let request_with = |attempt_id, expected_revision, digest: &str| RequestBinding {
        request_id: Uuid::new_v4(),
        attempt_id,
        expected_revision,
        review_digest: digest.into(),
    };
    let request = |attempt_id, revision| request_with(attempt_id, revision, &review_digest);
    for changed in [
        companion_application::Binding {
            inspection_id: Uuid::new_v4(),
            ..binding.clone()
        },
        companion_application::Binding {
            passive_digest: "0".repeat(64),
            ..binding.clone()
        },
        companion_application::Binding {
            destination_digest: "0".repeat(64),
            ..binding.clone()
        },
    ] {
        let denied = RequestBinding {
            review_digest: changed.digest().unwrap(),
            ..request(Uuid::new_v4(), 0)
        };
        assert_eq!(
            companion_application::reserve_placement(
                root,
                &goal,
                &denied,
                changed,
                documents.clone()
            )
            .err()
            .unwrap()
            .code,
            "application_review_changed"
        );
    }
    let stopped_id = Uuid::new_v4();
    let stopped_binding = companion_application::Binding {
        form_witness_digest: "7".repeat(64),
        ..binding.clone()
    };
    let stopped_digest = stopped_binding.digest().unwrap();
    let stop_request = |revision| request_with(stopped_id, revision, &stopped_digest);
    let pending = companion_application::reserve_placement(
        root,
        &goal,
        &stop_request(0),
        stopped_binding.clone(),
        documents.clone(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(pending.receipt.state, State::PlacementUncertain);
    let placement = companion_application::status(root, &goal, stopped_id).unwrap();
    assert!(
        companion_application::approve(
            root,
            &goal,
            &stop_request(placement.revision),
            stopped_binding.clone(),
        )
        .is_err()
    );
    let stopped =
        companion_application::stop(root, &goal, &stop_request(placement.revision)).unwrap();
    assert_eq!(stopped.receipt.unwrap().state, State::PlacementStopped);
    {
        use super::application_ways::{SavedPacket, describe};
        let operation = binding.packet.clone();
        let packet = SavedPacket::Documents { operation };
        let stopped = describe(root, &packet, || Browser::Paired).unwrap();
        assert!(stopped.form == Form::AttemptRecorded);
    }
    assert!(
        companion_application::complete_placement(
            root,
            &goal,
            stopped_id,
            &stopped_digest,
            &binding.placement_digest,
        )
        .is_err()
    );
    assert_eq!(
        companion_application::claim(root, &goal, &stop_request(stopped.revision), || {
            panic!("a stopped operation cannot rebind the browser")
        })
        .err()
        .unwrap()
        .code,
        "mandate_unavailable"
    );

    let attempt = Uuid::new_v4();
    let placement = request(attempt, stopped.revision);
    let vacancy = reviewed_packet.source().vacancy_id.clone();
    let excluded = |run: &dyn Fn() -> Option<&'static str>| {
        use super::employer_exclusions::{Input, execute};
        // The posting has closed too, and the excluded employer is named first.
        posting_closed(true);
        let listed = execute(
            root,
            Input::Add {
                goal_id: goal.clone(),
                name: "Excluded employer".into(),
                domain: None,
                all_goals: false,
                vacancy_id: Some(vacancy.clone()),
                include_board: false,
            },
        )
        .unwrap();
        let revision = companion_application::status(root, &goal, attempt)
            .unwrap()
            .revision;
        assert_eq!(run(), Some("employer_excluded"));
        assert_eq!(
            companion_application::status(root, &goal, attempt)
                .unwrap()
                .revision,
            revision
        );
        execute(
            root,
            Input::Remove {
                goal_id: goal.clone(),
                id: listed["entries"][0]["id"].as_str().unwrap().into(),
            },
        )
        .unwrap();
        assert_eq!(run(), Some("vacancy_closed"));
        posting_closed(false);
    };
    excluded(&|| {
        companion_application::reserve_placement(
            root,
            &goal,
            &placement,
            binding.clone(),
            documents.clone(),
        )
        .err()
        .map(|error| error.code)
    });
    let reserved = companion_application::reserve_placement(
        root,
        &goal,
        &placement,
        binding.clone(),
        documents.clone(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(reserved.receipt.state, State::PlacementUncertain);
    assert_eq!(reserved.members.len(), 1);
    assert_eq!(reserved.members[0].member.filename, "synthetic.pdf");
    assert_eq!(
        reserved.members[0].bytes,
        b"%PDF-1.7\nSynthetic CV for the observed form"
    );
    assert!(
        companion_application::reserve_placement(
            root,
            &goal,
            &placement,
            binding.clone(),
            documents.clone()
        )
        .unwrap()
        .is_none()
    );
    let reservation = companion_application::status(root, &goal, attempt).unwrap();
    assert!(
        companion_application::reserve_placement(
            root,
            &goal,
            &request(Uuid::new_v4(), reservation.revision),
            binding.clone(),
            documents,
        )
        .is_err()
    );
    assert!(
        companion_application::complete_placement(
            root,
            &goal,
            attempt,
            &review_digest,
            &"0".repeat(64),
        )
        .is_err()
    );
    let placed = companion_application::complete_placement(
        root,
        &goal,
        attempt,
        &review_digest,
        &binding.placement_digest,
    )
    .unwrap();
    assert_eq!(placed.receipt.unwrap().state, State::Placed);
    let ways = |browser| {
        use super::application_ways::{SavedPacket, describe};
        let operation = binding.packet.clone();
        describe(root, &SavedPacket::Documents { operation }, || browser).unwrap()
    };
    assert!(ways(Browser::Paired).form == Form::Filled);
    excluded(&|| {
        companion_application::approve(
            root,
            &goal,
            &request(attempt, placed.revision),
            binding.clone(),
        )
        .err()
        .map(|error| error.code)
    });
    let approved = companion_application::approve(
        root,
        &goal,
        &request(attempt, placed.revision),
        binding.clone(),
    )
    .unwrap();
    let submission = request(attempt, approved.revision);
    excluded(&|| {
        companion_application::claim(root, &goal, &submission, || Ok(binding.clone()))
            .err()
            .map(|error| error.code)
    });
    let mut stale_witness = binding.clone();
    stale_witness.form_witness_digest = "0".repeat(64);
    let mut stale_inspection = binding.clone();
    stale_inspection.passive_digest = "0".repeat(64);
    for changed in [stale_witness, stale_inspection] {
        assert_eq!(
            companion_application::claim(root, &goal, &submission, || Ok(changed))
                .err()
                .unwrap()
                .code,
            "application_review_changed"
        );
    }
    assert_eq!(
        companion_application::status(root, &goal, attempt)
            .unwrap()
            .revision,
        approved.revision
    );
    let shared_claim = || {
        Store::new(root)
            .read_history(|db| {
                db.query_row(
                    "SELECT goal,channel,settled FROM submission_sources WHERE attempt=?1",
                    [attempt.to_string()],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?,
                        ))
                    },
                )
                .map_err(Into::into)
            })
            .unwrap()
            .unwrap()
    };
    let claimed = companion_application::claim(root, &goal, &submission, || Ok(binding.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(claimed.state, State::Uncertain);
    assert_eq!(shared_claim(), (goal.clone(), "portal".into(), 0));
    assert!(
        companion_application::claim(root, &goal, &submission, || {
            panic!("exact replay cannot rebind the browser")
        })
        .unwrap()
        .is_none()
    );

    let reopened = companion_application::status(root, &goal, attempt).unwrap();
    assert_eq!(reopened.receipt.unwrap(), claimed);
    let evidence = ConfirmedEvidence {
        attempt_id: attempt,
        review_digest,
        destination_digest: binding.destination_digest,
        provider_reference: "synthetic-portal-confirmation".into(),
        evidence_kind: None,
    };
    let wrong = ConfirmedEvidence {
        destination_digest: "0".repeat(64),
        ..evidence.clone()
    };
    assert_eq!(
        companion_application::confirm(root, &goal, wrong)
            .err()
            .unwrap()
            .code,
        "application_receipt_changed"
    );
    let done = companion_application::confirm(root, &goal, evidence.clone()).unwrap();
    assert_eq!(done.state, State::Confirmed);
    assert_eq!(done.confirmation, Some(evidence.clone()));
    assert_eq!(shared_claim(), (goal.clone(), "portal".into(), 1));
    // The page of these documents shows the record and opens no new form.
    let submitted = ways(Browser::Paired);
    assert!(submitted.form == Form::AttemptRecorded);
    assert!(ways(Browser::NotPaired).form == Form::AttemptRecorded);
    assert!(ways(Browser::Unsupported).form == Form::UnsupportedHere);
    assert!(matches!(
        submitted.earlier.applications.as_slice(),
        [Listed::FormPage { sent, packet }] if sent.confirmed && *packet == binding.packet
    ));
    let verified = companion_application::status(root, &goal, attempt).unwrap();
    assert_eq!(verified.receipt.unwrap(), done);
    assert_eq!(
        companion_application::confirm(root, &goal, evidence).unwrap(),
        done
    );
    assert_eq!(
        companion_application::status(root, &goal, attempt)
            .unwrap()
            .revision,
        verified.revision
    );
}

/// Exclude the employer of one job; the returned identity allows it again.
pub(crate) fn exclude_employer_of(root: &Path, goal: uuid::Uuid, vacancy: &str) -> String {
    let listed = employer_exclusions::execute(
        root,
        employer_exclusions::Input::Add {
            goal_id: goal.to_string(),
            name: "Synthetic excluded employer".into(),
            domain: None,
            all_goals: true,
            vacancy_id: Some(vacancy.into()),
            include_board: false,
        },
    )
    .unwrap();
    listed["entries"][0]["id"].as_str().unwrap().into()
}

pub(crate) fn allow_employer_again(root: &Path, goal: uuid::Uuid, id: String) {
    employer_exclusions::execute(
        root,
        employer_exclusions::Input::Remove {
            goal_id: goal.to_string(),
            id,
        },
    )
    .unwrap();
}

/// A sender whose account check or hand-over never ends, or which leaves a
/// history that can no longer take its answer.
struct HeldMail<'a> {
    fixture: FakeMail,
    checking: bool,
    lose_application_in: Option<&'a Path>,
}
impl Mail for HeldMail<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.fixture.account(id, generation)
    }
    async fn verify(&self, _: &Account) -> Result<()> {
        if self.checking {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
    async fn send(&self, _: Envelope) -> MailResult {
        let Some(root) = self.lose_application_in else {
            return std::future::pending().await;
        };
        rusqlite::Connection::open(root.join("goal-agent.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE sessions SET state=json_set(state,'$.applications',json('[]'))",
                [],
            )
            .unwrap();
        MailResult::Sent("synthetic-provider-receipt".into())
    }
    async fn reconcile(&self, _: Lookup) -> MailResult {
        MailResult::Uncertain
    }
}

#[test]
fn a_reply_names_each_send_still_running_and_none_is_saved() {
    use std::{
        future::Future,
        task::{Context, Waker},
    };
    for (checking, status) in [
        (true, DeliveryStatus::Approved),
        (false, DeliveryStatus::Sending),
    ] {
        let f = Fixture::new();
        f.fact(
            None,
            "Mapped coastal plants and documented the observations.",
        );
        let app = f.review(FIRST, "example/coast");
        let id = app.id.clone();
        let input = f.approve(FIRST, app);
        let mail = HeldMail {
            fixture: FakeMail::default(),
            checking,
            lose_application_in: None,
        };
        let live = LiveOperations::default();
        let reply = || snapshot(f.session(FIRST), f.root(), &live);
        // The send keeps its time limits, which need the runtime.
        tauri::async_runtime::block_on(async {
            let mut operation = Box::pin(delivery::send(f.root(), &live, &mail, input));
            assert!(
                operation
                    .as_mut()
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
            let held = reply();
            assert_eq!(held.running_sends, Some(vec![id.clone()]));
            assert_eq!(held.applications[0].status, status);
            assert!(f.session(FIRST).running_sends.is_none());
            let saved: String = rusqlite::Connection::open(f.root().join("goal-agent.sqlite3"))
                .unwrap()
                .query_row(
                    "SELECT state FROM sessions WHERE goal_id=?1",
                    [FIRST],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(!saved.contains("runningSends"));
            // A read which began while the send ran still names it.
            let before = live.keys();
            drop(operation);
            assert_eq!(reply().running_sends, Some(Vec::new()));
            assert_eq!(
                with_earlier_sends(reply(), &before).running_sends,
                Some(vec![id.clone()])
            );
            // So does the first session of the Agent page.
            let first = |held: &[String]| {
                let read = original_person_session(f.root(), FIRST).unwrap();
                present_person_session(read, f.root(), &live, held).running_sends
            };
            assert_eq!(first(&before), Some(vec![id]));
        });
    }
}

#[test]
fn a_failure_to_save_after_the_hand_over_is_never_a_refusal() {
    let f = Fixture::new();
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let app = f.review(FIRST, "example/coast");
    let input = f.approve(FIRST, app);
    let mail = HeldMail {
        fixture: FakeMail::default(),
        checking: false,
        lose_application_in: Some(f.root()),
    };
    let error = tauri::async_runtime::block_on(delivery::send(
        f.root(),
        &LiveOperations::default(),
        &mail,
        input,
    ))
    .unwrap_err();
    assert_eq!(error.code, "write_outcome_unknown");
}

#[test]
fn mail_and_forms_take_the_type_of_a_saved_file_from_its_stored_format() {
    use crate::{
        campaign_document_packet::{Member, Role},
        career_documents::{DocumentFormat, DocumentMember, DocumentStore},
    };
    use companion_delivery::{Choice, Control, ControlKind, MediaType};

    let root = tempfile::tempdir().unwrap();
    let store = DocumentStore::new(root.path());
    // A prepared PDF under a name of the person's choosing. Nothing makes one yet.
    let inspected = crate::career_documents::inspect(
        "Maria-Rossi-CV.pdf",
        b"%PDF-1.7\nSynthetic prepared CV.".to_vec(),
    )
    .unwrap();
    let metadata = inspected.metadata();
    let saved = store
        .import_generated(
            &inspected,
            &metadata.token,
            &metadata.content_digest,
            &uuid::Uuid::new_v4().to_string(),
            &"a".repeat(64),
            DocumentFormat::Pdf,
        )
        .unwrap();
    let read = || {
        store
            .read_verified_members(&[DocumentMember {
                file_version_id: saved.file_version_id.clone(),
                filename: saved.filename.clone(),
                content_digest: saved.content_digest.clone(),
            }])
            .unwrap()
    };
    let form = |accepted: MediaType| {
        companion_delivery::select_disclosures(
            &[Control {
                id: "cv".into(),
                kind: ControlKind::File,
                label: "Resume".into(),
                required: true,
                accepted_media_types: vec![accepted],
            }],
            vec![Choice::Document {
                control_id: "cv".into(),
                file_version_id: saved.file_version_id.clone(),
            }],
            &[Member {
                role: Role::Cv,
                file_version_id: saved.file_version_id.clone(),
                filename: saved.filename.clone(),
                content_digest: saved.content_digest.clone(),
            }],
            &read(),
        )
    };
    let mail = || delivery::mail_attachment(read().remove(0));

    assert!(mail().is_ok_and(|file| file.content_type == "application/pdf"));
    assert!(gmail_mandate::original_content_type(&read()[0]) == Ok("application/pdf"));
    assert!(form(MediaType::Pdf).is_ok());
    assert!(form(MediaType::Docx).is_err());

    // The stored format no longer matches the ending of the name.
    let changed = rusqlite::Connection::open(root.path().join("career-documents.sqlite3"))
        .unwrap()
        .execute("UPDATE document_versions SET format='docx'", [])
        .unwrap();
    assert_eq!(changed, 1);
    assert!(mail().is_err_and(|error| error.code == "unsupported_mail_attachments"));
    assert!(gmail_mandate::original_content_type(&read()[0]).is_err());
    assert!(form(MediaType::Pdf).is_err());
    assert!(form(MediaType::Docx).is_err());
}
