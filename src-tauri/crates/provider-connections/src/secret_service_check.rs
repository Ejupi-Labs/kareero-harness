//! Whether the Linux password store can save, with a time limit on its unlock
//! window. Saving and reading of connections stay with the keyring library,
//! which waits for that window without a limit.
use std::collections::HashMap;

use dbus_secret_service::{Collection, EncryptionType, Error, Item, SecretService};
use uuid::Uuid;

use crate::vault::StoreProblem;

/// How long an unlock window may stay unanswered.
pub(crate) const PROMPT_SECONDS: u64 = 120;

pub(crate) fn unlock(prompt_seconds: u64) -> Result<(), StoreProblem> {
    let service = connect(prompt_seconds)?;
    unlocked(&service).map(drop)
}

/// Remove what was saved for `account`, unless that would need an unlock window.
pub(crate) fn remove_unasked(owner: &str, account: &str) -> Result<(), StoreProblem> {
    // No time for a prompt: a window which the store wants is never shown.
    let service = connect(0)?;
    let keyring = service
        .get_default_collection()
        .map_err(|error| problem(&error))?;
    remove_where_open(&Saved {
        service: &service,
        keyring: &keyring,
        attributes: HashMap::from([("service", owner), ("username", account)]),
    })
}

/// What a removal without a window asks the store.
trait SavedEntries {
    type Entry;
    fn keyring_locked(&self) -> Result<bool, StoreProblem>;
    /// The entries of one name: those which are open, and whether any is locked.
    fn find(&self) -> Result<(Vec<Self::Entry>, bool), StoreProblem>;
    fn delete(&self, entry: &Self::Entry) -> Result<(), StoreProblem>;
}

/// A locked keyring can answer that it has no such entry, so it is refused
/// first, and so is a locked entry: removing either would ask for an unlock.
fn remove_where_open(store: &impl SavedEntries) -> Result<(), StoreProblem> {
    if store.keyring_locked()? {
        return Err(StoreProblem::Locked);
    }
    let (open, locked) = store.find()?;
    if locked {
        return Err(StoreProblem::Locked);
    }
    open.iter().try_for_each(|entry| store.delete(entry))
}

struct Saved<'a> {
    service: &'a SecretService,
    keyring: &'a Collection<'a>,
    attributes: HashMap<&'a str, &'a str>,
}

impl<'a> SavedEntries for Saved<'a> {
    type Entry = Item<'a>;

    fn keyring_locked(&self) -> Result<bool, StoreProblem> {
        self.keyring.is_locked().map_err(|error| problem(&error))
    }

    fn find(&self) -> Result<(Vec<Item<'a>>, bool), StoreProblem> {
        let found = self
            .service
            .search_items(self.attributes.clone())
            .map_err(|error| problem(&error))?;
        Ok((found.unlocked, !found.locked.is_empty()))
    }

    fn delete(&self, entry: &Item<'a>) -> Result<(), StoreProblem> {
        entry.delete().map_err(|error| problem(&error))
    }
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

    /// A store which holds two entries of one name.
    #[derive(Default)]
    struct Named {
        keyring_locked: bool,
        entry_locked: bool,
        searched: Cell<bool>,
        deleted: RefCell<Vec<u8>>,
    }

    impl SavedEntries for Named {
        type Entry = u8;

        fn keyring_locked(&self) -> Result<bool, StoreProblem> {
            Ok(self.keyring_locked)
        }

        fn find(&self) -> Result<(Vec<u8>, bool), StoreProblem> {
            self.searched.set(true);
            Ok((vec![1, 2], self.entry_locked))
        }

        fn delete(&self, entry: &u8) -> Result<(), StoreProblem> {
            self.deleted.borrow_mut().push(*entry);
            Ok(())
        }
    }

    #[test]
    fn a_removal_without_a_window_touches_nothing_which_is_locked() {
        let locked = Named {
            keyring_locked: true,
            ..Default::default()
        };
        assert_eq!(remove_where_open(&locked), Err(StoreProblem::Locked));
        assert!(!locked.searched.get() && locked.deleted.borrow().is_empty());
        let one_locked = Named {
            entry_locked: true,
            ..Default::default()
        };
        assert_eq!(remove_where_open(&one_locked), Err(StoreProblem::Locked));
        assert!(one_locked.deleted.borrow().is_empty());
        let open = Named::default();
        assert_eq!(remove_where_open(&open), Ok(()));
        assert_eq!(*open.deleted.borrow(), [1, 2]);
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
