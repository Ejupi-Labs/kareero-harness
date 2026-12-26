"""Inner entry for one isolated installed retained-search qualification."""

from dataclasses import dataclass
import json
from pathlib import Path
import sys


COUNTS = {"windows": 4, "charges": 1, "polls": 1, "arrivals": 1, "effects": 2, "references": 1}
PHASE_REASONS = {"arguments": "invalid-input"}


@dataclass(frozen=True)
class Pins:
    origin: str
    archive: Path
    revision: str
    tree: str
    archive_sha256: str
    binary_sha256: str


class TrialFailure(RuntimeError):
    def __init__(self, phase, reason):
        self.phase, self.reason = phase, reason
        super().__init__(phase, reason)


def accepts_failure(phase, reason):
    return PHASE_REASONS.get(phase) == reason


def _pins(argv):
    raise TrialFailure("arguments", "invalid-input")


def _preflight(stage):
    raise TrialFailure("account", "account-unavailable")


def _install(pins, home):
    raise TrialFailure("install", "install-refused")


def _desktop():
    raise TrialFailure("desktop", "desktop-unavailable")


def run_trial(pins, stage):
    raise TrialFailure("journey", "journey-unconfirmed")


def main(argv=None, *, trial=None, output=None):
    if output is None:
        output = sys.stdout
    print(json.dumps({"origin": "unknown", "outcome": "INCOMPLETE", "phase": "arguments", "reason": "invalid-input"}), file=output)
    return 1
