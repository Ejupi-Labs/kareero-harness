"""Small keyboard and observation boundary for the installed qualification."""

from collections.abc import Callable
from dataclasses import dataclass
from re import Pattern
from typing import Protocol


_FAILURES = frozenset({
    "cut", "phase", "observation", "control", "scope", "driver",
})


class JourneyFailure(RuntimeError):
    """Only these closed reasons can leave the keyboard sequence."""

    def __init__(self, reason: str):
        self.reason = reason if reason in _FAILURES else "driver"
        super().__init__(self.reason)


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


class Window(Protocol):
    def observe(self, target: Target, *, require_focus: bool = False) -> str:
        """Read one semantically visible match, allowing scroll-reachable text."""
        ...

    def assert_absent(self, target: Target) -> None:
        """Prove no semantically visible match under the existing exact owner."""
        ...

    def activate(
        self, target: Target, *, scope_guard: Callable[[], None] | None = None, confirm: bool = False,
    ) -> None:
        """Reach by keyboard and prove unique expected ownership, focus and enablement.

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
