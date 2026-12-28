"""Closed stages of the installed Campaign order comparison."""

DIRECT_STEPS = (
    "direct-goal-opened", "direct-publication-selected", "direct-draft-opened",
    "direct-order-reviewed", "direct-order-saved", "direct-check-returned",
)
REOPEN_STEPS = ("cold-goal-opened", "cold-publication-selected", "cold-draft-opened")
FAILURES = frozenset({
    "sourced-cv-grant", "sourced-cv-goal", "sourced-cv-shortlist", "sourced-cv-picker",
    "sourced-cv-open", "sourced-cv-draft", "sourced-cv-order-move", "sourced-cv-order-save",
    "sourced-cv-order-cue", "sourced-cv-order-return", "sourced-cv-order-viewport",
})
