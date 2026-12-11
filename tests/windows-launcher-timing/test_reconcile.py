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
            baseline["native_exit"].update(kill_requested=cutoff + 4, kill=[cutoff + 5, True, "terminate_process"], reap=[cutoff + 6, True, 1])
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


def event(rows, case, name):
    return next(row["evidence"] for row in rows if row["case"] == case and row["launcher_timing"] == name)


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

    def test_terminal_poll_cannot_predate_input_close_but_ready_can(self):
        rows = list(capture_rows())
        event(rows, "nonzero_exit", "child_phases")["phases"][0][0] = 45
        self.assertTrue(reconcile(capture(rows), IDENTITY)["all_cases_verified"])
        event(rows, "nonzero_exit", "native_exit")["exit"][0] = 49
        report = reconcile(capture(rows), IDENTITY)
        self.assertFalse(report["all_cases_verified"])
        self.assertEqual(report["cases"]["nonzero_exit"]["actual"], {"failed": "scheduler_exit"})

    def test_terminal_and_timeout_receipts_are_mutually_exclusive(self):
        rows = list(capture_rows())
        event(rows, "nonzero_exit", "native_timeout")["decision"] = [8_000_100, 8_000_110, 8_000_120, ["disabled", None]]
        event(rows, "lookup_stall", "native_exit").update(exit=[400, 0], reply=[410, True, True])
        report = reconcile(capture(rows), IDENTITY)
        for case in ("nonzero_exit", "lookup_stall"):
            with self.subTest(case=case):
                self.assertEqual(report["cases"][case]["classification"], "unqualified")
                self.assertTrue(report["cases"][case]["actual"])

    def test_terminal_publication_cannot_move_ahead_of_its_case_phases(self):
        rows = list(capture_rows())
        rows.insert(2, rows.pop(6))
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(report["cases"]["nonzero_exit"]["classification"], "unqualified")
        self.assertEqual(report["cases"]["nonzero_exit"]["actual"], {"failed": "scheduler_exit"})

    def test_parent_delay_samples_cannot_reverse_or_precede_child_spawn(self):
        rows = list(capture_rows())
        event(rows, "delayed_owned_reply", "child_phases")["phases"][3][0] = 101
        event(rows, "lookup_stall", "child_phases")["phases"][0][0] = 9
        report = reconcile(capture(rows), IDENTITY)
        for case in ("delayed_owned_reply", "lookup_stall"):
            with self.subTest(case=case):
                self.assertEqual(report["cases"][case]["classification"], "unqualified")

    def test_early_lookup_delivery_can_precede_datagram_ready_without_implying_a_new_phase(self):
        rows = list(capture_rows())
        event(rows, "lookup_stall", "child_phases")["early_lookup_us"] = 79
        self.assertTrue(reconcile(capture(rows), IDENTITY)["all_cases_verified"])
        event(rows, "lookup_stall", "child_phases")["phases"][1] = [81, 6]
        report = reconcile(capture(rows), IDENTITY)
        self.assertIn("unsupported_child_phase", report["cases"]["lookup_stall"]["conflicts"])
        self.assertFalse(report["all_cases_verified"])

    def test_refused_stop_then_later_reap_is_not_a_forced_cutoff_stop(self):
        rows = list(capture_rows())
        exit_record = event(rows, "short_timeout", "native_exit")
        exit_record["kill"][1] = False
        exit_record["reap"] = [10_000_001, True, 29]
        report = reconcile(capture(rows), IDENTITY)
        short = report["cases"]["short_timeout"]
        self.assertEqual(short["classification"], "unqualified")
        self.assertEqual(short["actual"], {"failed": "scheduler_timeout"})
        self.assertTrue(short["cleanup"]["reap_observed"])
        self.assertEqual(short["cleanup"]["termination"], "scripted_natural_exit")

    def test_wait_without_exit_status_or_reap_at_natural_cutoff_cannot_prove_stop(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "native_exit")["reap"] = [10_000_000, True, 1]
        event(rows, "lookup_stall", "native_exit")["reap"].pop()
        report = reconcile(capture(rows), IDENTITY)
        for case in ("short_timeout", "lookup_stall"):
            with self.subTest(case=case):
                self.assertEqual(report["cases"][case]["classification"], "unqualified")
                self.assertTrue(report["cases"][case]["cleanup"]["reap_observed"])
                self.assertIn("forced_cutoff_stop", report["cases"][case]["missing"])

    def test_live_image_cannot_follow_the_same_terminal_poll(self):
        for case in ("nonzero_exit", "delayed_owned_reply"):
            with self.subTest(case=case):
                rows = list(capture_rows())
                terminal, _ = event(rows, case, "native_exit")["exit"]
                event(rows, case, "native_input")["image"] = [terminal + 1, terminal + 2, True]
                result = reconcile(capture(rows), IDENTITY)["cases"][case]
                self.assertEqual(result["classification"], "unqualified")
                self.assertTrue(result["actual"])

    def test_coarse_image_and_exit_equality_allows_later_independent_packet_receipt(self):
        rows = list(capture_rows())
        case = "delayed_owned_reply"
        terminal, _ = event(rows, case, "native_exit")["exit"]
        event(rows, case, "native_input")["image"][1] = terminal
        event(rows, case, "child_phases")["phases"][3][0] = terminal + 1
        report = reconcile(capture(rows), IDENTITY)
        self.assertTrue(report["all_cases_verified"], report)

    def test_short_timeout_needs_an_explicit_valid_four_null_phase_envelope(self):
        variants = [
            {},
            {"phases": None, "invalid": False, "early_lookup_us": None},
            {"phases": [None] * 3, "invalid": False, "early_lookup_us": None},
            {"phases": [None] * 4, "invalid": True, "early_lookup_us": None},
            {"phases": [None] * 4, "invalid": 0, "early_lookup_us": None},
            {"phases": [None] * 4, "invalid": False},
        ]
        for envelope in variants:
            with self.subTest(envelope=envelope):
                rows = list(capture_rows())
                child = event(rows, "short_timeout", "child_phases")
                child.clear()
                child.update(envelope)
                result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
                self.assertEqual(result["classification"], "unqualified")
                self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})

    def test_same_code_with_wrapper_success_does_not_establish_raw_acceptance(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "native_exit")["kill"] = [50_055, True]
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})
        self.assertEqual(result["cleanup"]["reaped_exit_code"], 1)
        self.assertIsNone(result["cleanup"]["native_stop_accepted"])
        self.assertEqual(result["cleanup"]["stop_source"], "child_kill_wrapper")

    def test_native_refusal_keeps_same_code_reap_without_forced_cause(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "native_exit")["kill"][1] = False
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})
        cleanup = result["cleanup"]
        self.assertIs(cleanup["native_stop_accepted"], False)
        self.assertEqual(cleanup["stop_source"], "terminate_process")
        self.assertTrue(cleanup["reap_observed"])
        self.assertEqual(cleanup["reaped_exit_code"], 1)
        self.assertEqual(cleanup["termination"], "unavailable")
        self.assertLess(cleanup["stop_returned_us"], cleanup["reaped_us"])

    def test_child_elapsed_time_must_fit_the_parent_spawn_to_terminal_interval(self):
        rows = list(capture_rows())
        event(rows, "delayed_owned_reply", "native_exit").update(
            exit=[150, 0], reply=[210, True, True]
        )
        result = reconcile(capture(rows), IDENTITY)["cases"]["delayed_owned_reply"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], "owned")

    def test_child_elapsed_time_also_fits_the_parent_finish_observation(self):
        rows = list(capture_rows())
        event(rows, "delayed_owned_reply", "child_phases")["phases"][2][0] = 150
        result = reconcile(capture(rows), IDENTITY)["cases"]["delayed_owned_reply"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], "owned")

    def test_late_readiness_packet_must_fit_the_natural_exit_bound(self):
        rows = list(capture_rows())
        case = "nonzero_exit"
        ready = event(rows, case, "child_phases")["phases"][0]
        ready[:] = [400, 192]
        self.assertTrue(reconcile(capture(rows), IDENTITY)["all_cases_verified"])

        ready[1] += 1
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertIn("child_phase_chronology", result["conflicts"])
        self.assertEqual(result["actual"], {"failed": "scheduler_exit"})

    def test_valid_delay_cannot_substitute_for_reply_emission_lifetime(self):
        rows = list(capture_rows())
        case = "delayed_owned_reply"
        spawned = event(rows, case, "native_input")["spawn_returned_us"]
        terminal = event(rows, case, "native_exit")["exit"][0]
        phases = event(rows, case, "child_phases")["phases"]
        phases[3] = [terminal + 100, terminal - spawned + 3]
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertIn("child_phase_chronology", result["conflicts"])
        self.assertEqual(result["actual"], "owned")

    def test_parent_bound_allows_only_the_documented_clock_rounding(self):
        rows = list(capture_rows())
        case = "delayed_owned_reply"
        phases = event(rows, case, "child_phases")["phases"]
        child_delay = phases[2][1] - phases[1][1]
        spawned = event(rows, case, "native_input")["spawn_returned_us"]
        # At the rounding boundary, both absolute samples and the full delay
        # fit the lifetime. The finish and emission packets can arrive later.
        phases[0][1] = phases[1][1] = 0
        phases[2][1] = phases[3][1] = child_delay
        exit_record = event(rows, case, "native_exit")
        exit_record["exit"][0] = spawned + child_delay - 2
        self.assertTrue(reconcile(capture(rows), IDENTITY)["all_cases_verified"])
        exit_record["exit"][0] -= 1
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertIn("child_phase_chronology", result["conflicts"])
        self.assertEqual(result["actual"], "owned")

    def test_non_lookup_phases_need_explicit_absent_early_lookup(self):
        for case in ("nonzero_exit", "delayed_owned_reply"):
            with self.subTest(case=case):
                rows = list(capture_rows())
                event(rows, case, "child_phases").pop("early_lookup_us")
                result = reconcile(capture(rows), IDENTITY)["cases"][case]
                self.assertEqual(result["classification"], "unqualified")
                self.assertEqual(result["actual"], CASES[case][1])

    def test_surplus_payload_key_cannot_supply_complete_evidence(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "native_exit")["unexpected"] = None
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})

    def test_raw_stop_acceptance_and_conflicting_reaped_status_have_unknown_cause(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "native_exit")["reap"] = [10_000_001, True, 29]
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})
        self.assertIs(result["cleanup"]["native_stop_accepted"], True)
        self.assertEqual(result["cleanup"]["reaped_exit_code"], 29)
        self.assertEqual(result["cleanup"]["termination"], "unavailable")

    def test_delay_cannot_consume_time_before_spawn_return(self):
        rows = list(capture_rows())
        case = "delayed_owned_reply"
        native = event(rows, case, "native_input")
        native.update(spawn_returned_us=7_000_000, input=[True, 7_000_010, 37_000_010],
                      image=[7_000_012, 7_000_015, True])
        phases = event(rows, case, "child_phases")["phases"]
        phases[0][0] = 7_000_080
        phases[1][0] = 7_000_100
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], "owned")

    def test_inflated_child_epoch_cannot_hide_behind_a_plausible_delay_difference(self):
        rows = list(capture_rows())
        case = "delayed_owned_reply"
        phases = event(rows, case, "child_phases")["phases"]
        for phase in phases:
            phase[1] += 1_000_000_000
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], "owned")

    def test_every_ready_sample_must_fit_its_matching_parent_receipt(self):
        for case in ("nonzero_exit", "lookup_stall"):
            with self.subTest(case=case):
                rows = list(capture_rows())
                event(rows, case, "child_phases")["phases"][0][1] = 1_000_000_000
                result = reconcile(capture(rows), IDENTITY)["cases"][case]
                self.assertEqual(result["classification"], "unqualified")
                self.assertEqual(result["actual"], CASES[case][1])

    def test_early_readiness_allows_only_the_child_sample_rounding(self):
        rows = list(capture_rows())
        case = "nonzero_exit"
        native = event(rows, case, "native_input")
        # Readiness is still observed before the parent input-close timestamp.
        ready = event(rows, case, "child_phases")["phases"][0]
        ready[0] = 45
        ready[1] = ready[0] - native["spawn_returned_us"] + 2
        self.assertTrue(reconcile(capture(rows), IDENTITY)["all_cases_verified"])
        ready[1] += 1
        result = reconcile(capture(rows), IDENTITY)["cases"][case]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], CASES[case][1])

    def test_runner_case_count_must_be_an_integer(self):
        rows = list(capture_rows())
        event(rows, "short_timeout", "runner")["case_count"] = 4.0
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})

    def test_unknown_stop_source_does_not_assign_scripted_exit_cause(self):
        rows = list(capture_rows())
        cleanup = event(rows, "short_timeout", "native_exit")
        cleanup["kill"] = [50_055, False, "unattributed"]
        cleanup["reap"] = [10_000_010, True, 29]
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertEqual(result["actual"], {"failed": "scheduler_timeout"})
        self.assertIsNone(result["cleanup"]["stop_source"])
        self.assertEqual(result["cleanup"]["reaped_exit_code"], 29)
        self.assertEqual(result["cleanup"]["termination"], "unavailable")

    def test_explicit_legacy_wrapper_preserves_known_scripted_exit_scope(self):
        rows = list(capture_rows())
        cleanup = event(rows, "short_timeout", "native_exit")
        cleanup["kill"] = [50_055, True]
        cleanup["reap"] = [10_000_010, True, 29]
        result = reconcile(capture(rows), IDENTITY)["cases"]["short_timeout"]
        self.assertEqual(result["classification"], "unqualified")
        self.assertIsNone(result["cleanup"]["native_stop_accepted"])
        self.assertEqual(result["cleanup"]["stop_source"], "child_kill_wrapper")
        self.assertEqual(result["cleanup"]["termination"], "scripted_natural_exit")

    def test_a_bad_record_preserves_other_facts_and_never_earns_capture_credit(self):
        rows = list(capture_rows())
        rows[2]["evidence"]["unexpected"] = "a" * 256
        report = reconcile(capture(rows), IDENTITY)
        self.assertEqual(len(report["malformed_lines"]), 1)
        self.assertEqual(report["cases"]["nonzero_exit"]["actual"], {"failed": "scheduler_exit"})
        self.assertFalse(report["all_cases_verified"])


if __name__ == "__main__":
    unittest.main()
