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
        self.assertEqual(len(CASES), 43)
        self.assertEqual(len(set(CASES.values())), 43)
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
                self.assertEqual(len(visits), count)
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
        cases = {
            "writing_claim_orders_withdrawal_and_reopens_the_original_source_without_effects": custody,
            "writing_claim_refuses_crossed_request_proof_and_owner_before_releasing_any_historical_body": custody,
            "the_same_letter_and_word_file_survive_a_direction_change_and_a_new_review_session": material,
            "a_changed_direction_precedes_the_material_operation_and_does_not_claim_a_result": material,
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
                if prefix == material:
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
