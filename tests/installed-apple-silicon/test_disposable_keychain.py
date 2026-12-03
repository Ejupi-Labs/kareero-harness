"""Exercise Keychain custody and restoration without a live Keychain."""

from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import disposable_keychain as fixture


class SecurityFixture:
    def __init__(self):
        self.default = str(Path(tempfile.gettempdir()) / "original.keychain-db")
        self.search = [self.default, str(Path(tempfile.gettempdir()) / "other.keychain-db")]
        self.fail_list_restore = False
        self.calls = []

    def __call__(self, *args):
        self.calls.append(args[0])
        if args[:3] == ("default-keychain", "-d", "user"):
            if len(args) == 3:
                return shlex.quote(self.default)
            self.default = str(args[4])
            return ""
        if args[:3] == ("list-keychains", "-d", "user"):
            if len(args) == 3:
                return "\n".join(map(shlex.quote, self.search))
            if self.fail_list_restore and len(args) > 5:
                raise RuntimeError("unavailable")
            self.search = list(map(str, args[4:]))
            return ""
        if args[0] == "create-keychain":
            Path(args[-1]).touch(exist_ok=False)
            return ""
        if args[0] == "unlock-keychain":
            return ""
        if args[0] == "delete-keychain":
            Path(args[1]).unlink()
            return ""
        raise AssertionError("Unexpected operation")


class DisposableKeychainTests(unittest.TestCase):
    def test_timeout_does_not_expose_command_arguments(self):
        with patch.object(fixture.subprocess, "run", side_effect=subprocess.TimeoutExpired(["secret"], 30)):
            with self.assertRaisesRegex(RuntimeError, "Keychain operation unavailable") as error:
                fixture.security("create-keychain", "-p", "secret")
            self.assertNotIn("secret", str(error.exception))
            self.assertIsNone(error.exception.__cause__)

    def test_isolates_then_restores_and_removes_owned_keychain(self):
        fake = SecurityFixture()
        with tempfile.TemporaryDirectory() as directory, patch.object(fixture, "security", fake):
            stage = Path(directory) / "stage"
            stage.mkdir()
            original = (fake.default, fake.search[:])
            with fixture.disposable_keychain(stage) as target:
                self.assertEqual((fake.default, fake.search), (str(target), [str(target)]))
                self.assertTrue(target.is_file())
            self.assertEqual((fake.default, fake.search), original)
            self.assertFalse(target.exists())

    def test_restores_after_exercise_failure(self):
        fake = SecurityFixture()
        with tempfile.TemporaryDirectory() as directory, patch.object(fixture, "security", fake):
            stage = Path(directory) / "stage"
            stage.mkdir()
            original = (fake.default, fake.search[:])
            with self.assertRaisesRegex(ValueError, "exercise"):
                with fixture.disposable_keychain(stage) as target:
                    raise ValueError("exercise")
            self.assertEqual((fake.default, fake.search), original)
            self.assertFalse(target.exists())

    def test_restoration_failure_attempts_default_and_withholds_cleanup(self):
        fake = SecurityFixture()
        with tempfile.TemporaryDirectory() as directory, patch.object(fixture, "security", fake):
            stage = Path(directory) / "stage"
            stage.mkdir()
            original_default = fake.default
            with self.assertRaisesRegex(RuntimeError, "restoration unavailable"):
                with fixture.disposable_keychain(stage) as target:
                    fake.fail_list_restore = True
            self.assertEqual(fake.default, original_default)
            shutil.rmtree(stage)
            self.assertTrue(target.exists())

    def test_ambiguous_prior_state_prevents_mutation(self):
        fake = SecurityFixture()
        fake.search = [fake.default, fake.default]
        with tempfile.TemporaryDirectory() as directory, patch.object(fixture, "security", fake):
            stage = Path(directory) / "stage"
            stage.mkdir()
            with self.assertRaisesRegex(RuntimeError, "state unavailable"):
                with fixture.disposable_keychain(stage):
                    self.fail("unexpected entry")
            self.assertNotIn("create-keychain", fake.calls)


if __name__ == "__main__":
    unittest.main()
