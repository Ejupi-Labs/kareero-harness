pub(crate) mod application_ways;
#[cfg(target_os = "linux")]
pub(crate) mod campaign_history;
pub(crate) mod captured_export;
pub(crate) mod companion_application;
pub mod companion_delivery;
mod delivery;
pub(crate) mod delivery_reports;
#[cfg(all(test, target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use delivery::protected_application as controlled_campaign;
pub(crate) mod employer_exclusions;
mod employer_replies;
pub(crate) mod gmail_mandate;
pub(crate) mod history;
mod history_storage;
#[cfg(target_os = "linux")]
pub(crate) mod mail_calibration;
mod material_claim;
pub(crate) use types::AgentError;

#[cfg(test)]
pub(crate) fn material_claim_refusal(
    root: &std::path::Path,
    files: &[crate::career_documents::VerifiedMember],
) -> Option<AgentError> {
    material_claim::MaterialClaim::from_files(root, files).err()
}
mod providers;
pub(crate) mod sent_applications;
mod store;
pub(crate) use store::end_stopped_save as end_stopped_history_save;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
pub(crate) use types::CampaignMailPacket;
#[cfg(test)]
pub(crate) use types::PantaMailPacket;
mod tools;
mod turns;
mod types;

use crate::{
    model_proposals::{self, LocalModel},
    model_transport::ModelServer,
    packet_export::VersionDocuments,
};
use delivery::Mail;
use providers::Connections;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};
use store::Store;
use tauri::{AppHandle, Manager, State};
use turns::{Model, ModelFailure, ModelReply, ModelRequest};
use types::*;

#[derive(Default)]
pub(crate) struct LiveOperations(Mutex<HashMap<String, bool>>);

struct Lease<'a> {
    live: &'a LiveOperations,
    key: String,
}
impl Lease<'_> {
    fn sending(&self) -> Result<()> {
        let mut live = self.live.0.lock().map_err(|_| unavailable())?;
        *live.get_mut(&self.key).ok_or_else(unavailable)? = true;
        Ok(())
    }
}
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if let Ok(mut live) = self.live.0.lock() {
            live.remove(&self.key);
        }
    }
}
impl LiveOperations {
    fn claim(&self, key: &str) -> Result<Lease<'_>> {
        let mut live = self.0.lock().map_err(|_| unavailable())?;
        if live.contains_key(key) {
            return Err(AgentError::new("operation_in_progress"));
        }
        live.insert(key.into(), false);
        Ok(Lease {
            live: self,
            key: key.into(),
        })
    }
    fn contains(&self, key: &str) -> bool {
        self.0.lock().map_or(true, |live| live.contains_key(key))
    }

    /// What this process holds now. A reply takes it before it reads a session,
    /// whose copy may be older than the claim of a send which ends meanwhile.
    pub(crate) fn keys(&self) -> Vec<String> {
        self.0
            .lock()
            .map(|live| live.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn sending(&self, key: &str) -> bool {
        self.0.lock().is_ok_and(|live| live.get(key) == Some(&true))
    }
}

/// The applications whose send, check or running batch this process holds.
fn running_sends(session: &Session, live: &LiveOperations) -> Vec<String> {
    session
        .applications
        .iter()
        .filter(|app| {
            live.contains(&app.id) || app.batch_id.as_deref().is_some_and(|id| live.contains(id))
        })
        .map(|app| app.id.clone())
        .collect()
}

fn snapshot(mut session: Session, root: &Path, live: &LiveOperations) -> Session {
    session.running_sends = Some(running_sends(&session, live));
    let other_turn = session
        .turns
        .iter()
        .any(|turn| turn.status == TurnStatus::Running && !live.contains(&turn.id))
        && Store::new(root)
            .turn_lease(&session.goal_id, false)
            .is_err_and(|error| error.code == "turn_in_progress");
    for turn in &mut session.turns {
        if turn.status == TurnStatus::Running && !live.contains(&turn.id) && !other_turn {
            turn.status = TurnStatus::Interrupted;
        }
        turn.completed_tools.clear();
        turn.finish_without_tools = false;
    }
    for batch in &mut session.batches {
        if batch.status == BatchStatus::Running && !live.contains(&batch.id) {
            batch.status = BatchStatus::Interrupted;
        }
    }
    for app in &mut session.applications {
        if app.status == DeliveryStatus::Uncertain && live.sending(&app.id) {
            app.status = DeliveryStatus::Sending;
        }
        if app.status == DeliveryStatus::Approved
            && app.batch_id.as_deref().is_some_and(|id| {
                session
                    .batches
                    .iter()
                    .any(|batch| batch.id == id && batch.status != BatchStatus::Running)
            })
        {
            app.status = DeliveryStatus::Revoked;
        }
    }
    let application = session.applications.last();
    let status = application.map(|app| app.status);
    let sent = status == Some(DeliveryStatus::Sent);
    let search = session.context.selected_vacancy_id.is_some() || !session.vacancies.is_empty();
    let actionable_vacancy = session
        .context
        .selected_vacancy_id
        .as_deref()
        .is_some_and(|id| !tools::is_manual_vacancy(id))
        || session
            .vacancies
            .iter()
            .any(|vacancy| !tools::is_manual_vacancy(&vacancy.id));
    let assessed = session
        .assessment
        .as_ref()
        .is_some_and(|item| !item.findings.is_empty());
    let packet = session
        .packet
        .as_ref()
        .is_some_and(|item| item.operation_id.is_some());
    let approved = matches!(
        status,
        Some(
            DeliveryStatus::Approved
                | DeliveryStatus::Sending
                | DeliveryStatus::Uncertain
                | DeliveryStatus::Sent
                | DeliveryStatus::NotSent
        )
    );
    let uncertain = status == Some(DeliveryStatus::Uncertain);
    session.plan = vec![
        Step {
            id: "search",
            label: "Find a vacancy",
            status: if search { "complete" } else { "ready" },
            detail: if search {
                "The goal has saved vacancy evidence."
            } else {
                "Search saved vacancies or review an external search."
            },
        },
        Step {
            id: "assessment",
            label: "Assess the evidence",
            status: if assessed {
                "complete"
            } else if actionable_vacancy {
                "ready"
            } else {
                "pending"
            },
            detail: if assessed {
                "Source-bound findings are available."
            } else if search && !actionable_vacancy {
                "Manually entered listings need verified evidence before assessment."
            } else {
                "Select a saved vacancy and check its evidence."
            },
        },
        Step {
            id: "materials",
            label: "Review application materials",
            status: if packet {
                "complete"
            } else if actionable_vacancy {
                "ready"
            } else {
                "pending"
            },
            detail: if packet {
                "An exact packet version is available."
            } else if search && !actionable_vacancy {
                "Manually entered listings need verified evidence before preparing materials."
            } else {
                "Prepare materials grounded in confirmed facts."
            },
        },
        Step {
            id: "mandate",
            label: "Approve an application",
            status: if approved {
                "complete"
            } else if packet || application.is_some() {
                "ready"
            } else {
                "pending"
            },
            detail: if approved {
                "The exact application was approved."
            } else {
                "Review the account, recipient, message and attachments."
            },
        },
        Step {
            id: "delivery",
            label: "Deliver the approved application",
            status: if sent {
                "complete"
            } else if uncertain {
                "blocked"
            } else if status == Some(DeliveryStatus::Approved) {
                "ready"
            } else {
                "pending"
            },
            detail: if sent {
                "The connector accepted the application."
            } else if uncertain {
                "Check the original attempt without sending it again."
            } else {
                "Send only an application with a current mandate."
            },
        },
        Step {
            id: "followup",
            label: "Record a follow-up",
            status: if application.is_some_and(|app| app.followup.is_some()) {
                "complete"
            } else if sent {
                "ready"
            } else {
                "pending"
            },
            detail: if sent {
                "Record a reply or reminder for the sent application."
            } else {
                "Follow-up starts after the application is confirmed."
            },
        },
    ];
    session
}

fn with_earlier_sends(mut session: Session, held: &[String]) -> Session {
    let running = session.running_sends.get_or_insert_default();
    for app in &session.applications {
        if held.contains(&app.id) && !running.contains(&app.id) {
            running.push(app.id.clone());
        }
    }
    session
}

fn update(root: &Path, mail: &impl Mail, input: UpdateInput) -> Result<Session> {
    use UpdateAction::*;
    let action = |tx: &rusqlite::Transaction<'_>, session: &mut Session| {
        let (kind, detail) = match &input.action {
            SaveContext { note } => {
                session.context.note = text(note, 2000, true, true)?;
                ("context_saved", "The decision note is saved for this goal.")
            }
            SearchSavedVacancies { terms } => {
                session.vacancies = tools::search(root, &input.goal_id, terms)?;
                (
                    "vacancies_searched",
                    "The search covered saved vacancies for this goal.",
                )
            }
            RecordVacancySearch { vacancy_id } => {
                tools::record(root, session, vacancy_id)?;
                (
                    "vacancy_selected",
                    "Kareero joined a saved vacancy and its source to this goal.",
                )
            }
            AssessVacancy {
                vacancy_id,
                criteria,
            } => {
                tools::assess(root, session, vacancy_id, criteria.as_deref())?;
                (
                    "vacancy_assessed",
                    "The assessment uses current vacancy evidence.",
                )
            }
            PrepareMaterials { vacancy_id } => {
                tools::prepare(root, session, vacancy_id)?;
                (
                    "materials_prepared",
                    "The draft uses confirmed profile facts and awaits review.",
                )
            }
            UseReviewedPacket {
                vacancy_id,
                packet_operation_id,
            } => {
                tools::use_packet(root, session, vacancy_id, packet_operation_id)?;
                (
                    "packet_selected",
                    "Kareero bound the exact saved packet version.",
                )
            }
            ReviewApplication {
                account_id,
                account_generation,
                recipient,
                subject,
                body,
                campaign_packet,
                panta_packet,
            } => {
                let source = delivery::review(
                    root,
                    session,
                    mail,
                    delivery::MailDraft {
                        account_id,
                        account_generation,
                        recipient,
                        subject,
                        body,
                        campaign_packet: campaign_packet.as_deref(),
                        panta_packet: panta_packet.as_deref(),
                    },
                )?;
                // A review only tells the person early. One which would ask a
                // question is shown, and approval asks it.
                if let Err(error) = employer_exclusions::check(
                    root,
                    tx,
                    &source,
                    employer_exclusions::Contact {
                        recipient: Some(&delivery::address(recipient)?),
                        mode: employer_exclusions::Mode::Reviewed,
                    },
                ) && !matches!(
                    error.code,
                    employer_exclusions::NEEDS_ANSWER | employer_exclusions::UNKNOWN
                ) {
                    return Err(error);
                }
                (
                    "application_reviewed",
                    "The application is ready for an explicit mandate.",
                )
            }
            ApproveApplication {
                application_id,
                review_digest,
            } => {
                let source = delivery::approve(
                    root,
                    &input.goal_id,
                    session,
                    mail,
                    application_id,
                    review_digest,
                )?;
                employer_exclusions::check(
                    root,
                    tx,
                    &source,
                    employer_exclusions::Contact {
                        recipient: Some(&session.application(application_id)?.review.recipient),
                        mode: employer_exclusions::Mode::Reviewed,
                    },
                )?;
                (
                    "application_approved",
                    "The person approved one exact application.",
                )
            }
            RevokeApplication {
                application_id,
                mandate_id,
            } => {
                delivery::revoke(session, application_id, mandate_id)?;
                (
                    "application_revoked",
                    "The person revoked the application mandate.",
                )
            }
            SaveFollowup {
                application_id,
                note,
                reminder_on,
            } => {
                delivery::followup(session, application_id, note, reminder_on.clone())?;
                ("followup_saved", "Kareero saved the local follow-up.")
            }
            RecordEmployerReply { .. } => {
                employer_replies::record(tx, session, &input)?;
                (
                    "employer_reply_recorded",
                    "The person saved a local employer response.",
                )
            }
        };
        session.event(kind, detail)
    };
    let store = Store::new(root);
    let report = matches!(&input.action, RecordEmployerReply { .. });
    let change = if report {
        // An accepted attempt necessarily lives in an existing store. Refusal
        // on a never-created goal doesn't initialize a new database.
        store.apply_existing(input.request(), "update", &input, action)
    } else {
        store.apply(input.request(), "update", &input, action)
    }
    .map_err(|refusal| excluded_first(root, &input, refusal))?;
    if report {
        employer_replies::confirms_request(&change.session, &input)?;
    }
    Ok(change.session)
}

/// A review or approval refused for its vacancy names an excluded employer first.
fn excluded_first(root: &Path, input: &UpdateInput, refusal: AgentError) -> AgentError {
    match &input.action {
        UpdateAction::ReviewApplication {
            recipient,
            campaign_packet: Some(packet),
            ..
        } => employer_exclusions::named_first(
            root,
            &packet.operation,
            delivery::address(recipient).ok().as_deref(),
            refusal,
        ),
        UpdateAction::ApproveApplication { application_id, .. } => {
            delivery::excluded_application_first(root, &input.goal_id, application_id, refusal)
        }
        _ => refusal,
    }
}

struct LocalModelAdapter<'a> {
    root: &'a Path,
    goal: &'a str,
}
impl LocalModelAdapter<'_> {
    fn selection(&self, id: &str, generation: &str) -> Result<LocalModel> {
        let (model, selected_generation) =
            model_proposals::preference_selection(self.root, self.goal)
                .map_err(|_| AgentError::new("model_unavailable"))?
                .ok_or(AgentError::new("model_unavailable"))?;
        if model.identity != id || selected_generation != generation {
            return Err(AgentError::new("model_changed"));
        }
        Ok(model)
    }
}
impl Model for LocalModelAdapter<'_> {
    fn check(&self, goal: &str, id: &str, generation: &str) -> Result<()> {
        if self.goal != goal {
            return Err(AgentError::new("model_changed"));
        }
        self.selection(id, generation).map(|_| ())
    }

    async fn complete(
        &self,
        request: ModelRequest,
    ) -> std::result::Result<ModelReply, ModelFailure> {
        let selected = self
            .selection(&request.model_id, &request.generation)
            .map_err(|_| ModelFailure::Unavailable)?;
        let mut server = ModelServer::new(selected.port).map_err(|_| ModelFailure::Unavailable)?;
        let observed = server
            .inspect()
            .await
            .map_err(|_| ModelFailure::Disconnected)?;
        if observed != selected
            || self
                .selection(&request.model_id, &request.generation)
                .as_ref()
                != Ok(&selected)
        {
            return Err(ModelFailure::Unavailable);
        }
        let reply = server
            .goal_agent_completion(
                &selected,
                request.system,
                &request.context,
                request.max_output_tokens,
                request.reply_only,
            )
            .await
            .map_err(|code| {
                if code == "unavailable" {
                    ModelFailure::Disconnected
                } else {
                    ModelFailure::InvalidOutput
                }
            })?;
        turns::decode_local_reply(&reply, request.reply_only)
    }
}

pub(crate) use types::Session as PersonSession;

/// The accepted person-operated Agent view reads the same session as the ordinary native route.
pub(crate) fn original_person_session(root: &Path, id: &str) -> Result<PersonSession> {
    // The ordinary view and its optional retained admission may request the same
    // history concurrently. Keep their original pathname/handle reads serial.
    static READING: Mutex<()> = Mutex::new(());
    let _reading = READING.lock().map_err(|_| unavailable())?;
    let session = Store::new(root).read(id)?;
    if session.goal_id == id {
        Ok(session)
    } else {
        Err(unavailable())
    }
}

pub(crate) fn present_person_session(
    session: PersonSession,
    root: &Path,
    live: &LiveOperations,
    held_before_reading: &[String],
) -> PersonSession {
    with_earlier_sends(snapshot(session, root, live), held_before_reading)
}

fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_local_data_dir().map_err(|_| unavailable())
}

#[tauri::command]
pub(crate) async fn get_goal_agent_choices(
    app: AppHandle,
    input: ReadInput,
) -> Result<providers::Choices> {
    let root = directory(&app)?;
    local(move || {
        tools::goal(&root, &input.goal_id)?;
        Connections::new(&root, &input.goal_id).choices()
    })
    .await
}

async fn local<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| unavailable())?
}

fn captured_packet_attachments(
    root: &Path,
    input: CapturedPacketAttachmentsInput,
) -> Result<CapturedPacketAttachments> {
    captured_packet_attachments_checked(root, input, || {})
}

fn captured_packet_attachments_checked(
    root: &Path,
    input: CapturedPacketAttachmentsInput,
    after_read: impl FnOnce(),
) -> Result<CapturedPacketAttachments> {
    let (documents, attachments) = checked_captured_documents(root, &input, after_read)?;
    Ok(CapturedPacketAttachments {
        packet: documents.version,
        attachments: attachments.into(),
    })
}

fn checked_captured_documents(
    root: &Path,
    input: &CapturedPacketAttachmentsInput,
    after_read: impl FnOnce(),
) -> Result<(VersionDocuments, [Attachment; 2])> {
    let operation = &input.operation;
    if input.version == 0
        || operation.digest.len() != 64
        || !operation
            .digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(AgentError::new("validation"));
    }
    tools::goal(root, &operation.goal_id)?;
    if !operation.vacancy_id.starts_with("browser:") {
        return Err(AgentError::new("invalid_selection"));
    }
    let docs = tools::documents(
        root,
        &operation.goal_id,
        &operation.vacancy_id,
        &operation.operation_id,
    )?;
    if docs.version.operation != *operation || docs.version.version != input.version {
        return Err(AgentError::new("stale_packet"));
    }
    let reviewed = &docs.version.reviewed;
    if reviewed.source.provider != "Browser"
        || reviewed.source.browser_observation.is_none()
        || reviewed.source.reference_state != "attached"
    {
        return Err(AgentError::new("invalid_selection"));
    }
    if reviewed.draft.facts.len() != reviewed.facts.len()
        || reviewed
            .draft
            .facts
            .iter()
            .zip(&reviewed.facts)
            .any(|(wording, fact)| wording.id != fact.id || wording.revision != fact.revision)
    {
        return Err(AgentError::new("stale_fact"));
    }
    let attachments = delivery::captured_attachment_receipts(&docs);
    if attachments
        .iter()
        .any(|file| file.bytes == 0 || file.bytes as u64 > 9_007_199_254_740_991)
    {
        return Err(unavailable());
    }
    after_read();
    tools::recheck_documents(root, &docs.version)?;
    Ok((docs, attachments))
}

#[tauri::command]
pub(crate) async fn get_captured_packet_attachments(
    app: AppHandle,
    input: CapturedPacketAttachmentsInput,
) -> Result<CapturedPacketAttachments> {
    let root = directory(&app)?;
    local(move || captured_packet_attachments(&root, input)).await
}

#[tauri::command]
pub(crate) async fn get_goal_agent_session(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: ReadInput,
) -> Result<Session> {
    let root = directory(&app)?;
    let work_root = root.clone();
    // A send which ends while the session is read must still count as running.
    let held = live.keys();
    let session = local(move || {
        tools::goal(&work_root, &input.goal_id)?;
        original_person_session(&work_root, &input.goal_id)
    })
    .await?;
    Ok(present_person_session(session, &root, &live, &held))
}

#[tauri::command]
pub(crate) async fn update_goal_agent_session(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: UpdateInput,
) -> Result<Session> {
    let root = directory(&app)?;
    let work_root = root.clone();
    let session = local(move || {
        tools::goal(&work_root, &input.goal_id)?;
        let goal = input.goal_id.clone();
        update(&work_root, &Connections::new(&work_root, &goal), input)
    })
    .await?;
    Ok(snapshot(session, &root, &live))
}

#[tauri::command]
pub(crate) async fn send_goal_agent_application(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: SendInput,
) -> Result<Session> {
    let root = directory(&app)?;
    tools::goal(&root, &input.goal_id)?;
    let goal = input.goal_id.clone();
    Ok(snapshot(
        delivery::send(&root, &live, &Connections::new(&root, &goal), input).await?,
        &root,
        &live,
    ))
}

#[tauri::command]
pub(crate) async fn reconcile_goal_agent_application(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: ReconcileInput,
) -> Result<Session> {
    let root = directory(&app)?;
    tools::goal(&root, &input.goal_id)?;
    let goal = input.goal_id.clone();
    Ok(snapshot(
        delivery::reconcile(&root, &live, &Connections::new(&root, &goal), input).await?,
        &root,
        &live,
    ))
}

#[tauri::command]
pub(crate) async fn authorize_and_send_goal_agent_applications(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: BatchInput,
) -> Result<Session> {
    let root = directory(&app)?;
    tools::goal(&root, &input.goal_id)?;
    let goal = input.goal_id.clone();
    Ok(snapshot(
        delivery::batch(&root, &live, &Connections::new(&root, &goal), input).await?,
        &root,
        &live,
    ))
}

#[tauri::command]
pub(crate) async fn stop_goal_agent_application_batch(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: StopBatchInput,
) -> Result<Session> {
    let root = directory(&app)?;
    let work_root = root.clone();
    let session = local(move || {
        tools::goal(&work_root, &input.goal_id)?;
        delivery::stop_batch(&work_root, input)
    })
    .await?;
    Ok(snapshot(session, &root, &live))
}

#[tauri::command]
pub(crate) async fn run_goal_agent_turn(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: RunTurnInput,
) -> Result<Session> {
    let root = directory(&app)?;
    tools::goal(&root, &input.goal_id)?;
    let goal = input.goal_id.clone();
    let model = Connections::new(&root, &goal);
    Ok(snapshot(
        turns::run(&root, &live, &model, input).await?,
        &root,
        &live,
    ))
}

#[tauri::command]
pub(crate) async fn control_goal_agent_turn(
    app: AppHandle,
    live: State<'_, LiveOperations>,
    input: ControlTurnInput,
) -> Result<Session> {
    let root = directory(&app)?;
    tools::goal(&root, &input.goal_id)?;
    let goal = input.goal_id.clone();
    let model = Connections::new(&root, &goal);
    Ok(snapshot(
        turns::control(&root, &live, &model, input).await?,
        &root,
        &live,
    ))
}
