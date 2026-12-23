"""Negative controls for the hosted first-applicant check. No real account required."""

import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from applicant_assessment_check import (
    CASES, CHECKS, CheckFailed, check_directory, check_evidence, check_inventory,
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
