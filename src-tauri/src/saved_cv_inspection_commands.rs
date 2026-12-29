//! User-owned inspection record checks and workspace setup for one saved Word version.

#[path = "saved_cv_inspection_consent.rs"]
mod consent;
#[path = "saved_cv_page_commands.rs"]
mod pages;
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) use pages::request as inspect_page_request;
#[path = "saved_cv_passage_commands.rs"]
pub(crate) mod passage_actions;

use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::workspace_birth::ordinary::inspection::{
            self, Failure, ParentSeal, Record, Status,
        },
    },
    campaign_materials::draft_order::saved_binding::Lookup,
    saved_cv_inspection::contract::SavedBinding,
    saved_goal_entries::{Caller, Entries, InspectionOwner},
};
pub(crate) use consent::Offers;
use consent::{Confirmation, Proof, Proposal};
use serde::Serialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::{Manager, Runtime, State, WebviewWindow, async_runtime::spawn_blocking};
use uuid::Uuid;

#[derive(Clone, Copy, Serialize)]
pub(crate) enum Reason {
    #[serde(rename = "reference_unavailable")]
    Reference,
    #[serde(rename = "workspace_unavailable")]
    Workspace,
    #[serde(rename = "original_save_unavailable")]
    OriginalSave,
    #[serde(rename = "inspection_unavailable")]
    Inspection,
}

#[derive(Serialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Reply {
    SetupAvailable {
        binding: Box<SavedBinding>,
    },
    Uninspected {
        binding: Box<SavedBinding>,
    },
    Reserved {
        binding: Box<SavedBinding>,
    },
    Recorded {
        binding: Box<SavedBinding>,
    },
    PagesAvailable {
        binding: Box<SavedBinding>,
        view_id: Uuid,
        reservation_digest: String,
    },
    Prepared {
        binding: Box<SavedBinding>,
        workspace: String,
        confirmation_id: Uuid,
    },
    SetupComplete {
        binding: Box<SavedBinding>,
        confirmation_id: Uuid,
    },
    Cancelled {
        confirmation_id: Uuid,
    },
    Unconfirmed {
        reason: Reason,
    },
}

impl From<Failure> for Reason {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Workspace => Self::Workspace,
            Failure::OriginalSave => Self::OriginalSave,
            Failure::Inspection => Self::Inspection,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Prepare,
    Confirm(Uuid),
    Cancel(Uuid),
}

fn confirmation_uuid(input: &Value) -> Option<Uuid> {
    let code = input.as_str()?;
    if code.len() != 36 {
        return None;
    }
    let id = Uuid::parse_str(code).ok()?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || id.to_string() != code
    {
        return None;
    }
    Some(id)
}

fn parse_action(input: &Value) -> Option<(Action, &Value)> {
    let object = input.as_object()?;
    let reference = object.get("reference")?;
    let action = match (object.get("action")?.as_str()?, object.len()) {
        ("prepare", 2) => Action::Prepare,
        (verb @ ("confirm" | "cancel"), 3) => {
            let id = confirmation_uuid(object.get("confirmationId")?)?;
            if verb == "confirm" {
                Action::Confirm(id)
            } else {
                Action::Cancel(id)
            }
        }
        _ => return None,
    };
    Some((action, reference))
}

fn workspace_name(profile: &Path) -> Option<&str> {
    let text = profile.to_str()?;
    (profile.is_absolute() && text.len()<=4096 && !text.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })).then_some(text)
}

struct Selected {
    workspace: PathBuf,
    owner: InspectionOwner,
    entries: Arc<Entries>,
    lookup: Lookup,
}

impl Selected {
    fn open(
        workspace: PathBuf,
        window: &str,
        entries: &Arc<Entries>,
        reference: &Value,
    ) -> Result<Self, Reason> {
        if window != "main" {
            return Err(Reason::Workspace);
        }
        let lookup = Lookup::parse(window, reference).map_err(|_| Reason::Reference)?;
        let caller = Caller {
            profile: workspace,
            window: window.to_owned(),
        };
        let owner = entries
            .inspection_owner(&caller, lookup.goal_id())
            .ok_or(Reason::Workspace)?;
        Ok(Self {
            workspace: caller.profile,
            lookup,
            owner,
            entries: Arc::clone(entries),
        })
    }

    fn live(&self) -> bool {
        self.owner.current(&self.entries)
    }

    fn verify(&self) -> Result<(), Reason> {
        self.owner
            .verified(&self.entries)
            .then_some(())
            .ok_or(Reason::Workspace)
    }

    async fn read(self: &Arc<Self>, proposal: Option<Arc<Proposal>>) -> Result<Record, Reason> {
        let selected = Arc::clone(self);
        let record = spawn_blocking(move || {
            selected.verify()?;
            let live =
                || selected.live() && proposal.as_ref().is_none_or(|p| p.permission.current());
            let record = inspection::check(&selected.workspace, &selected.lookup, &live)?;
            selected.verify()?;
            Ok::<_, Reason>(record)
        })
        .await
        .map_err(|_| Reason::Inspection)??;
        self.release(&record)?;
        Ok(record)
    }

    // Only physical witnesses are retained over the worker boundary. No store or lock.
    fn release(&self, record: &Record) -> Result<(), Reason> {
        (self.live()
            && {
                #[cfg(test)]
                {
                    inspection::released_read_tests::at_release(record)
                }
                #[cfg(not(test))]
                {
                    record.seal.current()
                }
            }
            && self.live())
        .then_some(())
        .ok_or(Reason::Workspace)
    }

    async fn check(self: Arc<Self>) -> Result<Reply, Reason> {
        self.report(self.read(None).await?)
    }

    fn report(&self, record: Record) -> Result<Reply, Reason> {
        let binding = Box::new(record.binding);
        match record.state {
            Status::SetupAvailable if workspace_name(&self.workspace).is_some() => {
                Ok(Reply::SetupAvailable { binding })
            }
            Status::SetupAvailable => Err(Reason::Workspace),
            Status::Uninspected => Ok(Reply::Uninspected { binding }),
            Status::Reserved => Ok(Reply::Reserved { binding }),
            Status::Recorded => Ok(Reply::Recorded { binding }),
        }
    }

    async fn prepare(self: &Arc<Self>, proposal: &Arc<Proposal>) -> Result<Reply, Reason> {
        let workspace = workspace_name(&self.workspace)
            .ok_or(Reason::Workspace)?
            .to_owned();
        let record = self.read(Some(Arc::clone(proposal))).await?;
        if record.state != Status::SetupAvailable || !proposal.permission.current() {
            return Err(Reason::Inspection);
        }
        let binding = Box::new(record.binding.clone());
        proposal
            .proof
            .set(Proof {
                binding: record.binding,
                seal: record.seal,
            })
            .map_err(|_| Reason::Inspection)?;
        if !self.live() || !proposal.permission.current() {
            return Err(Reason::Workspace);
        }
        Ok(Reply::Prepared {
            binding,
            workspace,
            confirmation_id: proposal.id,
        })
    }

    async fn confirm(self: &Arc<Self>, proposal: &Arc<Proposal>) -> Result<Reply, Reason> {
        let selected = Arc::clone(self);
        let pending = Arc::clone(proposal);
        let record = spawn_blocking(move || {
            selected.verify()?;
            let proof = pending.proof.get().ok_or(Reason::Inspection)?;
            let consent = Confirmation {
                proposal: &pending,
                entries: &selected.entries,
            };
            let record = inspection::setup(
                &selected.workspace,
                &selected.lookup,
                &proof.seal,
                &proof.binding,
                &consent,
            )?;
            if record.state != Status::Uninspected || record.binding != proof.binding {
                return Err(Reason::Inspection);
            }
            selected.verify()?;
            Ok::<_, Reason>(record)
        })
        .await
        .map_err(|_| Reason::Inspection)??;
        self.release(&record)?;
        if !proposal.permission.current() {
            return Err(Reason::Inspection);
        }
        Ok(Reply::SetupComplete {
            binding: Box::new(record.binding),
            confirmation_id: proposal.id,
        })
    }

    async fn withdraw(&self, offers: &Offers, key: &str, id: Uuid) -> Result<(), Reason> {
        let pending = offers
            .matching(&self.owner, key, id)
            .ok_or(Reason::Inspection)?;
        let withdrawing = Arc::clone(&pending);
        let cancelled = spawn_blocking(move || withdrawing.permission.cancel())
            .await
            .unwrap_or(false);
        if !cancelled {
            return Err(Reason::Inspection);
        }
        offers.finish(&pending);
        if !self.live() {
            return Err(Reason::Workspace);
        }
        Ok(())
    }

    async fn setup(self: Arc<Self>, offers: &Arc<Offers>, action: Action) -> Result<Reply, Reason> {
        let key = self
            .lookup
            .reference_identity()
            .map_err(|_| Reason::Reference)?;
        match action {
            Action::Prepare => {
                let pending = offers
                    .start(self.owner.clone(), key)
                    .ok_or(Reason::Workspace)?;
                let result = self.prepare(&pending).await;
                if result.is_err() {
                    offers.finish(&pending);
                } else {
                    expire(offers, &pending);
                }
                result
            }
            Action::Confirm(id) => {
                let pending = offers
                    .matching(&self.owner, &key, id)
                    .ok_or(Reason::Inspection)?;
                if pending.proof.get().is_none() || !pending.permission.claim() {
                    return Err(Reason::Inspection);
                }
                let result = self.confirm(&pending).await;
                offers.finish(&pending);
                result
            }
            Action::Cancel(id) => {
                self.withdraw(offers, &key, id).await?;
                Ok(Reply::Cancelled {
                    confirmation_id: id,
                })
            }
        }
    }
}

fn expire(offers: &Arc<Offers>, pending: &Arc<Proposal>) {
    // Drop stale file witnesses even if the renderer disappears before Cancel.
    let weak = Arc::downgrade(offers);
    let token = Arc::downgrade(pending);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(consent::LIFETIME).await;
        if let (Some(offers), Some(pending)) = (weak.upgrade(), token.upgrade()) {
            offers.finish(&pending);
        }
    });
}

pub(crate) async fn inspect_request(
    root: PathBuf,
    window: &str,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    setup: bool,
    input: &Value,
) -> Reply {
    let discovery = (!setup).then(|| pages::parse_check(input)).flatten();
    let (action, reference) = if setup {
        let Some((action, reference)) = parse_action(input) else {
            return Reply::Unconfirmed {
                reason: Reason::Reference,
            };
        };
        (Some(action), reference)
    } else if let Some((_, reference)) = discovery {
        (None, reference)
    } else {
        (None, input)
    };
    let selected = match Selected::open(root, window, entries, reference) {
        Ok(selected) => Arc::new(selected),
        Err(reason) => return Reply::Unconfirmed { reason },
    };
    let result = match action {
        Some(action) => selected.setup(offers, action).await,
        None => match discovery {
            Some((request, reference)) => {
                pages::discover(selected, &offers.pages, request, reference).await
            }
            None => {
                offers
                    .pages
                    .clear_current(&selected.entries, &selected.owner);
                selected.check().await
            }
        },
    };
    result.unwrap_or_else(|reason| Reply::Unconfirmed { reason })
}

async fn invoke<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
    entries: &Arc<Entries>,
    offers: &Arc<Offers>,
    setup: bool,
) -> Reply {
    let Some(input) = super::saved_cv_reference_input(request.body()) else {
        return Reply::Unconfirmed {
            reason: Reason::Reference,
        };
    };
    let Ok(root) = super::root(window.app_handle()) else {
        return Reply::Unconfirmed {
            reason: Reason::Workspace,
        };
    };
    inspect_request(root, window.label(), entries, offers, setup, input).await
}

#[tauri::command]
pub(crate) async fn check_saved_campaign_cv_inspection<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
    entries: State<'_, Arc<Entries>>,
    offers: State<'_, Arc<Offers>>,
) -> Result<Reply, ()> {
    Ok(invoke(window, request, &entries, &offers, false).await)
}

#[tauri::command]
pub(crate) async fn setup_saved_campaign_cv_inspection<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
    entries: State<'_, Arc<Entries>>,
    offers: State<'_, Arc<Offers>>,
) -> Result<Reply, ()> {
    Ok(invoke(window, request, &entries, &offers, true).await)
}

#[tauri::command]
pub(crate) async fn read_saved_campaign_cv_pages<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
    entries: State<'_, Arc<Entries>>,
    offers: State<'_, Arc<Offers>>,
) -> Result<Option<Value>, ()> {
    let Some(input) = super::saved_cv_reference_input(request.body()) else {
        return Ok(None);
    };
    Ok(pages::request(
        || super::root(window.app_handle()).ok(),
        window.label(),
        &entries,
        &offers,
        input,
    )
    .await)
}

#[tauri::command]
pub(crate) async fn saved_campaign_cv_passages<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
    entries: State<'_, Arc<Entries>>,
    offers: State<'_, Arc<Offers>>,
) -> Result<passage_actions::Reply, ()> {
    use passage_actions::Reply::Unconfirmed;
    let Some(input) = super::saved_cv_reference_input(request.body()) else {
        return Ok(Unconfirmed {
            reason: Reason::Reference,
        });
    };
    let Ok(root) = super::root(window.app_handle()) else {
        return Ok(Unconfirmed {
            reason: Reason::Workspace,
        });
    };
    Ok(passage_actions::request(root, window.label(), &entries, &offers, input).await)
}

#[cfg(test)]
#[path = "saved_cv_inspection_command_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "saved_cv_passage_command_tests.rs"]
mod passage_tests;
