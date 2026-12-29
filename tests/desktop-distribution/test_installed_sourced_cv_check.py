"""Bounded results for a two-session installed paragraph edit."""

import copy
import unittest

from installed_sourced_cv_check import (
    DESKTOP, DIGESTS, PIN_LENGTHS, STEPS, checked_result, new_receipt,
)


class SourcedCvCheckTests(unittest.TestCase):
    def setUp(self):
        self.pins = {name: "a" * size for name, size in PIN_LENGTHS.items()}

    def progress(self, count):
        report = new_receipt(self.pins)
        steps = report["observations"] = list(STEPS[:count])
        for name in ("direct-window", "agent-window"):
            if name in steps:
                report["viewports"].append(dict(DESKTOP))
        for name, key in DIGESTS.items():
            if name in steps:
                report[key] = ("b" if key == "seedSha256" else "c") * 64
        if "agent-window-closed" in steps:
            report["pendingObserved"] = False
        if count == len(STEPS):
            report.update(outcome="PASS", reason="complete")
        else:
            report["reason"] = "sourced-cv-grant"
        return report

    def test_require_the_whole_visit_and_preserve_every_bounded_stop(self):
        for count in range(len(STEPS) + 1):
            report = self.progress(count)
            with self.subTest(count=count):
                self.assertEqual(checked_result(report, self.pins, 0), report)
                self.assertIsNone(checked_result(report, self.pins, 97))
                self.assertIsNone(checked_result(report, self.pins, False))
                if count < len(STEPS):
                    report.update(outcome="PASS", reason="complete")
                    self.assertIsNone(checked_result(report, self.pins, 0))

    def test_distinct_seed_and_exact_closed_records_on_the_second_visit(self):
        report = self.progress(len(STEPS))
        for name, value in (("seedSha256", "c" * 64), ("agentSha256", "d" * 64),
                            ("directSha256", "x" * 64), ("pendingObserved", 0),
                            ("observations", list(reversed(STEPS))),
                            ("viewports", [DESKTOP, {"width": 960.0, "height": 700}]),
                            ("viewports", [DESKTOP, {"width": 600, "height": 480}]),
                            ("extra", "text must remain private")):
            with self.subTest(field=name):
                self.assertIsNone(checked_result({**report, name: value}, self.pins, 0))
        report["pendingObserved"] = True
        self.assertEqual(checked_result(report, self.pins, 0), report)

    def test_reject_foreign_packages_driver_fixtures_and_unbounded_failures(self):
        report = self.progress(len(STEPS))
        for name in self.pins:
            changed = copy.deepcopy(report)
            changed["package"][name] = "d" * len(self.pins[name])
            self.assertIsNone(checked_result(changed, self.pins, 0))
        for key in ("seedSha256", "directSha256", "agentSha256", "pendingObserved", "reason"):
            stop = self.progress(1)
            stop[key] = "unbounded error"
            self.assertIsNone(checked_result(stop, self.pins, 0))
