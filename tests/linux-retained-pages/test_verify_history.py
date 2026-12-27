"""Closed qualification controls without running Cargo or starting a network."""

import json
from pathlib import Path
from types import SimpleNamespace
import tempfile
import unittest
from unittest.mock import patch

import verify_history as worker


class ExactLibtest(unittest.TestCase):
    def setUp(self):
        self.names = worker.TEST_NAMES
        self.listing = b"".join(name.encode() + b": test\n" for name in self.names)

    def test_selects_all_and_only_the_seven_registered_names(self):
        self.assertEqual(len(self.names), 7)
        self.assertEqual(len(set(self.names)), 7)
        worker.check_inventory(self.listing, b"")
        for listing, ignored in (
            (self.listing.split(b"\n", 1)[1], b""),
            (self.listing + self.listing.splitlines(keepends=True)[0], b""),
            (self.listing + b"unrelated::control: test\n", b""),
            (self.listing.replace(b": test", b": benchmark", 1), b""),
            (self.listing, self.listing.splitlines(keepends=True)[0]),
            (self.listing, b"unexpected data\n"),
        ):
            with self.subTest(listing=listing, ignored=ignored), self.assertRaises(worker.Refusal):
                worker.check_inventory(listing, ignored)

    def test_requires_the_exact_success_instead_of_exit_or_summary_alone(self):
        name = self.names[0]
        accepted = (
            f"\nrunning 1 test\ntest {name} ... ok\n\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 100 filtered out; finished in 0.01s\n\n"
        ).encode()
        worker.check_test(accepted, name)
        for output in (
            accepted.replace(b"1 passed", b"0 passed"),
            accepted.replace(b"0 ignored", b"1 ignored"),
            accepted.replace(b" ... ok", b" ... ignored"),
            accepted.replace(name.encode(), self.names[1].encode()),
            accepted + accepted,
            accepted + b"private output\n",
            accepted.split(b"\n", 2)[2],
        ):
            with self.subTest(output=output), self.assertRaises(worker.Refusal):
                worker.check_test(output, name)


class ClosedBuildEvidence(unittest.TestCase):
    def test_diagnostics_never_preserve_raw_messages_or_unbound_paths(self):
        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary).resolve() / "source"
            fixture = "src/history_scenarios.rs"
            def message(file, code="E0308", line=83):
                return {
                    "reason": "compiler-message",
                    "message": {"level": "error", "message": "private text", "code": {"code": code},
                                "spans": [{"file_name": file, "line_start": line, "is_primary": True}]},
                }

            documents = [message("/unrelated/history_scenarios.rs"), message(fixture, "private"),
                         message(fixture, line=True), message(fixture)]
            output = b"".join(json.dumps(row).encode() + b"\n" for row in documents)
            self.assertEqual(worker.build_diagnostic(output, source),
                             {"code": "E0308", "file": "history_scenarios.rs", "line": 83})
            self.assertIsNone(worker.build_diagnostic(output.splitlines()[0], source))

    def test_cargo_command_is_locked_offline_and_uses_the_target_outside_the_derivative(self):
        command = worker.build_command(Path("/pin/bin/cargo"), Path("/scratch/source"), Path("/scratch/target"))
        self.assertEqual(command, [
            "/pin/bin/cargo", "test", "--lib", "--locked", "--offline", "--no-run", "--message-format=json",
            "--manifest-path", "/scratch/source/src-tauri/crates/panta-source/Cargo.toml",
            "--target-dir", "/scratch/target",
        ])

    def test_pass_evidence_requires_full_count_and_a_retired_root(self):
        evidence = {"revision": "a" * 40, "tree": "b" * 40, "inputSha256": "c" * 64, "derivativeSha256": "d" * 64}
        for completed, clean, expected in ((7, True, "PASS"), (6, True, "INCOMPLETE"), (7, False, "INCOMPLETE")):
            output = worker.closed_result("verify", "complete", completed, clean, evidence)
            self.assertEqual(output["outcome"], expected)
            self.assertEqual(output["source"], evidence)
            self.assertEqual(output["cleanup"], clean)
            self.assertNotIn("/scratch", json.dumps(output))


class PreparedRootControl(unittest.TestCase):
    def test_retained_output_qualifies_for_cleanup_but_never_for_execution(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary).resolve()
            source, root = directory / "checkout", directory / "owned"
            source.mkdir()
            root.mkdir(mode=0o700)
            derivative = root / "source"
            derivative.mkdir(mode=0o700)
            evidence = {"revision": "a" * 40, "tree": "b" * 40,
                        "inputSha256": "c" * 64, "derivativeSha256": "d" * 64}
            receipt = root / "prepared.json"
            receipt.write_bytes(worker._receipt_bytes({
                "root": list(worker._directory(root)), "derivative": list(worker._directory(derivative)),
                "objects": worker._derivative_objects(derivative), "source": evidence,
            }))
            receipt.chmod(0o600)
            (root / "target").mkdir()
            (source / "keep").touch()
            options = SimpleNamespace(source=source, root=root, revision=evidence["revision"], tree=evidence["tree"])
            with patch.object(worker, "_isolated"), patch.object(worker, "_run") as process:
                result = worker.verify(options)
            process.assert_not_called()
            self.assertEqual((result["outcome"], result["reason"], result["completed"], result["cleanup"]),
                             ("INCOMPLETE", "retained-output", 0, True))
            self.assertFalse(root.exists())
            self.assertTrue((source / "keep").is_file())


if __name__ == "__main__":
    unittest.main()
