"""Bound the one native Word visit and attribute only fixed observer starts."""

import re
import signal
import time


VISIT_SECONDS = 72 * 60
ORIGINAL_SECONDS = 12 * 60
RESERVATION_SECONDS = 12 * 60
LATER_SECONDS = 18 * 60
REORDER_SECONDS = 24 * 60
INTERRUPTION_SECONDS = 16 * 60
STEPS = tuple((phase, ordinal) for phase, count in (
    ("parent", 8), ("ordinary", 59), ("native-choice", 3), ("published-save", 4),
    ("inspection", 4), ("first-reservation", 4), ("later-word-save", 8), ("reorder", 12), ("interrupted-reservation", 8), ("final-verification", 1),
) for ordinal in range(1, count + 1))
DIGEST = re.compile(r"[0-9a-f]{64}")

GUARD_FIRST_SEQUENCE_CASES = frozenset({("campaign", 2), ("panta", 4)})
GUARD_FIRST_SEQUENCE_STEPS = frozenset(("first-reservation", ordinal) for _, ordinal in GUARD_FIRST_SEQUENCE_CASES)
GUARD_FIRST_SEQUENCE_REFUSALS = frozenset(
    "RESERVATION_SEQUENCE_" + boundary for boundary in (
        "CHOICE_CONFIRMATION", "CHOICE_CORRECTION", "CHOICE_COMPLETION",
        "WINNER_REOPEN", "WINNER_PROPOSAL", "WINNER_COMMITMENT", "WINNER_REPLY", "WINNER_COMPLETION",
        "COMPETITOR_REFUSAL", "COMPETITOR_COMPLETION",
        "WRITER_READY", "WRITER_STORE_OPEN", "WRITER_STORE_BEGIN", "WRITER_BLOCKED",
        "WRITER_RESUME_STORE_OPEN", "WRITER_RESUME_STORE_BEGIN", "WRITER_COMPLETION",
        "COLD_FIRST_READ", "COLD_FIRST_COMPLETION", "COLD_SECOND_READ", "COLD_SECOND_COMPLETION",
    )
)

CHOICE_CHECKPOINT_DEADLINE = "RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE"
CHOICE_DEADLINE_PHASES = ("FIRST_PROOF", "CORRECTION", "CORRECTED")
CHOICE_DEADLINE_REFUSALS = frozenset(f"{CHOICE_CHECKPOINT_DEADLINE}_{phase}" for phase in CHOICE_DEADLINE_PHASES)

def line(executable, step):
    phase, ordinal = step
    return f"WORD-VISIT-1 {executable} {phase} {ordinal}\n"


class VisitTimeout(Exception):
    """The active group exceeded its fixed monotonic deadline."""


class VisitProgress:
    def __init__(self, executable, stream):
        if not isinstance(executable, str) or not DIGEST.fullmatch(executable):
            raise ValueError("unexpected image")
        self.executable = executable
        self.stream = stream
        self.position = 0
        self.deadline = None
        self._visit_deadline = None
        self.later_started = False
        self.timed_out = False
        self.completed = False

    def __enter__(self):
        if self.deadline is not None or signal.getitimer(signal.ITIMER_REAL) != (0, 0):
            raise ValueError("visit already timed")
        self.previous_handler = signal.signal(signal.SIGALRM, self._alarm)
        entered_at = time.monotonic()
        self._visit_deadline = entered_at + VISIT_SECONDS
        self.deadline = min(entered_at + ORIGINAL_SECONDS, self._visit_deadline)
        try:
            self._arm()
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *exc):
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, self.previous_handler)

    def _time(self):
        now = time.monotonic()
        if self.deadline is None:
            raise ValueError("visit not timed")
        if self.timed_out or now >= self.deadline:
            self.timed_out = True
            raise VisitTimeout()
        return now

    def _arm(self):
        signal.setitimer(signal.ITIMER_REAL, self.deadline - self._time())

    def _alarm(self, *_):
        # Interrupt blocking Python calls as well as long phases between marks.
        # If delivery precedes the monotonic boundary, rearm only its remainder.
        self._arm()

    def _start_group(self, now, allowance):
        self.deadline = min(now + allowance, self._visit_deadline)
        self._arm()

    def mark(self, phase, ordinal):
        now = self._time()
        step = phase, ordinal
        if (self.completed or self.position == len(STEPS) or type(ordinal) is not int
                or step != STEPS[self.position]):
            raise ValueError("unexpected visit step")
        if step == ("first-reservation", 1):
            self._start_group(now, RESERVATION_SECONDS)
        elif step == ("later-word-save", 1):
            self._start_group(now, LATER_SECONDS)
            self.later_started = True
        elif step == ("reorder", 1):
            self._start_group(now, REORDER_SECONDS)
        elif step == ("interrupted-reservation", 1):
            self._start_group(now, INTERRUPTION_SECONDS)
        self.stream.write(line(self.executable, step))
        self.stream.flush()
        self.position += 1
        self._time()

    def complete(self):
        self._time()
        if self.completed or self.position != len(STEPS):
            raise ValueError("incomplete visit sequence")
        self.completed = True


def last_progress(path, executable):
    """The complete available stream must be one bounded prefix of this image."""
    if not isinstance(executable, str) or not DIGEST.fullmatch(executable):
        return None
    expected = [line(executable, step).encode("ascii") for step in STEPS]
    limit = sum(map(len, expected))
    try:
        with path.open("rb") as file:
            raw = file.read(limit + 1)
    except OSError:
        return None
    if not raw or len(raw) > limit:
        return None
    records = raw.splitlines(keepends=True)
    if records != expected[:len(records)]:
        return None
    return STEPS[len(records) - 1]
