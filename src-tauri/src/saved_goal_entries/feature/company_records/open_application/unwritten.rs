//! What a refused preparation or save may truthfully say: that nothing was
//! written, and that the system had no free file watch.
use super::*;

/// How far one save came.
#[derive(Default)]
pub(super) struct Attempt {
    /// This command took the offered review for its request.
    pub(super) submitted: Cell<bool>,
    /// The database was allowed to change its contents.
    pub(super) may_have_changed: Cell<bool>,
}

pub(super) fn is_shortage(answer: &Value) -> bool {
    answer["status"] == "watch_limit"
}

enum Kind {
    Prepare,
    Save { request: Uuid, offered: bool },
    Read,
}

/// What a command is about, noted before it runs: the visit may be gone
/// afterwards.
pub(super) struct Subject {
    kind: Kind,
    entry: Uuid,
    evidence: Uuid,
    visit: Option<Arc<Mutex<CompanyVisit>>>,
}

impl Subject {
    /// Whether the shown detail offers this request, not yet taken by a save.
    fn offers(&self, request: Uuid) -> bool {
        let Some(Ok(visit)) = self.visit.as_ref().map(|visit| visit.lock()) else {
            return false;
        };
        let Some(session) = visit.records.draft_session(self.entry, self.evidence) else {
            return false;
        };
        session
            .0
            .try_lock()
            .is_ok_and(|stage| matches!(&*stage, Stage::Offered(offer) if offer.request == request))
    }

    /// Withdraw an offer which no command took, so that no later one can
    /// write its request. False unless that request can no longer be written
    /// and was not taken by another command.
    fn withdraw(&self, request: Uuid, taken_here: bool) -> bool {
        let Some(visit) = self.visit.as_ref() else {
            return false;
        };
        let Ok(visit) = visit.lock() else {
            return false;
        };
        // A detail which is gone took its offer with it.
        let Some(session) = visit.records.draft_session(self.entry, self.evidence) else {
            return true;
        };
        let Ok(mut stage) = session.0.try_lock() else {
            return false;
        };
        match &*stage {
            Stage::Offered(offer) if offer.request == request => *stage = Stage::Idle,
            Stage::Submitted(frozen) if frozen.request == request => return taken_here,
            _ => {}
        }
        true
    }

    /// Replace a refusal with its cause where that is certain. No refusal
    /// becomes an admission.
    pub(super) fn name_unwritten(
        &self,
        attempt: &Attempt,
        result: Result<Value, Unavailable>,
    ) -> Result<Value, Unavailable> {
        let refusal = match &result {
            Ok(answer) => answer["status"].as_str(),
            Err(Unavailable) => None,
        };
        // Answers which a missing file watch can cause.
        let misleading = matches!(
            refusal,
            Some(
                "unverified" | "stale" | "policy_unavailable" | "document_changed" | "unavailable"
            )
        );
        let failed = result.is_err() || refusal == Some("unconfirmed");
        match self.kind {
            Kind::Prepare if (failed || misleading) && short_of_watches() => {
                Ok(status("watch_limit"))
            }
            Kind::Save { request, offered } if failed || misleading => {
                let short = short_of_watches();
                // Only the command which holds the offered review knows that
                // its request was never written before.
                let unwritten = !attempt.may_have_changed.get()
                    && (attempt.submitted.get() || offered)
                    && (failed || short)
                    && self.withdraw(request, attempt.submitted.get());
                if unwritten {
                    Ok(status(if short { "watch_limit" } else { "not_saved" }))
                } else {
                    result
                }
            }
            _ => result,
        }
    }
}

impl Entries {
    pub(super) fn subject(&self, caller: &Caller, action: &Action) -> Subject {
        let (entry, evidence) = action.target();
        let mut subject = Subject {
            kind: match action {
                Action::Prepare { .. } => Kind::Prepare,
                Action::Save(intent) => Kind::Save {
                    request: intent.request_id,
                    offered: false,
                },
                Action::Check(_) | Action::History { .. } => Kind::Read,
            },
            entry,
            evidence,
            visit: self
                .get(caller, entry)
                .ok()
                .map(|original| original.company_visit),
        };
        if let Kind::Save { request, .. } = subject.kind {
            let offered = subject.offers(request);
            subject.kind = Kind::Save { request, offered };
        }
        subject
    }
}
