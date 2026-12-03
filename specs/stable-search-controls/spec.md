# Stable controls while a search is pending

When a person is waiting for a goal-scoped search, an unchanged status refresh must not replace the available Stop waiting control or disturb its keyboard focus. A person using assistive technology must be able to activate the currently exposed control while the same attempt remains pending.

The control remains scoped to the original goal and attempt. It disappears when the existing state rules no longer permit stopping; a completed result, changed goal, detached wait or unavailable authority must not be made actionable by retaining an old control. Status changes, check and recovery behavior, native authority, and the single authorized dispatch remain unchanged.

Acceptance: exercise the real renderer through its public controller with a controlled pending adapter. Repeated unchanged pending reads preserve the exposed control and keyboard focus; activating it records Stop for the original attempt once, and a later result remains available through the existing Check and cold-return path. A changed or completed state still follows the existing eligibility and correlation rules.
