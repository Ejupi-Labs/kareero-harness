"""Negative controls for the hosted first-applicant check. No real account required."""

from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import DEFAULT, Mock, call, patch
from uuid import uuid4

import applicant_assessment_check as driver
from applicant_assessment_check import (
    CASES, CHECKS, COEXISTENCE, COMMANDS, PERSONAL_LETTERS, RENUMBERED, SETUP, CheckFailed,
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
                    manifest_path=str(manifest), profile={"test": True}, executable=executable, features=[])
        valid = json.dumps(item)
        production = json.dumps(dict(item, profile={"test": False}))
        different = json.dumps(dict(item, manifest_path="/other/Cargo.toml"))
        self.assertEqual(select_binary([production, different, valid], manifest), Path(executable))
        for lines in ([], [production], [different], [valid, valid],
                      [json.dumps(dict(item, executable=None))]):
            with self.assertRaises(CheckFailed):
                select_binary(lines, manifest)

    def test_selects_an_exact_feature_set_for_each_protected_binary(self):
        manifest = Path("/source/src-tauri/Cargo.toml")
        artifact = dict(reason="compiler-artifact", target={"name": "kareero_lib"},
                        manifest_path=str(manifest), profile={"test": True},
                        executable="/source/src-tauri/target/debug/deps/kareero_lib-1234")
        ordinary = json.dumps(dict(artifact, features=[]))
        features = ("protected-employer-discovery", "verified-employer-openings")
        opted_in = json.dumps(dict(artifact, features=list(features)))
        expected = Path(artifact["executable"])
        self.assertEqual(select_binary([ordinary], manifest), expected)
        self.assertEqual(select_binary([opted_in], manifest, features), expected)
        wrong_features = ([features[0]], [features[1]], [*features, "extra"],
                          [*features, features[1]], list(reversed(features)))
        invalid = [([ordinary], features), ([opted_in], ()), ([ordinary, opted_in], ()),
                   ([ordinary, opted_in], features), ([json.dumps(artifact)], features)]
        invalid.extend(([json.dumps(dict(artifact, features=wrong))], features) for wrong in wrong_features)
        for records, wanted in invalid:
            with self.assertRaises(CheckFailed):
                select_binary(records, manifest, wanted)

    def test_only_one_exact_test_may_run(self):
        name = CASES["two-goals"]
        check_inventory(name, f"{name}: test\n\n1 test, 0 benchmarks\n")
        for record in ("", "0 tests, 0 benchmarks", f"{name}_other: test",
                       f"{name}: test\n{name}: test", f"{name}: test\nextra: test"):
            with self.assertRaises(CheckFailed):
                check_inventory(name, record)

    def result(self, case):
        observed = "\n".join([*progress(case), CHECKS[case]]) if case in REPORT_STEPS else CHECKS[case]
        if case == driver.BESIDE_LEFT_FOLDER:
            observed = "\n".join([*driver.FOLLOW_RETRY, observed])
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
        self.assertEqual(len(CASES), 309)
        self.assertEqual(len(set(CASES.values())), 309)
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
            "company-draft-follows": (
                "writer::source_check::installed_draft::tests::installed_company_follow_uses_the_admitted_original_owner_and_first_confirmation",
                "draft original=1 peer=1"),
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

    def test_company_draft_follows_admits_only_the_exact_disposable_case_and_marker(self):
        case = "company-draft-follows"
        signal = CHECKS[case]
        output = self.result(case)
        self.assertIn(case, driver.COMPANY_CASES)
        check_output(case, output)
        for bad in (output.replace(signal, ""), output.replace(signal, signal + "\n" + signal),
                    output.replace(signal, "extra " + signal), output.replace(signal, signal + " extra"),
                    output.replace(signal, CHECKS["company-reader"]),
                    output.replace(CASES[case], CASES["company-reader"])):
            with self.assertRaises(CheckFailed):
                check_output(case, bad)
        with self.assertRaises(CheckFailed):
            check_output("company-reader", self.result("company-reader") + "\n" + signal)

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

    def test_only_one_complete_employer_failure_identifies_a_writer_or_reader(self):
        case = driver.SELECTED_EMPLOYER
        restart = driver.COMPANY_FIXTURE_SOURCE + "/writer/source_check/employer_restart.rs"
        panic = f"thread '{CASES[case]}' (401) panicked at {restart}:148:24:"
        for role, source in (("writer", "employer-choice"), ("reader", "employer-restart"),
                             ("writer", "source-check")):
            marker = f"EMPLOYER_CHILD_FAILURE {role} {source} 217"
            failure = self.failed_report(case, [marker, "", panic, "an exact employer restart child failed"])
            evidence = ((role, "failed"), (source, 217))
            self.assertEqual(driver.company_failure_evidence(case, failure), evidence)
            with_empty_successes = failure.replace("failures:", "successes:\n\nsuccesses:\n\nfailures:", 1)
            self.assertEqual(driver.company_failure_evidence(case, with_empty_successes), evidence)
            for insert in ("successes:\n", "successes:\nsuccesses:\nsuccesses:\n",
                           "successes:\n    unrelated\nsuccesses:\n", "successes:\nsuccesses:\n    other\n"):
                crossed = failure.replace("failures:", insert + "failures:", 1)
                self.assertEqual(driver.company_failure_evidence(case, crossed), (None, None))
            for other in ("EMPLOYER_RESTART_ORIGINALS private", "EMPLOYER_RESTART_READ_COMPLETE", "successes:"):
                conflicting = failure.replace(marker, other + "\n" + marker)
                self.assertEqual(driver.company_failure_evidence(case, conflicting), (None, None))
            for bad in (failure.replace("an exact employer restart child failed", "unrelated"),
                        failure.replace(marker, marker + "\n" + marker),
                        failure.replace(marker, marker + " /private"),
                        failure.replace(marker, marker.replace(role, "other")),
                        failure.replace(marker, marker.replace(source, "private")),
                        failure.replace(marker, marker.replace("217", "1025")),
                        failure.replace(marker, marker.replace("217", "01")),
                        self.failed_report(case, [panic, marker]),
                        self.failed_report(case, [marker, panic, panic]),
                        self.failed_report(case, [CHECKS[case], marker, panic]),
                        failure.replace("running 1 test\n", "").replace(marker, "running 1 test\n" + marker),
                        failure.replace("0.01s", "0.01s unexpected"),
                        failure.replace("826 filtered out; finished in 0.01s", "partial"),
                        failure + "/private/more\n",
                        failure.replace(restart, "/private/" + restart)):
                self.assertEqual(driver.company_failure_evidence(case, bad), (None, None))
        self.assertEqual(driver.company_failure_evidence(case, self.failed_report(case, [panic])),
                         (None, ("employer-restart", 148)))

    def test_child_failure_is_classified_after_group_retirement_and_disposal_without_its_output(self):
        case = driver.SELECTED_EMPLOYER
        path = driver.COMPANY_FIXTURE_SOURCE + "/writer/source_check/employer_restart.rs"
        report = self.failed_report(case, [
            "EMPLOYER_CHILD_FAILURE reader employer-choice 347",
            f"thread '{CASES[case]}' panicked at {path}:82:23:",
            "an exact employer restart child failed",
            "private original decision and owner",
        ])
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            with patch.object(driver.subprocess, "Popen") as launch, \
                    patch.object(driver.subprocess, "run", return_value=Mock(stdout=CASES[case] + ": test\n")), \
                    patch.object(driver, "require_retired_group") as retired, patch("builtins.print") as printed:
                child = launch.return_value.__enter__.return_value
                child.pid = 901
                child.returncode = 101
                child.communicate.return_value = (report.encode(), None)
                with self.assertRaises(CheckFailed):
                    driver.prove_case(home, Path("tests"), case)
                retired.assert_called_once_with(901)
                self.assertEqual(printed.call_count, 2)
                self.assertRegex(printed.call_args_list[0].args[0],
                                 rf"^Applicant proof elapsed {case} [0-9]+\.[0-9]{{3}}s$")
                printed.assert_called_with(
                    f"Company assessment {case} native failed last reader failed panic employer-choice line 347",
                    flush=True)
                self.assertEqual(list(home.iterdir()), [])
                for invalid in (b"\xff", b"private", report.encode() + b"x" * (1024 * 1024)):
                    child.communicate.return_value = (invalid, None)
                    with self.assertRaises(subprocess.CalledProcessError) as raised:
                        driver.employer_visit(["tests", CASES[case]], home, {}, 120)
                    self.assertIsNone(raised.exception.output)
                    self.assertEqual(raised.exception.evidence, (None, None))

    def test_protected_native_failure_reports_only_an_allowed_location_after_retirement(self):
        case = driver.ENROLLED_DISCOVERY
        path = "src/saved_goal_entries/feature/tests/employer_discovery.rs"
        panic = f"thread '{CASES[case]}' (401) panicked at {path}:308:19:"
        result = self.failed_report(case, [panic, "private observation and path /private/owner"])
        result = result.replace("failures:", "successes:\n\nsuccesses:\n\nfailures:", 1)
        self.assertEqual(driver.company_failure_evidence(case, result), (None, ("employer-discovery", 308)))
        for denied in (result.replace(path, f"/private/{path}"), result.replace(":308:", ":1025:"),
                       result.replace(panic, f"{panic}\n{panic}"), result.replace(panic, CHECKS[case]),
                       result.replace(panic, f"{panic}\nEMPLOYER_CHILD_FAILURE reader employer-choice 17"),
                       result + "trailing output\n"):
            self.assertEqual(driver.company_failure_evidence(case, denied), (None, None))
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            with patch.object(driver.subprocess, "Popen") as launch, \
                    patch.object(driver.subprocess, "run", return_value=Mock(stdout=CASES[case] + ": test\n")), \
                    patch.object(driver, "require_retired_group") as retired, patch("builtins.print") as printed:
                child = launch.return_value.__enter__.return_value
                child.pid = 901
                child.returncode = 101
                child.communicate.return_value = (result.encode(), None)
                with self.assertRaises(CheckFailed):
                    driver.prove_case(home, Path("tests"), case)
                retired.assert_called_once_with(901)
                self.assertEqual(list(home.iterdir()), [])
                self.assertEqual(printed.call_count, 2)
                self.assertRegex(printed.call_args_list[0].args[0],
                                 rf"^Applicant proof elapsed {case} [0-9]+\.[0-9]{{3}}s$")
                printed.assert_called_with(
                    f"Company assessment {case} native failed last unknown panic employer-discovery line 308",
                    flush=True)
                for invalid in (b"\xff", b"private", result.encode() + b"x" * (1024 * 1024)):
                    child.communicate.return_value = (invalid, None)
                    with self.assertRaises(subprocess.CalledProcessError) as raised:
                        driver.employer_visit(["tests", CASES[case]], home, {}, 120)
                    self.assertIsNone(raised.exception.output)
                    self.assertEqual(raised.exception.evidence, (None, None))

    def test_pending_decision_failures_cannot_borrow_the_cold_company_case(self):
        case = "original_account_reopens_the_pending_request_and_anchors_its_exact_successor"
        path = "src/applicant_enrollment_bootstrap/linux/anchor/report_store/exclusion_store/tests.rs"
        panic = f"thread '{CASES[case]}' panicked at {path}:129:21:"
        result = self.failed_report(case, [panic])
        self.assertEqual(driver.company_failure_evidence(case, result), (None, ("employer-original", 129)))
        for denied in (self.failed_report(case, ["EMPLOYER_CHILD_FAILURE reader employer-choice 347", panic]),
                       result.replace("tests.rs", "transaction_tests.rs"), result.replace(":129:", ":1025:")):
            self.assertEqual(driver.company_failure_evidence(case, denied), (None, None))
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            with patch.object(driver, "invoke", side_effect=[CASES[case] + ": test\n",
                    subprocess.CalledProcessError(101, ["tests"], output=result)]), patch("builtins.print") as printed:
                with self.assertRaises(CheckFailed):
                    driver.prove_case(home, Path("tests"), case)
                self.assertEqual(list(home.iterdir()), [])
                printed.assert_called_once_with(
                    f"Company assessment {case} native failed last unknown panic employer-original line 129",
                    flush=True)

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
        for state in ("clean", "dirty", "replaced"):
            with self.subTest(state=state), tempfile.TemporaryDirectory() as name:
                home = Path(name) / "home"
                home.mkdir(mode=0o700)
                observed = []
                first, second = "company-existing", "company-reader"
                last = "private_experience_first_save_and_editor_revisions_are_independent"
                checks = {case: CASES[case] for case in (first, second, last, "two-goals", *driver.REPORT_RETURN)}

                def prove(path, binary, case):
                    self.assertEqual(path, home)
                    self.assertEqual(list(path.iterdir()), [])
                    observed.append(case)
                    if case == first:
                        if state == "dirty":
                            (home / "unretired").mkdir()
                        elif state == "replaced":
                            home.rename(home.with_name("original"))
                            home.mkdir(mode=0o700)
                        raise CheckFailed()

                with patch.object(driver, "CASES", checks), patch.object(driver, "prove_case", side_effect=prove), \
                     patch.object(driver, "prove_report_return") as report, \
                     patch.object(driver, "prove_accepted_mail_return") as accepted, patch("builtins.print") as printed:
                    with self.assertRaises(CheckFailed):
                        driver.prove_part_cases(home, Path("tests"), "company")
                # The history part runs its restarts itself, so a refused company never repeats them.
                report.assert_not_called()
                accepted.assert_not_called()
                printed.assert_any_call("Checking", first, flush=True)
                self.assertFalse(any(args.args == (CHECKS[first],) for args in printed.call_args_list))
                if state != "clean":
                    self.assertEqual(observed, [first])
                else:
                    self.assertEqual(observed, [first, second, last])
                    printed.assert_any_call(CHECKS[second], flush=True)

    def test_history_part_runs_its_two_restarts_in_order(self):
        for failure in (None, "report", "mail"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as name:
                home = Path(name)
                binary = home.parent / "assessment-tests"
                order = []

                def restart(path, chosen, family):
                    self.assertEqual((path, chosen), (home, binary))
                    order.append(family)
                    if family == failure:
                        raise CheckFailed()

                with patch.object(driver, "prove_report_return", side_effect=lambda *args: restart(*args, "report")), \
                        patch.object(driver, "prove_accepted_mail_return", side_effect=lambda *args: restart(*args, "mail")), \
                        patch("builtins.print") as published:
                    if failure is None:
                        driver.prove_history_cases(home, binary)
                    else:
                        with self.assertRaises(CheckFailed):
                            driver.prove_history_cases(home, binary)
                self.assertEqual(order, ["report", *([] if failure == "report" else ["mail"])])
                signals = [arguments.args[0] for arguments in published.call_args_list if len(arguments.args) == 1]
                restarts = [signal for signal in signals if signal in
                            {CHECKS[case] for case in (*driver.REPORT_RETURN, *driver.ACCEPTED_RETURN)}]
                expected = () if failure == "report" else driver.REPORT_RETURN
                if failure is None:
                    expected = (*expected, *driver.ACCEPTED_RETURN)
                self.assertEqual(restarts, [CHECKS[case] for case in expected])

    def test_every_case_belongs_to_exactly_one_part(self):
        listed = [case for cases in driver.PART_CASES.values() for case in cases]
        self.assertEqual(sorted(listed), sorted(CASES))
        self.assertEqual(set(driver.DISCOVERY_PARTS) - set(driver.PART_CASES), set())

    def test_every_account_test_in_the_sources_is_run_by_a_part(self):
        sources = Path(__file__).resolve().parents[2] / "src-tauri" / "src"
        found = driver.account_tests(sources)
        self.assertEqual(driver.unlisted_account_tests(sources), [])
        plain = {CASES[case] for case in driver.PLAIN_CASES}
        self.assertEqual(plain - found, set())

    def test_an_account_test_which_no_part_runs_is_refused(self):
        with tempfile.TemporaryDirectory() as name:
            sources = Path(name)
            (sources / "records").mkdir()
            (sources / "records" / "tests.rs").write_text(
                f"#[test]\n{driver.ACCOUNT_REASON}\nfn a_saved_record_opens() {{}}\n"
                f"macro_rules! stopped_after {{\n    ($name:ident) => {{\n        #[test]\n"
                f"        {driver.ACCOUNT_REASON}\n        fn $name() {{}}\n    }};\n}}\n"
                "stopped_after!(stopped_after_the_first_step);\n", encoding="utf-8")
            self.assertEqual(driver.unlisted_account_tests(sources),
                             ["records::tests::a_saved_record_opens",
                              "records::tests::stopped_after_the_first_step"])

    def test_an_account_case_is_credited_only_for_its_one_passing_test(self):
        case = driver.PLAIN_CASES[0]
        output = (f"running 1 test\ntest {CASES[case]} ... ok\n\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 826 filtered out; "
                  "finished in 0.01s\n")
        check_output(case, output)
        for changed in (output.replace("1 passed", "0 passed"), output.replace("0 ignored", "1 ignored"),
                        output.replace(CASES[case], "other_test"), output + CHECKS["two-goals"] + "\n"):
            with self.assertRaises(CheckFailed):
                check_output(case, changed)

    def test_a_failed_account_case_does_not_hide_the_cases_after_it(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            expected = [case for case in CASES if case in driver.PART_CASES["saves"]]
            visited = []

            def single(path, binary, case):
                visited.append(case)
                if case == expected[0]:
                    raise CheckFailed()

            with patch.object(driver, "prove_case", side_effect=single), patch("builtins.print") as published:
                with self.assertRaises(CheckFailed):
                    driver.prove_part_cases(home, home / "assessment-tests", "saves")
            self.assertEqual(visited, expected)
            self.assertIn(call("Failed", expected[0], flush=True), published.call_args_list)
            self.assertNotIn(call(CHECKS[expected[0]], flush=True), published.call_args_list)

    def test_the_parts_together_run_every_case_and_protected_unit_exactly_once(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name) / "home"
            home.mkdir(mode=0o700)
            visits = []
            current = []

            def single(path, binary, case):
                visits.append((current[0], binary.name, case))

            def journey(path, binary, roles, *unused):
                visits.extend((current[0], binary.name, role) for role in roles)

            with patch.object(driver.os, "umask"), patch.object(driver, "checked_home", return_value=home), \
                    patch.object(driver, "prove_case", side_effect=single), \
                    patch.object(driver, "prove_protected_unit") as units, \
                    patch.object(driver, "prove_history_return", side_effect=journey), patch("builtins.print"):
                for part in driver.PART_CASES:
                    current[:] = [part]
                    with patch.object(driver.sys, "argv", ["check.py", "prove", part, "49:301"]):
                        driver.main()
        self.assertEqual(sorted(case for _, _, case in visits), sorted(CASES))
        for part, binary, case in visits:
            self.assertIn(case, driver.PART_CASES[part])
            self.assertEqual(binary, "assessment-tests-protected-employer-discovery"
                             if part in driver.DISCOVERY_PARTS else "assessment-tests")
        self.assertEqual([call.args[2] for call in units.call_args_list], list(driver.PROTECTED_UNITS))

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
            "followed_companies_are_read_and_saved_after_the_disk_is_renumbered",
            "saves_stopped_inside_a_transaction_are_readable_again_at_the_next_start",
            "a_start_keeps_every_recorded_journal_and_recovers_each_store_by_itself",
            "set_up_abandons_each_stopped_first_follow_and_a_later_follow_saves",
            "set_up_continues_after_stops_of_the_folder_the_files_and_the_action_itself",
            "finish_completes_a_saved_first_follow_without_following_again",
            "finish_undoes_a_stopped_later_save_and_a_damaged_ready_list_offers_nothing",
            "a_full_company_log_offers_no_further_set_up",
            "a_follow_refused_beside_a_left_folder_is_not_saved_and_offered_again",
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
            "only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal":
                "KAREERO_EMPLOYER_STORE_CHECK selected=1 withdrawn=1 restored=1 remaining=1",
            "only_the_current_detail_can_update_the_original_official_page":
                "KAREERO_COMPANY_SHELF_CHECK source named=1 withdrawn=1",
        }
        self.assertEqual(set(CASES) - set(CHECKS), set())
        self.assertEqual({name for name, value in CASES.items() if value.startswith(owner)},
                         set(expected) | set(driver.OPENING_CASES)
                         | {"company-draft-follows", driver.COMPANY_PAGE_FACTS, driver.NOTE_EDITOR_FACTS,
                            driver.PAGE_SAVE_FACTS, driver.WATCH_SHORTAGE, driver.TURNS})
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
                if case == "only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal":
                    cold = "KAREERO_EMPLOYER_STORE_CHECK cold=1 originals=3 active=1 closed=1"
                    with self.assertRaises(CheckFailed):
                        check_output(case, output)
                    output = output.replace(marker, marker + "\n" + cold)
                    for bad in (output.replace("originals=3", "originals=2"), output.replace("cold=1", "cold=0"),
                                output.replace("active=1", "active=2"), output.replace("closed=1", "closed=0"),
                                output.replace(cold, cold + "\n" + cold),
                                output.replace(marker + "\n" + cold, cold + "\n" + marker),
                                output.replace(cold, "") + cold + "\n",
                                output.replace(cold, cold + " extra")):
                        with self.assertRaises(CheckFailed):
                            check_output(case, bad)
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

    def test_only_exact_compound_visits_and_the_restart_editor_have_extended_deadlines(self):
        compound_employer_cases = (
            "deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision",
            "only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal",
            "discovery_joins_the_real_enrolled_company_and_policy_owners",
            "an_original_campaign_approval_cannot_resume_after_reinstatement",
            "an_exclusion_after_claim_keeps_both_reservations_without_contact",
            "a_later_exclusion_preserves_the_original_application_arrival",
        )
        with patch.object(driver.subprocess, "run") as run, patch.object(driver, "employer_visit") as employer, \
                patch("builtins.print"):
            for case, selector in CASES.items():
                with self.subTest(case=case):
                    # One case needs only the protected build, so its test is not ignored.
                    flags = [] if case == driver.OPENING_REVIEW else ["--ignored"]
                    inventory = ["--list", *flags, "--exact", selector]
                    visit = [selector, *flags, "--exact", "--show-output", "--test-threads=1"]
                    expected = {"company-existing": 360, "report-editor": 240,
                                driver.PAGE_SAVE_FACTS: 240, driver.WATCH_SHORTAGE: 360,
                                "recorded_applications_are_read_and_changed_after_the_disk_is_renumbered": 360,
                                "private_note_set_up_completes_every_stop_of_a_first_save": 360,
                                "a_full_company_log_offers_no_further_set_up": 360,
                                **dict.fromkeys(driver.REPORT_STOPPED_CASES, 540),
                                }.get(case, 120)
                    for arguments, limit in (
                            (inventory, 120), (visit, expected), (visit + ["--ignored"], 120),
                            (visit[:-1], 120), (visit[:-1] + ["--test-threads=2"], 120),
                            (visit[:-3] + visit[-2:], 120), (visit[:1] + visit[1:][::-1], 120),
                            ([selector + "_lookalike", *visit[1:]], 120),
                            ([selector.rsplit("::", 1)[-1], *visit[1:]], 120)):
                        run.reset_mock()
                        employer.reset_mock()
                        driver.invoke("test-binary", "case", {}, arguments)
                        if case in driver.EMPLOYER_RETURN and arguments == visit:
                            run.assert_not_called()
                            employer.assert_called_once_with(["test-binary", *visit], "case", {},
                                                             540 if case == "restored-writer" else 120)
                            continue
                        if case in driver.RETIRED_VISITS and arguments == visit:
                            run.assert_not_called()
                            employer.assert_called_once_with(["test-binary", *visit], "case", {},
                                                             540 if case in compound_employer_cases else expected)
                            continue
                        employer.assert_not_called()
                        run.assert_called_once()
                        self.assertEqual(run.call_args.kwargs["timeout"], limit)
                        self.assertTrue(run.call_args.kwargs["check"])
            run.side_effect = subprocess.TimeoutExpired("test-binary", 360)
            run.reset_mock()
            with self.assertRaises(subprocess.TimeoutExpired):
                driver.invoke("test-binary", "case", {}, [
                    CASES["company-existing"], "--ignored", "--exact", "--show-output", "--test-threads=1",
                ])
            run.assert_called_once()

    def test_entire_reinstatement_transaction_uses_the_retired_process_group(self):
        case = "deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision"
        selector = ("applicant_enrollment_bootstrap::linux::anchor::report_store::"
                    "exclusion_store::transaction_tests::" + case)
        self.assertEqual(CASES[case], selector)
        arguments = [selector, "--ignored", "--exact", "--show-output", "--test-threads=1"]
        with patch.object(driver, "employer_visit") as employer, patch.object(driver.subprocess, "run") as run, \
                patch.object(driver.time, "monotonic", side_effect=[2, 134.25]), patch("builtins.print") as printed:
            employer.return_value = "result"
            self.assertEqual(driver.invoke("test-binary", "case", {}, arguments), "result")
            run.assert_not_called()
            employer.assert_called_once_with(["test-binary", *arguments], "case", {}, 540)
            printed.assert_called_once_with(f"Applicant proof elapsed {case} 132.250s", flush=True)

    def test_original_employer_visit_retires_nested_reader_before_returning_a_timeout(self):
        visit = [CASES[driver.SELECTED_EMPLOYER], "--ignored", "--exact", "--show-output", "--test-threads=1"]
        with patch.object(driver.subprocess, "Popen") as launch, \
                patch.object(driver.os, "killpg", create=True) as group, \
                patch.object(driver.time, "monotonic", side_effect=[100.0, 640.0, 640.25]), \
                patch("builtins.print") as printed:
            child = launch.return_value.__enter__.return_value
            child.pid = 901
            child.returncode = None
            child.communicate.side_effect = subprocess.TimeoutExpired("private", 540, output=b"partial")
            group.side_effect = [None, ProcessLookupError()]
            with self.assertRaises(subprocess.TimeoutExpired) as raised:
                driver.invoke("test-binary", "case", {}, visit)
            self.assertEqual(raised.exception.timeout, 540)
            self.assertIsNone(raised.exception.output)
            printed.assert_called_once_with(f"Applicant proof elapsed {driver.SELECTED_EMPLOYER} 540.250s", flush=True)
            self.assertTrue(launch.call_args.kwargs["start_new_session"])
            self.assertEqual([call.args for call in group.call_args_list], [(901, 9), (901, 0)])
            child.wait.assert_called_once_with(timeout=5)
            child.communicate.assert_called_once_with(timeout=540)

    def test_original_employer_visit_withholds_a_pass_if_retirement_cannot_be_proved(self):
        visit = [CASES[driver.SELECTED_EMPLOYER], "--ignored", "--exact", "--show-output", "--test-threads=1"]
        with patch.object(driver.subprocess, "Popen") as launch, \
                patch.object(driver.os, "killpg", create=True, side_effect=PermissionError()):
            child = launch.return_value.__enter__.return_value
            child.pid = 902
            child.returncode = 0
            child.communicate.return_value = (b"partial observation", None)
            with self.assertRaises(driver.UnretiredVisit):
                driver.invoke("test-binary", "case", {}, visit)

    def test_checked_home_identity_requires_the_original_owned_empty_directory(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            home = root / "home"
            home.mkdir(mode=0o700)
            original = home.lstat()
            identity = f"{original.st_dev}:{original.st_ino}"
            driver.check_home_identity(home, original.st_uid, identity)
            with self.assertRaises(CheckFailed):
                driver.check_home_identity(home, original.st_uid, f"{original.st_dev + 1}:{original.st_ino}")
            with self.assertRaises(CheckFailed):
                driver.check_home_identity(home, original.st_uid + 1, identity)
            (home / "leftover").touch()
            with self.assertRaises(CheckFailed):
                driver.check_home_identity(home, original.st_uid, identity)
            (home / "leftover").unlink()
            moved = home.rename(root / "original")
            home.symlink_to(moved, target_is_directory=True)
            with self.assertRaises(CheckFailed):
                driver.check_home_identity(home, original.st_uid, identity)
            home.unlink()
            home.mkdir(mode=0o700)
            with self.assertRaises(CheckFailed):
                driver.check_home_identity(home, original.st_uid, identity)

    def test_each_fixed_proof_mode_checks_the_same_home_around_only_its_own_binary(self):
        home = Path("/var/lib/kareero-assessment.Synthetic1/home")
        identity = "49:301"
        ordinary, discovery = "assessment-tests", "assessment-tests-protected-employer-discovery"
        modes = {
            "records": ("prove_part_cases", ordinary),
            "company": ("prove_part_cases", ordinary),
            "employer": ("prove_part_cases", ordinary),
            "history": ("prove_history_cases", ordinary),
            "protected": ("prove_opening_cases", discovery),
            "reinstatement": ("prove_reinstatement_case", discovery),
            "setup": ("prove_part_cases", ordinary),
            "saves": ("prove_part_cases", ordinary),
            "enrollment": ("prove_part_cases", ordinary),
        }
        self.assertEqual(set(modes), set(driver.PART_CASES))
        for mode, (selected, binary) in modes.items():
            with self.subTest(mode=mode), \
                    patch.object(driver.sys, "argv", ["check.py", "prove", mode, identity]), \
                    patch.object(driver.os, "umask"), \
                    patch.multiple(driver, **{function: DEFAULT for function, _ in modes.values()
                                             if function != selected}) as skipped:
                events = []

                def verified(witness):
                    events.append(("home", witness))
                    return home

                def visit(path, executable, *part):
                    self.assertEqual(part, (mode,) if selected == "prove_part_cases" else ())
                    events.append(("visit", path, executable))

                with patch.object(driver, "checked_home", side_effect=verified), \
                        patch.object(driver, selected, side_effect=visit):
                    driver.main()
                self.assertEqual(events, [("home", identity), ("visit", home, home.parent / binary),
                                          ("home", identity)])
                for visit in skipped.values():
                    visit.assert_not_called()

    def test_proof_refuses_wrong_modes_home_replacement_and_failed_visits(self):
        home = Path("/var/lib/kareero-assessment.Synthetic1/home")
        identity = "49:301"
        with patch.object(driver.os, "umask"), patch.object(driver, "checked_home") as checked, \
                patch.object(driver, "prove_part_cases") as original, patch.object(driver, "prove_opening_cases") as protected:
            for arguments in (["prove"], ["prove", "records"], ["prove", "records", "49:"],
                              ["prove", "default", identity], ["prove", "protected", ""], ["prove", "history", "49:"],
                              ["prove", "History", identity], ["prove", "history", identity, "report"],
                              ["prove", "assessment-tests", identity],
                              ["prove", driver.ENROLLED_DISCOVERY, identity],
                              ["prove", "records", identity, driver.SELECTED_EMPLOYER]):
                with self.subTest(arguments=arguments), patch.object(driver.sys, "argv", ["check.py", *arguments]):
                    with self.assertRaises(CheckFailed):
                        driver.main()
            checked.assert_not_called()
            original.assert_not_called()
            protected.assert_not_called()
            with patch.object(driver.sys, "argv", ["check.py", "prove", "records", identity]):
                checked.side_effect = CheckFailed()
                with self.assertRaises(CheckFailed):
                    driver.main()
                original.assert_not_called()
                checked.side_effect = [home, CheckFailed()]
                with self.assertRaises(CheckFailed):
                    driver.main()
                checked.side_effect = [home, home.with_name("replacement")]
                with self.assertRaises(CheckFailed):
                    driver.main()
                checked.reset_mock(side_effect=True, return_value=True)
                checked.return_value = home
                original.side_effect = CheckFailed()
                with self.assertRaises(CheckFailed):
                    driver.main()
                checked.assert_called_once_with(identity)
            protected.assert_not_called()

    def test_every_part_has_a_fresh_home_and_a_bounded_isolated_service(self):
        root = Path(__file__).resolve().parent.parent.parent
        workflow = (root / ".github" / "workflows" / "check.yml").read_text(encoding="utf-8")
        label = "      - name: Reopen saved assessments as a fresh Linux applicant\n"
        self.assertEqual(workflow.count(label), 1)
        native = workflow.split("\n  linux-native:\n", 1)[1].split("\n  applicant-account-programs:\n", 1)[0]
        self.assertIn("    runs-on: ubuntu-26.04\n    timeout-minutes: 60\n", native)
        self.assertNotIn("applicant_assessment_check", native)
        job = workflow.split("\n  applicant-account-part:\n", 1)[1].split("\n  applicant-account:\n", 1)[0]
        self.assertIn("    runs-on: ubuntu-26.04\n    timeout-minutes: 50\n", job)
        self.assertIn("      fail-fast: false\n", job)
        self.assertNotIn("continue-on-error", job)
        # Only a manual start for another part, a pushed tree which already passed, or a failed build of the
        # programs may leave the parts out.
        selection = ("    needs: [already-checked, applicant-account-programs]\n"
                     "    if: >-\n"
                     "      !cancelled() && needs.already-checked.outputs.already_checked != 'true' &&\n"
                     "      needs.applicant-account-programs.result == 'success' &&\n"
                     "      (github.event_name != 'workflow_dispatch' || inputs.part == '' || "
                     "inputs.part == 'everything' || inputs.part == 'accounts')\n")
        self.assertEqual(job.count(selection), 1)
        self.assertNotRegex(job.replace(selection, ""), r"(?m)^    (if|needs):")
        matrix = job.split("        include:\n", 1)[1].split("    steps:\n", 1)[0]
        entries = [line.strip() for line in matrix.splitlines() if line.strip()]
        self.assertEqual(entries, [line for part in driver.PART_CASES for line in (
            f"- part: {part}",
            "program: " + ("protected-employer-discovery" if part in driver.DISCOVERY_PARTS else "ordinary"))])
        step = job.split(label, 1)[1]
        self.assertIn("timeout-minutes: 40\n", step)
        self.assertIn("PART: ${{ matrix.part }}\n", step)
        self.assertIn("PROGRAM: ${{ matrix.program }}\n", step)
        for guard in ('test "$CHECK_ENVIRONMENT" = github-hosted', 'test "$(id -u)" != 0',
                      "python3 -ISB -m unittest discover -s tests/desktop-distribution -p test_applicant_assessment_check.py"):
            self.assertIn(guard, step)
        self.assertEqual(step.count("RuntimeMaxSec="), 1)
        for setting in ("RuntimeMaxSec=1800s", "TimeoutStopSec=10s", "KillMode=control-group",
                        "PrivateNetwork=yes", "NoNewPrivileges=yes", "ProtectSystem=strict", "ProtectHome=yes"):
            self.assertIn("--property=" + setting + " ", step)
        self.assertEqual(step.split("        run: |\n", 1)[1].splitlines()[0].strip(), "set -euo pipefail")
        self.assertLess(step.index("trap cleanup EXIT"), step.index("sudo -n /usr/sbin/useradd"))
        self.assertIn('test "$(getent passwd "$account" | cut -d: -f6)" = "$stage/home"', step)
        self.assertIn('sudo -n /usr/sbin/userdel "$account"', step)
        self.assertIn('sudo -n rm -rf --one-file-system -- "$stage"', step)
        # A part builds nothing. It takes the one program of its kind and checks its digest before installing it.
        self.assertNotRegex(job, r"cargo|rustup|npm |actions/cache")
        self.assertIn("          name: applicant-account-${{ matrix.program }}\n"
                      "          path: ${{ runner.temp }}/assessment-program\n", job)
        self.assertIn("DIGEST: ${{ matrix.program == 'ordinary' && "
                      "needs.applicant-account-programs.outputs.ordinary_sha256 || "
                      "needs.applicant-account-programs.outputs.protected_sha256 }}\n", step)
        build = step.split('if [[ "$PROGRAM" == ordinary ]]; then\n', 1)[1].split("\n          fi\n", 1)[0]
        ordinary, discovery = build.split("\n          else\n")
        self.assertIn("installed=assessment-tests", ordinary)
        self.assertIn('test "$PROGRAM" = protected-employer-discovery', discovery)
        self.assertIn("installed=assessment-tests-protected-employer-discovery", discovery)
        self.assertIn('binary="$RUNNER_TEMP/assessment-program/$installed"\n', step)
        comparison = 'printf \'%s  %s\\n\' "$DIGEST" "$binary" | sha256sum --check --strict\n'
        self.assertEqual(step.count(comparison), 1)
        self.assertLess(step.index(comparison), step.index("install -m 0550"))
        self.assertEqual(step.count("install -m 0550"), 1)
        self.assertIn('install -m 0550 -g "$account" "$binary" "$stage/$installed"', step)
        settings = step.split("readonly -a proof_service=(\n", 1)[1].split(")", 1)[0]
        self.assertEqual(settings.replace(chr(92), "").split(), [
            "--quiet", "--wait", "--pipe", "--collect", '--uid="$account"', '--gid="$account"',
            '--working-directory="$stage/home"', "--property=RuntimeMaxSec=1800s", "--property=TimeoutStopSec=10s",
            "--property=KillMode=control-group", "--property=PrivateNetwork=yes", "--property=NoNewPrivileges=yes",
            "--property=ProtectSystem=strict", "--property=ProtectHome=yes", '--property=ReadWritePaths="$stage/home"',
            "/usr/bin/env", "-i", "PATH=/usr/bin:/bin", "LANG=C.UTF-8", 'HOME="$stage/home"',
        ])
        witness = 'home_identity="$(sudo -n stat --format=\'%d:%i\' -- "$stage/home")"'
        self.assertEqual(step.count(witness), 1)
        self.assertLess(step.index(witness), step.index("readonly home_identity"))
        service = 'sudo -n systemd-run "${proof_service[@]}" \\'
        self.assertEqual(step.count("systemd-run"), 1)
        home_check = step.split("check_empty_home() {\n", 1)[1].split("\n          }", 1)[0]
        self.assertEqual([line.strip() for line in home_check.splitlines()], [
            "local identity entry",
            'identity="$(sudo -n -u "$account" /usr/bin/stat --format=\'%d:%i\' -- "$stage/home" 2>/dev/null)"',
            'test "$identity" = "$home_identity"',
            'entry="$(sudo -n -u "$account" /usr/bin/find -P "$stage/home" -mindepth 1 -maxdepth 1 -printf x -quit 2>/dev/null)"',
            'test -z "$entry"',
        ])
        commands = [line.strip() for line in step[step.index("          check_empty_home\n"):].splitlines()
                    if line.strip()]
        self.assertEqual(commands, [
            "check_empty_home",
            service, '/usr/bin/python3 -ISB "$stage/check.py" prove "$PART" "$home_identity"',
            "check_empty_home",
        ])

    def test_one_job_builds_the_two_programs_and_states_their_digests(self):
        root = Path(__file__).resolve().parent.parent.parent
        workflow = (root / ".github" / "workflows" / "check.yml").read_text(encoding="utf-8")
        job = workflow.split("\n  applicant-account-programs:\n", 1)[1].split("\n  applicant-account-part:\n", 1)[0]
        self.assertIn("    runs-on: ubuntu-26.04\n    timeout-minutes: 45\n", job)
        self.assertNotRegex(job, r"continue-on-error|actions/cache")
        self.assertIn("(github.event_name != 'workflow_dispatch' || inputs.part == '' || "
                      "inputs.part == 'everything' || inputs.part == 'accounts')\n", job)
        default = 'python3 -ISB "$driver" select)"'
        opted_in = 'python3 -ISB "$driver" select protected-employer-discovery)"'
        self.assertIn('--workspace --locked --no-run --message-format=json-render-diagnostics |', job)
        self.assertIn('--locked --lib', job)
        self.assertEqual(job.count('cargo test --manifest-path'), 2)
        self.assertEqual(job.count('--features protected-employer-discovery --no-run --message-format=json-render-diagnostics |'), 1)
        self.assertNotIn('--features verified-employer-openings', job)
        # The list of cases is checked before anything is built, and each program is kept before the next build.
        listed = "python3 -ISB -m unittest discover -s tests/desktop-distribution -p test_applicant_assessment_check.py"
        kept = 'install -D -m 0700 -- "$binary" "$RUNNER_TEMP/ordinary/assessment-tests"'
        self.assertLess(job.index(listed), job.index(default))
        self.assertLess(job.index(default), job.index(kept))
        self.assertLess(job.index(kept), job.index(opted_in))
        for output, path in (("ordinary_sha256", "ordinary/assessment-tests"),
                             ("protected_sha256", "protected/assessment-tests-protected-employer-discovery")):
            self.assertIn(f"      {output}: ${{{{ steps.build.outputs.{output} }}}}\n", job)
            self.assertIn(f'digest="$(sha256sum -- "$RUNNER_TEMP/{path}")"\n'
                          f'          echo "{output}=${{digest%% *}}" >> "$GITHUB_OUTPUT"\n', job)
            self.assertIn(f"          path: ${{{{ runner.temp }}}}/{path}\n", job)

    @unittest.skipUnless(sys.platform == "linux", "The comparison runs on the hosted Linux computer.")
    def test_a_program_with_another_or_no_digest_is_refused(self):
        root = Path(__file__).resolve().parent.parent.parent
        workflow = (root / ".github" / "workflows" / "check.yml").read_text(encoding="utf-8")
        comparison = next(line.strip() for line in workflow.splitlines() if "sha256sum --check" in line)
        with tempfile.TemporaryDirectory() as folder:
            program = Path(folder, "program")
            program.write_bytes(b"invented program")
            right = hashlib.sha256(program.read_bytes()).hexdigest()
            other = hashlib.sha256(b"another program").hexdigest()
            for digest, accepted in ((right, True), (other, False), ("", False)):
                with self.subTest(accepted=accepted, empty=not digest):
                    result = subprocess.run(["bash", "-c", "set -euo pipefail\n" + comparison], capture_output=True,
                                            env=dict(os.environ, DIGEST=digest, binary=str(program)), timeout=30)
                    self.assertEqual(result.returncode == 0, accepted)

    def test_one_final_job_requires_every_part(self):
        root = Path(__file__).resolve().parent.parent.parent
        workflow = (root / ".github" / "workflows" / "check.yml").read_text(encoding="utf-8")
        final = workflow.split("\n  applicant-account:\n", 1)[1].split("\n\n", 1)[0]
        self.assertEqual([line.strip() for line in final.splitlines()], [
            "name: Reopen saved assessments as a fresh Linux applicant",
            "needs: [already-checked, applicant-account-part]",
            "if: >-",
            "always() && needs.already-checked.outputs.already_checked != 'true' &&",
            "(github.event_name != 'workflow_dispatch' || inputs.part == '' || "
            "inputs.part == 'everything' || inputs.part == 'accounts')",
            "runs-on: ubuntu-26.04", "timeout-minutes: 5",
            "steps:", "- name: Require every part of the applicant check", "env:",
            "PARTS_RESULT: ${{ needs.applicant-account-part.result }}",
            'run: test "$PARTS_RESULT" = success',
        ])

    def test_require_the_original_exclusion_owner_on_each_fresh_visit(self):
        names = (
            "the_unused_employer_owner_survives_review_without_creating_a_policy",
            "the_employer_store_is_separate_and_rejects_replaced_request_history_or_journal",
            "the_exclusion_owner_requires_its_own_selection_and_only_a_review_reads_the_company",
        )
        transactions = {
            "original_account_reopens_the_pending_request_and_anchors_its_exact_successor": "tests",
            "an_unsettled_original_stays_checkable_across_a_read_and_blocks_a_second_stage": "tests",
            "deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision": "transaction_tests",
            "each_fact_of_a_decision_write_refuses_in_its_own_answer": "transaction_tests",
            "a_stopped_later_decision_save_gives_back_the_earlier_decisions_at_the_next_start":
                "transaction_tests",
        }
        owner = "applicant_enrollment_bootstrap::linux::anchor::report_store::exclusion_store::"
        self.assertEqual(driver.EMPLOYER_STORAGE, (*names, *transactions))
        for case in (*names, *transactions):
            parent = (owner + transactions[case] + "::" if case in transactions
                      else driver.PARENT + "protected_exclusions::")
            self.assertEqual(CASES[case], parent + case)
            marker = "KAREERO_EMPLOYER_STORE_CHECK " + case
            self.assertEqual(CHECKS[case], marker)
            observed = self.result(case)
            check_output(case, observed)
            for changed in (observed.replace(marker, ""), observed.replace(marker, CHECKS[names[0 if case == names[1] else 1]]),
                            observed.replace(" stdout ----", " other ----"), observed + marker,
                            observed + "\ntest unrelated ... ok\n", observed.replace("0 ignored", "1 ignored")):
                with self.assertRaises(CheckFailed):
                    check_output(case, changed)

    def test_real_opening_and_note_cases_require_only_their_own_captured_marker(self):
        opening_cases = (
            "unchanged_text_refreshes_and_withdraws_the_verified_opening",
            "legacy_shelf_stays_writable_without_opening_evidence",
            "missing_or_substituted_company_openings_refuse_cold_reuse",
        )
        note_cases = (
            "private_experience_first_save_and_editor_revisions_are_independent",
            "private_experience_missing_or_substituted_witness_never_provisions",
            "private_experience_is_read_and_saved_after_the_disk_is_renumbered",
            "private_note_set_up_completes_every_stop_of_a_first_save",
            "private_note_set_up_completes_a_stopped_first_transaction",
            "a_stopped_later_note_save_is_finished_only_by_the_person",
            "private_note_set_up_is_never_offered_for_a_store_it_cannot_prove",
        )
        self.assertEqual(driver.OPENING_CASES, opening_cases)
        self.assertEqual(driver.PRIVATE_EXPERIENCE_CASES, note_cases)
        report_cases = (
            "report_set_up_completes_every_stop_of_a_first_save",
            "report_set_up_completes_a_stopped_first_transaction",
            "a_stopped_later_report_save_is_finished_only_by_the_person",
            "report_set_up_is_never_offered_for_a_store_it_cannot_prove",
        )
        self.assertEqual(driver.REPORT_STOPPED_CASES, report_cases)
        for case in (*opening_cases, *note_cases, *report_cases):
            with self.subTest(case=case):
                if case in opening_cases:
                    selector = driver.SOURCE_OWNER + "openings::" + case
                    marker = "KAREERO_COMPANY_WRITE_CHECK " + case
                elif case in report_cases:
                    selector = "saved_goal_entries::application_history::tests::stopped_reports::" + case
                    marker = "KAREERO_REPORT_STOPPED_CHECK " + case
                else:
                    selector = ("applicant_enrollment_bootstrap::linux::anchor::report_store::"
                                "experience_store::tests::" + case)
                    marker = "KAREERO_PRIVATE_EXPERIENCE_CHECK " + case
                self.assertEqual(CASES[case], selector)
                self.assertEqual(CHECKS[case], marker)
                output = self.result(case)
                check_output(case, output)
                for bad in (output.replace(marker, ""), output.replace(marker, CHECKS["company-reader"]),
                            output.replace(" stdout ----", " other ----"),
                            output + "\n " + marker, output + "\ntest unrelated ... ok\n",
                            output.replace(f"test {selector} ... ok\n", "") + f"test {selector} ... ok\n"):
                    with self.assertRaises(CheckFailed):
                        check_output(case, bad)

    def test_opted_in_binary_runs_both_original_owners_and_preserves_every_opening_case(self):
        focused = driver.OPENING_REVIEW
        selector = ("saved_goal_entries::feature::company_follow::tests::"
                    "the_approved_page_stays_with_its_own_job_without_exposing_a_second_source")
        self.assertEqual(CASES[focused], selector)
        self.assertEqual(CHECKS[focused], "KAREERO_COMPANY_WRITE_CHECK verified-opening=1 private=1")
        outcome = self.result(focused)
        check_output(focused, outcome)
        for bad in (outcome.replace(CHECKS[focused], ""), outcome.replace("... ok", "... FAILED"),
                    outcome + f"\ntest {selector} ... ok\n",
                    outcome + f"\n---- {selector} stdout ----\n",
                    outcome.replace("running 1 test", "running 2 tests"),
                    outcome + CHECKS[driver.OPENING_CASES[0]]):
            with self.assertRaises(CheckFailed):
                check_output(focused, bad)

        enrolled = driver.ENROLLED_DISCOVERY
        self.assertEqual(CASES[enrolled], "saved_goal_entries::feature::tests::employer_discovery::"
                         "discovery_joins_the_real_enrolled_company_and_policy_owners")
        marker = "PROTECTED_EMPLOYER_DISCOVERY_ENROLLED_OWNER_CONFIRMED"
        self.assertEqual(CHECKS[enrolled], marker)
        self.assertIn(enrolled, driver.RETIRED_VISITS)
        self.assertEqual(driver.OPTED_IN_CASES, (*driver.OPENING_CASES, focused, enrolled, *driver.CAMPAIGN_CASES))
        outcome = self.result(enrolled)
        check_output(enrolled, outcome)
        for bad in (outcome.replace(marker, ""), outcome.replace(marker, marker + " incomplete"),
                    outcome.replace(marker, marker + "\n" + marker), outcome.replace("0 ignored", "1 ignored"),
                    outcome.replace(marker, CHECKS[focused]), outcome.replace(marker, "") + "\n" + marker,
                    marker + "\n" + outcome.replace(marker, ""), outcome + "\n " + marker,
                    outcome.replace("running 1 test", "running 2 tests"),
                    outcome + f"\ntest {CASES[focused]} ... ok\n"):
            with self.assertRaises(CheckFailed):
                check_output(enrolled, bad)
        for case in ("two-goals", focused):
            with self.assertRaises(CheckFailed):
                check_output(case, self.result(case) + "\n " + marker)

        campaign_markers = {
            "an_original_campaign_approval_cannot_resume_after_reinstatement": "PROTECTED_CAMPAIGN_REVIEW_RETAINED",
            "an_exclusion_after_claim_keeps_both_reservations_without_contact": "PROTECTED_CAMPAIGN_CONTACT_PREVENTED",
            "a_later_exclusion_preserves_the_original_application_arrival": "PROTECTED_CAMPAIGN_CONTACT_OBSERVED",
        }
        self.assertEqual(driver.CAMPAIGN_CASES, tuple(campaign_markers))
        for case, marker in campaign_markers.items():
            self.assertEqual(CASES[case], "saved_goal_entries::feature::tests::employer_discovery::deferred_application::" + case)
            self.assertIn(case, driver.RETIRED_VISITS)
            self.assertEqual(CHECKS[case], marker)
            outcome = self.result(case)
            check_output(case, outcome)
            for bad in (outcome.replace(marker, ""), outcome.replace(marker, marker + " incomplete"),
                        outcome.replace(marker, marker + "\n" + marker),
                        outcome.replace(marker, CHECKS[enrolled]), outcome.replace(marker, "") + "\n" + marker,
                        marker + "\n" + outcome.replace(marker, ""), outcome + "\n " + marker):
                with self.assertRaises(CheckFailed):
                    check_output(case, bad)
            for other in (enrolled, *driver.CAMPAIGN_CASES):
                if other != case:
                    with self.assertRaises(CheckFailed):
                        check_output(other, self.result(other) + "\n " + marker)

        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            default_binary = home.parent / "assessment-tests"
            proof_binary = home.parent / "assessment-tests-protected-employer-discovery"
            visits = []

            def observe(path, binary, case):
                self.assertEqual(path, home)
                self.assertEqual(list(path.iterdir()), [])
                visits.append((binary, case))

            with patch.object(driver, "prove_case", side_effect=observe), \
                    patch.object(driver, "prove_protected_unit") as units, \
                    patch.object(driver, "prove_report_return") as report, \
                    patch.object(driver, "prove_accepted_mail_return") as accepted, \
                    patch.object(driver, "prove_history_return") as joined, patch("builtins.print"):
                for part in ("records", "company", "employer", *driver.ACCOUNT_PARTS):
                    driver.prove_part_cases(home, default_binary, part)
                driver.prove_history_cases(home, default_binary)
                driver.prove_opening_cases(home, proof_binary)
                driver.prove_reinstatement_case(home, proof_binary)
            self.assertEqual([call.args for call in units.call_args_list],
                             [(home, proof_binary, selector) for selector in driver.PROTECTED_UNITS])
            self.assertEqual(sorted(case for binary, case in visits if binary == default_binary),
                             sorted(case for case in CASES if case not in
                              (*driver.REPORT_RETURN, *driver.ACCEPTED_RETURN, *driver.EMPLOYER_RETURN, *driver.OPTED_IN_CASES)))
            self.assertEqual([case for binary, case in visits if binary == proof_binary],
                             [*driver.OPENING_CASES, focused, enrolled, *campaign_markers])
            report.assert_called_once_with(home, default_binary)
            accepted.assert_called_once_with(home, default_binary)
            joined.assert_called_once_with(home, proof_binary, driver.EMPLOYER_RETURN, driver.ACCEPTED_EVIDENCE,
                                           driver.check_accepted_mail_record, "Restored employer application restart")

    def test_protected_controls_require_the_exact_test_before_admitting_an_applicant(self):
        expected = (
            "goal_agent::store::protected_application::tests::original_history_and_the_controlled_profile_never_adopt_one_another",
            "goal_agent::store::protected_application::tests::a_replaced_file_or_a_version_number_with_incomplete_tables_cannot_claim",
            "goal_agent::store::protected_application::tests::the_final_original_file_check_and_commit_share_the_writer",
            "goal_agent::delivery::protected_application::local_transport::tests::counts_the_guarded_transfer_and_verified_arrival_separately",
            "goal_agent::delivery::protected_application::local_transport::tests::dropped_transfer_proves_no_local_arrival_but_an_open_channel_does_not",
            "goal_agent::delivery::protected_application::local_transport::tests::mismatched_claim_or_transport_data_never_produces_a_sender",
            "goal_agent::delivery::protected_application::local_transport::tests::receiver_checks_transferred_bytes_even_after_sender_preparation",
            "goal_agent::delivery::protected_application::local_transport::tests::an_arrival_can_be_dropped_or_consumed_only_for_its_original_attempt",
            "campaign::verify::public_openings::reviewed_application_tests::the_application_requires_its_exact_assessed_publication_even_among_current_ties",
            "campaign::verify::public_openings::reviewed_application_tests::campaign_and_company_age_must_each_pass_at_the_final_second",
            "campaign::verify::public_openings::reviewed_application_tests::the_final_cut_refuses_an_expired_campaign_even_when_both_observations_and_ties_are_fresh",
        )
        self.assertEqual(driver.PROTECTED_UNITS, expected)
        self.assertTrue(set(expected).isdisjoint(CASES.values()))
        selector = expected[0]
        listing = selector + ": test\n\n1 test, 0 benchmarks\n"
        passed = ("\nrunning 1 test\ntest " + selector + " ... ok\n\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 19 filtered out; finished in 0.02s\n\n")
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            binary = home.parent / "assessment-tests-protected-employer-discovery"
            def prove(answers, requested=selector):
                with patch.object(driver, "employer_visit", side_effect=answers) as visit:
                    driver.prove_protected_unit(home, binary, requested)
                return visit.call_args_list

            calls = prove([listing, passed])
            self.assertEqual([call.args[0] for call in calls], [
                [str(binary), "--list", "--exact", selector],
                [str(binary), selector, "--exact", "--test-threads=1"],
            ])
            for call in calls:
                self.assertEqual(call.args[1].parent, home)
                self.assertFalse(call.args[1].exists())
                self.assertEqual(call.args[2]["HOME"], str(home))
                self.assertEqual(call.args[3], 120)
            for wrong in ("", selector.split("::")[-1], CASES[driver.CAMPAIGN_CASES[0]]):
                with self.assertRaises(CheckFailed):
                    prove([], wrong)
            for bad in (listing.replace(selector, expected[1]), listing + listing, "", selector + ": benchmark"):
                with self.assertRaises(CheckFailed):
                    prove([bad])
            for bad in (passed.replace(selector, expected[1]), passed.replace("... ok", "... ignored"),
                        passed.replace("1 passed", "0 passed"), passed.replace("0 ignored", "1 ignored"),
                        passed.replace("running 1 test", "running 2 tests"), passed * 2, "",
                        passed + CHECKS[driver.CAMPAIGN_CASES[0]]):
                with self.assertRaises(CheckFailed):
                    prove([listing, bad])
            with self.assertRaises(driver.UnretiredVisit):
                prove([listing, driver.UnretiredVisit()])
            with self.assertRaises(subprocess.TimeoutExpired):
                prove([listing, subprocess.TimeoutExpired("private", 120)])
            self.assertEqual(list(home.iterdir()), [])
            with patch.object(driver, "prove_protected_unit", side_effect=CheckFailed), \
                    patch.object(driver, "prove_case") as enrolled, patch("builtins.print"):
                with self.assertRaises(CheckFailed):
                    driver.prove_opening_cases(home, binary)
                enrolled.assert_not_called()

    def test_application_check_observes_each_isolated_owner_and_all_four_processes(self):
        owner = "applicant_enrollment_review::owner::consent::tests::settlement::personal_reports::"
        storage = (
            "fresh_confirmation_proves_unused_report_storage_without_initializing_it",
            "report_purpose_lends_only_its_original_writing_owner_and_never_assessment_access",
            "a_lost_or_replaced_unused_witness_cannot_be_rebuilt_by_open_or_save",
            "deliberate_first_use_commits_the_two_original_names_and_never_recreates_a_missing_file",
            "a_consumed_unused_witness_cannot_return_to_first_use_after_its_prefix_is_restored",
            "lost_original_posting_during_first_use_holds_before_any_report_file_can_be_created",
            "recorded_applications_are_read_and_changed_after_the_disk_is_renumbered",
            "a_change_between_two_checks_of_one_answer_is_refused_in_that_answer",
            "each_fact_of_a_first_report_save_refuses_in_its_own_answer",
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

    def test_report_return_emits_fixed_role_and_failure_labels_without_partial_credit(self):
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
                    self.assertEqual(printed.call_args_list, [
                        *(call("Starting native history role", role, flush=True) for role in visits),
                        call(expected, flush=True),
                    ])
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

    def test_restoring_an_employer_requires_the_same_dated_interview_and_cold_read(self):
        owner = ("applicant_enrollment_review::owner::consent::tests::settlement::"
                 "personal_reports::accepted_campaign_mail::")
        self.assertEqual(driver.EMPLOYER_RETURN, ("restored-writer", "restored-reader"))
        for case, name, ordinary in zip(driver.EMPLOYER_RETURN, (
            "restore_the_selected_employer_after_recording_the_interview",
            "return_to_the_original_interview_after_restoring_the_employer",
        ), driver.ACCEPTED_RETURN):
            self.assertEqual(CASES[case], owner + name)
            signal = CHECKS[ordinary] + " restored=1"
            self.assertEqual(CHECKS[case], signal)
            good = self.result(case)
            check_output(case, good)
            for bad in (good.replace(signal, CHECKS[ordinary]), good + signal,
                        good.replace(" restored=1", " restored=0"), good.replace(" replies=2", ""),
                        good.replace(" replies=2", " replies=1"), good.replace(CASES[case], CASES[ordinary]),
                        good.replace(" stdout ----", " other ----"), good.replace("0 ignored", "1 ignored"),
                        good + "test another_case ... ok\n", good + "\n---- another stdout ----\n",
                        good.replace(signal, "unrelated " + signal + "\n" + signal)):
                with self.assertRaises(CheckFailed):
                    check_output(case, bad)

    def test_restored_employer_diagnostics_require_an_exact_bounded_failure(self):
        writer, reader = driver.EMPLOYER_RETURN
        sources = (
            ("src/saved_goal_entries/feature/company_follow/tests.rs",
             "employer-follow", 764, 1024, (writer,)),
            ("src/saved_goal_entries/feature/company_records/employer_tests.rs",
             "employer-decision", 825, 1024, (writer, reader)),
            ("src/saved_goal_entries/application_history/tests/accepted_campaign_mail.rs",
             "accepted-mail-history", 483, 768, (writer, reader)),
            ("src/applicant_enrollment_review/owner/consent/tests/settlement/personal_reports/"
             "accepted_campaign_mail.rs", "registered-accepted-mail", 90, 256, (writer, reader)),
        )

        def visit(case, output, status=101, selector=None, show="--show-output"):
            command = ["/private/test-binary", selector or CASES[case],
                       "--ignored", "--exact", show, "--test-threads=1"]
            error = driver.EmployerVisitFailed(status, command, output)
            self.assertIsNone(error.output)
            self.assertIsNone(error.stderr)
            return error.evidence

        for source, label, line, maximum, roles in sources:
            for case in (writer, reader):
                with self.subTest(case=case, source=source):
                    header = f"thread '{CASES[case]}' (401) panicked at {source}:{line}:19:"
                    failure = self.failed_report(case, [header])
                    expected = (None, (label, line)) if case in roles else (None, None)
                    self.assertEqual(visit(case, failure.encode()), expected)
                    with_success_headings = failure.replace(
                        "failures:", "successes:\n\nsuccesses:\n\nfailures:", 1)
                    self.assertEqual(visit(case, with_success_headings.encode()), expected)
                    absolute_checkout = failure.replace(source, "/private/checkout/" + source)
                    for bad in (
                        absolute_checkout,
                        failure.replace(source, "src/other/accepted_campaign_mail.rs"),
                        failure.replace(f":{line}:", f":{maximum + 1}:"),
                        failure.replace(":19:", ":257:"),
                        failure.replace(header, header + " private value"),
                        failure.replace(header, f"{header}\n{header}"),
                        failure.replace(header, header.replace(CASES[case],
                                                                CASES[reader if case == writer else writer])),
                        failure.replace(header, CHECKS[case]),
                        failure.replace(header, f"{header}\n{CHECKS[case]}"),
                        failure.replace(header, f"{header}\nEMPLOYER_CHILD_FAILURE reader employer-choice 17"),
                        failure.replace(" stdout ----", " other ----"),
                        failure.replace("0 ignored", "1 ignored"),
                        failure.replace("running 1 test", "running 2 tests"),
                        failure.rsplit("test result:", 1)[0],
                        failure + "/private/trailing",
                    ):
                        self.assertEqual(visit(case, bad.encode()), (None, None))
                    self.assertEqual(visit(case, failure.encode(), status=1), (None, None))
                    self.assertEqual(visit(case, failure.encode(), show="--nocapture"), (None, None))
                    self.assertEqual(visit(case, b"\xff"), (None, None))
                    self.assertEqual(visit(case, failure.encode() + b"x" * (1024 * 1024)), (None, None))

    def test_restored_employer_reports_closed_failures_after_disposing_the_visit(self):
        writer, reader = driver.EMPLOYER_RETURN
        for role, fault, stage in (
            (writer, "panic", "writer native failed panic employer-follow line 764"),
            (reader, "panic", "reader native failed panic employer-decision line 825"),
            (reader, "crossed", "reader observation failed"),
            (reader, "missing marker", "reader observation failed"),
            (reader, "timeout", "reader native timeout"),
            (reader, "changed handoff", "reader handoff failed"),
            (writer, "launch", "writer launch failed"),
        ):
            with self.subTest(role=role, fault=fault), tempfile.TemporaryDirectory() as name:
                home = Path(name)
                roots = []

                def invoke(binary, root, env, arguments):
                    if "--list" in arguments:
                        return arguments[-1] + ": test\n"
                    case = driver.EMPLOYER_RETURN[len(roots)]
                    roots.append(root)
                    handoff = root / driver.ACCEPTED_EVIDENCE
                    if case == role:
                        if fault == "timeout":
                            raise subprocess.TimeoutExpired(arguments, 120, output=b"/private/timeout")
                        if fault == "launch":
                            raise OSError("/private/launch")
                        if fault == "missing marker":
                            return self.result(case).replace(CHECKS[case], "")
                        if fault == "changed handoff":
                            handoff.write_text(json.dumps({**self.accepted_mail(), "stateDigest": "a" * 64}))
                        if fault in ("panic", "crossed"):
                            observed = writer if fault == "crossed" else case
                            source = ("company_follow/tests.rs:764" if observed == writer else
                                      "company_records/employer_tests.rs:825")
                            panic = (f"thread '{CASES[observed]}' panicked at "
                                     f"src/saved_goal_entries/feature/{source}:12:")
                            report = self.failed_report(observed, [panic])
                            command = [str(binary), CASES[observed], *arguments[1:]]
                            raise driver.EmployerVisitFailed(101, command, report.encode())
                    if case == writer:
                        handoff.write_text(json.dumps(self.accepted_mail()))
                        handoff.chmod(0o600)
                    return self.result(case)

                with patch.object(driver, "invoke", side_effect=invoke), patch("builtins.print") as announced:
                    with self.assertRaises(CheckFailed):
                        driver.prove_history_return(home, Path("tests"), driver.EMPLOYER_RETURN,
                                                    driver.ACCEPTED_EVIDENCE, driver.check_accepted_mail_record,
                                                    "Restored employer application restart")
                self.assertEqual(len(roots), 1 if role == writer else 2)
                self.assertFalse(any(root.exists() for root in roots))
                self.assertEqual(list(home.iterdir()), [])
                announced.assert_called_once_with("Restored employer application restart " + stage, flush=True)

    def test_restored_writer_timeout_uses_only_complete_ordered_milestones_after_retirement(self):
        stages = (
            "accepted-original", "followed-publishers", "selected-excluded", "active-history",
            "renewed-history", "reinstated", "closed-originals",
        )
        self.assertEqual(driver.RESTORED_WRITER_STAGES, stages)
        command = ["/private/assessment-tests-protected-employer-discovery", CASES["restored-writer"],
                   "--ignored", "--exact", "--show-output", "--test-threads=1"]
        markers = [b"KAREERO_RESTORED_WRITER_STAGE " + stage.encode() + b"\n" for stage in stages]
        prefix = b"".join(markers[:3])
        for argv, timeout, output, milestone in (
            (command, 540, prefix, stages[2]),
            (command, 540, None, None),
            (command, 540, b"", None),
            (command, 540, prefix[:-1], None),
            (command, 540, prefix + markers[2], None),
            (command, 540, markers[0] + markers[2], None),
            (command, 540, markers[1] + markers[0], None),
            (command, 540, prefix + b"KAREERO_RESTORED_WRITER_STAGE not-an-enrolled-stage\n", None),
            (command, 540, prefix + b"/private/unrelated\n", None),
            (command, 540, prefix + b"x" * 512 + b"\n", None),
            ([*command[:1], CASES["restored-reader"], *command[2:]], 540, prefix, None),
            ([*command[:4], "--nocapture", command[-1]], 540, prefix, None),
            (["/private/assessment-tests", *command[1:]], 540, prefix, None),
            (command, 120, prefix, None),
        ):
            with (self.subTest(argv=argv, timeout=timeout, output=output),
                  patch.object(driver.subprocess, "Popen") as launch,
                  patch.object(driver.os, "killpg") as kill,
                  patch.object(driver, "require_retired_group") as retired,
                  patch("builtins.print") as announced):
                child = launch.return_value.__enter__.return_value
                child.pid = 901
                child.returncode = None
                child.communicate.side_effect = subprocess.TimeoutExpired(
                    argv, timeout, output=b"/private/partial", stderr=output,
                )
                with self.assertRaises(subprocess.TimeoutExpired) as caught:
                    driver.employer_visit(argv, "case", {}, timeout)
                self.assertEqual(getattr(caught.exception, "stage", None), milestone)
                self.assertIsNone(caught.exception.output)
                self.assertIsNone(caught.exception.stderr)
                child.communicate.assert_called_once_with(timeout=timeout)
                child.wait.assert_called_once_with(timeout=5)
                kill.assert_called_once_with(901, 9)
                retired.assert_called_once_with(901)
                announced.assert_not_called()

    def test_restored_writer_success_keeps_the_native_receipt_and_requires_the_separate_complete_trace(self):
        command = ["/private/assessment-tests-protected-employer-discovery", CASES["restored-writer"],
                   "--ignored", "--exact", "--show-output", "--test-threads=1"]
        expected = self.result("restored-writer")
        stages = [driver.RESTORED_WRITER_MARKER + stage.encode() + b"\n"
                  for stage in driver.RESTORED_WRITER_STAGES]
        for complete in (True, False):
            with (self.subTest(complete=complete), patch.object(driver.subprocess, "Popen") as launch,
                  patch.object(driver, "require_retired_group") as retired):
                child = launch.return_value.__enter__.return_value
                child.pid = 901
                child.returncode = 0
                child.communicate.return_value = (expected.encode(), b"".join(stages if complete else stages[:-1]))
                if complete:
                    output = driver.employer_visit(command, "case", {}, 540)
                    self.assertEqual(output, expected)
                    check_output("restored-writer", output)
                else:
                    with self.assertRaises(CheckFailed):
                        driver.employer_visit(command, "case", {}, 540)
                retired.assert_called_once_with(901)
                self.assertEqual(launch.call_args.kwargs["stderr"], subprocess.PIPE)

    def test_restored_writer_retirement_failure_suppresses_timeout_evidence(self):
        command = ["/private/assessment-tests-protected-employer-discovery", CASES["restored-writer"],
                   "--ignored", "--exact", "--show-output", "--test-threads=1"]
        with (patch.object(driver.subprocess, "Popen") as launch, patch.object(driver.os, "killpg"),
              patch.object(driver, "require_retired_group", side_effect=driver.UnretiredVisit()),
              patch.object(driver, "restored_writer_progress") as parse):
            child = launch.return_value.__enter__.return_value
            child.pid = 901
            child.returncode = None
            child.communicate.side_effect = subprocess.TimeoutExpired(command, 540, stderr=b"private")
            with self.assertRaises(driver.UnretiredVisit):
                driver.employer_visit(command, "case", {}, 540)
            parse.assert_not_called()

    def test_report_uses_the_retired_exact_writer_milestone_only(self):
        for fault, detail in (("stage", " after selected-excluded"), ("crossed", ""), ("cleanup", None)):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as name:
                home = Path(name)
                roots = []
                binary = Path("/private/assessment-tests-protected-employer-discovery")

                def invoke(_, root, env, arguments):
                    if "--list" in arguments:
                        return arguments[-1] + ": test\n"
                    roots.append(root)
                    if fault == "cleanup":
                        raise driver.UnretiredVisit()
                    command = [str(binary) if fault == "stage" else "/private/wrong", *arguments]
                    raise driver.RestoredWriterTimeout(command, 540, "selected-excluded")

                with (patch.object(driver, "invoke", side_effect=invoke), patch("builtins.print") as announced,
                      self.assertRaises(driver.UnretiredVisit if fault == "cleanup" else CheckFailed)):
                    driver.prove_history_return(home, binary, driver.EMPLOYER_RETURN, driver.ACCEPTED_EVIDENCE,
                                                driver.check_accepted_mail_record, "Restored employer application restart")
                self.assertEqual(len(roots), 1)
                self.assertFalse(roots[0].exists())
                if detail is None:
                    announced.assert_not_called()
                else:
                    announced.assert_called_once_with("Restored employer application restart writer native timeout"
                                                      + detail, flush=True)

    def test_reader_failure_cannot_publish_the_writer_as_a_restored_interview(self):
        with tempfile.TemporaryDirectory() as name:
            home = Path(name)
            binary = home.parent / "assessment-tests-protected-employer-discovery"
            with patch.object(driver, "prove_case"), patch.object(driver, "prove_protected_unit"), \
                    patch.object(driver, "prove_history_return", side_effect=CheckFailed), \
                    patch("builtins.print") as announced, self.assertRaises(CheckFailed):
                driver.prove_reinstatement_case(home, binary)
            for role in driver.EMPLOYER_RETURN:
                self.assertNotIn(CHECKS[role], [call.args[0] for call in announced.call_args_list])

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

    def test_renumbering_and_personal_letter_cases_require_their_completion(self):
        groups = (*RENUMBERED.items(), *PERSONAL_LETTERS.items())
        self.assertEqual(sum(len(names) for _, names in groups), 12)
        for prefix, names in groups:
            for case in names:
                with self.subTest(case=case):
                    self.assertEqual(CASES.get(case), prefix + case)
                    self.assertEqual(CHECKS[case], "KAREERO_ACCOUNT_CHECK " + case)
                    success = self.result(case)
                    check_output(case, success)
                    # An early return passes libtest without reporting completion.
                    with self.assertRaises(CheckFailed):
                        check_output(case, success.replace(CHECKS[case], ""))

    def test_local_letter_cases_require_the_exact_entered_native_fixture(self):
        custody = ("applicant_enrollment_review::owner::consent::tests::settlement::"
                   "writing_current_person::local_letter_preparation::")
        material = "campaign_materials::prepared_letter::tests::"
        inputs = "campaign_materials::letter_input_check::tests::ordinary::"
        catalogue = "campaign_materials::catalogue::local_letter_access::"
        cases = {
            "a_graphical_reservation_in_another_goal_holds_only_the_conflicting_letter": catalogue,
            "a_photo_reservation_holds_only_the_conflicting_letter": catalogue,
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
