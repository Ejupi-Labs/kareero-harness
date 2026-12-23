//! Short-lived page-bound choices for the existing-only return command.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::{ReturningSnapshot, read_returning};
use crate::applicant_enrollment_commands::NamedCheckTarget;
use std::time::{Duration, Instant};

// Observations for the isolated native return tests only. Neither boundary
// changes the ordinary return owner or admits a writing preference action.
#[cfg(test)]
pub(super) mod read_observer {
    use std::cell::RefCell;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Point {
        BeforeOpen,
        OpenCall,
        BeforeProjection,
    }

    type Observer = Box<dyn FnMut(Point)>;
    thread_local! {
        static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) };
    }

    pub(crate) fn install(observer: impl FnMut(Point) + 'static) {
        OBSERVER.with(|slot| assert!(slot.replace(Some(Box::new(observer))).is_none()));
    }

    pub(crate) fn clear() {
        OBSERVER.with(|slot| {
            let _ = slot.replace(None);
        });
    }

    pub(in super::super) fn observe(point: Point) {
        OBSERVER.with(|slot| {
            if let Some(observer) = slot.borrow_mut().as_mut() {
                observer(point);
            }
        });
    }
}

const LIFETIME: Duration = Duration::from_secs(300);

enum Phase {
    CheckingEligibility,
    Available(ReturningSnapshot),
    Entering(ReturningSnapshot),
    Chosen {
        entry: Uuid,
        original: ReturningSnapshot,
    },
}

pub(super) struct ReturnFlow {
    token: Uuid,
    expires: Instant,
    phase: Phase,
}

impl ReturnFlow {
    fn new(phase: Phase) -> Self {
        Self {
            token: Uuid::new_v4(),
            expires: Instant::now() + LIFETIME,
            phase,
        }
    }

    fn begin(flow: &mut Option<Self>, target: NamedCheckTarget) -> Option<Uuid> {
        if matches!(target, NamedCheckTarget::ReturnEligibility {}) {
            let next = Self::new(Phase::CheckingEligibility);
            let token = next.token;
            *flow = Some(next);
            return Some(token);
        }
        let current = flow.as_mut()?;
        if Instant::now() >= current.expires {
            *flow = None;
            return None;
        }
        match (&current.phase, target) {
            (Phase::Available(original), NamedCheckTarget::EnterReturn { entry })
                if entry == current.token =>
            {
                current.phase = Phase::Entering(original.clone());
                Some(entry)
            }
            (Phase::Chosen { .. }, NamedCheckTarget::CheckReturn { choice })
                if choice == current.token =>
            {
                Some(choice)
            }
            (_, NamedCheckTarget::LeaveReturn { reference }) => {
                if current.matches(reference) {
                    *flow = None;
                }
                None
            }
            _ => None,
        }
    }

    fn matches(&self, reference: Uuid) -> bool {
        reference == self.token
            || matches!(&self.phase, Phase::Chosen { entry, .. } if reference == *entry)
    }

    fn finish(&mut self, snapshot: ReturningSnapshot) -> NamedEnrollmentResult {
        match &self.phase {
            Phase::CheckingEligibility => {
                self.phase = Phase::Available(snapshot);
                NamedEnrollmentResult::ReturnAvailable { entry: self.token }
            }
            Phase::Entering(original) if original == &snapshot => {
                let workspace_code = snapshot.presentation.workspace_code.clone();
                *self = Self::new(Phase::Chosen {
                    entry: self.token,
                    original: snapshot,
                });
                NamedEnrollmentResult::ReturnChoice {
                    choice: self.token,
                    workspace_code,
                }
            }
            Phase::Chosen { original, .. } if original == &snapshot => {
                NamedEnrollmentResult::Returned {
                    choice: self.token,
                    current: snapshot.original == snapshot.active,
                    display_name: snapshot.presentation.display_name,
                    workspace_code: snapshot.presentation.workspace_code,
                }
            }
            _ => NamedEnrollmentResult::Held,
        }
    }
}

impl ApplicantSetupReviews {
    pub(crate) fn admit_return(&self, target: NamedCheckTarget) -> Option<Uuid> {
        let mut owner = self.0.lock().ok()?;
        ReturnFlow::begin(&mut owner.returning, target)
    }

    pub(crate) fn returning_admitted(
        &self,
        config: &Path,
        workspace: &Path,
        token: Uuid,
    ) -> NamedEnrollmentResult {
        // A replaced page or later admit clears the token before queued
        // work can touch storage. The passive read also rechecks at release.
        if !self.0.lock().is_ok_and(|owner| {
            owner
                .returning
                .as_ref()
                .is_some_and(|flow| flow.token == token && Instant::now() < flow.expires)
        }) {
            return NamedEnrollmentResult::Held;
        }
        #[cfg(test)]
        read_observer::observe(read_observer::Point::BeforeOpen);
        // This call cannot be skipped after OpenCall; the cut above is before admission.
        #[cfg(test)]
        read_observer::observe(read_observer::Point::OpenCall);
        let result = read_returning(config, workspace, |snapshot| {
            #[cfg(test)]
            read_observer::observe(read_observer::Point::BeforeProjection);
            self.0
                .lock()
                .ok()
                .and_then(|mut owner| {
                    owner
                        .returning
                        .as_mut()
                        .filter(|flow| flow.token == token && Instant::now() < flow.expires)
                        .map(|flow| flow.finish(snapshot))
                })
                .unwrap_or(NamedEnrollmentResult::Held)
        })
        .unwrap_or(NamedEnrollmentResult::Held);
        if let Ok(mut owner) = self.0.lock()
            && let Some(flow) = owner.returning.as_ref().filter(|flow| flow.matches(token))
        {
            if matches!(result, NamedEnrollmentResult::Held) || Instant::now() >= flow.expires {
                owner.returning = None;
            } else {
                return result;
            }
        }
        NamedEnrollmentResult::Held
    }

    #[cfg(test)]
    pub(crate) fn returning(
        &self,
        config: &Path,
        workspace: &Path,
        target: NamedCheckTarget,
    ) -> NamedEnrollmentResult {
        self.admit_return(target)
            .map_or(NamedEnrollmentResult::Held, |token| {
                self.returning_admitted(config, workspace, token)
            })
    }
}
