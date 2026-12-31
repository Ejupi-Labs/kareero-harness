//! Whether the Linux password store can save, with a time limit on its unlock
//! window. Saving and reading of connections stay with the keyring library,
//! which waits for that window without a limit.
use std::collections::HashMap;

use dbus_secret_service::{Collection, EncryptionType, Error, SecretService};
use uuid::Uuid;

use crate::vault::StoreProblem;

/// How long an unlock window may stay unanswered.
pub(crate) const PROMPT_SECONDS: u64 = 120;

pub(crate) fn unlock(prompt_seconds: u64) -> Result<(), StoreProblem> {
    let service = connect(prompt_seconds)?;
    unlocked(&service).map(drop)
}

/// Save a random test value in the default keyring and remove it.
pub(crate) fn check(prompt_seconds: u64, owner: &str) -> Result<(), StoreProblem> {
    let service = connect(prompt_seconds)?;
    let keyring = unlocked(&service)?;
    let name = format!("store-check-{}", Uuid::new_v4());
    let item = keyring
        .create_item(
            "Kareero password store check",
            HashMap::from([("service", owner), ("username", name.as_str())]),
            Uuid::new_v4().as_bytes(),
            false,
            "text/plain",
        )
        .map_err(|error| problem(&error))?;
    item.delete()
        .or_else(|_| item.delete())
        .map_err(|error| problem(&error))
}

fn connect(prompt_seconds: u64) -> Result<SecretService, StoreProblem> {
    SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, prompt_seconds).map_err(
        |error| match &error {
            Error::Dbus(cause)
                if cause.name() == Some("org.freedesktop.DBus.Error.AccessDenied") =>
            {
                StoreProblem::Locked
            }
            // Without an open session there is no store to speak of.
            _ => match problem(&error) {
                StoreProblem::TimedOut => StoreProblem::TimedOut,
                _ => StoreProblem::Missing,
            },
        },
    )
}

fn unlocked(service: &SecretService) -> Result<Collection<'_>, StoreProblem> {
    let keyring = service
        .get_default_collection()
        .map_err(|error| problem(&error))?;
    keyring.ensure_unlocked().map_err(|error| problem(&error))?;
    Ok(keyring)
}

fn problem(error: &Error) -> StoreProblem {
    match error {
        // No default keyring, or no store to ask.
        Error::NoResult | Error::Unavailable => StoreProblem::Missing,
        Error::Dbus(cause) => named(cause.name()),
        // Locked, a dismissed or unanswered unlock window, or another refusal.
        _ => StoreProblem::Locked,
    }
}

fn named(name: Option<&str>) -> StoreProblem {
    let Some(name) = name.and_then(|name| name.strip_prefix("org.freedesktop.DBus.Error.")) else {
        return StoreProblem::Locked;
    };
    match name {
        "NoReply" | "Timeout" | "TimedOut" => StoreProblem::TimedOut,
        "ServiceUnknown" | "NameHasNoOwner" | "FileNotFound" | "NoServer" | "Disconnected"
        | "NotSupported" => StoreProblem::Missing,
        name if name.starts_with("Spawn.") => StoreProblem::Missing,
        _ => StoreProblem::Locked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_store_error_has_its_cause() {
        for (error, cause) in [
            (Error::NoResult, StoreProblem::Missing),
            (Error::Unavailable, StoreProblem::Missing),
            (Error::Locked, StoreProblem::Locked),
            (Error::Prompt, StoreProblem::Locked),
            (Error::Parse, StoreProblem::Locked),
        ] {
            assert_eq!(problem(&error), cause, "{error:?}");
        }
        for (name, cause) in [
            ("NoReply", StoreProblem::TimedOut),
            ("ServiceUnknown", StoreProblem::Missing),
            ("Spawn.ExecFailed", StoreProblem::Missing),
            ("NotSupported", StoreProblem::Missing),
            ("AccessDenied", StoreProblem::Locked),
        ] {
            let name = format!("org.freedesktop.DBus.Error.{name}");
            assert_eq!(named(Some(&name)), cause, "{name}");
        }
        assert_eq!(named(None), StoreProblem::Locked);
    }
}
