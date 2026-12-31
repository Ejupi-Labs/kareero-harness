//! What a new OpenAI or Gmail connection needs beyond saving it: why it was not
//! made, and how a wait for Google is stopped.
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::{Failure, vault::StoreProblem};

/// Why a new connection was not made. Each has its own public outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectFailure {
    Cancelled,
    SecretUnusable,
    StoreMissing,
    StoreLocked,
    StoreTimeout,
    NotStored,
    /// Something saved for a connection could not be removed again.
    LeftInStore,
    EntryUnavailable,
    NoBrowser,
    Expired,
    Refused,
    ClientRefused,
    GoogleUnreachable,
    Unsupported,
    ConnectionChanged,
    Unavailable,
}

/// What a window or a terminal prompt answers. The value is zeroed when dropped.
pub type EnteredSecret = std::result::Result<Zeroizing<String>, ConnectFailure>;

impl ConnectFailure {
    pub fn outcome(self) -> &'static str {
        match self {
            Self::Cancelled => "cancelled",
            Self::SecretUnusable => "secret_unusable",
            Self::StoreMissing => "store_missing",
            Self::StoreLocked => "store_locked",
            Self::StoreTimeout => "store_timeout",
            Self::NotStored => "not_stored",
            Self::LeftInStore => "left_in_store",
            Self::EntryUnavailable => "entry_unavailable",
            Self::NoBrowser => "no_browser",
            Self::Expired => "expired",
            Self::Refused => "refused",
            Self::ClientRefused => "client_refused",
            Self::GoogleUnreachable => "google_unreachable",
            Self::Unsupported => "unsupported",
            Self::ConnectionChanged => "connection_changed",
            Self::Unavailable => "unavailable",
        }
    }
}

impl From<Failure> for ConnectFailure {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::InvalidInput | Failure::Refused => Self::Refused,
            Failure::Cancelled => Self::Cancelled,
            Failure::Timeout => Self::Expired,
            Failure::Unsupported => Self::Unsupported,
            Failure::Disconnected => Self::ConnectionChanged,
            _ => Self::Unavailable,
        }
    }
}

/// For callers which keep the general failures, such as a separate read grant.
impl From<ConnectFailure> for Failure {
    fn from(failure: ConnectFailure) -> Self {
        match failure {
            ConnectFailure::Cancelled => Self::Cancelled,
            ConnectFailure::Expired => Self::Timeout,
            ConnectFailure::Refused => Self::Refused,
            ConnectFailure::NotStored | ConnectFailure::LeftInStore => Self::VaultUnavailable,
            ConnectFailure::Unsupported => Self::Unsupported,
            _ => Self::Unavailable,
        }
    }
}

impl From<StoreProblem> for ConnectFailure {
    fn from(problem: StoreProblem) -> Self {
        match problem {
            StoreProblem::Missing => Self::StoreMissing,
            StoreProblem::Locked => Self::StoreLocked,
            StoreProblem::TimedOut => Self::StoreTimeout,
        }
    }
}

#[derive(Default)]
enum Wait {
    #[default]
    NotWaiting,
    Waiting(oneshot::Sender<()>),
    Stopped,
}

/// Stops one wait for Google's answer, and only while there is one.
#[derive(Clone, Default)]
pub(crate) struct SignInStop(Arc<Mutex<Wait>>);

impl SignInStop {
    /// Begin to wait. The receiver resolves when the wait is stopped.
    pub(crate) fn wait(&self) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        if let Ok(mut wait) = self.0.lock() {
            *wait = Wait::Waiting(sender);
        }
        receiver
    }

    /// Whether a wait is open, so that stopping would end it.
    pub(crate) fn waiting(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|wait| matches!(*wait, Wait::Waiting(_)))
    }

    /// The wait is over. False when it was stopped first.
    pub(crate) fn answered(&self) -> bool {
        match self.0.lock() {
            Ok(mut wait) if !matches!(*wait, Wait::Stopped) => {
                *wait = Wait::NotWaiting;
                true
            }
            _ => false,
        }
    }

    /// True when a wait was open and is now ended.
    pub(crate) fn stop(&self) -> bool {
        let Ok(mut wait) = self.0.lock() else {
            return false;
        };
        match std::mem::replace(&mut *wait, Wait::Stopped) {
            Wait::Waiting(sender) => {
                let _ = sender.send(());
                true
            }
            other => {
                *wait = other;
                false
            }
        }
    }
}
