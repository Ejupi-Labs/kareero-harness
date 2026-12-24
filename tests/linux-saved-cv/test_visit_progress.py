"""Controls for the two fixed disposable visit budgets and private progress."""

from io import StringIO
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch


DIGEST = "e" * 64
STEPS = tuple((phase, ordinal) for phase, count in (
    ("parent", 8), ("ordinary", 59), ("native-choice", 3), ("published-save", 4),
    ("inspection", 4), ("first-reservation", 4), ("later-word-save", 8), ("final-verification", 1),
) for ordinal in range(1, count + 1))
TRANSITION = STEPS.index(("later-word-save", 1))


def wire(steps=STEPS, digest=DIGEST):
    return "".join(f"WORD-VISIT-1 {digest} {phase} {ordinal}\n" for phase, ordinal in steps).encode("ascii")


class VisitBudgetTests(unittest.TestCase):
    def test_exact_first_deadline_prevents_transition_and_cannot_restart(self):
        import visit_progress as progress
        source = StringIO()
        now = [30.0]
        with patch.object(progress.time, "monotonic", side_effect=lambda: now[0]), \
                patch.object(progress.signal, "setitimer"):
            with progress.VisitProgress(DIGEST, source) as visit:
                for step in STEPS[:TRANSITION]:
                    visit.mark(*step)
                now[0] += 720
                with self.assertRaises(progress.VisitTimeout):
                    visit.mark(*STEPS[TRANSITION])
                with self.assertRaises(progress.VisitTimeout):
                    visit.mark(*STEPS[TRANSITION])
        self.assertEqual(source.getvalue().encode(), wire(STEPS[:TRANSITION]))

    def test_later_deadline_starts_at_actual_transition_and_never_extends(self):
        import visit_progress as progress
        source = StringIO()
        now = [10.0]
        with patch.object(progress.time, "monotonic", side_effect=lambda: now[0]), \
                patch.object(progress.signal, "setitimer"):
            with progress.VisitProgress(DIGEST, source) as visit:
                for step in STEPS[:TRANSITION]:
                    visit.mark(*step)
                now[0] = 100.0
                visit.mark(*STEPS[TRANSITION])
                now[0] += 839.0
                for step in STEPS[TRANSITION + 1:]:
                    visit.mark(*step)
                now[0] += 1.0
                with self.assertRaises(progress.VisitTimeout):
                    visit.complete()
        self.assertEqual(source.getvalue().encode(), wire())

    def test_both_budgets_interrupt_a_blocking_wait(self):
        import visit_progress as progress
        for later in (False, True):
            with self.subTest(later=later), patch.object(progress, "ORIGINAL_SECONDS", 1 if later else 0.05), \
                    patch.object(progress, "LATER_SECONDS", 0.05):
                source = StringIO()
                started = time.monotonic()
                with self.assertRaises(progress.VisitTimeout):
                    with progress.VisitProgress(DIGEST, source) as visit:
                        if later:
                            for step in STEPS[:TRANSITION + 1]:
                                visit.mark(*step)
                        else:
                            visit.mark(*STEPS[0])
                        time.sleep(3)
                self.assertLess(time.monotonic() - started, 2)
                self.assertEqual(source.getvalue().encode(), wire(STEPS[:TRANSITION + 1] if later else STEPS[:1]))

    def test_complete_sequence_is_required_even_without_expiration(self):
        import visit_progress as progress
        source = StringIO()
        with progress.VisitProgress(DIGEST, source) as visit:
            with self.assertRaises(ValueError):
                visit.mark(*STEPS[1])
            visit.mark(*STEPS[0])
            with self.assertRaises(ValueError):
                visit.mark(*STEPS[0])
            with self.assertRaises(ValueError):
                visit.complete()
            for step in STEPS[1:]:
                visit.mark(*step)
            visit.complete()
            with self.assertRaises(ValueError):
                visit.mark(*STEPS[-1])
        self.assertEqual(source.getvalue().encode(), wire())


class ProgressReceiptTests(unittest.TestCase):
    def test_last_attributable_start_is_a_strict_prefix_of_the_fixed_sequence(self):
        import visit_progress as progress
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "progress"
            for length in (1, 8, 24, TRANSITION, TRANSITION + 1, len(STEPS)):
                path.write_bytes(wire(STEPS[:length]))
                self.assertEqual(progress.last_progress(path, DIGEST), STEPS[length - 1])
            for invalid in (
                    b"", wire(STEPS[1:3]), wire((STEPS[0], STEPS[0])), wire((STEPS[0], STEPS[2])),
                    wire((STEPS[1], STEPS[0])), wire(STEPS[:2], "f" * 64),
                    wire(STEPS[:2])[:-1], wire(STEPS[:2]) + b"private text\n",
                    wire() + wire(STEPS[-1:]), wire(STEPS[:1]).replace(b" 1\n", b" 01\n"),
                    wire() * 100, wire(STEPS[:2]).replace(b"parent", b"unknown", 1)):
                path.write_bytes(invalid)
                with self.subTest(length=len(invalid)):
                    self.assertIsNone(progress.last_progress(path, DIGEST))
            path.unlink()
            self.assertIsNone(progress.last_progress(path, DIGEST))


if __name__ == "__main__":
    unittest.main()
