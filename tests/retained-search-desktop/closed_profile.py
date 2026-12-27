"""Independent observation of the original closed retained-search profile."""

from dataclasses import dataclass
from pathlib import Path
import sqlite3
from uuid import UUID

from closed_records import History, destinations, goals, history, recovery
from closed_storage import (
    GOAL, JOURNAL, LEDGER, PROVIDER_DIR, RECOVERY, SOURCE, VACANCY,
    ProfileFailure, capture, need,
)


_PHASES = ("preview", "kept", "forgotten", "acknowledged")
_ORIGINS = ("opportunities", "agent")


@dataclass(frozen=True, repr=False)
class _Cut:
    phase: str
    origin: str
    saved_operation: str | None
    source_operation: str | None
    _ancestry: tuple
    _goal: UUID
    _files: tuple
    _provider: tuple | None
    _recovery: tuple | None
    _history: History | None


def _seal(snapshot):
    return tuple((key, file.seal) for key, file in snapshot.files.items())


def _check_continuity(snapshot, previous, phase, goal):
    if previous is None:
        return
    need(snapshot.ancestry == previous._ancestry and goal == previous._goal, "profile-identity")
    earlier = dict(previous._files)
    key = (None, GOAL)
    need(snapshot.files[key].seal == earlier[key], "goals-changed")
    if phase == "kept":
        return
    need(snapshot.parent == previous._provider and snapshot.recovery == previous._recovery, "profile-identity")
    need(
        all(snapshot.files[(None, leaf)].seal == earlier[(None, leaf)] for leaf in (VACANCY, SOURCE)),
        "destinations-changed",
    )
    for leaf in (LEDGER, JOURNAL):
        key = (PROVIDER_DIR, leaf)
        if phase == "acknowledged":
            need(snapshot.files[key].seal == earlier[key], "history-changed")
        else:
            need(snapshot.files[key].physical == earlier[key][0], "profile-identity")
    for operation in (previous.saved_operation, previous.source_operation):
        key = (RECOVERY, operation)
        if phase == "acknowledged" and operation == previous.saved_operation:
            need(key not in snapshot.files, "references-changed")
        else:
            need(key in snapshot.files and snapshot.files[key].seal == earlier[key], "references-changed")


def read_cut(root: Path, phase: str, origin: str, previous=None):
    """Read one retired original profile. Only operation references leave the cut."""
    need(isinstance(root, Path) and phase in _PHASES and origin in _ORIGINS, "invalid-cut")
    position = _PHASES.index(phase)
    if position == 0:
        need(previous is None, "invalid-cut")
    else:
        need(
            type(previous) is _Cut and previous.phase == _PHASES[position - 1] and previous.origin == origin,
            "invalid-cut",
        )
    try:
        snapshot = capture(root, phase)
        goal = goals(snapshot)
        _check_continuity(snapshot, previous, phase, goal)
        saved = source = retained = None
        if position:
            retained = history(snapshot, goal, phase, previous._history)
            matched, receipt, row, pair = destinations(snapshot, retained)
            saved, source = recovery(snapshot, retained, phase, matched, receipt, row, pair)
            if position >= 2:
                need(source == previous.source_operation, "references-changed")
                if phase == "forgotten":
                    need(saved == previous.saved_operation, "references-changed")
        # Confirm the original remains the one read, even while the immutable
        # private copies were being inspected for this observation.
        current = capture(root, phase)
        need(
            (current.ancestry, current.parent, current.recovery, _seal(current))
            == (snapshot.ancestry, snapshot.parent, snapshot.recovery, _seal(snapshot)),
            "profile-changed",
        )
        return _Cut(
            phase, origin, saved, source, snapshot.ancestry, goal, _seal(snapshot),
            snapshot.parent, snapshot.recovery, retained,
        )
    except (OSError, sqlite3.Error, ValueError, TypeError, OverflowError, RecursionError):
        raise ProfileFailure("storage-unavailable") from None
