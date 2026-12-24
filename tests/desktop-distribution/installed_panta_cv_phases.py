"""Fixed observations and failures for the earlier Panta Word CV comparison."""

from installed_sourced_cv_phases import FAILURES as SOURCED_FAILURES


PREPARE_STEPS = (
    'agent-goal-opened', 'agent-publication-selected', 'agent-draft-opened',
    'agent-first-order-reviewed', 'agent-first-order-saved', 'agent-a2-focused',
    'agent-wording-reviewed', 'agent-wording-saved', 'agent-file-reviewed',
    'agent-file-saved', 'agent-file-inspected', 'agent-saved-text-compared',
    'agent-file-closed', 'agent-later-order-reviewed', 'agent-later-order-saved',
)
REOPEN_STEPS = (
    'history-goal-opened', 'history-opened', 'history-review-selected',
    'history-file-inspected', 'history-saved-text-compared', 'history-file-closed',
    'history-goal-returned', 'history-current-publication-selected', 'history-current-draft-verified',
)
FAILURES = SOURCED_FAILURES | {
    'panta-cv-publication', 'panta-cv-file-review', 'panta-cv-file-save',
    'panta-cv-file-inspect', 'panta-cv-file-return',
    'panta-cv-compare-activation', 'panta-cv-compare-status', 'panta-cv-compare-list',
    'panta-cv-compare-paragraph', 'panta-cv-compare-attribution', 'panta-cv-compare-sources',
    'panta-cv-compare-visible',
    'panta-cv-history-review', 'panta-cv-current-draft',
}
