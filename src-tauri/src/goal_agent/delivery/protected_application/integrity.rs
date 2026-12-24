//! Alter the disposable record inside a transaction, read it through the
//! original store and always roll back. Never save a replacement receipt.
use super::*;

pub(crate) fn require_attempt(application: &Application, expected: Option<&str>) {
    assert_eq!(application.attempt_id.as_deref(), expected);
}

pub(crate) fn require_original_approval(held: &HeldSavedGoal<'_>, id: &str) -> Result<()> {
    database::write(held.profile, |tx, current| {
        let session = store::load(&tx, &held.goal.id)?;
        binding::validate(&tx, held, &session)?;
        assert_eq!(application(&session, id)?.status, DeliveryStatus::Approved);
        assert_eq!(tx.execute(
            "UPDATE application_approvals SET stamp=(SELECT stamp FROM application_reviews WHERE application=?1) WHERE application=?1",
            [id],
        )?, 1);
        assert!(binding::validate(&tx, held, &session).is_err());
        assert_eq!(
            tx.execute(
                "DELETE FROM application_approvals WHERE application=?1",
                [id]
            )?,
            1
        );
        assert!(binding::validate(&tx, held, &session).is_err());
        current()?;
        tx.rollback()?;
        Ok(())
    })
}

pub(crate) fn require_original_receipt(held: &HeldSavedGoal<'_>, id: &str) -> Result<()> {
    let goal = &held.goal.id;
    database::write(held.profile, |tx, current| {
        let original = store::load(&tx, goal)?;
        binding::validate(&tx, held, &original)?;
        let received = application(&original, id)?
            .receipt
            .as_ref()
            .ok_or_else(unavailable)?;
        for replace_reference in [true, false] {
            let mut session = store::load(&tx, goal)?;
            let receipt = session
                .application(id)?
                .receipt
                .as_mut()
                .ok_or_else(unavailable)?;
            // Each substitution remains well-formed and preserves the attempt.
            *receipt = received.clone();
            if replace_reference {
                receipt.provider_ref = Uuid::new_v4().to_string();
                assert_ne!(receipt.provider_ref, received.provider_ref);
            } else {
                receipt.settled_at = "2024-01-02T03:04:05Z".to_owned();
                assert_ne!(receipt.settled_at, received.settled_at);
            }
            let state = serde_json::to_string(&session).map_err(|_| unavailable())?;
            assert_eq!(
                tx.execute(
                    "UPDATE sessions SET state=?1 WHERE goal_id=?2",
                    params![state, goal]
                )?,
                1
            );
            let restored = store::load(&tx, goal)?;
            assert!(binding::validate(&tx, held, &restored).is_err());
        }
        // The undisturbed binding still validates the genuine receipt.
        binding::validate(&tx, held, &original)?;
        current()?;
        tx.rollback()?;
        Ok(())
    })
}

// An ordinary dispatch must refuse this store synchronously before it can
// prepare any account. A pending preflight is already too far.
struct NoProvider;

impl Mail for NoProvider {
    fn account(&self, _: &str, _: &str) -> Result<Account> {
        panic!("ordinary account reached for a protected application")
    }

    async fn send(&self, _: Envelope) -> MailResult {
        panic!("ordinary sender reached for a protected application")
    }

    async fn reconcile(&self, _: Lookup) -> MailResult {
        panic!("ordinary reconciliation reached for a protected application")
    }
}

pub(crate) fn require_ordinary_refusal(root: &Path, input: SendInput) {
    use std::task::{Context as PollContext, Poll, Waker};
    let live = LiveOperations::default();
    let mut attempt = std::pin::pin!(super::super::send(root, &live, &NoProvider, input));
    let mut context = PollContext::from_waker(Waker::noop());
    assert!(matches!(
        attempt.as_mut().poll(&mut context),
        Poll::Ready(Err(AgentError {
            code: "store_unavailable",
            ..
        }))
    ));
}
