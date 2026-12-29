"""Negative controls for the hosted first-applicant check. No real account required."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

from applicant_assessment_check import (
    CASES, CHECKS, COEXISTENCE, COMMANDS, PERSONAL_REFUSAL, RENUMBERED, SETUP, CheckFailed,
    check_directory, check_evidence, check_inventory, check_writing_record,
    check_output, prepare_case, require_readable_ancestor, select_binary,
)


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
        return (f"running 1 test\ntest {CASES[case]} ... ok\n\nsuccesses:\n\n"
                f"---- {CASES[case]} stdout ----\n{CHECKS[case]}\n"
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 826 filtered out; "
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
        self.assertEqual(len(CASES), 39)
        self.assertEqual(len(set(CASES.values())), 39)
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

    def test_renumbering_and_personal_refusal_cases_require_their_completion(self):
        groups = (*RENUMBERED.items(), *PERSONAL_REFUSAL.items())
        self.assertEqual(sum(len(names) for _, names in groups), 9)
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
