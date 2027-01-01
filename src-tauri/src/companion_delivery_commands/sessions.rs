//! The one browser host this app holds, and what can be said about it without
//! waiting for a running command.
use super::Error;
use serde::Serialize;
use std::sync::{Mutex, MutexGuard, TryLockError};
use uuid::Uuid;

/// A browser host which holds one application form.
pub(crate) trait FormHost {
    /// Whether the session has not ended.
    fn active(&mut self) -> bool;
}

/// A system which fills no browser forms never has a host.
#[cfg(not(windows))]
pub(crate) enum NoHost {}
#[cfg(not(windows))]
impl FormHost for NoHost {
    fn active(&mut self) -> bool {
        match *self {}
    }
}

/// The form of the current host.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenForm {
    pub session_id: Uuid,
    pub goal_id: Uuid,
    pub campaign_id: Uuid,
    pub assessment_id: Uuid,
    pub packet_version_id: Uuid,
    pub review_digest: String,
    /// Known once the entries were reviewed.
    pub attempt_id: Option<Uuid>,
    pub expires_at: i64,
}

#[derive(Serialize)]
pub(crate) struct Lookup {
    /// A command of the browser host is running.
    pub busy: bool,
    pub open: Option<OpenForm>,
}

pub(crate) struct Sessions<H> {
    /// Held for as long as a command of the host runs.
    pub(super) host: Mutex<Option<H>>,
    /// Kept outside that lock, so that it can be read while a command runs.
    open: Mutex<Option<OpenForm>>,
    /// Held while the host lock is tried, so that the moment a lookup holds it
    /// is not taken for a running command.
    looking: Mutex<()>,
}

impl<H> Default for Sessions<H> {
    fn default() -> Self {
        Self {
            host: Mutex::new(None),
            open: Mutex::new(None),
            looking: Mutex::new(()),
        }
    }
}

impl<H: FormHost> Sessions<H> {
    fn open(&self) -> MutexGuard<'_, Option<OpenForm>> {
        // Only whole values are stored, so a panic leaves nothing half written.
        self.open.lock().unwrap_or_else(|held| held.into_inner())
    }

    #[cfg(any(windows, test))]
    pub(super) fn opened(&self, form: OpenForm) {
        *self.open() = Some(form);
    }

    #[cfg(any(windows, test))]
    pub(super) fn reviewed(&self, attempt: Uuid) {
        if let Some(form) = self.open().as_mut() {
            form.attempt_id = Some(attempt);
        }
    }

    /// The host was dropped.
    pub(super) fn closed(&self) {
        *self.open() = None;
    }

    fn looking(&self) -> MutexGuard<'_, ()> {
        self.looking.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Answers at once, also while a command runs.
    pub(super) fn lookup(&self) -> Lookup {
        let _looking = self.looking();
        let (busy, ended) = match self.host.try_lock() {
            Ok(mut host) => (false, !host.as_mut().is_some_and(H::active)),
            Err(TryLockError::WouldBlock) => (true, false),
            Err(TryLockError::Poisoned(_)) => (false, true),
        };
        Lookup {
            busy,
            open: (!ended).then(|| self.open().clone()).flatten(),
        }
    }

    /// End the host when it holds this attempt, then settle the saved record.
    /// Nothing waits for a running command, and no new command starts meanwhile.
    pub(super) fn stopping<T>(
        &self,
        attempt: Uuid,
        settle: impl FnOnce() -> Result<T, Error>,
    ) -> Result<T, Error> {
        let looking = self.looking();
        let mut host = match self.host.try_lock() {
            Ok(host) => host,
            Err(TryLockError::WouldBlock) => return Err(Error::new("form_busy")),
            // A command failed inside the host; it is ended below like any other.
            Err(TryLockError::Poisoned(held)) => held.into_inner(),
        };
        drop(looking);
        if self
            .open()
            .as_ref()
            .is_some_and(|form| form.attempt_id == Some(attempt))
        {
            *host = None;
            self.closed();
        }
        settle()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };

    struct Fake {
        live: bool,
        ended: Arc<AtomicBool>,
    }
    impl FormHost for Fake {
        fn active(&mut self) -> bool {
            self.live
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.ended.store(true, Ordering::SeqCst);
        }
    }

    fn held(attempt: Option<Uuid>) -> (Sessions<Fake>, Arc<AtomicBool>) {
        let sessions = Sessions::default();
        let ended = Arc::new(AtomicBool::new(false));
        *sessions.host.lock().unwrap() = Some(Fake {
            live: true,
            ended: ended.clone(),
        });
        sessions.opened(OpenForm {
            session_id: Uuid::new_v4(),
            goal_id: Uuid::new_v4(),
            campaign_id: Uuid::new_v4(),
            assessment_id: Uuid::new_v4(),
            packet_version_id: Uuid::new_v4(),
            review_digest: "0".repeat(64),
            attempt_id: None,
            expires_at: 90,
        });
        if let Some(attempt) = attempt {
            sessions.reviewed(attempt);
        }
        (sessions, ended)
    }

    #[test]
    fn stop_ends_only_the_host_which_holds_the_attempt_before_it_settles() {
        let attempt = Uuid::new_v4();
        let (sessions, ended) = held(Some(attempt));
        sessions
            .stopping(Uuid::new_v4(), || {
                assert!(!ended.load(Ordering::SeqCst));
                Ok(())
            })
            .unwrap();
        assert!(sessions.lookup().open.is_some());
        sessions
            .stopping(attempt, || {
                assert!(ended.load(Ordering::SeqCst));
                Ok(())
            })
            .unwrap();
        assert!(sessions.lookup().open.is_none());
    }

    #[test]
    fn stop_and_the_lookup_answer_at_once_while_a_command_runs() {
        let attempt = Uuid::new_v4();
        let (sessions, ended) = held(Some(attempt));
        let sessions = Arc::new(sessions);
        let (started, running) = mpsc::channel();
        let (finish, finished) = mpsc::channel::<()>();
        let placing = {
            let sessions = sessions.clone();
            std::thread::spawn(move || {
                let _host = sessions.host.lock().unwrap();
                started.send(()).unwrap();
                finished.recv().unwrap();
            })
        };
        running.recv().unwrap();
        let refused = sessions
            .stopping(attempt, || -> Result<(), Error> {
                panic!("a running command was stopped")
            })
            .unwrap_err();
        assert_eq!(refused.code, "form_busy");
        let seen = sessions.lookup();
        assert!(seen.busy);
        assert_eq!(seen.open.unwrap().attempt_id, Some(attempt));
        assert!(!ended.load(Ordering::SeqCst));
        finish.send(()).unwrap();
        placing.join().unwrap();
        assert!(!sessions.lookup().busy);
    }

    #[test]
    fn a_lookup_is_never_taken_for_a_running_command() {
        let (sessions, _) = held(None);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    while !done.load(Ordering::SeqCst) {
                        sessions.lookup();
                    }
                });
            }
            // Not asserted inside the loop, so that a failure still ends the threads.
            let busy = (0..50_000)
                .filter(|_| sessions.stopping(Uuid::new_v4(), || Ok(())).is_err())
                .count();
            done.store(true, Ordering::SeqCst);
            assert_eq!(busy, 0);
        });
    }

    #[test]
    fn an_ended_session_is_not_offered_again() {
        let (sessions, _) = held(None);
        assert!(sessions.lookup().open.is_some());
        sessions.host.lock().unwrap().as_mut().unwrap().live = false;
        let seen = sessions.lookup();
        assert!(!seen.busy && seen.open.is_none());
    }
}
