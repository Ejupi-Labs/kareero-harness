//! Native commands accept positions, never document text or attribution.
use super::{
    Arc, Confirmation, Entries, Offers, PathBuf, Proposal, Reason, SavedBinding, Selected,
    Serialize, Uuid, Value, inspection::passages, spawn_blocking,
};
use crate::{
    campaign_materials::draft_order::saved_binding::ComparedParagraph,
    saved_cv_inspection::native_custody::{PassageConfirmation, PassagePositions},
};
use serde::Deserialize;

pub(super) enum Action {
    Read,
    Check(Uuid),
    Prepare,
    Confirm(Uuid, PassagePositions),
    Cancel(Uuid),
}

pub(super) fn parse(input: &Value) -> Option<(Action, &Value)> {
    let object = input.as_object()?;
    let reference = object.get("reference")?;
    let id = || super::confirmation_uuid(object.get("operationId")?);
    let action = match (object.get("action")?.as_str()?, object.len()) {
        ("read", 2) => Action::Read,
        ("prepare", 2) => Action::Prepare,
        ("check", 3) => Action::Check(id()?),
        ("cancel", 3) => Action::Cancel(id()?),
        ("confirm", 4) => {
            let code = id()?;
            let submitted = object.get("positions")?;
            for key in ["contact", "essential"] {
                if submitted.get(key)?.as_array()?.len() > 64 {
                    return None;
                }
            }
            let positions = PassagePositions::deserialize(submitted).ok()?;
            if !positions.valid() {
                return None;
            }
            Action::Confirm(code, positions)
        }
        _ => return None,
    };
    Some((action, reference))
}

#[derive(Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Reply {
    Read {
        binding: Box<SavedBinding>,
        paragraphs: Vec<ComparedParagraph>,
        confirmation: Option<PassageConfirmation>,
    },
    Prepared {
        binding: Box<SavedBinding>,
        paragraphs: Vec<ComparedParagraph>,
        previous: Option<PassageConfirmation>,
        operation_id: Uuid,
    },
    Checked {
        binding: Box<SavedBinding>,
        paragraphs: Vec<ComparedParagraph>,
        confirmation: PassageConfirmation,
    },
    Confirmed {
        binding: Box<SavedBinding>,
        paragraphs: Vec<ComparedParagraph>,
        confirmation: PassageConfirmation,
    },
    Cancelled {
        operation_id: Uuid,
    },
    Unconfirmed {
        reason: Reason,
    },
}

pub(super) fn key(reference: &str) -> String {
    format!("passages:{reference}")
}

impl Selected {
    async fn read_passages(
        self: &Arc<Self>,
        operation: Option<Uuid>,
        pending: Option<Arc<Proposal>>,
    ) -> Result<passages::Reading, Reason> {
        let selected = Arc::clone(self);
        let reading = spawn_blocking(move || {
            selected.verify()?;
            let live =
                || selected.live() && pending.as_ref().is_none_or(|p| p.permission.current());
            let reading = passages::read(&selected.workspace, &selected.lookup, operation, &live)?;
            selected.verify()?;
            Ok::<_, Reason>(reading)
        })
        .await
        .map_err(|_| Reason::Inspection)??;
        self.release(&reading.record)?;
        Ok(reading)
    }

    async fn prepare_passages(self: &Arc<Self>, pending: &Arc<Proposal>) -> Result<Reply, Reason> {
        let reading = self.read_passages(None, Some(Arc::clone(pending))).await?;
        pending
            .passages
            .set(reading.offer())
            .map_err(|_| Reason::Inspection)?;
        if !self.live() || !pending.permission.current() {
            return Err(Reason::Workspace);
        }
        Ok(Reply::Prepared {
            binding: Box::new(reading.record.binding),
            paragraphs: reading.matched.paragraphs,
            previous: reading.confirmation,
            operation_id: pending.id,
        })
    }

    async fn save_passages(
        self: &Arc<Self>,
        pending: &Arc<Proposal>,
        positions: PassagePositions,
    ) -> Result<Reply, Reason> {
        let selected = Arc::clone(self);
        let proposal = Arc::clone(pending);
        let reading = spawn_blocking(move || {
            selected.verify()?;
            let offer = proposal.passages.get().ok_or(Reason::Inspection)?;
            let permission = Confirmation {
                proposal: &proposal,
                entries: &selected.entries,
            };
            let reading = passages::save(
                &selected.workspace,
                &selected.lookup,
                offer,
                proposal.id,
                positions,
                &permission,
            )?;
            selected.verify()?;
            Ok::<_, Reason>(reading)
        })
        .await
        .map_err(|_| Reason::Inspection)??;
        self.release(&reading.record)?;
        if !pending.permission.current() {
            return Err(Reason::Inspection);
        }
        let confirmation = reading.confirmation.ok_or(Reason::Inspection)?;
        Ok(Reply::Confirmed {
            binding: Box::new(reading.record.binding),
            paragraphs: reading.matched.paragraphs,
            confirmation,
        })
    }

    async fn passages(
        self: Arc<Self>,
        offers: &Arc<Offers>,
        action: Action,
    ) -> Result<Reply, Reason> {
        let key = key(&self
            .lookup
            .reference_identity()
            .map_err(|_| Reason::Reference)?);
        match action {
            Action::Read => {
                let reading = self.read_passages(None, None).await?;
                Ok(Reply::Read {
                    binding: Box::new(reading.record.binding),
                    paragraphs: reading.matched.paragraphs,
                    confirmation: reading.confirmation,
                })
            }
            Action::Check(operation) => {
                let reading = self.read_passages(Some(operation), None).await?;
                Ok(Reply::Checked {
                    binding: Box::new(reading.record.binding),
                    paragraphs: reading.matched.paragraphs,
                    confirmation: reading.confirmation.ok_or(Reason::Inspection)?,
                })
            }
            Action::Prepare => {
                let pending = offers
                    .start(self.owner.clone(), key)
                    .ok_or(Reason::Workspace)?;
                let result = self.prepare_passages(&pending).await;
                if result.is_err() {
                    offers.finish(&pending);
                } else {
                    super::expire(offers, &pending);
                }
                result
            }
            Action::Confirm(operation, positions) => {
                let pending = offers
                    .matching(&self.owner, &key, operation)
                    .ok_or(Reason::Inspection)?;
                if pending.passages.get().is_none() || !pending.permission.claim() {
                    return Err(Reason::Inspection);
                }
                let result = self.save_passages(&pending, positions).await;
                offers.finish(&pending);
                result
            }
            Action::Cancel(operation_id) => {
                self.withdraw(offers, &key, operation_id).await?;
                Ok(Reply::Cancelled { operation_id })
            }
        }
    }
}

pub(crate) async fn request(
    root: PathBuf,
    window: &str,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    input: &Value,
) -> Reply {
    let Some((action, reference)) = parse(input) else {
        return Reply::Unconfirmed {
            reason: Reason::Reference,
        };
    };
    let selected = match Selected::open(root, window, entries, reference) {
        Ok(selected) => Arc::new(selected),
        Err(reason) => return Reply::Unconfirmed { reason },
    };
    selected
        .passages(offers, action)
        .await
        .unwrap_or_else(|reason| Reply::Unconfirmed { reason })
}
