//! Present a final order outcome. This display operation has no access to the
//! draft, its receipt, the document store or a caller-selected speech target.
use serde::{Deserialize, Serialize};
use tauri::{Runtime, WebviewWindow, ipc::InvokeBody};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Order {
    Unsaved,
    SavedOrderRestored,
    UnsavedRestoration,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OmissionUndoOrder {
    Unsaved,
    SavedOrderRestored,
}

#[derive(Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
enum Outcome {
    Moved {
        from: u8,
        position: u8,
        count: u8,
        order: Order,
    },
    Undone {
        from: u8,
        position: u8,
        count: u8,
        order: Order,
    },
    Unchanged {
        position: u8,
        count: u8,
    },
    SectionOmitted {},
    SectionOmissionUndone {
        position: u8,
        count: u8,
        order: OmissionUndoOrder,
    },
    SectionRestored {
        position: u8,
        count: u8,
    },
    SectionRestorationUndone {},
    Canceled {},
    RevisionSaved {
        revision: u32,
    },
    RevisionSuperseded {
        revision: u32,
    },
    RevisionHeadUnavailable {
        revision: u32,
    },
    SaveUnchanged {},
    SavePending {},
    SaveRefused {},
    SaveSuperseded {},
    SaveUnconfirmed {},
}

fn outcome_message(body: &InvokeBody) -> Result<String, ()> {
    let InvokeBody::Json(payload) = body else {
        return Err(());
    };
    let envelope = payload.as_object().filter(|map| map.len() == 1).ok_or(())?;
    let input = envelope.get("input").ok_or(())?;
    // Serde also accepts sequence representations and object-shaped unit
    // variants. This command admits only the documented JSON object and names.
    if !input.get("outcome").is_some_and(|name| name.is_string())
        || input.get("order").is_some_and(|name| !name.is_string())
    {
        return Err(());
    }
    let outcome = Outcome::deserialize(input).map_err(|_| ())?;
    let valid_position = |rank, count| count <= 32 && (1..=count).contains(&rank);
    let valid_move = |rank, count| count >= 2 && valid_position(rank, count);
    use Outcome::*;
    Ok(match outcome {
        Moved {
            from,
            position,
            count,
            ref order,
        }
        | Undone {
            from,
            position,
            count,
            ref order,
        } if valid_move(from, count) && valid_move(position, count) && from != position => {
            let state = match order {
                Order::Unsaved => "Unsaved order.",
                Order::SavedOrderRestored => "Saved order restored.",
                Order::UnsavedRestoration => "Unsaved restoration.",
            };
            if matches!(outcome, Undone { .. }) {
                format!(
                    "Move undone. Section from position {from} is now at position {position} of {count}. {state}"
                )
            } else {
                format!(
                    "Section from position {from} moved to position {position} of {count}. {state}"
                )
            }
        }
        Unchanged { position, count } if valid_move(position, count) => {
            format!("Section stayed at position {position} of {count}.")
        }
        SectionOmitted {} => "Section omitted from this CV. Unsaved change.".into(),
        SectionOmissionUndone {
            position,
            count,
            order,
        } if valid_position(position, count) => {
            let state = match order {
                OmissionUndoOrder::Unsaved => "Unsaved order.",
                OmissionUndoOrder::SavedOrderRestored => "Saved order restored.",
            };
            format!("Section returned to position {position} of {count}. {state}")
        }
        SectionRestored { position, count } if valid_position(position, count) => {
            format!("Section restored to position {position} of {count}. Unsaved change.")
        }
        SectionRestorationUndone {} => "Section remains omitted. Saved order restored.".into(),
        Canceled {} => "Move canceled.".into(),
        RevisionSaved { revision } if revision >= 2 => format!("Saved revision {revision}."),
        RevisionSuperseded { revision } if revision >= 2 => {
            format!("Saved revision {revision}. A newer revision is current.")
        }
        RevisionHeadUnavailable { revision } if revision >= 2 => {
            format!("Saved revision {revision}. The current draft could not be refreshed.")
        }
        SaveUnchanged {} => "Order unchanged.".into(),
        SavePending {} => "This order save is pending.".into(),
        SaveRefused {} => "The order was refused.".into(),
        SaveSuperseded {} => "The saved order changed. Compare both orders.".into(),
        SaveUnconfirmed {} => "The order save is unconfirmed.".into(),
        _ => return Err(()),
    })
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Disposition {
    Unsupported,
    #[cfg(target_os = "linux")]
    Retired,
    #[cfg(target_os = "linux")]
    Dispatched,
}

#[tauri::command]
pub(crate) fn announce_cv_order_outcome<R: Runtime>(
    window: WebviewWindow<R>,
    request: tauri::ipc::Request<'_>,
) -> Result<Disposition, ()> {
    if window.label() != "main" {
        return Err(());
    }
    let message = outcome_message(request.body())?;
    #[cfg(target_os = "linux")]
    return Ok(linux::announce(&window, &message));

    #[cfg(not(target_os = "linux"))]
    {
        drop(message);
        Ok(Disposition::Unsupported)
    }
}
