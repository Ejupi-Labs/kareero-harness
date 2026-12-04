from contextlib import closing, redirect_stderr, redirect_stdout
from importlib.util import module_from_spec, spec_from_file_location
import io
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


@unittest.skipUnless(os.name == "posix", "The installed verifier uses a POSIX terminal")
class InstalledCredentialEvidence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        path = Path(__file__).with_name("installed_connection_secret.py")
        spec = spec_from_file_location("installed_connection_secret", path)
        cls.verifier = module_from_spec(spec)
        spec.loader.exec_module(cls.verifier)

    def invoke(self, *, refuse_metadata=False, reader_timeout=False, refuse_disconnect=False, wrong_value=False):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            store = base / "provider-connections.sqlite3"
            keychain = base / "synthetic.keychain-db"
            keychain.touch()
            helper = base / "Contents/MacOS/kareero-connection-secret"
            helper.parent.mkdir(parents=True)
            helper.touch(mode=0o700)
            calls = []
            secret = None
            disconnected = False
            receipt = {"id": "synthetic-id", "generation": "synthetic-generation"}

            def entered(_args, value, _evidence):
                nonlocal secret
                secret = value
                with closing(sqlite3.connect(store)) as db:
                    db.execute("CREATE TABLE provider_connections (id, generation, config, active)")
                    db.execute("INSERT INTO provider_connections VALUES (?, ?, ?, 1)",
                               (*receipt.values(), json.dumps({"route": {"credential_ref": "synthetic-reference"}})))
                    db.commit()
                return {"outcome": "configured", "connection": receipt}

            def native(args):
                nonlocal disconnected
                operation = args[1]
                if operation == "--verify":
                    return subprocess.CompletedProcess(args, 0, b"", b"")
                if operation == "default-keychain":
                    self.assertEqual(args[2:], ["-d", "user"])
                    return subprocess.CompletedProcess(args, 0, f'"{keychain}"\n'.encode(), b"")
                if operation == "find-generic-password":
                    self.assertEqual(args[-1], keychain)
                    value_read = "-w" in args
                    calls.append("value" if value_read else "metadata")
                    if value_read and reader_timeout:
                        raise subprocess.TimeoutExpired(args, 15, output=secret, stderr=b"private-command-data")
                    if disconnected or refuse_metadata:
                        return subprocess.CompletedProcess(args, 44, b"", b"private-command-data")
                    value = b"private-item-data" if wrong_value or not value_read else secret
                    return subprocess.CompletedProcess(args, 0, value, b"")
                if operation == "disconnect":
                    calls.append("disconnect")
                    if refuse_disconnect:
                        return subprocess.CompletedProcess(args, 1, b"", b"private-command-data")
                    with closing(sqlite3.connect(store)) as db:
                        db.execute("UPDATE provider_connections SET active = 0")
                        db.commit()
                    disconnected = True
                    return subprocess.CompletedProcess(args, 0, b'{"outcome":"disconnected"}', b"")
                if operation == "status":
                    return subprocess.CompletedProcess(args, 0, b'{"state":"none"}', b"")
                self.fail(f"Unexpected operation {operation}")

            output, errors = io.StringIO(), io.StringIO()
            args = ["--app", str(base), "--keychain", str(keychain), "--store", str(store)]
            with (patch.object(self.verifier.sys, "platform", "darwin"),
                  patch.object(self.verifier.os, "getuid", return_value=12345),
                  patch.object(self.verifier.os, "geteuid", return_value=12345),
                  patch.object(self.verifier, "hidden_entry", side_effect=entered),
                  patch.object(self.verifier, "run", side_effect=native),
                  redirect_stdout(output), redirect_stderr(errors)):
                code = self.verifier.main(args)
            self.assertEqual(errors.getvalue(), "")
            self.assertEqual(len(output.getvalue().splitlines()), 1)
            for value in (str(base), secret.decode(), "synthetic-id", "private-command-data", "private-item-data"):
                self.assertNotIn(value, output.getvalue())
            return code, json.loads(output.getvalue()), calls

    def test_metadata_refusal_does_not_read_the_value(self):
        code, result, calls = self.invoke(refuse_metadata=True)
        self.assertEqual((code, result, calls), (1, {
            "schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
            "phase": "VAULT_METADATA", "reason": "REFUSED", "disconnect": "PASS",
        }, ["metadata", "disconnect", "metadata"]))

    def test_reader_timeout_survives_later_disconnect_refusal(self):
        code, result, calls = self.invoke(reader_timeout=True, refuse_disconnect=True)
        self.assertEqual((code, result, calls), (1, {
            "schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
            "phase": "VAULT_VALUE", "reason": "TIMEOUT", "disconnect": "INCOMPLETE",
        }, ["metadata", "value", "disconnect"]))

    def test_success_keeps_the_existing_receipt_and_requires_exact_value_and_absence(self):
        code, result, calls = self.invoke()
        self.assertEqual((code, result, calls), (0, {
            "system": "darwin", "installedHelper": True, "hiddenInput": True,
            "vaultRoundTrip": True, "removed": True, "catalogSecretAbsent": True,
        }, ["metadata", "value", "disconnect", "metadata"]))

    def test_metadata_success_does_not_qualify_the_wrong_value(self):
        code, result, calls = self.invoke(wrong_value=True)
        self.assertEqual((code, result, calls), (1, {
            "schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
            "phase": "VAULT_VALUE", "reason": "MISMATCH", "disconnect": "PASS",
        }, ["metadata", "value", "disconnect", "metadata"]))

    def test_the_real_terminal_refuses_an_echoed_synthetic_value(self):
        script = """
import sys
import termios
fd = sys.stdin.fileno()
state = termios.tcgetattr(fd)
state[3] &= ~termios.ECHO
termios.tcsetattr(fd, termios.TCSANOW, state)
print('OpenAI API key (input hidden): ', end='', flush=True)
print(sys.stdin.readline(), end='', flush=True)
"""
        evidence = self.verifier.Evidence()
        with self.assertRaises(self.verifier.CheckFailure) as failure:
            self.verifier.hidden_entry([sys.executable, "-B", "-c", script], b"synthetic-echo-control", evidence)
        self.assertEqual(evidence.refusal(failure.exception), {
            "schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE",
            "phase": "CONFIGURE", "reason": "ECHO_DETECTED", "disconnect": "NOT_ATTEMPTED",
        })


if __name__ == "__main__":
    unittest.main()
