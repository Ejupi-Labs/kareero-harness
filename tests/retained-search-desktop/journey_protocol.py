"""Small keyboard and observation boundary for the installed qualification."""

from collections.abc import Callable
from dataclasses import dataclass
from re import Pattern
from typing import Protocol


_FAILURES = frozenset({
    "command",
    "cut", "phase", "observation", "control", "scope", "driver",
})


# Fixed task names describe the script, never a native accessible name or value.
_READ = frozenset(("inventory", "unavailable", "no-match", "ambiguous"))
_RESULT_MISSING = frozenset(("title-missing", "article-owner", "non-page"))
_ABSENCE = frozenset(("inventory", "present"))
_ACTION = _READ | {"reach", "recheck"}
_VALUE = _ACTION | {"changed"}
_PREVIEW = frozenset(("preview",))
_KEPT = frozenset(("kept",))
_REVIEW = _PREVIEW | _KEPT
_VISIT = _REVIEW | {"forgotten", "acknowledged"}

_TASKS = (
    (_VISIT, _READ, ("today", "goal-heading", "goal-aim", "agent-heading")),
    (_VISIT, _ACTION, ("goal-open", "agent-open", "agent-source", "agent-panta")),
    (_VISIT, _ABSENCE, ("goal-other-aim",)),
    (_PREVIEW, _READ, tuple(f"goal-{visit}-{check}" for visit in ("old", "new")
                           for check in ("form", "heading", "aim-heading", "aim", "today"))),
    (_PREVIEW, _ACTION, tuple(f"goal-{visit}-{check}" for visit in ("old", "new")
                             for check in ("start", "save", "back"))),
    (_PREVIEW, _VALUE, tuple(f"goal-{visit}-{check}" for visit in ("old", "new")
                            for check in ("title", "write-aim"))),
    (_REVIEW, _READ, ("search-heading", "review-heading", "review-goal", "review-terms", "review-size", "review-location")),
    (_REVIEW, _ACTION, ("direct-panta", "review-open")),
    (_REVIEW, _VALUE, ("search-terms", "search-internship", "search-keep")),
    (_REVIEW, _ABSENCE, ("review-no-canton",)),
    (_PREVIEW, _ABSENCE, ("review-no-engagement", "edit-no-confirm")),
    (_PREVIEW, _ACTION, ("edit-open",)),
    (_PREVIEW, _READ, ("edit-heading",)),
    (_KEPT, _READ, ("review-engagement",)),
    (_KEPT, _ACTION, ("confirm-send",)),
    (_KEPT, _READ | {"recheck"}, ("confirm-focus",)),
    (_KEPT, _READ, tuple(f"kept-{visit}-{check}" for visit in ("first", "opened")
                         for check in ("heading", "continuation"))),
    (_KEPT, _READ | _RESULT_MISSING, tuple(f"kept-{visit}-{check}" for visit in ("first", "opened")
                                           for check in ("match", "source"))),
    (_KEPT, _ACTION, ("kept-open", "kept-save", "kept-keep")),
    (_KEPT, _READ, ("kept-save-reference", "kept-keep-reference")),
)
# Later visits approach the saved goal from the opposite person entry.
_ORIGINS = ("opportunities", "agent")
_ALL_CUTS = frozenset((origin, phase) for origin in _ORIGINS for phase in _VISIT)
_AGENT_CUTS = frozenset((("agent", "preview"), ("agent", "kept"),
                         ("opportunities", "forgotten"), ("opportunities", "acknowledged")))
_ENTRY_CUTS = dict.fromkeys(("agent-open", "agent-heading", "agent-source", "agent-panta"), _AGENT_CUTS)
_ENTRY_CUTS["direct-panta"] = frozenset((("opportunities", "preview"), ("opportunities", "kept")))
NATIVE_FAILURES = frozenset(f"native-{detail}" for detail in (
    "missing", "change", "owner", "text", "label", "limit", "read",
))
COMMAND_OPERATIONS = frozenset({
    "active", "active-before-tab", "active-after-tab", "raw-focus",
    "enumerate", "geometry", "activate", "resize", "tab", "key", "text", "close",
})


def _command_failures(operations):
    return frozenset(f"cmd-{operation}-{outcome}" for operation in operations
                     for outcome in ("timeout", "launch", "exit", "output"))


_COMMAND_READS = {"active", "enumerate", "geometry"}
_COMMAND_KEYS = {"key", "tab", "active-before-tab", "active-after-tab"}


def _task_command_failures(details):
    operations = set(_COMMAND_READS)
    if details in (_ACTION, _VALUE):
        operations.update(_COMMAND_KEYS)
    if details == _VALUE:
        operations.add("text")
    return _command_failures(operations)


_DIAGNOSTICS = {
    f"{task}-{detail}": _ENTRY_CUTS.get(task, _ALL_CUTS)
    & frozenset((origin, phase) for origin in _ORIGINS for phase in phases)
    for phases, details, tasks in _TASKS for task in tasks
    for detail in details | NATIVE_FAILURES | _task_command_failures(details)
}
_DIAGNOSTICS["kept-references-repeated"] = frozenset((origin, "kept") for origin in _ORIGINS)
_DIAGNOSTICS.update({
    reason: _ALL_CUTS for native in NATIVE_FAILURES for reason in (native, f"ready-{native}")
})
_LABEL_DETAILS = frozenset({"bridge", "cardinality", "duplicate", "literal", "conflict"})
_LABEL_TASKS = frozenset({"search-heading", "search-terms", "search-internship", "search-keep"})
_AGENT_LABEL_SOURCES = frozenset({"checkbox", "heading", "article", "region", "control", "other"})
_AGENT_LABEL_ISSUES = frozenset({
    "relation-count", "relation-duplicate", "target-binding", "source-binding",
    "target-role", "target-editable", "owner", "state", "nonliteral", "name-mismatch",
    "child-count", "child-shape", "visibility", "missing-text", "interface",
})
_DIAGNOSTICS.update({
    f"agent-heading-native-label-{source}-{issue}": _AGENT_CUTS
    for source in _AGENT_LABEL_SOURCES for issue in _AGENT_LABEL_ISSUES
})

_DIAGNOSTICS.update({
    f"{task}-native-label-{detail}": frozenset((origin, phase) for origin in _ORIGINS for phase in _REVIEW)
    for task in _LABEL_TASKS for detail in _LABEL_DETAILS
})
_DIAGNOSTICS.update({reason: _ALL_CUTS for reason in _command_failures(COMMAND_OPERATIONS)})
_DIAGNOSTICS.update({f"ready-{reason}": _ALL_CUTS for reason in
                     _command_failures(_COMMAND_READS | {"activate", "resize"})})
_DIAGNOSTICS.update({f"retirement-{reason}": _ALL_CUTS for reason in
                     _command_failures({"active", "enumerate", "close"})})
_FIRST_REACH = frozenset({
    "document-absent", "document-owner", "keyboard-owner", "focus-lost", "focus-repeat",
    "target-changed", "target-unusable", "tab-limit",
    "documents-multiple", "root-window", "root-other", "root-inactive",
    "heading-owner", "heading-changed", "action-owner", "owner-ancestry",
    "owner-binding", "focus-competing", "owner-editable", "owner-hidden", "owner-changed",
})
_DIAGNOSTICS.update({
    f"{task}-{detail}": frozenset((origin, phase) for origin in _ORIGINS for phase in phases)
    for task, phases in (("goal-old-start", _PREVIEW), ("goal-open", _VISIT - _PREVIEW))
    for detail in _FIRST_REACH | _command_failures({"raw-focus"})
})
_DETAILS = _VALUE | _ABSENCE | _FIRST_REACH | _RESULT_MISSING


def accepts_diagnostic(phase: str, reason: str, origin: str | None) -> bool:
    return (origin, phase) in _DIAGNOSTICS.get(reason, ())


def checked_task(task, check, *args, **kwargs):
    try:
        return check(*args, **kwargs)
    except (CommandFailure, NativeReadFailure) as error:
        reason = f"{task}-{error.reason}"
        if isinstance(error, NativeReadFailure):
            if task == "agent-heading" and error.label_source and error.label_issue:
                reason += f"-{error.label_source}-{error.label_issue}"
            elif task in _LABEL_TASKS and error.label_detail:
                reason += f"-{error.label_detail}"
        if reason not in _DIAGNOSTICS:
            raise
        raise JourneyFailure(reason) from None
    except KeyboardFailure as error:
        reason = f"{task}-{error.detail}"
        if reason not in _DIAGNOSTICS:
            raise
        raise JourneyFailure(reason) from None


class JourneyFailure(RuntimeError):
    """Only these closed reasons can leave the keyboard sequence."""

    def __init__(self, reason: str):
        self.reason = reason if reason in _FAILURES or reason in _DIAGNOSTICS else "driver"
        super().__init__(self.reason)


class CommandFailure(JourneyFailure):
    def __init__(self, operation: str, outcome: str):
        self.operation = operation if operation in COMMAND_OPERATIONS else None
        self.outcome = outcome if outcome in ("timeout", "launch", "exit", "output") else None
        super().__init__(f"cmd-{self.operation}-{self.outcome}"
                         if self.operation is not None and self.outcome is not None else "command")


class NativeReadFailure(JourneyFailure):
    def __init__(self, reason: str, *, label_detail: str | None = None,
                 label_source: str | None = None, label_issue: str | None = None):
        self.label_detail = label_detail if reason == "native-label" and label_detail in _LABEL_DETAILS else None
        known = (reason == "native-label" and isinstance(label_source, str) and label_source in _AGENT_LABEL_SOURCES
                 and isinstance(label_issue, str) and label_issue in _AGENT_LABEL_ISSUES)
        self.label_source = label_source if known else None
        self.label_issue = label_issue if known else None
        super().__init__(reason if reason in NATIVE_FAILURES else "native-read")

    @property
    def transition(self):
        return self.reason == "native-change"


class KeyboardFailure(JourneyFailure):
    """Private detail from a decision already made on a native frame."""

    def __init__(self, reason: str, detail: str):
        self.detail = detail if detail in _DETAILS else None
        super().__init__(reason)


@dataclass(frozen=True)
class Target:
    """Canonical accessible role, exact name/text, and ordered outer owners.

    A pattern is a full match. An anchor is a unique visible descendant of a
    matched owner. For a definition, its anchor is instead the immediately
    preceding term in the same list. Resolve both together.
    """

    role: str
    name: str | Pattern[str]
    within: tuple["Target", ...] = ()
    anchor: "Target | None" = None
    own_title: bool = False
    result_context: "tuple[Target, Target] | None" = None


class Window(Protocol):
    def observe(self, target: Target, *, require_focus: bool = False) -> str:
        """Read one semantically visible match, allowing scroll-reachable text."""
        ...

    def assert_absent(self, target: Target) -> None:
        """Prove no semantically visible match under the existing exact owner."""
        ...

    def activate(
        self, target: Target, *, scope_guard: Callable[[], None] | None = None,
        confirm: bool = False, first_today: bool = False,
    ) -> None:
        """Reach by keyboard and prove unique expected ownership, focus and enablement.

        first_today is reserved for the original first goal action.
        Run the optional scope guard before the final same-control check.
        For the provider confirmation, mark the interval immediately before
        sending one Return, after all native observation and eligibility checks.
        """
        ...

    def enter(self, target: Target, value: str) -> None:
        """Replace field text with keyboard input after the same focus proof."""
        ...

    def toggle(self, target: Target, checked: bool) -> None:
        """Use keyboard input and verify the exact checkbox's resulting state."""
        ...

    def select(self, target: Target, label: str) -> None:
        """Select and verify the exact option of a named control by keyboard."""
        ...

    def before_confirm(self) -> None:
        """Mark the boundary between the pre-confirm and confirmed intervals."""
        ...


class PreviousCut(Protocol):
    phase: str
    origin: str
    saved_operation: str | None
    source_operation: str | None
