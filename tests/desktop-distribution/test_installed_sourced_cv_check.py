"""Bounded results for a two-session installed CV reorder."""

import copy
import io
import json
from pathlib import Path
import unittest
from unittest.mock import patch

import installed_order_focus as focus
import installed_sourced_cv_check as checker
from installed_sourced_cv_check import (
    DESKTOP, DIGESTS, PIN_LENGTHS, STEPS, checked_result, new_receipt,
)


class SourcedCvCheckTests(unittest.TestCase):
    def setUp(self):
        self.pins = {name: "a" * size for name, size in PIN_LENGTHS.items()}

    def dispatch(self, *command, scale=1, pins=None):
        argv = ["installed_sourced_cv_check.py"]
        for key, value in (self.pins if pins is None else pins).items():
            argv.extend(["--" + key, value])
        argv.extend(["--scale", str(scale), *command])
        with patch.object(checker.sys, "argv", argv):
            return checker.main()

    def test_import_and_repeated_dispatch_share_closed_reasons(self):
        reasons = checker.FAILURES
        self.assertIsInstance(reasons, frozenset)
        self.assertEqual(reasons, checker.WINDOW_FAILURES | checker.PRODUCER_FAILURES |
                         checker.RECORD_FAILURES | checker.RESOURCE_FAILURES | focus.FAILURES | {
                             "account-preflight", "package-verification", "occupied-workspace",
                             "unexpected-failure", "session-start", "window-start", "window-identity",
                             "accessibility-unavailable", "control-unavailable", "native-state",
                             "window-close", "scope-retirement", "driver-verification", "sourced-cv-drift",
                         })
        for reason in focus.FAILURES:
            stop = dict(self.progress(0), reason=reason)
            self.assertEqual(checked_result(stop, self.pins, 0, 1), stop)
        with patch.object(checker, "compare") as compare:
            for scale in (1, 2):
                self.assertEqual(self.dispatch("compare", "results", scale=scale), 0)
                compare.assert_called_once_with(Path("results"), self.pins)
                compare.reset_mock()
                self.assertIs(checker.FAILURES, reasons)

    def test_refusals_survive_run_recovery_and_summary_without_becoming_successes(self):
        for reason, expected in ((focus.EVENT, focus.EVENT), (focus.pixels.SHIFT, focus.pixels.SHIFT),
                                 ("unknown private reason", "unexpected-failure")):
            with (self.subTest(reason=reason), patch.object(checker, "registered_home", return_value=Path("home")),
                  patch.object(checker, "prove_route", side_effect=checker.CheckFailure(reason)) as route,
                  patch.object(checker, "write_private_result") as write):
                self.assertEqual(self.dispatch("run", "archive", "package.json"), 0)
                route.assert_called_once()
                stop = dict(new_receipt(self.pins, 1), reason=expected)
                write.assert_called_once_with(Path("home"), stop)
            stream = io.BytesIO()
            with (patch.object(checker, "registered_home", return_value=Path("home")),
                  patch.object(checker, "read_private_result", return_value=stop),
                  patch.object(checker.sys, "stdout", buffer=stream)):
                self.assertEqual(self.dispatch("recover"), 0)
            with (patch.object(checker, "bounded_bytes", return_value=stream.getvalue()),
                  patch.object(checker.sys, "stdout", new_callable=io.StringIO) as summary):
                self.assertEqual(self.dispatch("summarize", "carrier", "0", "output"), 1)
                self.assertEqual(json.loads(summary.getvalue()), stop)

    def test_bad_pins_and_contradictory_recovery_stop_before_use(self):
        with patch.object(checker, "compare") as compare:
            for name in self.pins:
                self.assertEqual(self.dispatch("compare", "results", pins={**self.pins, name: "bad"}), 2)
            compare.assert_not_called()
        for invalid in (dict(self.progress(1), reason="unknown"),
                        dict(self.progress(1), outcome="PASS", reason="complete"),
                        dict(self.progress(len(STEPS)), reason=focus.EVENT)):
            with (patch.object(checker, "registered_home", return_value=Path("home")),
                  patch.object(checker, "read_private_result", return_value=invalid),
                  patch.object(checker.evidence, "transfer") as transfer):
                self.assertEqual(self.dispatch("recover"), 2)
                transfer.assert_not_called()

    def progress(self, count):
        report = new_receipt(self.pins, 1)
        steps = report["observations"] = list(STEPS[:count])
        for name in ("direct-window", "cold-window"):
            if name in steps:
                report["viewports"].append(dict(DESKTOP))
        for name, key in DIGESTS.items():
            if name in steps:
                report[key] = ("b" if key == "seedSha256" else "c") * 64
        if count == len(STEPS):
            report.update(outcome="PASS", reason="complete")
        else:
            report["reason"] = "sourced-cv-grant"
        return report

    def test_require_the_whole_visit_and_preserve_every_bounded_stop(self):
        for count in range(len(STEPS) + 1):
            report = self.progress(count)
            with self.subTest(count=count):
                self.assertEqual(checked_result(report, self.pins, 0, 1), report)
                self.assertIsNone(checked_result(report, self.pins, 97, 1))
                self.assertIsNone(checked_result(report, self.pins, False, 1))
                if count < len(STEPS):
                    report.update(outcome="PASS", reason="complete")
                    self.assertIsNone(checked_result(report, self.pins, 0, 1))

    def test_distinct_seed_and_exact_closed_records_on_the_second_visit(self):
        report = self.progress(len(STEPS))
        for name, value in (("seedSha256", "c" * 64), ("coldSha256", "d" * 64),
                            ("directSha256", "x" * 64), ("focusSha256", None), ("scale", True), ("scale", 2),
                            ("observations", list(reversed(STEPS))),
                            ("viewports", [DESKTOP, {"width": 960.0, "height": 480}]),
                            ("viewports", [DESKTOP, {"width": 600, "height": 480}]),
                            ("extra", "text must remain private")):
            with self.subTest(field=name):
                self.assertIsNone(checked_result({**report, name: value}, self.pins, 0, 1))
        self.assertEqual(checked_result(report, self.pins, 0, 1), report)

    def test_reject_foreign_packages_driver_fixtures_and_unbounded_failures(self):
        report = self.progress(len(STEPS))
        for name in self.pins:
            changed = copy.deepcopy(report)
            changed["package"][name] = "d" * len(self.pins[name])
            self.assertIsNone(checked_result(changed, self.pins, 0, 1))
        for key in ("seedSha256", "directSha256", "coldSha256", "focusSha256", "reason"):
            stop = self.progress(1)
            stop[key] = "unbounded error"
            self.assertIsNone(checked_result(stop, self.pins, 0, 1))
