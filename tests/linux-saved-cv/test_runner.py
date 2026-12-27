"""Synthetic controls for exact candidate, artifact and parent selection."""

import json
from pathlib import Path
import tempfile
import unittest

from case_results import CASES, require_parent_result
from select_artifact import select_artifact


class ParentResultTests(unittest.TestCase):
    def setUp(self):
        self.case = CASES[0]
        self.success = (
            f"\nrunning 1 test\ntest {self.case} ... ok\n\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
            "42 filtered out; finished in 0.02s\n\n"
        ).encode()

    def test_exact_parent_succeeds(self):
        require_parent_result(self.success, self.case, 0)

    def test_only_unique_parents_are_selectable(self):
        self.assertEqual(len(CASES), 8)
        self.assertEqual(len(set(CASES)), 8)
        self.assertTrue(all("actor" not in case for case in CASES))
        with self.assertRaises(ValueError):
            require_parent_result(self.success, "controlled_actor", 0)

    def test_absence_duplicate_skip_wrong_name_and_failure_refuse(self):
        samples = (
            self.success.replace(b"running 1", b"running 0"),
            self.success + self.success,
            self.success.replace(b" ... ok", b" ... ignored"),
            self.success.replace(self.case.encode(), CASES[1].encode()),
            self.success.replace(b"1 passed", b"0 passed"),
            self.success.replace(b"0 ignored", b"1 ignored"),
            self.success.replace(b"0 failed", b"1 failed"),
            self.success.replace(b"0 measured", b"1 measured"),
            self.success.replace(b"test result: ok", b"test result: FAILED"),
        )
        for output in samples:
            with self.subTest(output=output), self.assertRaises(ValueError):
                require_parent_result(output, self.case, 0)
        with self.assertRaises(ValueError):
            require_parent_result(self.success, self.case, 1)


class CargoArtifactTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name).resolve()
        self.manifest = self.root / "Cargo.toml"
        self.target = self.root / "target"
        self.artifact = self.target / "debug/deps/kareero_lib-1234abcdef567890"
        self.artifact.parent.mkdir(parents=True)
        # Minimal ELF identity header. Test fixtures never execute it.
        self.elf = bytearray(64)
        self.elf[:7] = b"\x7fELF\x02\x01\x01"
        self.elf[16:18] = (3).to_bytes(2, "little")
        self.elf[18:20] = (62).to_bytes(2, "little")
        self.elf[20:24] = (1).to_bytes(4, "little")
        self.elf[52:54] = (64).to_bytes(2, "little")
        self.artifact.write_bytes(self.elf)
        self.artifact.chmod(0o700)
        self.record = {
            "reason": "compiler-artifact",
            "package_id": f"path+file://{self.root}#kareero@0.1.0",
            "manifest_path": str(self.manifest),
            "target": {
                "name": "kareero_lib",
                "kind": ["staticlib", "cdylib", "rlib"],
                "crate_types": ["staticlib", "cdylib", "rlib"],
                "src_path": str(self.root / "src/lib.rs"),
                "test": True,
            },
            "profile": {"test": True},
            "executable": str(self.artifact),
            "filenames": [str(self.artifact)],
        }
        self.finished = {"reason": "build-finished", "success": True}
        self.metadata = {
            "target_directory": str(self.target),
            "packages": [{"id": self.record["package_id"], "name": "kareero",
                          "manifest_path": str(self.manifest), "targets": [self.record["target"]]}],
            "workspace_members": [self.record["package_id"]],
        }

    def select(self, records):
        return select_artifact(
            self.metadata, [json.dumps(record) for record in records], self.manifest, self.target
        )

    def test_arm64_selection_is_separate_from_the_ordinary_x86_case(self):
        from select_artifact import select_arm64_artifact

        record = {**self.record, "features": [], "fresh": False}
        records = [json.dumps(item) for item in (record, self.finished)]
        with self.assertRaises(ValueError):
            select_arm64_artifact(self.metadata, records, self.manifest, self.target)
        self.elf[18:20] = (183).to_bytes(2, "little")
        self.artifact.write_bytes(self.elf)
        self.assertEqual(select_arm64_artifact(self.metadata, records, self.manifest, self.target)[0], self.artifact)
        with self.assertRaises(ValueError):
            self.select([record, self.finished])
        for bad in ({**record, "fresh": True}, {**record, "features": ["cv-inspection-workspace"]},
                    {**record, "profile": {"test": True, "debuginfo": 2}}):
            with self.assertRaises(ValueError):
                select_arm64_artifact(self.metadata, [json.dumps(item) for item in (bad, self.finished)],
                                      self.manifest, self.target)

    def test_exact_one_native_library_test(self):
        path, digest = self.select([self.record, self.finished])
        self.assertEqual(path, self.artifact)
        self.assertRegex(digest, r"^[0-9a-f]{64}$")

    def test_current_v9_profile_is_required_without_changing_the_default_selector(self):
        from select_artifact import select_confirmed_artifact, select_v9_artifact

        profile = {"test": True, "opt_level": "2", "debug_assertions": True}
        def v9(record):
            records = [json.dumps(item) for item in (record, self.finished)]
            return select_v9_artifact(self.metadata, records, self.manifest, self.target)

        record = {**self.record, "profile": profile}
        self.assertEqual(v9(record)[0], self.artifact)
        self.assertEqual(self.select([self.record, self.finished])[0], self.artifact)
        for changes in ({"opt_level": "0"}, {"opt_level": "1"}, {"opt_level": 2}, {"test": False},
                        {"test": 1}, {"debug_assertions": False}, {"debug_assertions": 1}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                v9({**record, "profile": {**profile, **changes}})
        for fields in ({"test": True}, {"test": True, "opt_level": "2"}, {"test": True, "debug_assertions": True}):
            with self.subTest(fields=fields), self.assertRaises(ValueError):
                v9({**record, "profile": fields})
        with self.assertRaises(ValueError):
            select_confirmed_artifact(self.metadata, [json.dumps(row) for row in (record, self.finished)],
                                      self.manifest, self.target)
        with self.assertRaises(ValueError):
            v9({**record, "executable": str(self.artifact.parent / "historical-writer")})

    def test_only_v9_current_build_supplies_exact_invocation_scoped_profile(self):
        import shlex

        wrapper = Path(__file__).with_name("qualify.sh").read_text()
        current, archived = wrapper.split("# Only an archived test build", 1)
        lines = current.replace("\\\n", " ").splitlines()
        build, = (shlex.split(line) for line in lines
                  if line.startswith("cargo test "))
        selector, = (shlex.split(line) for line in lines
                     if '"$verifier/select_artifact.py"' in line)
        self.assertEqual(build, [
            "cargo", "test", "--manifest-path", "$root/src-tauri/Cargo.toml",
            "--locked", "--package", "kareero", "--lib", "--no-run",
            "--config", "profile.test.package.kareero.opt-level=2",
            "--config", "profile.test.package.kareero.debug-assertions=true",
            "--config", "profile.test.package.kareero.overflow-checks=true",
            "--message-format=json", ">$logs/cargo.jsonl", "2>$logs/cargo.log",
        ])
        self.assertEqual(selector[-3:], ["$CARGO_TARGET_DIR", "--v9-current", ">$logs/selected"])
        self.assertEqual(current.count('--config '), 3)
        self.assertEqual(wrapper.count("--v9-current"), 1)
        self.assertNotIn("profile.test.package.kareero", archived)
        self.assertNotIn("--v9-current", Path(__file__).with_name("qualify_bound.sh").read_text())

    def test_confirmed_passage_profile_is_selected_explicitly_and_exclusively(self):
        from contextlib import redirect_stdout
        from io import StringIO
        import sys
        from unittest.mock import patch
        from select_artifact import main

        root = self.target.parent
        source, messages = root / "metadata.json", root / "build.jsonl"
        source.write_text(json.dumps(self.metadata))
        prefix = ["select_artifact.py", str(source), str(messages), str(self.manifest), str(self.target)]
        flags = ["--confirmed-passages"]
        profile = {"test": True, "opt_level": "1", "debug_assertions": True}

        def choose(item, arguments):
            messages.write_text(json.dumps(item) + "\n" + json.dumps(self.finished) + "\n")
            with patch.object(sys, "argv", prefix + arguments), redirect_stdout(StringIO()) as output:
                status = main()
                if status:
                    self.assertEqual(output.getvalue(), "")
                else:
                    self.assertEqual(output.getvalue().splitlines()[0], str(self.artifact))
                return status

        good = {**self.record, "profile": profile}
        v9 = {**good, "profile": {**profile, "opt_level": "2"}}
        v9_flags = ["--v9-current"]
        self.assertEqual(choose(good, flags), 0)
        self.assertEqual(choose(v9, v9_flags), 0)
        self.assertEqual(choose(v9, flags), 1)
        self.assertEqual(choose(good, v9_flags), 1)
        self.assertEqual(choose(self.record, []), 0)
        for arguments in (flags + v9_flags, v9_flags + flags, flags * 2, v9_flags * 2, ["--confirmed"]):
            self.assertEqual(choose(good, arguments), 1)
            self.assertEqual(choose(v9, arguments), 1)
        for wrong in (self.record, {**good, "profile": {"test": True, "opt_level": "1"}},
                      {**good, "profile": {"test": True, "debug_assertions": True}},
                      {**good, "executable": str(self.artifact.with_name("another-test"))},
                      *({**good, "profile": {**profile, **changes}} for changes in
                        ({"opt_level": 1}, {"opt_level": "0"}, {"debug_assertions": 1},
                         {"debug_assertions": False}, {"test": False}))):
            with self.subTest(wrong=wrong):
                self.assertEqual(choose(wrong, flags), 1)

    def test_confirmed_passages_require_all_three_options_in_the_actual_build(self):
        import shlex
        wrapper = Path(__file__).with_name("qualify_bound.sh").read_text()
        lines = wrapper.replace("\\\n", " ").splitlines()
        build, = (shlex.split(line) for line in lines if line.startswith("cargo test "))
        selector, = (shlex.split(line) for line in lines if '"$verifier/select_artifact.py"' in line)
        self.assertEqual(build, [
            "cargo", "test", "--manifest-path", "$root/src-tauri/Cargo.toml",
            "--locked", "--package", "kareero", "--lib", "--no-run",
            "--config", "profile.test.package.kareero.opt-level=1",
            "--config", "profile.test.package.kareero.debug-assertions=true",
            "--config", "profile.test.package.kareero.overflow-checks=true",
            "--message-format=json", ">$logs/cargo.jsonl", "2>$logs/cargo.log",
        ])
        self.assertEqual(selector[-3:], ["$CARGO_TARGET_DIR", "--confirmed-passages", ">$logs/selected"])
        self.assertEqual(wrapper.count("--confirmed-passages"), 1)
        self.assertNotIn("--confirmed-passages", Path(__file__).with_name("qualify.sh").read_text())

    def test_missing_duplicate_unexpected_and_incomplete_build_refuse(self):
        bad_target = {**self.record, "target": {**self.record["target"], "name": "kareero"}}
        for records in (
            [self.finished],
            [self.record, self.record, self.finished],
            [self.record, bad_target, self.finished],
            [self.record],
            [self.record, {**self.finished, "success": False}],
            [self.record, self.finished, self.finished],
        ):
            with self.subTest(records=records), self.assertRaises(ValueError):
                self.select(records)

    def test_wrong_image_and_symlink_refuse(self):
        self.artifact.write_bytes(b"not an ELF executable")
        with self.assertRaises(ValueError):
            self.select([self.record, self.finished])
        self.artifact.unlink()
        other = self.root / "other"
        other.write_bytes(self.elf)
        other.chmod(0o700)
        self.artifact.symlink_to(other)
        with self.assertRaises(ValueError):
            self.select([self.record, self.finished])

class ObservationReceiptTests(unittest.TestCase):
    def test_exact_counts_and_no_untrusted_fields(self):
        from receipt import observed

        expected = {
            "schema": "linux-saved-cv-v1", "outcome": "PASS", "case": "COMPLETE", "refusal": "NONE",
            "parents": 8, "actors": 107, "successfulWorkspaces": 2, "controlledClaims": 6,
            "ordinaryClaims": 2, "interruptionWorkspaces": 12, "coldReads": 51,
            "executableSha256": "0" * 64,
        }
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "observation"
            path.write_text(json.dumps(expected))
            self.assertEqual(observed(path, "0" * 64), expected)
            for change in (
                {"parents": 7}, {"actors": 106}, {"coldReads": 50}, {"controlledClaims": 7},
                {"ordinaryClaims": 0}, {"interruptionWorkspaces": 11}, {"case": "SETUP"},
                {"executableSha256": "1" * 64}, {"private": "unexpected"},
            ):
                path.write_text(json.dumps({**expected, **change}))
                with self.subTest(change=change), self.assertRaises(ValueError):
                    observed(path, "0" * 64)


if __name__ == "__main__":
    unittest.main()
