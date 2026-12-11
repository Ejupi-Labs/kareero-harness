import json
import unittest

from reconcile import CASES, reconcile

IDENTITY = {"run": "123456", "attempt": "1", "job": "windows-arm64", "revision": "a" * 40}


def capture_rows():
    for case, (budget, expected) in CASES.items():
        ready = [80, 5]
        cutoff = 50 + budget
        baseline = {
            "start": IDENTITY,
            "runner": {"image": "win11-vs2026-arm64", "version": "20261207.238.1", "arch": "aarch64", "case_count": len(CASES)},
            "native_input": {"spawn_requested": True, "spawn_returned_us": 10, "input": [True, 50, cutoff], "image": [70, 75, True]},
            "child_phases": {"phases": [ready, None, None, None], "invalid": False, "early_lookup_us": None},
            "native_timeout": {"decision": None, "reply": "unavailable", "reply_seen_us": None},
            "native_exit": {"exit": None, "reply": None, "kill_requested": None, "kill": None, "reap": None},
            "terminal": {"actual": expected, "expected": expected, "disposition": "verified"},
        }
        if case == "nonzero_exit":
            baseline["native_exit"]["exit"] = [200, 7]
        elif case == "delayed_owned_reply":
            baseline["child_phases"]["phases"] = [ready, [100, 25], [8_201_000, 8_200_025], [8_201_100, 8_200_600]]
            baseline["native_exit"].update(exit=[8_205_000, 0], reply=[8_205_005, True, True])
        else:
            consumed = ["complete", "scheduler_lookup_timeout"] if case == "lookup_stall" else ["disabled", None]
            baseline["native_timeout"].update(decision=[cutoff + 1, cutoff + 2, cutoff + 3, consumed], reply="absent")
            baseline["native_exit"].update(kill_requested=cutoff + 4, kill=[cutoff + 5, True], reap=[cutoff + 6, True])
            if case == "lookup_stall":
                baseline["child_phases"]["early_lookup_us"] = 150
            else:
                baseline["child_phases"]["phases"][0] = None
        yield from ({"launcher_timing": event, "case": case, "scope": "123456.1", "evidence": data}
                    for event, data in baseline.items())


def capture(rows):
    log = ["Image: windows-11-vs2026-arm64", "Version: 20261207.238.1",
           r'[command]"C:\Program Files\Git\bin\git.exe" log -1 --format=%H', IDENTITY["revision"]]
    log.extend(json.dumps(row, separators=(",", ":")) for row in rows)
    return "\n".join(f"2026-01-01T10:01:00.0000000Z {line}" for line in log).encode()


class CapturedLauncherTiming(unittest.TestCase):
    def test_complete_native_matrix_is_attributable_and_within_record_caps(self):
        report = reconcile(capture(capture_rows()), IDENTITY)
        self.assertTrue(report["all_cases_verified"], report)
        self.assertEqual(list(report["cases"]), list(CASES))

    def test_empty_capture_and_unfinished_cases_stay_visible(self):
        report = reconcile(b"", IDENTITY)
        self.assertFalse(report["all_cases_verified"])
        self.assertEqual([row["inventory"] for row in report["cases"].values()], ["no_attributable_start"] * 4)
        rows = [row for row in capture_rows() if row["case"] == "nonzero_exit" and row["launcher_timing"] == "start"]
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(report["cases"]["nonzero_exit"]["inventory"], "started_without_unique_terminal")
        self.assertEqual(report["cases"]["short_timeout"]["inventory"], "no_attributable_start")

    def test_wrong_attempt_cannot_fill_missing_phase_and_duplicate_termination_is_a_conflict(self):
        rows = list(capture_rows())
        rows[3]["scope"] = "123456.2"
        rows.append(rows[13])
        report = reconcile(capture(rows), IDENTITY)
        self.assertIn("child_phases", report["cases"]["nonzero_exit"]["missing"])
        self.assertIn("terminal", report["cases"]["delayed_owned_reply"]["conflicts"])
        self.assertEqual(len(report["unattributed_lines"]), 1)
        self.assertEqual(report["cases"]["lookup_stall"]["classification"], "verified")
        self.assertFalse(report["all_cases_verified"])

    def test_lost_readiness_preserves_actual_timeout_and_cutoff_samples_are_not_substitutes(self):
        rows = list(capture_rows())
        rows[3]["evidence"]["phases"][0] = None
        rows[6]["evidence"] = {"actual": {"failed": "scheduler_timeout"}, "expected": None, "disposition": "unqualified"}
        rows[9]["evidence"]["image"][1] = rows[9]["evidence"]["input"][2]
        rows[25]["evidence"]["decision"][2] -= 50
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(report["cases"]["nonzero_exit"]["actual"], {"failed": "scheduler_timeout"})
        self.assertIn("after_read_readiness", report["cases"]["nonzero_exit"]["missing"])
        self.assertIn("live_child_image", report["cases"]["delayed_owned_reply"]["missing"])
        self.assertIn("separate_pending_threshold_and_classifier_completion", report["cases"]["lookup_stall"]["missing"])

    def test_extra_checkout_cannot_qualify_an_otherwise_complete_capture(self):
        original = capture(capture_rows())
        extra = b'\n[command]git log -1 --format=%H\n' + b'b' * 40
        report = reconcile(original + extra, IDENTITY)
        self.assertFalse(report["checkout_observed"])
        self.assertFalse(report["all_cases_verified"])

    def test_an_attributable_incompatible_result_is_a_discrepancy(self):
        rows = list(capture_rows())
        rows[6]["evidence"].update(actual={"failed": "scheduler_timeout"}, disposition="discrepancy")
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(report["cases"]["nonzero_exit"]["classification"], "discrepancy")
        self.assertFalse(report["all_cases_verified"])

    def test_a_bad_record_preserves_other_facts_and_never_earns_capture_credit(self):
        rows = list(capture_rows())
        rows[2]["evidence"]["unexpected"] = "a" * 256
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(len(report["malformed_lines"]), 1)
        self.assertEqual(report["cases"]["nonzero_exit"]["actual"], {"failed": "scheduler_exit"})
        self.assertFalse(report["all_cases_verified"])


if __name__ == "__main__":
    unittest.main()
