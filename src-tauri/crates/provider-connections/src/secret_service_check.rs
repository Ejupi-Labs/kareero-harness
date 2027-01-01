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

/// Remove what was saved for `account`, unless that would need an unlock window.
/// A locked keyring can answer that it has no such entry, so it is refused first.
pub(crate) fn remove_unasked(owner: &str, account: &str) -> Result<(), StoreProblem> {
    // No unlock is asked for. A store which asks all the same has one second.
    let service = connect(1)?;
    let keyring = service
        .get_default_collection()
        .map_err(|error| problem(&error))?;
    if keyring.is_locked().map_err(|error| problem(&error))? {
        return Err(StoreProblem::Locked);
    }
    let found = service
        .search_items(HashMap::from([("service", owner), ("username", account)]))
        .map_err(|error| problem(&error))?;
    if !found.locked.is_empty() {
        return Err(StoreProblem::Locked);
    }
    found
        .unlocked
        .iter()
        .try_for_each(|item| item.delete())
        .map_err(|error| problem(&error))
}

/// The test entry has one name, so one left behind can be found and removed.
const CHECK_NAME: &str = "store-check";

/// Save a random test value in the default keyring and remove it.
pub(crate) fn check(prompt_seconds: u64, owner: &str) -> Result<(), StoreProblem> {
    let service = connect(prompt_seconds)?;
    let keyring = unlocked(&service)?;
    save_and_remove(&Keyring {
        keyring: &keyring,
        attributes: HashMap::from([("service", owner), ("username", CHECK_NAME)]),
    })
}

/// What the check does with the store.
trait TestEntries {
    fn save(&self) -> Result<(), StoreProblem>;
    /// Remove every test entry which is there.
    fn remove(&self) -> Result<(), StoreProblem>;
}

fn save_and_remove(store: &impl TestEntries) -> Result<(), StoreProblem> {
    // One left by an earlier attempt. The check does not depend on it.
    let _ = store.remove();
    let saved = store.save();
    // Also after a failed save: the store may have saved and answered late.
    let removed = store.remove().or_else(|_| store.remove());
    saved.and(removed)
}

struct Keyring<'a> {
    keyring: &'a Collection<'a>,
    attributes: HashMap<&'a str, &'a str>,
}

impl TestEntries for Keyring<'_> {
    fn save(&self) -> Result<(), StoreProblem> {
        self.keyring
            .create_item(
                "Kareero password store check",
                self.attributes.clone(),
                Uuid::new_v4().as_bytes(),
                true,
                "text/plain",
            )
            .map(drop)
            .map_err(|error| problem(&error))
    }

    fn remove(&self) -> Result<(), StoreProblem> {
        self.keyring
            .search_items(self.attributes.clone())
            .and_then(|items| items.iter().try_for_each(|item| item.delete()))
            .map_err(|error| problem(&error))
    }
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
    use std::cell::{Cell, RefCell};

    /// A store whose answer to a save can be lost after it has saved.
    #[derive(Default)]
    struct Entries {
        kept: Cell<usize>,
        late: bool,
        calls: RefCell<Vec<&'static str>>,
    }

    impl TestEntries for Entries {
        fn save(&self) -> Result<(), StoreProblem> {
            self.calls.borrow_mut().push("save");
            self.kept.set(self.kept.get() + 1);
            if self.late {
                Err(StoreProblem::TimedOut)
            } else {
                Ok(())
            }
        }

        fn remove(&self) -> Result<(), StoreProblem> {
            self.calls.borrow_mut().push("remove");
            self.kept.set(0);
            Ok(())
        }
    }

    #[test]
    fn the_test_entry_is_removed_also_when_the_save_answered_late_and_from_earlier() {
        for (late, answer) in [(false, Ok(())), (true, Err(StoreProblem::TimedOut))] {
            let store = Entries {
                kept: Cell::new(1),
                late,
                ..Default::default()
            };
            assert_eq!(save_and_remove(&store), answer);
            assert_eq!(store.kept.get(), 0);
            assert_eq!(*store.calls.borrow(), ["remove", "save", "remove"]);
        }
    }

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
