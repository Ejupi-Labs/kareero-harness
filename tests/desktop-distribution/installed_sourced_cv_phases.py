"""Bounded input and feedback phases, also usable outside a graphical session."""

DIRECT_STEPS = (
    "direct-goal-opened", "direct-publication-selected", "direct-draft-opened", "direct-a2-focused",
    "direct-wording-reviewed", "direct-wording-saved", "direct-wording-reopened", "direct-order-reviewed",
    "direct-order-saved",
)
REOPEN_STEPS = (
    "agent-goal-opened", "agent-publication-selected", "agent-draft-opened", "agent-b2-unchanged",
    "agent-lookup-opened", "agent-lookup-cancelled", "agent-wording-receipt-confirmed", "agent-draft-returned",
)
FAILURES = frozenset({
    "sourced-cv-grant", "sourced-cv-goal", "sourced-cv-shortlist", "sourced-cv-picker", "sourced-cv-open",
    "sourced-cv-draft", "sourced-cv-occurrence-focus", "sourced-cv-paragraph", "sourced-cv-field-focus",
    "sourced-cv-field-input", "sourced-cv-review", "sourced-cv-accuracy", "sourced-cv-wording-save",
    "sourced-cv-wording-return", "sourced-cv-order-move", "sourced-cv-order-save", "sourced-cv-agent",
    "sourced-cv-lookup-scope", "sourced-cv-lookup-return", "sourced-cv-lookup-check", "sourced-cv-receipt",
})
