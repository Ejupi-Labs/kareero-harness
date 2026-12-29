"""Fixed observations and failures for the pending Word CV journey."""

from installed_panta_cv_phases import FAILURES as PANTA_FAILURES

PREPARE_STEPS = (
    'agent-goal-opened', 'agent-publication-selected', 'agent-draft-opened',
    'agent-first-order-reviewed', 'agent-first-order-saved', 'agent-a2-focused',
    'agent-wording-reviewed', 'agent-wording-saved', 'agent-file-reviewed',
    'agent-file-unconfirmed', 'agent-reservation-retired',
)
REOPEN_STEPS = (
    'pending-goal-opened', 'history-current-publication-selected',
    'pending-draft-verified', 'pending-file-checked',
)
FAILURES = PANTA_FAILURES | {'pending-cv-save', 'pending-cv-reopen', 'pending-cv-check'}
