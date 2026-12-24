//! Test-only access to the actual retained-opening service lifecycle.
use super::*;
use crate::saved_goal_entries::Unavailable;
use serde_json::Value;
use std::path::Path;

pub(crate) struct ComputedPersonalOpening(Result<Prepared>);

impl ComputedPersonalOpening {
    pub(crate) fn compute_json(
        held: &HeldSavedGoal<'_>,
        request: Value,
    ) -> std::result::Result<Self, Unavailable> {
        let request = serde_json::from_value(request).map_err(|_| Unavailable)?;
        Ok(Self(prepare(held, request)))
    }

    pub(crate) fn release(self, held: &HeldSavedGoal<'_>) -> Result<String> {
        self.0
            .and_then(|prepared| release(held, prepared, &Cell::new(false)))
    }
}

/// Seed an actual completed official observation under its own private goal.
/// The existing fixture supplies the sole simulated Greenhouse response.
pub(crate) fn personal_opening_fixture(profile: &Path) -> Vec<u8> {
    use super::super::super::tests::{goal, unverified_public_attempt, verify_public_fixture};
    let origin = goal(profile, "Synthetic private producer title");
    let at = campaign::now();
    let input = unverified_public_attempt(profile, origin, "personal-opening-fixture", 41, at);
    tauri::async_runtime::block_on(verify_public_fixture(
        profile,
        input,
        at,
        false,
        "<h2>Requirements</h2><p>We require at least 3 years of firmware testing.</p>",
    ))
    .unwrap();
    std::fs::read(profile.join(campaign::FILE)).unwrap()
}
