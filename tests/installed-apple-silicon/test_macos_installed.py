"""Verify that Quit receives the identity of the window observed after launch."""

import unittest
import json
import os
import hashlib
import tempfile
import subprocess
import sys
from contextlib import contextmanager
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch

import macos_installed as installed
import disposable_keychain as fixture
from test_disposable_keychain import SecurityFixture


class SecureEntryTests(unittest.TestCase):
    def test_setup_failure_with_changed_keychain_withholds_rollback(self):
        fake = SecurityFixture()
        def security(*args):
            if args[0] == "unlock-keychain":
                target = Path(args[-1])
                replacement = target.with_name("replacement")
                replacement.touch()
                replacement.replace(target)
                raise RuntimeError("private-detail")
            return fake(*args)
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()
            calls = []
            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(
                    fixture, "security", side_effect=security), patch.object(installed.subprocess, "run") as child:
                with self.assertRaises(installed.SecureEntryError) as error:
                    installed.verify_secure_entry(app, stage, verifier)
                self.assertEqual(error.exception.functional, {"phase": "KEYCHAIN_SETUP", "result": "UNAVAILABLE"})
                self.assertEqual(error.exception.cleanup, "IDENTITY_UNVERIFIED")
                with self.assertRaises(installed.SecureEntryError):
                    installed.recover_after_secure_entry(error.exception, lambda: calls.append("rollback"))
                self.assertEqual(error.exception.rollback, "NOT_ATTEMPTED")
                self.assertEqual(calls, [])
                child.assert_not_called()

    def test_workflow_selects_the_reviewed_verifier_not_candidate_copy(self):
        root = Path(__file__).resolve().parents[2]
        verifier = root / "tests/desktop-distribution/installed_connection_secret.py"
        digest = hashlib.sha256(verifier.read_bytes()).hexdigest()
        workflow = (root / ".github/workflows/macos-installed-integrated.yml").read_text()
        self.assertEqual(digest, "7f874fb1cc37220a9132d855a5b4cf77c8f019b0d871739a20a9d91027c38b75")
        self.assertIn(digest, workflow)
        self.assertIn('Path("tests/desktop-distribution/installed_connection_secret.py").resolve(strict=True)', workflow)
        self.assertNotIn('root / "later-source/tests/desktop-distribution/installed_connection_secret.py"', workflow)

    @unittest.skipUnless(os.name == "posix", "The reviewed verifier requires a POSIX terminal")
    def test_selected_verifier_real_entry_point_projects_a_closed_refusal(self):
        verifier = Path(__file__).resolve().parents[1] / "desktop-distribution/installed_connection_secret.py"
        with tempfile.TemporaryDirectory() as directory:
            run = subprocess.run([sys.executable, verifier, "--store", str(Path(directory) / "absent.db"),
                                  "--app", str(Path(directory) / "absent.app")], capture_output=True, timeout=15)
        self.assertEqual(run.returncode, 1)
        self.assertEqual(run.stderr, b"")
        diagnostic = installed.parse_diagnostic(run.stdout)
        self.assertEqual(diagnostic["phase"], "PREFLIGHT")
        self.assertIn(diagnostic["result"], {"UNAVAILABLE", "REFUSED", "UNEXPECTED"})
        self.assertEqual(diagnostic["disconnect"], "NOT_ATTEMPTED")

    def test_rollback_continues_only_after_positive_security_restoration(self):
        for cleanup in ("RESTORED_AND_REMOVED", "IDENTITY_UNVERIFIED", "DELETE_UNAVAILABLE"):
            calls = []
            error = installed.SecureEntryError({"phase": "VAULT_VALUE", "result": "TIMEOUT"}, cleanup)
            with self.assertRaises(installed.SecureEntryError) as caught:
                installed.recover_after_secure_entry(error, lambda: calls.append("rollback"))
            self.assertIs(caught.exception, error)
            self.assertEqual(error.rollback, "PASS")
            self.assertEqual(calls, ["rollback"])
        for cleanup in ("RESTORE_UNAVAILABLE", "SETUP_UNAVAILABLE", "CLEANUP_UNAVAILABLE"):
            calls = []
            error = installed.SecureEntryError({"phase": "KEYCHAIN_SETUP", "result": "UNAVAILABLE"}, cleanup)
            with self.assertRaises(installed.SecureEntryError):
                installed.recover_after_secure_entry(error, lambda: calls.append("rollback"))
            self.assertEqual(error.rollback, "NOT_ATTEMPTED")
            self.assertEqual(calls, [])

    def test_rollback_failure_retains_first_functional_failure(self):
        error = installed.SecureEntryError({"phase": "VAULT_VALUE", "result": "TIMEOUT"}, "IDENTITY_UNVERIFIED")
        def fail():
            raise RuntimeError("private-detail")
        with self.assertRaises(installed.SecureEntryError) as caught:
            installed.recover_after_secure_entry(error, fail)
        self.assertIs(caught.exception, error)
        self.assertEqual(error.rollback, "INCOMPLETE")
        self.assertNotIn("private-detail", str(error))

    def test_only_closed_diagnostic_receipts_are_projected(self):
        receipt = {"schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
                   "phase": "VAULT_VALUE", "reason": "MISMATCH", "disconnect": "PASS"}
        expected = {"phase": "VAULT_VALUE", "result": "MISMATCH", "disconnect": "PASS"}
        self.assertEqual(installed.parse_diagnostic(json.dumps(receipt).encode()), expected)
        phases = ("PREFLIGHT", "BUNDLE_SIGNATURE", "KEYCHAIN_DEFAULT", "PTY_START", "PROMPT", "CONFIGURE",
                  "CATALOG", "VAULT_METADATA", "VAULT_VALUE", "DISCONNECT", "VAULT_ABSENCE", "CATALOG_CLEAN", "ACTION_STATUS")
        for phase in phases:
            observed = installed.parse_diagnostic(json.dumps({**receipt, "phase": phase}).encode())
            self.assertEqual(observed, {**expected, "phase": phase})
        for value in (b'{"private":"secret"}', b'{}', b'x' * 4097,
                      json.dumps({**receipt, "phase": "private"}).encode(),
                      json.dumps({**receipt, "secret": "private"}).encode(),
                      json.dumps({**receipt, "phase": []}).encode(),
                      b'{"schema":"installed-connection-secret-v1","schema":"installed-connection-secret-v1"}',
                      json.dumps({**receipt, "reason": "private"}).encode(),
                      json.dumps({**receipt, "disconnect": "private"}).encode()):
            self.assertEqual(installed.parse_diagnostic(value),
                             {"phase": "VERIFIER_RECEIPT", "result": "INVALID"})

    def test_functional_failure_survives_independent_keychain_cleanup_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                try:
                    yield stage / "owned.keychain-db"
                finally:
                    raise installed.KeychainCleanupError("IDENTITY_UNVERIFIED", "private detail")

            diagnostic = {"schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
                          "phase": "VAULT_VALUE", "reason": "MISMATCH", "disconnect": "PASS"}
            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(
                    installed, "disposable_keychain", isolated), patch.object(installed.subprocess, "run", return_value=
                    CompletedProcess([], 1, json.dumps(diagnostic).encode(), b"private-output")):
                with self.assertRaises(installed.SecureEntryError) as error:
                    installed.verify_secure_entry(app, stage, verifier)
            self.assertEqual(error.exception.functional, {"phase": "VAULT_VALUE", "result": "MISMATCH", "disconnect": "PASS"})
            self.assertEqual(error.exception.cleanup, "IDENTITY_UNVERIFIED")
            self.assertNotIn("private", str(error.exception))

    def test_only_exit_one_can_report_a_verifier_diagnostic(self):
        diagnostic = {"schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
                      "phase": "VAULT_VALUE", "reason": "MISMATCH", "disconnect": "PASS"}
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                yield stage / "owned.keychain-db"

            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(
                    installed, "disposable_keychain", isolated), patch.object(installed.subprocess, "run", return_value=
                    CompletedProcess([], 99, json.dumps(diagnostic).encode(), b"private-output")):
                with self.assertRaises(installed.SecureEntryError) as error:
                    installed.verify_secure_entry(app, stage, verifier)
            self.assertEqual(error.exception.functional, {"phase": "VERIFIER", "result": "UNAVAILABLE"})
            self.assertEqual(error.exception.cleanup, "RESTORED_AND_REMOVED")

    def test_functional_success_does_not_hide_cleanup_failure(self):
        receipt = {"system": "darwin", "installedHelper": True, "hiddenInput": True,
                   "vaultRoundTrip": True, "removed": True, "catalogSecretAbsent": True}
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                try:
                    yield stage / "owned.keychain-db"
                finally:
                    raise installed.KeychainCleanupError("RESTORE_UNAVAILABLE", "private detail")

            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(
                    installed, "disposable_keychain", isolated), patch.object(installed.subprocess, "run", return_value=
                    CompletedProcess([], 0, json.dumps(receipt).encode(), b"private-output")):
                with self.assertRaises(installed.SecureEntryError) as error:
                    installed.verify_secure_entry(app, stage, verifier)
            self.assertEqual(error.exception.functional, {"phase": "VERIFIER", "result": "PASS"})
            self.assertEqual(error.exception.cleanup, "RESTORE_UNAVAILABLE")

    def test_receipt_requires_the_installed_app_and_all_qualified_facts(self):
        receipt = {"system": "darwin", "installedHelper": True, "hiddenInput": True,
                   "vaultRoundTrip": True, "removed": True, "catalogSecretAbsent": True}
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier, keychain = stage / "Kareero.app", stage / "verify.py", stage / "owned.keychain-db"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                self.assertEqual(_stage, stage)
                yield keychain

            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(installed, "disposable_keychain", isolated), patch.object(
                    installed.subprocess, "run", return_value=CompletedProcess([], 0, json.dumps(receipt).encode())) as run:
                self.assertEqual(installed.verify_secure_entry(app, stage, verifier), receipt)
                args = run.call_args.args[0]
                self.assertEqual(args[2:], ["--app", app, "--keychain", keychain, "--store",
                                           stage / "secure-profile/provider-connections.sqlite3"])

    def test_missing_receipt_fact_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                yield stage / "owned.keychain-db"

            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(installed, "disposable_keychain", isolated), patch.object(
                    installed.subprocess, "run", return_value=CompletedProcess([], 0, b'{}')):
                with self.assertRaises(installed.SecureEntryError) as error:
                    installed.verify_secure_entry(app, stage, verifier)
                self.assertEqual(error.exception.functional, {"phase": "VERIFIER_RECEIPT", "result": "INVALID"})

    def test_wrong_helper_architecture_does_not_open_keychain(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()
            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"x86_64\n")), patch.object(
                    installed, "disposable_keychain") as isolated:
                with self.assertRaisesRegex(RuntimeError, "not native Apple Silicon"):
                    installed.verify_secure_entry(app, stage, verifier)
                isolated.assert_not_called()

    def test_verifier_timeout_does_not_expose_arguments(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            app, verifier = stage / "Kareero.app", stage / "verify.py"
            helper = app / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch()
            verifier.touch()

            @contextmanager
            def isolated(_stage):
                yield stage / "owned.keychain-db"

            with patch.object(installed, "cmd", return_value=CompletedProcess([], 0, b"arm64\n")), patch.object(
                    installed, "disposable_keychain", isolated), patch.object(
                    installed.subprocess, "run", side_effect=subprocess.TimeoutExpired(["private-path"], 120)):
                with self.assertRaisesRegex(RuntimeError, "verification unavailable") as error:
                    installed.verify_secure_entry(app, stage, verifier)
                self.assertNotIn("private-path", str(error.exception))
                self.assertIsNone(error.exception.__cause__)


class InstalledWindowTests(unittest.TestCase):
    def setUp(self):
        self.current = (101, 12345)
        self.quit_requests = []
        self.terminated = []

        def command(*args, **kwargs):
            if args[:2] == ("probe", "quit"):
                self.quit_requests.append(args[3:])
                if args[3:] != tuple(map(str, self.current)):
                    raise RuntimeError("Observed window process was replaced")
                self.terminated.append(self.current)
            return CompletedProcess(args, 1 if args[0] == "ps" else 0)

        self.enterContext(patch.object(installed, "cmd", side_effect=command))
        self.wait = self.enterContext(patch.object(installed, "wait_for", return_value=b"101 12345"))

    def test_quits_the_original_window_process(self):
        result = installed.open_and_close("probe", "Kareero.app")
        self.assertTrue(result["normalQuitAndOriginalProcessAbsent"])
        self.assertEqual(self.terminated, [(101, 12345)])

    def test_does_not_quit_a_different_process_or_reused_pid(self):
        for replacement in [(202, 98765), (101, 98765)]:
            with self.subTest(replacement=replacement):
                self.current = replacement
                self.quit_requests.clear()
                with self.assertRaisesRegex(RuntimeError, "was replaced"):
                    installed.open_and_close("probe", "Kareero.app")
                self.assertEqual(self.quit_requests, [("101", "12345")])
                self.assertEqual(self.terminated, [])

    def test_incomplete_or_invalid_observation_never_reaches_quit(self):
        for observation in [b"101", b"101 0", b"101 x", b"101 12345 6789"]:
            with self.subTest(observation=observation):
                self.wait.return_value = observation
                with self.assertRaisesRegex(RuntimeError, "Invalid window process identity"):
                    installed.open_and_close("probe", "Kareero.app")
                self.assertEqual(self.quit_requests, [])
