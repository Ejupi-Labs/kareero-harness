"""Negative controls for the hosted first-applicant check. No real account required."""

from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

import applicant_assessment_check as driver
from applicant_assessment_check import (
    CASES, CHECKS, COEXISTENCE, COMMANDS, SETUP, CheckFailed,
    check_directory, check_evidence, check_inventory, check_writing_record,
    check_output, prepare_case, require_readable_ancestor, select_binary,
)


REPORT_STEPS = {
    "report-writer": ("enrollment", "unused_witness", "campaign", "applicant", "history", "empty",
                      "offer", "invalid_date", "first_save", "first_check", "replay", "conflict",
                      "second_offer", "second_save", "retained_pair", "original_email", "sibling_email", "namesake",
                      "unrelated", "handoff"),
    "report-reader": ("handoff", "applicant", "history", "retained_pair", "first_check", "second_check",
                      "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-editor": ("handoff", "applicant", "history", "originals", "correction_offer",
                      "correction_save", "correction_check", "withdrawal_offer", "withdrawal_check",
                      "earlier_correction", "responses", "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-verifier": ("handoff", "applicant", "history", "chain", "correction_check", "withdrawal_check",
                        "originals", "responses", "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-retainer": ("handoff", "applicant", "history", "retained", "shortlist", "namesake", "complete"),
    "report-resolver": ("handoff", "applicant", "history", "fenced", "shortlist", "namesake", "complete"),
    "report-retrier": ("handoff", "applicant", "history", "recovered", "responses", "shortlist", "namesake", "complete"),
    "report-witness": ("handoff", "applicant", "history", "committed", "responses", "shortlist", "namesake", "complete"),
}


def progress(case, steps=None):
    role = case.split("-")[1]
    return [f"KAREERO_REPORT_PROGRESS {role} {step}" for step in (REPORT_STEPS[case] if steps is None else steps)]


class AssessmentChecks(unittest.TestCase):
    def test_selects_one_library_test_from_the_expected_manifest(self):
        manifest = Path("/source/src-tauri/Cargo.toml")
        executable = "/source/src-tauri/target/debug/deps/kareero_lib-1234"
        item = dict(reason="compiler-artifact", target={"name": "kareero_lib"},
                    manifest_path=str(manifest), profile={"test": True}, executable=executable)
        valid = json.dumps(item)
        production = json.dumps(dict(item, profile={"test": False}))
        different = json.dumps(dict(item, manifest_path="/other/Cargo.toml"))
        self.assertEqual(select_binary([production, different, valid], manifest), Path(executable))
        for lines in ([], [production], [different], [valid, valid],
                      [json.dumps(dict(item, executable=None))]):
            with self.assertRaises(CheckFailed):
                select_binary(lines, manifest)

    def test_only_one_exact_test_may_run(self):
        name = CASES["two-goals"]
        check_inventory(name, f"{name}: test\n\n1 test, 0 benchmarks\n")
        for record in ("", "0 tests, 0 benchmarks", f"{name}_other: test",
                       f"{name}: test\n{name}: test", f"{name}: test\nextra: test"):
            with self.assertRaises(CheckFailed):
                check_inventory(name, record)

    def result(self, case):
        observed = "\n".join([*progress(case), CHECKS[case]]) if case in REPORT_STEPS else CHECKS[case]
        return (f"running 1 test\ntest {CASES[case]} ... ok\n\nsuccesses:\n\n"
                f"---- {CASES[case]} stdout ----\n{observed}\n"
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 826 filtered out; "
                "finished in 0.01s\n")

    def failed_report(self, case, observations):
        return (f"running 1 test\ntest {CASES[case]} ... FAILED\n\nfailures:\n\n"
                f"---- {CASES[case]} stdout ----\n" + "\n".join(observations) +
                f"\nprivate native assertion and path /private/owner\n\nfailures:\n    {CASES[case]}\n\n"
                "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 826 filtered out; "
                "finished in 0.01s\n")

    def test_a_passing_test_without_real_account_entry_is_not_proof(self):
        for case in ("two-goals", "fresh-reader"):
            output = self.result(case)
            check_output(case, output)
            for replaced in (output.replace(CHECKS[case], ""),
                             output.replace(CHECKS[case], CHECKS[case] + "\n" + CHECKS[case]),
                             output.replace(CASES[case], "other_test"),
                             output.replace("1 passed", "0 passed"),
                             output.replace("0 ignored", "1 ignored")):
                with self.assertRaises(CheckFailed):
                    check_output(case, replaced)

    def test_every_sensitive_and_unrelated_leaf_is_observed_in_both_modes(self):
        rows = []
        for parent, names in [
            ("control", ["original.pending", "applicant-settlement.pending"]),
            ("registry", ["applicant-registry.sqlite3-wal", "applicant-registry.sqlite3-shm"]),
        ]:
            for leaf in [*names, "synthetic-unrelated-sibling"]:
                for transient in ("true", "false"):
                    withheld = "true" if leaf in names else "false"
                    rows.append(f"{leaf} in {parent}: transient={transient}, withheld={withheld}")
        base = self.result("late-names")
        check_output("late-names", base + "\n".join(rows))
        for changed in (rows[:-1], rows + rows[:1], rows[1:] + rows[1:2],
                        [row.replace("withheld=true", "withheld=false") for row in rows]):
            with self.assertRaises(CheckFailed):
                check_output("late-names", base + "\n".join(changed))

    def test_traversal_alone_is_insufficient_for_opening_the_registered_home(self):
        require_readable_ancestor(Path("/"))
        with patch("os.open", side_effect=PermissionError()):
            with self.assertRaises(CheckFailed):
                require_readable_ancestor(Path("/"))

    def test_private_roots_reject_substitution_and_leave_configuration_uninitialized(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            uid = root.stat().st_uid
            check_directory(root, uid)
            with self.assertRaises(CheckFailed):
                check_directory(root, uid + 1)
            opened = root / "unsafe"
            opened.mkdir(mode=0o700)
            opened.chmod(0o750)
            link = root / "link"
            link.symlink_to(root, target_is_directory=True)
            for unsafe in (opened, link):
                with self.assertRaises(CheckFailed):
                    check_directory(unsafe, uid)
            case = root / "kareero-account-review-synthetic"
            case.mkdir(mode=0o700)
            with patch.dict("os.environ", {"FAKE_SECRET": "never pass"}):
                env = prepare_case(root, case)
            self.assertNotIn("FAKE_SECRET", env)
            self.assertEqual(env["KAREERO_ACCOUNT_REVIEW_CASE"], str(case))
            self.assertFalse((Path(env["XDG_CONFIG_HOME"]) / "com.ejupilabs.kareero").exists())
            old = Path(env["XDG_DATA_HOME"]) / "com.ejupilabs.kareero" / "old-saved-item"
            self.assertEqual(old.read_bytes(), b"synthetic existing saved item")
            with self.assertRaises(CheckFailed):
                prepare_case(root, case)

    def test_writing_case_must_enter_the_requested_fixture_and_reach_the_command(self):
        self.assertEqual(len(COMMANDS), 13)
        self.assertEqual(len(SETUP), 4)
        self.assertEqual(len(COEXISTENCE), 2)
        self.assertEqual(len(CASES), 63)
        self.assertEqual(len(set(CASES.values())), 63)
        self.assertEqual(set(CHECKS), set(CASES))
        for case in (*SETUP, *COEXISTENCE, *COMMANDS, "writing-return"):
            lines = [] if case == "writing-return" else ["WRITING_CURRENT_PERSON_FIXTURE_ENTERED"]
            if case in COMMANDS or case in COEXISTENCE:
                lines.append("STORE_WRITING_FIXTURE_ENTERED")
            if case in COMMANDS or case == "writing-return":
                lines.append("WRITING_COMMAND_FIXTURE_ENTERED")
            if case in COMMANDS:
                lines.append("WRITING_COMMAND_BOUNDARY_REACHED action=open")
            success = self.result(case) + "\n".join(lines)
            check_output(case, success)
            for signal in [*lines, CHECKS[case]]:
                with self.assertRaises(CheckFailed):
                    check_output(case, success.replace(signal, ""))
            for signal in (CHECKS[case], lines[0]):
                with self.assertRaises(CheckFailed):
                    check_output(case, success + "\n" + signal)

    def test_direct_follow_must_recover_the_same_refusal_and_preserve_the_other_winner(self):
        case = "company-direct"
        retry = "KAREERO_COMPANY_SHELF_CHECK exact retry refusal=1 recovered=1"
        winner = "KAREERO_COMPANY_SHELF_CHECK exact retry winner=1 extra_receipt=0"
        marker = CHECKS[case]
        confirmed = "\n".join((retry, winner, marker))
        simple = self.result(case)
        success = simple.replace(marker, confirmed)
        check_output(case, success)
        for rejected in (simple, success.replace(retry, ""), success.replace(winner, ""),
                         success.replace(retry, winner).replace(marker, retry),
                         success.replace(confirmed, "\n".join((winner, retry, marker))),
                         success.replace("extra_receipt=0", "extra_receipt=1"),
                         success.replace(retry, retry + "\n" + retry),
                         retry + "\n" + success.replace(retry, ""), success + "\n" + winner):
            with self.assertRaises(CheckFailed):
                check_output(case, rejected)
        with self.assertRaises(CheckFailed):
            check_output("company-reader", self.result("company-reader") + "\n" + retry)

    def test_company_shelf_reaches_the_registered_owner_and_preserves_earlier_work(self):
        owner = "applicant_enrollment_review::owner::consent::tests::settlement::company_shelf::"
        expected = {
            "company-direct": ("review_an_official_source_and_recover_its_actual_follow_from_the_selected_goal",
                               "direct saved=1 returned=1"),
            "company-existing": ("existing_writing_and_report_effects_keep_their_original_owner_after_company_extension",
                                 "existing originals=2 revisions=3"),
            "company-settled": ("previously_settled_applicant_has_direct_company_navigation_without_a_company_write",
                                "settled passive=1"),
            "company-reader": ("projection::original_company_reader_requires_reconciled_lifecycle_and_current_goal",
                               "reader scoped=1"),
        }
        self.assertEqual(driver.COMPANY_SHELF, tuple(expected))
        # The nested visit executes the four ordinary helpers together. The
        # recovery roles only run in the independent eight-process journey.
        ordinary = ("report-writer", "report-reader", "report-editor", "report-verifier")
        recovery = ("report-retainer", "report-resolver", "report-retrier", "report-witness")
        inner = [line for case in ordinary for line in progress(case)
                 if line.split()[-1] not in ("enrollment", "unused_witness", "handoff", "complete")]
        for case, (name, end) in expected.items():
            self.assertEqual(CASES[case], owner + name)
            signal = "KAREERO_COMPANY_SHELF_CHECK " + end
            self.assertEqual(CHECKS[case], signal)
            body = self.result(case)
            output = body.replace(signal, "\n".join([*inner, signal])) if case == "company-existing" else body
            if case == "company-direct":
                output = body.replace(signal, "\n".join((
                    "KAREERO_COMPANY_SHELF_CHECK exact retry refusal=1 recovered=1",
                    "KAREERO_COMPANY_SHELF_CHECK exact retry winner=1 extra_receipt=0", signal)))
            check_output(case, output)
            omitted = output.replace(signal, "")
            for bad in (omitted, omitted + signal, output + signal, output.replace(signal, CHECKS["two-goals"]),
                        output.replace(signal, signal + " more"), output.replace(" stdout ----", " other ----"),
                        output.replace("0 ignored", "1 ignored"), output + "\n---- another stdout ----\n",
                        output + "\ntest another ... ok\n", output + "\n" + inner[0],
                        output.replace(signal, CHECKS["company-reader"] + "\n" + signal)):
                with self.assertRaises(CheckFailed):
                    check_output(case, bad)
            if case == "company-existing":
                for bad in (body, output.replace(inner[0], ""), output.replace(inner[1], inner[0]),
                            output.replace(inner[-1], "").replace(signal, signal + "\n" + inner[-1])):
                    with self.assertRaises(CheckFailed):
                        check_output(case, bad)
                for role in recovery:
                    with self.subTest(recovery_role=role):
                        for extra in (*progress(role, ("applicant",)), CHECKS[role]):
                            with self.assertRaises(CheckFailed):
                                check_output(case, output.replace(signal, extra + "\n" + signal))
            with self.assertRaises(CheckFailed):
                check_output("two-goals", self.result("two-goals") + signal)

    def test_only_the_authorized_company_reader_reports_its_wire_assertion(self):
        path = "src/saved_goal_entries/feature/tests/company_shelf.rs"
        case = "company-reader"
        line = f"thread '{CASES[case]}' (401) panicked at {path}:252:13:"
        failed = self.failed_report(case, [line])
        self.assertEqual(driver.company_failure_evidence(case, failed), (None, ("company-wire", 252)))
        for bad in (line.replace(path, "/private/" + path), line.replace(":252:", ":513:"),
                    line.replace(path, path + ".tmp"), line + " private"):
            self.assertEqual(driver.company_failure_evidence(case, self.failed_report(case, [bad])), (None, None))
        other = "company-existing"
        crossed = self.failed_report(other, [line.replace(CASES[case], CASES[other])])
        self.assertEqual(driver.company_failure_evidence(other, crossed), (None, None))

    def test_company_failure_observation_only_reports_known_order_and_panic_location(self):
        existing = "company-existing"
        source = "src/saved_goal_entries/application_history/tests.rs"
        markers = progress("report-writer")[2:4]
        known = f"thread '{CASES[existing]}' (401) panicked at {source}:552:10:"
        failed = self.failed_report(existing, [*markers, known])
        self.assertEqual(driver.company_failure_evidence(existing, failed),
                         (("writer", "applicant"), ("report-fixture", 552)))
        self.assertEqual(driver.company_failure_evidence(existing, failed.replace(source, "src-tauri/" + source)),
                         (("writer", "applicant"), ("report-fixture", 552)))

        for line in (known.replace(source, "/private/" + source),
                     known.replace(":552:", ":999999:"),
                     known.replace(":552:", ":00552:"),
                     known.replace("401", "401 private"),
                     known.replace(CASES[existing], CASES["company-reader"]),
                     known + " /private/panic",
                     known + "\n" + known):
            with self.subTest(line=line):
                bad = self.failed_report(existing, [*markers, line])
                self.assertEqual(driver.company_failure_evidence(existing, bad), (("writer", "applicant"), None))

        for bad in (self.failed_report(existing, list(reversed(markers))),
                    self.failed_report(existing, [*markers, progress("report-reader")[1]]),
                    self.failed_report(existing, [*markers, *progress("report-retainer", ("applicant",)), known]),
                    self.failed_report(existing, [*markers, "KAREERO_REPORT_PROGRESS writer history /private"]),
                    failed + "\n" + markers[-1],
                    failed.replace("running 1 test", "running 2 tests"),
                    failed.replace("1 failed", "0 failed"),
                    failed.replace(" stdout ----", " other ----"),
                    self.failed_report(existing, [*markers, CHECKS[existing], known]),
                    self.result(existing)):
            with self.subTest(envelope=bad[:100]):
                self.assertEqual(driver.company_failure_evidence(existing, bad), (None, None))
        self.assertEqual(driver.company_failure_evidence("company-reader", self.failed_report("company-reader", [known])),
                         (None, None))

    def test_company_case_emits_fixed_native_failure_after_disposing_the_case(self):
        case = "company-existing"
        source = "src/saved_goal_entries/application_history/tests.rs"
        failure = self.failed_report(case, [
            *progress("report-writer")[2:4],
            f"thread '{CASES[case]}' panicked at {source}:552:10:",
            "private records /account/home",
        ])
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            roots = []

            def invoke(binary, root, env, args):
                if "--list" in args:
                    return CASES[case] + ": test\n"
                roots.append(root)
                raise subprocess.CalledProcessError(101, ["/private/binary"], output=failure)

            with patch.object(driver, "invoke", side_effect=invoke), patch("builtins.print") as printed:
                with self.assertRaises(CheckFailed):
                    driver.prove_case(home, Path("tests"), case)
            self.assertEqual(len(roots), 1)
            self.assertFalse(roots[0].exists())
            self.assertEqual(list(home.iterdir()), [])
            printed.assert_called_once_with(
                "Company assessment company-existing native failed last writer applicant panic report-fixture line 552",
                flush=True,
            )

    def test_company_failure_cannot_credit_completion_and_other_cases_still_use_an_empty_home(self):
        for dirty in (False, True):
            with self.subTest(dirty=dirty), tempfile.TemporaryDirectory() as name:
                home = Path(name)
                observed = []
                first, second = "company-existing", "company-reader"
                checks = {case: CASES[case] for case in (first, second, "two-goals", *driver.REPORT_RETURN)}

                def prove(path, binary, case):
                    self.assertEqual(path, home)
                    self.assertEqual(list(path.iterdir()), [])
                    observed.append(case)
                    if case == first:
                        if dirty:
                            (home / "unretired").mkdir()
                        raise CheckFailed()

                with patch.object(driver, "CASES", checks), patch.object(driver, "prove_case", side_effect=prove), \
                     patch.object(driver, "prove_report_return") as report, \
                     patch.object(driver, "prove_accepted_mail_return") as accepted, patch("builtins.print") as printed:
                    with self.assertRaises(CheckFailed):
                        driver.prove_all_cases(home, Path("tests"))
                accepted.assert_not_called()
                printed.assert_any_call("Checking", first, flush=True)
                self.assertFalse(any(args.args == (CHECKS[first],) for args in printed.call_args_list))
                if dirty:
                    self.assertEqual(observed, [first])
                    report.assert_not_called()
                else:
                    self.assertEqual(observed, [first, second, "two-goals"])
                    printed.assert_any_call(CHECKS[second], flush=True)
                    report.assert_called_once_with(home, Path("tests"))
                    for case in driver.REPORT_RETURN:
                        printed.assert_any_call(CHECKS[case], flush=True)

    def test_complete_registered_proof_runs_both_history_restarts_once_in_order(self):
        for failure in (None, "report", "mail"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as name:
                home = Path(name)
                binary = home.parent / "assessment-tests"
                order = []
                standalone = [case for case in CASES if case not in (*driver.REPORT_RETURN, *driver.ACCEPTED_RETURN)]

                def prove(path, chosen, case):
                    self.assertEqual((path, chosen), (home, binary))
                    order.append(case)

                def restart(path, chosen, family):
                    self.assertEqual((path, chosen), (home, binary))
                    order.append(family)
                    if family == failure:
                        raise CheckFailed()

                with patch.object(driver, "prove_case", side_effect=prove), \
                        patch.object(driver, "prove_report_return", side_effect=lambda *args: restart(*args, "report")), \
                        patch.object(driver, "prove_accepted_mail_return", side_effect=lambda *args: restart(*args, "mail")), \
                        patch("builtins.print") as published:
                    if failure is None:
                        driver.prove_all_cases(home, binary)
                    else:
                        with self.assertRaises(CheckFailed):
                            driver.prove_all_cases(home, binary)
                self.assertEqual(order, [*standalone, "report", *([] if failure == "report" else ["mail"])])
                signals = [arguments.args[0] for arguments in published.call_args_list if len(arguments.args) == 1]
                restarts = [signal for signal in signals if signal in
                            {CHECKS[case] for case in (*driver.REPORT_RETURN, *driver.ACCEPTED_RETURN)}]
                expected = () if failure == "report" else driver.REPORT_RETURN
                if failure is None:
                    expected = (*expected, *driver.ACCEPTED_RETURN)
                self.assertEqual(restarts, [CHECKS[case] for case in expected])

    def test_company_setup_must_reach_each_committed_step_under_the_original_applicant(self):
        owner = "applicant_enrollment_review::owner::consent::tests::settlement::company_shelf::writer::"
        cases = (
            "explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it",
            "rolled_back_first_follow_leaves_an_unconfirmed_original_and_never_replays",
            "settled_unused_company_namespace_recovers_one_exact_follow_after_reply_loss",
            "withdraw_after_company_migration_start",
            "withdraw_after_company_migration_settlement",
            "withdraw_after_company_provisioning_start",
            "withdraw_after_company_directory_creation",
            "withdraw_after_company_main_creation",
            "actual_follow_reuses_only_exact_identity_and_keeps_each_original_receipt",
            "competing_follow_reviews_preserve_one_original_and_its_private_reason",
        )
        self.assertEqual(driver.COMPANY_WRITES, cases)
        for case in cases:
            with self.subTest(case=case):
                self.assertEqual(CASES[case], owner + case)
                marker = "KAREERO_COMPANY_WRITE_CHECK " + case
                self.assertEqual(CHECKS[case], marker)
                output = self.result(case)
                check_output(case, output)
                missing = output.replace(marker, "")
                for bad in (missing, missing + marker, output + marker,
                            output.replace(" stdout ----", " other ----"),
                            output.replace(marker, CHECKS["company-reader"]),
                            output.replace(marker, marker + " incomplete"),
                            output + "\ntest extra ... ok\n", output + "\n---- extra stdout ----\n",
                            output + "\n" + progress("report-editor")[0]):
                    with self.assertRaises(CheckFailed):
                        check_output(case, bad)
                with self.assertRaises(CheckFailed):
                    check_output("company-reader", self.result("company-reader") + marker)

    def test_page_checks_require_the_original_detail_and_a_distinct_competing_process(self):
        owner = "applicant_enrollment_review::owner::consent::tests::settlement::company_shelf::writer::source_check::"
        expected = {
            "existing_source_check_keeps_the_original_follow_and_retains_changed_evidence":
                "KAREERO_COMPANY_SHELF_CHECK source original=1 history=1",
            "source_check_rejects_an_intervening_writer_even_when_its_status_is_identical":
                "KAREERO_COMPANY_SHELF_CHECK source same=1 roundtrip=1",
            "source_check_rejects_stale_evidence_held_by_another_process":
                "KAREERO_COMPANY_WRITE_CHECK source_check_rejects_stale_evidence_held_by_another_process",
            "first_source_check_can_commit_before_a_later_check":
                "KAREERO_COMPANY_WRITE_CHECK first_source_check_can_commit_before_a_later_check",
            "only_the_current_detail_can_update_the_original_official_page":
                "KAREERO_COMPANY_SHELF_CHECK source named=1 withdrawn=1",
        }
        self.assertEqual(set(CASES) - set(CHECKS), set())
        self.assertEqual({name for name, value in CASES.items() if value.startswith(owner)}, set(expected))
        for case, marker in expected.items():
            with self.subTest(case=case):
                process_case = case in (
                    "source_check_rejects_stale_evidence_held_by_another_process",
                    "first_source_check_can_commit_before_a_later_check",
                )
                nested = "processes::" if process_case else ""
                self.assertIn(case, driver.COMPANY_CASES)
                self.assertEqual(CASES[case], owner + nested + case)
                self.assertEqual(CHECKS[case], marker)
                output = self.result(case)
                if case == "only_the_current_detail_can_update_the_original_official_page":
                    opening = "KAREERO_COMPANY_SHELF_CHECK website exact=1 crossed=0 withdrawn=0"
                    with self.assertRaises(CheckFailed):
                        check_output(case, output)
                    output = output.replace(marker, opening + "\n" + marker)
                    for bad in (output.replace("exact=1", "exact=2"), output.replace("crossed=0", "crossed=1"),
                                output.replace("withdrawn=0", "withdrawn=1"),
                                output.replace(opening, opening + "\n" + opening),
                                output.replace(opening + "\n" + marker, marker + "\n" + opening),
                                opening + "\n" + output.replace(opening, "")):
                        with self.assertRaises(CheckFailed):
                            check_output(case, bad)
                check_output(case, output)
                for bad in (output.replace(marker, ""), output + marker,
                            output.replace(marker, CHECKS["company-reader"]),
                            output.replace(marker, marker + " incomplete")):
                    with self.assertRaises(CheckFailed):
                        check_output(case, bad)

    def test_only_the_complete_company_visit_and_restart_editor_have_extended_deadlines(self):
        with patch.object(driver.subprocess, "run") as run:
            for case, selector in CASES.items():
                with self.subTest(case=case):
                    flags = ["--ignored"] if case in (*driver.REPORT_RETURN, *driver.ACCEPTED_RETURN) else []
                    inventory = ["--list", *flags, "--exact", selector]
                    visit = [selector, *flags, "--exact", "--show-output", "--test-threads=1"]
                    expected = {"company-existing": 360, "report-editor": 240}.get(case, 120)
                    for arguments, limit in (
                            (inventory, 120), (visit, expected), (visit + ["--ignored"], 120),
                            (visit[:-1], 120), (visit[:-1] + ["--test-threads=2"], 120),
                            (visit[:1] + visit[2:], 120), (visit[:1] + visit[1:][::-1], 120)):
                        run.reset_mock()
                        driver.invoke("test-binary", "case", {}, arguments)
                        run.assert_called_once()
                        self.assertEqual(run.call_args.kwargs["timeout"], limit)
                        self.assertTrue(run.call_args.kwargs["check"])
            run.side_effect = subprocess.TimeoutExpired("test-binary", 360)
            run.reset_mock()
            with self.assertRaises(subprocess.TimeoutExpired):
                driver.invoke("test-binary", "case", {}, [
                    CASES["company-existing"], "--exact", "--show-output", "--test-threads=1",
                ])
            run.assert_called_once()

    def test_fresh_home_has_time_for_all_visits_and_remains_bounded_and_isolated(self):
        root = Path(__file__).resolve().parent.parent.parent
        workflow = (root / ".github" / "workflows" / "check.yml").read_text(encoding="utf-8")
        label = "Reopen saved assessments as a fresh Linux applicant"
        self.assertEqual(workflow.count(label), 1)
        before, after = workflow.split(label)
        self.assertIn("timeout-minutes: 50", before)
        step = after.split("\n      - ", 1)[0]
        self.assertIn("timeout-minutes: 24\n", step)
        self.assertEqual(step.count("RuntimeMaxSec="), 1)
        for setting in ("RuntimeMaxSec=1320s", "TimeoutStopSec=10s", "KillMode=control-group",
                        "PrivateNetwork=yes", "NoNewPrivileges=yes", "ProtectSystem=strict", "ProtectHome=yes"):
            self.assertIn("--property=" + setting + " ", step)
        self.assertIn("trap cleanup EXIT", step)

    def test_application_check_observes_each_isolated_owner_and_all_four_processes(self):
        owner = "applicant_enrollment_review::owner::consent::tests::settlement::personal_reports::"
        storage = (
            "fresh_confirmation_proves_unused_report_storage_without_initializing_it",
            "report_purpose_lends_only_its_original_writing_owner_and_never_assessment_access",
            "a_lost_or_replaced_unused_witness_cannot_be_rebuilt_by_open_or_save",
            "deliberate_first_use_commits_the_two_original_names_and_never_recreates_a_missing_file",
            "a_consumed_unused_witness_cannot_return_to_first_use_after_its_prefix_is_restored",
            "lost_original_posting_during_first_use_holds_before_any_report_file_can_be_created",
        )
        self.assertEqual(driver.REPORT_STORAGE, storage)
        self.assertEqual(driver.REPORT_RETURN, ("report-writer", "report-reader", "report-editor", "report-verifier",
                                                "report-retainer", "report-resolver", "report-retrier", "report-witness"))
        for case in (*storage, *driver.REPORT_RETURN):
            name = {"report-writer": "save_reports_from_the_actual_selected_goal",
                    "report-reader": "read_reports_from_the_actual_selected_goal_in_a_new_process",
                    "report-editor": "change_one_report_on_the_actual_selected_goal",
                    "report-verifier": "read_the_original_and_its_changes_in_a_new_process",
                    "report-retainer": "retain_the_interrupted_personal_report",
                    "report-resolver": "resolve_the_interrupted_personal_report_after_restart",
                    "report-retrier": "retry_the_verified_personal_report_after_restart",
                    "report-witness": "read_the_recovered_personal_report_after_restart"}.get(case, case)
            self.assertEqual(CASES[case], owner + name)
            signal = ("KAREERO_REPORT_STORAGE_CHECK " + case if case in storage else
                      "KAREERO_PERSONAL_APPLICATION_CHECK " + case.split("-")[1] + " originals=2 namesakes=1")
            if case in ("report-editor", "report-verifier"):
                signal = signal.replace("originals=2", "originals=2 revisions=3")
            if case in ("report-retainer", "report-resolver", "report-retrier", "report-witness"):
                count = 2 if case in ("report-retainer", "report-resolver") else 3
                signal = f"KAREERO_PERSONAL_APPLICATION_CHECK {case.split('-')[1]} originals=3 reports={count} namesakes=1"
            responses = {"report-editor": 1, "report-verifier": 1, "report-retrier": 2, "report-witness": 2}.get(case)
            if responses is not None:
                signal += f" responses={responses}"
            self.assertEqual(CHECKS[case], signal)
            output = self.result(case)
            check_output(case, output)
            if responses is not None:
                for bad in (signal.removesuffix(f" responses={responses}"),
                            signal.replace(f"responses={responses}", f"responses={3 - responses}"),
                            signal + f" responses={responses}"):
                    with self.assertRaises(CheckFailed):
                        check_output(case, output.replace(signal, bad))
            if case in ("report-retainer", "report-resolver", "report-retrier", "report-witness"):
                for changed in (signal.replace("originals=3", "originals=2"),
                                signal.replace(f"reports={count}", f"reports={5 - count}"),
                                signal.replace("namesakes=1", "namesakes=2")):
                    with self.assertRaises(CheckFailed):
                        check_output(case, output.replace(signal, changed))
            omitted = output.replace(signal, "")
            for bad in (omitted, omitted + signal, output + signal, output.replace(signal, CHECKS["two-goals"]),
                        output.replace(" stdout ----", " other ----"), output.replace("0 ignored", "1 ignored")):
                with self.assertRaises(CheckFailed):
                    check_output(case, bad)

    def test_report_success_requires_the_exact_ordered_completed_observations(self):
        for case in REPORT_STEPS:
            with self.subTest(case=case):
                output = self.result(case)
                markers = progress(case)
                check_output(case, output)
                invalid = [output.replace(markers[0], ""), output.replace(markers[0], markers[1]),
                           output.replace("\n".join(markers[:2]), "\n".join(reversed(markers[:2]))),
                           output.replace(markers[0], markers[0] + " extra"),
                           output.replace(markers[0], progress(next(role for role in REPORT_STEPS if role != case))[0]),
                           output.replace(markers[0], markers[0] + "\n" + markers[0]), output + markers[-1],
                           output.replace(markers[0], "").replace("successes:", markers[0] + "\nsuccesses:"),
                           output.replace(markers[-1], "").replace(CHECKS[case], CHECKS[case] + "\n" + markers[-1])]
                for bad in invalid:
                    with self.assertRaises(CheckFailed):
                        check_output(case, bad)

    def test_report_failure_observation_accepts_only_the_selected_ordered_prefix(self):
        for case in REPORT_STEPS:
            with self.subTest(case=case):
                markers = progress(case)
                output = self.failed_report(case, markers[:2])
                self.assertEqual(driver.report_failure_step(case, output), REPORT_STEPS[case][1])
                invalid = [self.failed_report(case, []), self.failed_report(case, markers[1:2]),
                           self.failed_report(case, list(reversed(markers[:2]))),
                           self.failed_report(case, markers[:2] + [markers[1]]),
                           self.failed_report(case, markers[:2] + [markers[2] + " /private/path"]),
                           self.failed_report(case, markers[:2] + [progress(next(role for role in REPORT_STEPS if role != case))[0]]),
                           self.failed_report(case, markers[:2] + [CHECKS[case]]),
                           self.failed_report(case, markers[:2] + [CHECKS["two-goals"]]),
                           output + markers[2], output.replace(" stdout ----", " other stdout ----"),
                           output.replace("1 failed", "0 failed"), output.replace("running 1 test", "running 2 tests"),
                           output.replace(markers[0], "").replace("failures:", markers[0] + "\nfailures:", 1)]
                for bad in invalid:
                    self.assertIsNone(driver.report_failure_step(case, bad))
                self.assertIsNone(driver.report_failure_step(case, None))

    def test_report_return_emits_only_a_fixed_failure_stage_and_never_credits_a_partial_visit(self):
        writer, reader, editor, verifier = driver.REPORT_RETURN[:4]
        for fault, expected, count in (
            ("writer_failed", "Personal application restart writer last step unused_witness", 1),
            ("reader_failed", "Personal application restart reader last step applicant", 2),
            ("crossed_progress", "Personal application restart writer observation failed", 1),
            ("launch", "Personal application restart writer launch failed", 1),
            ("bad_handoff", "Personal application restart writer handoff failed", 1),
            ("changed_handoff", "Personal application restart reader handoff failed", 2),
            ("editor_failed", "Personal application restart editor last step applicant", 3),
            ("editor_timeout", "Personal application restart editor native timeout", 3),
            ("editor_encoding", "Personal application restart editor observation failed", 3),
            ("verifier_failed", "Personal application restart verifier last step applicant", 4),
            ("correction_changed_handoff", "Personal application restart editor handoff failed", 3),
            ("verification_changed_handoff", "Personal application restart verifier handoff failed", 4),
            ("crossed_revision", "Personal application restart verifier observation failed", 4),
            ("repeated_editor", "Personal application restart verifier observation failed", 4),
            ("cleanup", "Personal application restart cleanup failed", 8),
        ):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as home:
                root_home = Path(home)
                visits = []

                def invoke(binary, root, env, args):
                    if "--list" in args:
                        return args[-1] + ": test\n"
                    case = driver.REPORT_RETURN[len(visits)]
                    visits.append(case)
                    path = root / "ordinary-report-receipts.json"
                    if fault == "launch" and case == writer:
                        raise OSError("private /account/path")
                    if fault == "editor_timeout" and case == editor:
                        raise subprocess.TimeoutExpired(
                            "private /account/path", 240, output=CHECKS[editor].encode(), stderr=b"private notice")
                    if fault == "editor_encoding" and case == editor:
                        raise UnicodeError("private /account/path")
                    if (fault == "writer_failed" and case == writer or
                            fault == "reader_failed" and case == reader or
                            fault == "editor_failed" and case == editor or
                            fault == "verifier_failed" and case == verifier or
                            fault == "crossed_progress" and case == writer):
                        markers = progress(case)[:2]
                        if fault == "crossed_progress":
                            markers.append(progress(reader)[0])
                        raise subprocess.CalledProcessError(101, ["/private/binary"], output=self.failed_report(case, markers))
                    if fault == "repeated_editor" and case == verifier:
                        return self.result(editor)
                    if fault == "crossed_revision" and case == verifier:
                        return self.result(verifier).replace("verifier correction_check", "verifier withdrawal_check")
                    if fault == "correction_changed_handoff" and case == editor:
                        body = path.read_bytes()
                        path.unlink()
                        path.write_bytes(body)
                        path.chmod(0o600)
                    if (case == writer and fault != "bad_handoff" or case == reader and fault == "changed_handoff"
                            or case == verifier and fault == "verification_changed_handoff"):
                        path.write_text(json.dumps(self.reports()))
                        path.chmod(0o600)
                    return self.result(case)

                original_directory = tempfile.TemporaryDirectory

                @contextmanager
                def directory(**args):
                    with original_directory(**args) as name:
                        yield name
                    if fault == "cleanup":
                        raise OSError("private cleanup exception")

                with patch.object(driver, "invoke", side_effect=invoke), patch.object(driver.tempfile, "TemporaryDirectory", side_effect=directory), patch("builtins.print") as printed:
                    with self.assertRaises(CheckFailed):
                        driver.prove_report_return(root_home, Path("tests"))
                    printed.assert_called_once_with(expected, flush=True)
                self.assertEqual(visits, list(driver.REPORT_RETURN[:count]))
                self.assertFalse(any(root_home.iterdir()))

    def reports(self):
        requests = [dict(requestId=str(uuid4()), reportedChannel=channel, applicationDate=date)
                    for channel, date in (("unknown", None), ("email", "2024-02-29"))]
        posting = {"goalTitle": "Baker", "title": "Baker", "organization": "Bakery",
                   "sourceUrl": "https://example.test/jobs/73"}
        receipts = [dict(kind="committed_original", requestId=item["requestId"], posting=posting.copy(),
                         report=dict(reportId=str(uuid4()), reportedChannel=item["reportedChannel"],
                                     applicationDate=item["applicationDate"], revision=1, withdrawn=False))
                    for item in requests]
        return dict(goal=str(uuid4()), campaign=str(uuid4()), assessment=str(uuid4()),
                    namesake_assessment=str(uuid4()), campaign_attempt=str(uuid4()), requests=requests, receipts=receipts,
                    unrelated={"profile/old-saved-item": "d" * 64, "config/owner": "a" * 64,
                               "profile/goal-agent.sqlite3": "1" * 64,
                               "profile/goal-vacancies.sqlite3": "2" * 64,
                               "profile/campaign-document-packets.sqlite3": "3" * 64})

    def test_application_return_refuses_crossed_receipts_or_substituted_dates(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "ordinary-report-receipts.json"
            original = self.reports()
            path.write_text(json.dumps(original))
            path.chmod(0o600)
            driver.check_report_record(path)
            for change in (
                lambda d: d.update(namesake_assessment=d["assessment"]),
                lambda d: d.pop("campaign_attempt"),
                lambda d: d.update(campaign_attempt=d["assessment"]),
                lambda d: d.update(campaign_attempt=d["requests"][0]["requestId"]),
                lambda d: d.update(campaign_attempt=d["receipts"][1]["report"]["reportId"]),
                lambda d: d.update(campaign_attempt="11111111-2222-1333-8444-555555555555"),
                lambda d: d.update(campaign_attempt="11111111-2222-4333-8444-55555555ABCD"),
                lambda d: d["unrelated"].pop("profile/goal-agent.sqlite3"),
                lambda d: d["unrelated"].pop("profile/goal-vacancies.sqlite3"),
                lambda d: d["unrelated"].pop("profile/campaign-document-packets.sqlite3"),
                lambda d: d["receipts"].reverse(),
                lambda d: d["requests"][0].update(applicationDate="2024-02-29"),
                lambda d: d["receipts"][0]["report"].update(applicationDate="2024-02-29"),
                lambda d: d["receipts"][1]["posting"].update(sourceUrl="https://example.test/jobs/93"),
                lambda d: d["receipts"][1]["report"].update(reportId=d["receipts"][0]["report"]["reportId"]),
                lambda d: d["requests"].pop(), lambda d: d["unrelated"].clear(),
                lambda d: d["receipts"][0].update(kind="unavailable"),
            ):
                corrupt = json.loads(json.dumps(original))
                change(corrupt)
                path.write_text(json.dumps(corrupt))
                with self.assertRaises(CheckFailed):
                    driver.check_report_record(path)
            path.write_text(json.dumps(original))
            path.chmod(0o640)
            with self.assertRaises(CheckFailed):
                driver.check_report_record(path)

    def test_report_reader_needs_a_prior_writer_exit_and_cannot_replace_the_handoff(self):
        for fault in ("none", "no receipt", "changed receipt", "no signal", "replaced receipt"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as home:
                visits = []

                def invoke(binary, root, env, args):
                    self.assertEqual(env["KAREERO_ACCOUNT_REVIEW_CASE"], str(root))
                    self.assertNotIn("KAREERO_PRIOR_APPLICATION_FIXTURE", env)
                    self.assertIn("--ignored", args)
                    self.assertIn("--exact", args)
                    if "--list" in args:
                        return args[-1] + ": test\n"
                    role = driver.REPORT_RETURN[len(visits)]
                    self.assertEqual(args[0], CASES[role])
                    self.assertIn("--show-output", args)
                    visits.append(root)
                    path = root / "ordinary-report-receipts.json"
                    if role == "report-writer":
                        if fault != "no receipt":
                            path.write_text(json.dumps(self.reports()))
                            path.chmod(0o600)
                    else:
                        self.assertEqual(root, visits[0])
                        self.assertTrue(path.is_file())
                        if fault == "changed receipt":
                            path.write_text(json.dumps(self.reports()))
                        if fault == "replaced receipt":
                            body = path.read_bytes()
                            path.unlink()
                            path.write_bytes(body)
                            path.chmod(0o600)
                        if fault == "no signal":
                            return self.result(role).replace(CHECKS[role], "")
                    return self.result(role)

                with patch.object(driver, "invoke", side_effect=invoke):
                    if fault == "none":
                        driver.prove_report_return(Path(home), Path("tests"))
                        self.assertEqual(len(visits), 8)
                    else:
                        with self.assertRaises(CheckFailed):
                            driver.prove_report_return(Path(home), Path("tests"))
                        if fault == "no receipt":
                            self.assertEqual(len(visits), 1)
                self.assertFalse(any(Path(home).iterdir()))

    def accepted_mail(self):
        names = ("goal", "campaign", "assessment", "namesakeAssessment", "attempt", "reportId",
                 "reportRequest", "withdrawalRequest")
        return {**{key: str(uuid4()) for key in names}, "stateDigest": "c" * 64}

    def test_mail_acceptance_needs_one_exact_completion_from_each_isolated_role(self):
        owner = ("applicant_enrollment_review::owner::consent::tests::settlement::"
                 "personal_reports::accepted_campaign_mail::")
        self.assertEqual(driver.ACCEPTED_RETURN, ("mail-writer", "mail-reader"))
        for case, name in zip(driver.ACCEPTED_RETURN, (
            "save_the_accepted_campaign_email_from_the_selected_goal",
            "read_the_accepted_campaign_email_in_a_new_process",
        )):
            self.assertEqual(CASES[case], owner + name)
            signal = "KAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK " + case.split("-")[1] + " originals=1 namesakes=1 replies=2"
            self.assertEqual(CHECKS[case], signal)
            good = self.result(case)
            check_output(case, good)
            for bad in (good.replace(signal, ""), good + signal, good.replace(signal, CHECKS["report-writer"]),
                        good.replace(" replies=2", ""), good.replace(" replies=2", " replies=1"),
                        good.replace(" stdout ----", " other ----"), good.replace("0 ignored", "1 ignored"),
                        good + "test another_case ... ok\n", good + "\n---- another stdout ----\n",
                        good.replace(signal, signal + "\nKAREERO_REPORT_PROGRESS writer enrollment")):
                with self.assertRaises(CheckFailed):
                    check_output(case, bad)

    def test_mail_handoff_has_only_distinct_public_ids_and_the_private_state_digest(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "accepted-campaign-mail-evidence.json"
            record = self.accepted_mail()
            path.write_text(json.dumps(record))
            path.chmod(0o600)
            driver.check_accepted_mail_record(path)
            for change in ({"attempt": record["reportId"]}, {"campaign": "00000000-0000-0000-0000-000000000000"},
                           {"attempt": "9135645E-14E4-4A56-AE70-7E2BB3614DF2"}, {"reportRequest": "broken"},
                           {"namesakeAssessment": record["assessment"]}, {"stateDigest": "x" * 64},
                           {"providerRef": "synthetic"}, {"receipt": None}):
                path.write_text(json.dumps({**record, **change}))
                with self.assertRaises(CheckFailed):
                    driver.check_accepted_mail_record(path)
            path.write_text(json.dumps(record) + " " * 4096)
            with self.assertRaises(CheckFailed):
                driver.check_accepted_mail_record(path)

    def test_mail_reader_requires_an_exited_writer_and_the_same_private_handoff(self):
        for fault in ("none", "no evidence", "changed digest", "replaced file", "wrong evidence",
                      "earlier report file", "writer failed", "reader failed", "reader timeout"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as home:
                visits = []
                record = self.accepted_mail()

                def invoke(binary, root, env, args):
                    self.assertEqual(env["KAREERO_ACCOUNT_REVIEW_CASE"], str(root))
                    self.assertNotIn("KAREERO_PRIOR_APPLICATION_FIXTURE", env)
                    if "--list" in args:
                        self.assertEqual(args, ["--list", "--ignored", "--exact", args[-1]])
                        return args[-1] + ": test\n"
                    role = driver.ACCEPTED_RETURN[len(visits)]
                    self.assertEqual(args, [CASES[role], "--ignored", "--exact", "--show-output", "--test-threads=1"])
                    visits.append(root)
                    path = root / "accepted-campaign-mail-evidence.json"
                    if role == "mail-writer":
                        if fault == "writer failed":
                            raise subprocess.CalledProcessError(101, args, output="private provider details")
                        if fault == "earlier report file":
                            (root / driver.REPORT_EVIDENCE).write_text("{}")
                        if fault != "no evidence":
                            path.write_text(json.dumps(self.reports() if fault == "wrong evidence" else record))
                            path.chmod(0o600)
                    else:
                        self.assertEqual(visits[0], root)
                        self.assertEqual(json.loads(path.read_text()), record)
                        if fault == "changed digest":
                            path.write_text(json.dumps({**record, "stateDigest": "a" * 64}))
                        if fault == "replaced file":
                            path.unlink()
                            path.write_text(json.dumps(record))
                            path.chmod(0o600)
                        if fault == "reader failed":
                            return self.result(role).replace(CHECKS[role], "")
                        if fault == "reader timeout":
                            raise subprocess.TimeoutExpired(args, 120, output="private path")
                    return self.result(role)

                with patch.object(driver, "invoke", side_effect=invoke), patch("builtins.print") as announced:
                    if fault == "none":
                        driver.prove_accepted_mail_return(Path(home), Path("tests"))
                        self.assertEqual(len(visits), 2)
                        announced.assert_not_called()
                    else:
                        with self.assertRaises(CheckFailed):
                            driver.prove_accepted_mail_return(Path(home), Path("tests"))
                        self.assertEqual(announced.call_count, 1)
                        self.assertRegex(announced.call_args.args[0],
                                         r"^Accepted Campaign email restart (writer|reader) (handoff|observation) failed$")
                        if fault in ("no evidence", "wrong evidence", "writer failed", "earlier report file"):
                            self.assertEqual(len(visits), 1)
                self.assertFalse(any(Path(home).iterdir()))

    def test_local_letter_cases_require_the_exact_entered_native_fixture(self):
        custody = ("applicant_enrollment_review::owner::consent::tests::settlement::"
                   "writing_current_person::local_letter_preparation::")
        material = "campaign_materials::prepared_letter::tests::"
        inputs = "campaign_materials::letter_input_check::tests::ordinary::"
        cases = {
            "writing_claim_orders_withdrawal_and_reopens_the_original_source_without_effects": custody,
            "writing_claim_refuses_crossed_request_proof_and_owner_before_releasing_any_historical_body": custody,
            "the_same_letter_and_word_file_survive_a_direction_change_and_a_new_review_session": material,
            "a_changed_direction_precedes_the_material_operation_and_does_not_claim_a_result": material,
            "exact_command_returns_only_counts_or_refusal_under_an_original_applicant": inputs,
        }
        base = ["WRITING_CURRENT_PERSON_FIXTURE_ENTERED", "STORE_WRITING_FIXTURE_ENTERED",
                "LOCAL_LETTER_MATERIAL_OWNER_FIXTURE_ENTERED"]
        custody_entry = "LOCAL_LETTER_WRITING_CUSTODY_FIXTURE_ENTERED"
        for case, prefix in cases.items():
            with self.subTest(case=case):
                selector = prefix + case
                self.assertEqual(CASES.get(case), selector)
                self.assertEqual(CHECKS[case], "KAREERO_LOCAL_LETTER_CHECK " + case)
                check_inventory(selector, f"{selector}: test\n\n1 test, 0 benchmarks\n")
                entries = base + ([custody_entry] if prefix == custody else [])
                header = (f"running 1 test\ntest {selector} ... ok\n\nsuccesses:\n\n"
                          f"---- {selector} stdout ----\n")
                result = ("\nsuccesses:\n    " + selector + "\n\n"
                          "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
                          "826 filtered out; finished in 0.01s\n")
                def report(markers):
                    return header + "\n".join(markers) + "\n" + result
                check_output(case, report(entries))
                invalid = [report([]), report(entries[1:]), report(list(reversed(entries))),
                           report(entries + [entries[-1]]), report(entries + [CHECKS[case]]),
                           report(entries).replace(f"---- {selector} stdout ----", "---- other test stdout ----"),
                           report(entries[:-1]) + entries[-1] + "\n",
                           report(entries).replace("1 passed", "0 passed"),
                           report(entries).replace("0 ignored", "1 ignored")]
                invalid.extend(report(entries[:i] + entries[i+1:]) for i in range(len(entries)))
                if prefix in (material, inputs):
                    invalid.append(report(entries + [custody_entry]))
                for output in invalid:
                    with self.assertRaises(CheckFailed):
                        check_output(case, output)

    def test_writing_recovery_requires_matching_original_receipt_and_source(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "writing-direction-restart-evidence.json"
            with self.assertRaises(CheckFailed):
                check_writing_record(path)
            change = {"text": "Short and direct", "languages": ["it", "fr-CH"]}
            revision = {**change, "version": 1}
            evidence = {
                "applicant": {key: str(uuid4()) for key in
                              ("operationId", "applicantId", "enrollmentGeneration", "selectionGeneration")},
                "change": change, "revision": revision, "receipt": {"change": change, "revision": revision},
                "writer_document": str(uuid4()), "writer_visit": str(uuid4()),
                "enrollment_hashes": ["1" * 64] * 5,
                "protected_hashes": {"data": {"device": 1, "inode": 2, "mode": 0o700, "links": 2, "sha256": None}},
            }
            path.write_text(json.dumps(evidence))
            path.chmod(0o600)
            check_writing_record(path)
            for alteration in ({"receipt": {"change": change, "revision": {}}},
                               {"change": {"text": "Other words"}}, {"enrollment_hashes": []},
                               {"writer_visit": evidence["writer_document"]}, {"protected_hashes": {}}):
                path.write_text(json.dumps({**evidence, **alteration}))
                with self.assertRaises(CheckFailed):
                    check_writing_record(path)

    def test_refuses_missing_partial_or_aliased_restart_records(self):
        with tempfile.TemporaryDirectory() as name:
            record = Path(name) / "personal-opening-restart-evidence.json"
            with self.assertRaises(CheckFailed):
                check_evidence(record)
            document = {
                "goals": ["2c8014e6-17e3-48a4-97dd-ccf1aed3ad22", "2c8014e6-17e3-48a4-97dd-ccf1aed3ad23"],
                "receipts": [{"decision": i} for i in range(3)],
                "profile_hashes": ["a" * 64] * 3,
                "record_hashes": {str(i): "b" * 64 for i in range(3)},
            }
            record.write_text(json.dumps(document))
            record.chmod(0o600)
            check_evidence(record)
            alias = record.with_name("alias")
            alias.symlink_to(record)
            with self.assertRaises(CheckFailed):
                check_evidence(alias)
            for key in document:
                record.write_text(json.dumps({**document, key: []}))
                with self.assertRaises(CheckFailed):
                    check_evidence(record)
