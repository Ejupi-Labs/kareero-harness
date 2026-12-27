"""Controls for the separate disposable visit budgets and private progress."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch


DIGEST = "e" * 64
STEPS = tuple((phase, ordinal) for phase, count in (
    ("parent", 8), ("ordinary", 59), ("native-choice", 3), ("published-save", 4),
    ("inspection", 4), ("first-reservation", 4), ("later-word-save", 8), ("reorder", 12), ("interrupted-reservation", 8), ("final-verification", 1),
) for ordinal in range(1, count + 1))
RESERVATION_TRANSITION = STEPS.index(("first-reservation", 1))
TRANSITION = STEPS.index(("later-word-save", 1))
REORDER_TRANSITION = STEPS.index(("reorder", 1))
INTERRUPTION_TRANSITION = STEPS.index(("interrupted-reservation", 1))


def wire(steps=STEPS, digest=DIGEST):
    return "".join(f"WORD-VISIT-1 {digest} {phase} {ordinal}\n" for phase, ordinal in steps).encode("ascii")


class VisitBudgetTests(unittest.TestCase):
    def test_exact_reservation_start_earns_one_non_sliding_window(self):
        import visit_progress as progress

        self.assertEqual(RESERVATION_TRANSITION, 78)
        self.assertEqual(len(STEPS), 111)
        for start_at in (729.0, 730.0):
            with self.subTest(start_at=start_at):
                trace = StringIO()
                now = [10.0]
                with (patch.object(progress.time, "monotonic", side_effect=lambda: now[0]),
                      patch.object(progress.signal, "setitimer") as timer):
                    with progress.VisitProgress(DIGEST, trace) as visit:
                        for step in STEPS[:RESERVATION_TRANSITION]:
                            visit.mark(*step)
                        self.assertEqual(visit.deadline, 730.0)
                        now[0] = start_at
                        if start_at == 730.0:
                            with self.assertRaises(progress.VisitTimeout):
                                visit.mark("first-reservation", 1)
                            self.assertEqual(trace.getvalue().encode(), wire(STEPS[:RESERVATION_TRANSITION]))
                            continue
                        for invalid in (("first-reservation", 2), ("later-word-save", 1)):
                            with self.assertRaises(ValueError):
                                visit.mark(*invalid)
                            self.assertEqual(visit.deadline, 730.0)
                        visit.mark("first-reservation", 1)
                        self.assertEqual(visit.deadline, start_at + 720)
                        with self.assertRaises(ValueError):
                            visit.mark("first-reservation", 1)
                        now[0] += 719
                        visit._alarm()
                        timer.assert_called_with(progress.signal.ITIMER_REAL, 1)
                        for step in STEPS[RESERVATION_TRANSITION + 1:TRANSITION]:
                            visit.mark(*step)
                        visit.mark("later-word-save", 1)
                        self.assertEqual(visit.deadline, now[0] + 1080)
                        self.assertEqual(trace.getvalue().encode(), wire(STEPS[:TRANSITION + 1]))

    def test_separate_bound_observer_without_v9_marks_has_only_original_window(self):
        import visit_progress as progress

        with (patch.object(progress.time, "monotonic", side_effect=(10, 10, 730)),
              patch.object(progress.signal, "setitimer")):
            trace = StringIO()
            with progress.VisitProgress(DIGEST, trace) as visit:
                self.assertEqual(visit.deadline, 730)
                with self.assertRaises(progress.VisitTimeout):
                    visit._time()
        self.assertEqual(trace.getvalue(), "")

    def test_exact_reservation_deadline_prevents_later_transition_and_cannot_restart(self):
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
                now[0] += 1079.0
                for step in STEPS[TRANSITION + 1:REORDER_TRANSITION]:
                    visit.mark(*step)
                now[0] += 1.0
                with self.assertRaises(progress.VisitTimeout):
                    visit.mark(*STEPS[REORDER_TRANSITION])
        self.assertEqual(source.getvalue().encode(), wire(STEPS[:REORDER_TRANSITION]))

    def test_reorder_deadline_prevents_a_late_interruption_visit(self):
        import visit_progress as progress
        source = StringIO()
        now = [30.0]
        with patch.object(progress.time, "monotonic", side_effect=lambda: now[0]), \
                patch.object(progress.signal, "setitimer"):
            with progress.VisitProgress(DIGEST, source) as visit:
                for step in STEPS[:REORDER_TRANSITION]:
                    visit.mark(*step)
                now[0] += 1079.0
                visit.mark(*STEPS[REORDER_TRANSITION])
                now[0] += 1439.0
                for step in STEPS[REORDER_TRANSITION + 1:INTERRUPTION_TRANSITION]:
                    visit.mark(*step)
                now[0] += 1.0
                with self.assertRaises(progress.VisitTimeout):
                    visit.mark(*STEPS[INTERRUPTION_TRANSITION])
        self.assertEqual(source.getvalue().encode(), wire(STEPS[:INTERRUPTION_TRANSITION]))

    def test_interruption_window_includes_final_verification_and_cannot_restart(self):
        import visit_progress as progress
        source = StringIO()
        now = [30.0]
        with patch.object(progress.time, "monotonic", side_effect=lambda: now[0]), \
                patch.object(progress.signal, "setitimer") as timer:
            with progress.VisitProgress(DIGEST, source) as visit:
                for step in STEPS[:INTERRUPTION_TRANSITION - 1]:
                    visit.mark(*step)
                now[0] += 1439.0
                with self.assertRaises(ValueError):
                    visit.mark(*STEPS[INTERRUPTION_TRANSITION])
                self.assertEqual(visit.deadline, now[0] + 1)
                visit.mark(*STEPS[INTERRUPTION_TRANSITION - 1])
                visit.mark(*STEPS[INTERRUPTION_TRANSITION])
                self.assertEqual(visit.deadline, now[0] + 960)
                now[0] += 959.0
                with self.assertRaises(ValueError):
                    visit.mark(*STEPS[INTERRUPTION_TRANSITION])
                visit._alarm()
                timer.assert_called_with(progress.signal.ITIMER_REAL, 1)
                for step in STEPS[INTERRUPTION_TRANSITION + 1:]:
                    visit.mark(*step)
                self.assertEqual(visit.deadline, now[0] + 1)
                now[0] += 1.0
                with self.assertRaises(progress.VisitTimeout):
                    visit.complete()
                with self.assertRaises(progress.VisitTimeout):
                    visit.complete()
        self.assertEqual(source.getvalue().encode(), wire())

    def test_fixed_visit_cutoff_limits_interruptions_and_final_verification(self):
        import visit_progress as progress

        for finish_at in (4329.875, 4330.0, 4330.125):
            with self.subTest(finish_at=finish_at):
                source = StringIO()
                now = [10.0]
                with (patch.object(progress.time, "monotonic", side_effect=lambda: now[0]),
                      patch.object(progress.signal, "setitimer") as timer):
                    with progress.VisitProgress(DIGEST, source) as visit:
                        boundaries = {
                            0: (10.0, 730.0),
                            RESERVATION_TRANSITION: (729.875, 1449.875),
                            TRANSITION: (1449.75, 2529.75),
                            REORDER_TRANSITION: (2529.625, 3969.625),
                            INTERRUPTION_TRANSITION: (3969.5, 4330.0),
                        }
                        for index, step in enumerate(STEPS):
                            if index in boundaries:
                                now[0], expected = boundaries[index]
                            if step == ("final-verification", 1):
                                now[0] = 4329.875
                                visit._alarm()
                                timer.assert_called_with(progress.signal.ITIMER_REAL, 0.125)
                            visit.mark(*step)
                            self.assertEqual(visit.deadline, expected)
                        now[0] = finish_at
                        if finish_at < 4330.0:
                            visit.complete()
                            self.assertTrue(visit.completed)
                        else:
                            with self.assertRaises(progress.VisitTimeout):
                                visit._alarm()
                            with self.assertRaises(progress.VisitTimeout):
                                visit.complete()
                            self.assertFalse(visit.completed)
                self.assertEqual(source.getvalue().encode(), wire())

    def test_each_budget_interrupts_a_blocking_wait(self):
        import visit_progress as progress
        for boundary, length in (("ORIGINAL_SECONDS", 1), ("RESERVATION_SECONDS", RESERVATION_TRANSITION + 1),
                                 ("LATER_SECONDS", TRANSITION + 1),
                                 ("REORDER_SECONDS", REORDER_TRANSITION + 1),
                                 ("INTERRUPTION_SECONDS", INTERRUPTION_TRANSITION + 1), ("VISIT_SECONDS", 1)):
            with self.subTest(boundary=boundary), patch.object(progress, boundary, 0.05):
                source = StringIO()
                started = time.monotonic()
                with self.assertRaises(progress.VisitTimeout):
                    with progress.VisitProgress(DIGEST, source) as visit:
                        for step in STEPS[:length]:
                            visit.mark(*step)
                        time.sleep(3)
                self.assertLess(time.monotonic() - started, 2)
                self.assertEqual(source.getvalue().encode(), wire(STEPS[:length]))

    def test_complete_sequence_is_required_even_without_expiration(self):
        import visit_progress as progress
        source = StringIO()
        with progress.VisitProgress(DIGEST, source) as visit:
            with self.assertRaises(ValueError):
                visit.mark(*STEPS[1])
            with self.assertRaises(ValueError):
                visit.mark("parent", True)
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

    def test_observer_marks_an_interrupted_blocking_group_as_limit_even_without_final_receipt(self):
        import observe
        import visit_progress as progress
        arguments = ["observe.py", "--executable", "/synthetic/image", "--home", "/synthetic/home",
                     "--gate", "/synthetic/gate", "--uid", "61001", "--gid", "61001", "--digest", DIGEST]

        def interrupted(_, report, visit):
            visit.mark(*STEPS[0])
            report["parents"] = 1
            time.sleep(3)

        with patch.object(observe.sys, "argv", arguments), patch.object(observe, "run", interrupted), \
                patch.object(progress, "ORIGINAL_SECONDS", 0.05), redirect_stdout(StringIO()) as output, \
                redirect_stderr(StringIO()) as trace:
            self.assertEqual(observe.main(), 124)
        self.assertEqual(trace.getvalue().encode(), wire(STEPS[:1]))
        result = json.loads(output.getvalue())
        self.assertEqual((result["outcome"], result["refusal"]), ("INCOMPLETE", "LIMIT"))


class ProgressReceiptTests(unittest.TestCase):
    def test_last_attributable_start_is_a_strict_prefix_of_the_fixed_sequence(self):
        import visit_progress as progress
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "progress"
            for length in (1, 8, 24, TRANSITION, TRANSITION + 1, REORDER_TRANSITION, REORDER_TRANSITION + 1, len(STEPS) - 8, len(STEPS) - 1, len(STEPS)):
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
