//! Attach only in an offline, disposable copy of eager source b3999bad:
//! #[cfg(all(test, target_os = "linux"))]
//! #[path = "first_use_eager_pin.rs"] pub(crate) mod first_use_eager_pin;
//!
//! The plain test needs only this module and first_use_client_fixture.rs. For the
//! timed test, check that `git hash-object` reports
//! 9136ef74fbf008eed095a837d353bf57154a9317 for the copied budget.rs, then insert only:
//! #[cfg(all(test, target_os = "linux"))]
//! if prior_binding.is_none() { crate::access::first_use_eager_pin::after_legacy_absence(profile); }
//! immediately after `let prior_binding = budget_file::binding(profile)?;` in
//! Budget::open_for. Do not edit the pinned checkout or use this copy for delivery.
use super::*;
use std::{cell::RefCell, path::PathBuf, sync::atomic::AtomicUsize};

#[path = "first_use_client_fixture.rs"]
mod fixture;
use fixture::{
    Cut, compare_protected_publication_at_legacy_cut, compare_unmodified_client,
    confirm_fixture_only,
};

thread_local! {
    static CUT: RefCell<Option<(PathBuf, Cut)>> = const { RefCell::new(None) };
}

pub(crate) fn after_legacy_absence(profile: &Path) {
    let publish = CUT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|(original, _)| original == profile)
        {
            slot.take()
        } else {
            None
        }
    });
    if let Some((_, publish)) = publish {
        publish();
    }
}

async fn eager(
    profile: PathBuf,
    seen: std::sync::Arc<AtomicUsize>,
    cut: Option<Cut>,
) -> Result<ReadReceipt, AccessError> {
    if let Some(publish) = cut {
        CUT.with(|slot| assert!(slot.replace(Some((profile.clone(), publish))).is_none()));
    }
    let access = PantaAccess::open(&profile);
    CUT.with(|slot| {
        assert!(
            slot.take().is_none(),
            "the historical absence cut did not fire"
        )
    });
    confirm_fixture_only(access?, seen).await
}

#[tokio::test]
async fn pinned_eager_ordinary_history_and_protected_refusal() {
    compare_unmodified_client(eager).await;
}

#[tokio::test]
async fn pinned_eager_loses_after_observing_absence() {
    compare_protected_publication_at_legacy_cut(eager).await;
}
