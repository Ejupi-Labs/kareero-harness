//! Native claim and result boundary for a human-reviewed Companion application.
//! The caller owns the current form witness and the one-use browser transport.
use super::material_claim::MaterialClaim;
use super::{
    companion_delivery::{ReviewedDocument, role_name},
    delivery_reports::{self, Answer, Route, Saved},
    employer_exclusions::{self, Contact},
    history,
    store::Store,
    types::*,
};
use crate::{
    campaign::{self, retained_browser::Reference},
    campaign_document_packet::{self, Operation},
    career_documents::VerifiedMember,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use time::OffsetDateTime;
use uuid::Uuid;

const APPROVAL_LIFETIME: i64 = 300;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Binding {
    pub reference: Reference,
    pub assessment_id: Uuid,
    pub inspection_id: Uuid,
    pub passive_digest: String,
    pub campaign_revision: i64,
    pub control_revision: i64,
    pub packet: Operation,
    pub destination_digest: String,
    pub form_digest: String,
    pub form_witness_digest: String,
    pub placement_digest: String,
    pub expires_at: i64,
}

impl Binding {
    pub(crate) fn digest(&self) -> Result<String> {
        let wire =
            serde_json::to_vec(&("companion-application-v1", self)).map_err(|_| unavailable())?;
        Ok(super::store::sha_hex(&wire))
    }

    fn validate(&self, goal: &str, at: i64) -> Result<()> {
        if self.reference.goal_id.to_string() != goal
            || self.campaign_revision < 1
            || self.control_revision < 0
            || self.expires_at <= at
            || self.expires_at > at.saturating_add(APPROVAL_LIFETIME)
            || [
                self.reference.goal_id,
                self.reference.campaign_id,
                self.reference.operation_id,
                self.reference.verification_id,
                self.assessment_id,
                self.inspection_id,
                self.packet.packet_version_id,
            ]
            .iter()
            .any(|id| id.get_version_num() != 4)
            || [
                &self.packet.review_digest,
                &self.passive_digest,
                &self.destination_digest,
                &self.form_digest,
                &self.form_witness_digest,
                &self.placement_digest,
            ]
            .iter()
            .any(|hash| {
                hash.len() != 64
                    || !hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(AgentError::new("application_review_changed"));
        }
        Ok(())
    }

    pub(super) fn materials(
        &self,
        root: &Path,
    ) -> Result<(campaign_document_packet::Receipt, Vec<VerifiedMember>)> {
        // Asked first: the inspection check also refuses a changed or closed
        // posting, without saying which.
        match campaign::source_check::send_hold(
            root,
            self.reference.campaign_id,
            self.assessment_id,
            campaign::now(),
        ) {
            Ok(None) => {}
            Ok(Some(code)) => return Err(AgentError::new(code)),
            Err(_) => return Err(AgentError::new("application_review_changed")),
        }
        let inspection = campaign::application_channel::current_inspection(
            root,
            self.reference,
            self.assessment_id,
            self.inspection_id,
        )
        .map_err(|_| AgentError::new("application_review_changed"))?;
        if inspection.reference != self.reference
            || inspection.assessment_id != self.assessment_id
            || inspection.inspection_id != self.inspection_id
            || inspection.campaign_revision != self.campaign_revision
            || inspection.control_revision != self.control_revision
            || inspection.passive_digest != self.passive_digest
            || inspection.destination_digest != self.destination_digest
        {
            return Err(AgentError::new("application_review_changed"));
        }
        campaign::with_eligible_vacancy(
            root,
            self.reference.campaign_id,
            self.assessment_id,
            |eligible, observation| {
                if self.reference.goal_id != eligible.goal_id
                    || self.reference.verification_id != observation.verification_id
                {
                    return Err(campaign::Error::ReviewUnavailable);
                }
                campaign_document_packet::verify_for_claim(
                    root,
                    self.reference.campaign_id,
                    &self.packet,
                    eligible,
                    observation,
                )
            },
        )
        .map_err(|_| AgentError::new("application_review_changed"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    PlacementUncertain,
    Placed,
    PlacementStopped,
    Approved,
    Stopped,
    Uncertain,
    Confirmed,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ConfirmedEvidence {
    pub attempt_id: Uuid,
    pub review_digest: String,
    pub destination_digest: String,
    pub provider_reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_kind: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    pub attempt_id: Uuid,
    pub review_digest: String,
    pub binding: Binding,
    pub state: State,
    pub confirmation: Option<ConfirmedEvidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<ReviewedDocument>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub revision: u64,
    pub receipt: Option<Receipt>,
}

#[derive(Serialize)]
pub(crate) struct RequestBinding {
    pub request_id: Uuid,
    pub attempt_id: Uuid,
    pub expected_revision: u64,
    pub review_digest: String,
}

impl RequestBinding {
    fn request<'a>(&self, goal: &'a str, id: &'a str) -> Request<'a> {
        Request {
            goal,
            id,
            revision: self.expected_revision,
        }
    }
}

fn read_record(session: Session, attempt: Uuid) -> Status {
    Status {
        revision: session.revision,
        receipt: session
            .companion_applications
            .into_iter()
            .find(|row| row.attempt_id == attempt),
    }
}

fn lookup(session: &mut Session, attempt: Uuid) -> Result<&mut Receipt> {
    session
        .companion_applications
        .iter_mut()
        .find(|row| row.attempt_id == attempt)
        .ok_or(AgentError::new("application_not_found"))
}

fn current_time() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// Only the first committed placement reservation may release native bytes.
pub(crate) struct PlacementReservation {
    pub receipt: Receipt,
    pub members: Vec<VerifiedMember>,
}

pub(crate) fn reserve_placement(
    root: &Path,
    goal: &str,
    request: &RequestBinding,
    current: Binding,
    documents: Vec<ReviewedDocument>,
) -> Result<Option<PlacementReservation>> {
    let request_id = request.request_id.to_string();
    let key = request.request(goal, &request_id);
    let store = Store::new(root);
    let input = (request, &current, &documents);
    if store
        .replay(key, "reserve_companion_placement", &input)?
        .is_some()
    {
        return Ok(None);
    }
    current.validate(goal, current_time())?;
    if current.digest()? != request.review_digest {
        return Err(AgentError::new("application_review_changed"));
    }
    let change = campaign::with_application_claim(root, || {
        store.apply_with_materials(
            key,
            "reserve_companion_placement",
            &input,
            |tx, session, materials| {
                if session.companion_applications.len() >= 128
                    || session.companion_applications.iter().any(|row| {
                        row.attempt_id == request.attempt_id
                            || row.binding.form_witness_digest == current.form_witness_digest
                    })
                {
                    return Err(AgentError::new("request_conflict"));
                }
                uuid(&request.attempt_id.to_string())?;
                let (packet, members) = current.materials(root)?;
                *materials = MaterialClaim::from_files(root, &members)?;
                if documents.is_empty()
                    || documents.len() > packet.members().len()
                    || !documents.iter().any(|file| file.role == "cv")
                    || documents.iter().enumerate().any(|(index, file)| {
                        documents[..index].iter().any(|previous| {
                            previous.control_id == file.control_id
                                || previous.file_version_id == file.file_version_id
                        }) || !packet.members().iter().any(|member| {
                            member.file_version_id == file.file_version_id
                                && member.filename == file.filename
                                && member.content_digest == file.content_digest
                                && role_name(&member.role) == file.role
                        })
                    })
                {
                    return Err(AgentError::new("application_review_changed"));
                }
                // Reserved before any data leaves: nothing else applies for
                // this job until the person stops the form.
                history::claim_application(
                    root,
                    tx,
                    packet.source(),
                    &request.attempt_id.to_string(),
                    history::SubmissionChannel::Portal,
                    Contact::FORM,
                )?;
                let receipt = Receipt {
                    attempt_id: request.attempt_id,
                    review_digest: request.review_digest.clone(),
                    binding: current.clone(),
                    state: State::PlacementUncertain,
                    confirmation: None,
                    documents: documents.clone(),
                };
                session.companion_applications.push(receipt.clone());
                Ok(PlacementReservation { receipt, members })
            },
        )
    })
    .map_err(|_| AgentError::new("application_review_changed"))?
    .map_err(|refusal| employer_exclusions::named_first(root, &current.packet, None, refusal))?;
    Ok(change.effect)
}

/// Record a positive placement acknowledgement from the same live session.
pub(crate) fn complete_placement(
    root: &Path,
    goal: &str,
    attempt: Uuid,
    review_digest: &str,
    placement_digest: &str,
) -> Result<Status> {
    let (session, ()) = Store::new(root).checkpoint(goal, |_, session| {
        let item = lookup(session, attempt)?;
        if item.state != State::PlacementUncertain
            || item.review_digest != review_digest
            || item.binding.placement_digest != placement_digest
        {
            return Err(AgentError::new("application_review_changed"));
        }
        item.state = State::Placed;
        Ok(())
    })?;
    Ok(read_record(session, attempt))
}

/// Approve activation after the person reviews the completed placement.
pub(crate) fn approve(
    root: &Path,
    goal: &str,
    request: &RequestBinding,
    current: Binding,
) -> Result<Status> {
    let request_id = request.request_id.to_string();
    let key = request.request(goal, &request_id);
    let store = Store::new(root);
    let input = (request, &current);
    if let Some(session) = store.replay(key, "approve_companion_application", &input)? {
        return Ok(read_record(session, request.attempt_id));
    }
    current.validate(goal, current_time())?;
    if current.digest()? != request.review_digest {
        return Err(AgentError::new("application_review_changed"));
    }
    let change = campaign::with_application_claim(root, || {
        store.apply_with_materials(
            key,
            "approve_companion_application",
            &input,
            |tx, session, materials| {
                let item = lookup(session, request.attempt_id)?;
                if item.state != State::Placed
                    || item.review_digest != request.review_digest
                    || item.binding != current
                {
                    return Err(AgentError::new("application_review_changed"));
                }
                let (packet, members) = current.materials(root)?;
                // The form holds the person's data; an exclusion saved since
                // it was filled still stops the submission here.
                employer_exclusions::check(root, tx, packet.source(), Contact::FORM)?;
                *materials = MaterialClaim::from_files(root, &members)?;
                item.state = State::Approved;
                Ok(())
            },
        )
    })
    .map_err(|_| AgentError::new("application_review_changed"))?
    .map_err(|refusal| employer_exclusions::named_first(root, &current.packet, None, refusal))?;
    Ok(read_record(change.session, request.attempt_id))
}

/// Stop a filled form, with the person's answer whether they submitted it in the
/// browser themselves. It needs no browser session. A submission which Kareero
/// claimed is never stopped.
pub(crate) fn stop(
    root: &Path,
    goal: &str,
    request: &RequestBinding,
    answer: Answer,
) -> Result<Status> {
    let request_id = request.request_id.to_string();
    let attempt = request.attempt_id.to_string();
    // A form which may have been sent keeps its job reserved, also when an
    // earlier version filled it without a reservation. Only that one needs the
    // saved documents, so a failure to read them is not yet a refusal.
    let source = match status(root, goal, request.attempt_id)?.receipt {
        Some(row) if answer != Answer::NotSubmitted => {
            campaign_document_packet::check(root, &row.binding.packet)
                .ok()
                .flatten()
                .map(|saved| saved.source().clone())
        }
        _ => None,
    };
    let change = Store::new(root).apply(
        request.request(goal, &request_id),
        "stop_companion_application",
        &(request, answer),
        |tx, session| {
            let item = lookup(session, request.attempt_id)?;
            if item.review_digest != request.review_digest {
                return Err(AgentError::new("mandate_unavailable"));
            }
            super::store::ensure_history(tx)?;
            let stopped = match item.state {
                State::PlacementUncertain => State::PlacementStopped,
                State::Placed | State::Approved => State::Stopped,
                // Only a person's own report can be corrected. A claimed
                // submission has none.
                State::Uncertain
                    if matches!(
                        delivery_reports::read(tx, goal, &attempt)?,
                        Saved::Answered(Route::FilledForm, _)
                    ) =>
                {
                    State::Stopped
                }
                _ => return Err(AgentError::new("mandate_unavailable")),
            };
            let job = if answer == Answer::NotSubmitted {
                history::release_form(tx, &attempt)?;
                item.state = stopped;
                None
            } else {
                item.state = State::Uncertain;
                Some(history::reserve_form(tx, source.as_ref(), &attempt)?)
            };
            delivery_reports::add(tx, goal, &attempt, Route::FilledForm, answer, job)
        },
    )?;
    Ok(read_record(change.session, request.attempt_id))
}

/// Some is returned only to the caller that committed the first admission; an
/// exact replay is passive even if the previous caller did not return.
/// The caller checks the live form before entering this method and reads the
/// checked binding from memory. The transaction reopens the retained
/// inspection and packet before reserving. It never waits on the browser.
pub(crate) fn claim(
    root: &Path,
    goal: &str,
    request: &RequestBinding,
    read_current: impl FnOnce() -> Result<Binding>,
) -> Result<Option<Receipt>> {
    let request_id = request.request_id.to_string();
    let attempt_id = request.attempt_id.to_string();
    let request_key = request.request(goal, &request_id);
    let store = Store::new(root);
    if store
        .replay(request_key, "claim_companion_application", request)?
        .is_some()
    {
        return Ok(None);
    }
    let change = campaign::with_application_claim(root, || {
        store.apply_with_materials(
            request_key,
            "claim_companion_application",
            request,
            |tx, session, materials| {
                let item = lookup(session, request.attempt_id)?;
                if item.state != State::Approved || item.review_digest != request.review_digest {
                    return Err(AgentError::new("mandate_unavailable"));
                }
                let current = read_current()?;
                current.validate(goal, current_time())?;
                if current != item.binding || current.digest()? != request.review_digest {
                    return Err(AgentError::new("application_review_changed"));
                }
                let (packet, members) = current.materials(root)?;
                *materials = MaterialClaim::from_files(root, &members)?;
                history::claim_filled_form(root, tx, packet.source(), &attempt_id)?;
                item.state = State::Uncertain;
                Ok(item.clone())
            },
        )
    })
    .map_err(|_| AgentError::new("application_review_changed"))?
    .map_err(|refusal| {
        let saved = Store::new(root).read(goal).ok().and_then(|mut session| {
            lookup(&mut session, request.attempt_id)
                .ok()
                .map(|item| item.binding.packet.clone())
        });
        match saved {
            Some(packet) => employer_exclusions::named_first(root, &packet, None, refusal),
            None => refusal,
        }
    })?;
    Ok(change.effect)
}

/// The browser owner calls this only with a positively correlated site receipt.
/// An unconfirmed click, timeout or missing page leaves the original claim alone.
pub(crate) fn confirm(root: &Path, goal: &str, evidence: ConfirmedEvidence) -> Result<Receipt> {
    let attempt = evidence.attempt_id;
    match Store::new(root).checkpoint(goal, |tx, session| {
        let item = lookup(session, evidence.attempt_id)?;
        if item.review_digest != evidence.review_digest
            || item.binding.destination_digest != evidence.destination_digest
            || text(&evidence.provider_reference, 256, false, false).as_deref()
                != Ok(evidence.provider_reference.as_str())
        {
            return Err(AgentError::new("application_receipt_changed"));
        }
        if item.state == State::Confirmed && item.confirmation.as_ref() == Some(&evidence) {
            return Err(AgentError::new("application_receipt_already_saved"));
        }
        if item.state != State::Uncertain
            || !history::mark_portal_confirmed(tx, &evidence.attempt_id.to_string())?
        {
            return Err(AgentError::new("application_receipt_changed"));
        }
        item.state = State::Confirmed;
        item.confirmation = Some(evidence);
        Ok(item.clone())
    }) {
        Ok((_, item)) => Ok(item),
        Err(error) if error.code == "application_receipt_already_saved" => {
            status(root, goal, attempt)?.receipt.ok_or_else(unavailable)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn status(root: &Path, goal: &str, attempt: Uuid) -> Result<Status> {
    Ok(read_record(Store::new(root).read(goal)?, attempt))
}

/// What the person answered about a stopped form. A report which cannot be read
/// is not the same as none.
pub(super) fn report(root: &Path, goal: &str, attempt: Uuid) -> Saved {
    Store::new(root)
        .read_any_history(|db| {
            if db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))? < 2 {
                return Ok(Saved::None);
            }
            delivery_reports::read(db, goal, &attempt.to_string())
        })
        .map_or(Saved::Unreadable, |saved| saved.unwrap_or(Saved::None))
}

pub(super) fn packet_status(
    root: &Path,
    goal: Uuid,
    campaign_id: Uuid,
    assessment_id: Uuid,
    packet: &Operation,
) -> Result<Status> {
    let mut session = Store::new(root).read(&goal.to_string())?;
    session.companion_applications.retain(|row| {
        row.binding.reference.goal_id == goal
            && row.binding.reference.campaign_id == campaign_id
            && row.binding.assessment_id == assessment_id
            && row.binding.packet == *packet
    });
    let submission = session
        .companion_applications
        .iter()
        .rposition(|row| matches!(row.state, State::Uncertain | State::Confirmed));
    let receipt = submission
        .map(|index| session.companion_applications.swap_remove(index))
        .or_else(|| session.companion_applications.pop());
    Ok(Status {
        revision: session.revision,
        receipt,
    })
}
