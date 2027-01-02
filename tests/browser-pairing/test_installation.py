"""Run with KAREERO_TEST_LISTING_HOST pointing at the built Linux host."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock
import uuid

TOOL = Path(__file__).resolve().parents[2] / "tools" / "pair_listing_browser.py"
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
OTHER = "chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/"
HOST = "com.ejupilabs.kareero.listing"
PAYLOAD = {
    "schemaVersion": 1,
    "source": {
        "kind": "odoo-recruitment",
        "origin": "http://127.0.0.1:18669",
        "listingId": "1",
        "originalUrl": "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1",
    },
    "title": "Kareero Fixture — Synthetic Research Associate",
    "employer": None,
    "excerpt": "Synthetic vacancy for the local Kareero recruitment fixture.",
    "observedAt": "2026-11-30T12:00:00Z",
}
DIGEST = hashlib.sha256(
    json.dumps(
        PAYLOAD, sort_keys=True, ensure_ascii=False, separators=(",", ":")
    ).encode()
).hexdigest()


def renumber_recorded_files(path):
    """Change only the device numbers, as a restart can on btrfs."""
    record = json.loads(path.read_bytes())
    for identity in record["files"].values():
        identity[0] += 1
    path.write_bytes(json.dumps(record).encode())


class PairingTests(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = {
            "HOME": str(self.home),
            "PATH": os.defpath,
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        self.host = Path(os.environ["KAREERO_TEST_LISTING_HOST"]).resolve(strict=True)
        self.app = self.home / ".local/share/com.ejupilabs.kareero"
        self.manifest = (
            self.home / ".config/google-chrome/NativeMessagingHosts" / (HOST + ".json")
        )

    def no_browsers(self):
        """So that the browsers of this computer do not count."""
        return ["--system-root", str(self.home / "no-system")]

    def command(self, action, browser="chrome", origin=ORIGIN, extra_env=None):
        args = [sys.executable, str(TOOL), action, "--browser", browser]
        if action == "install":
            args += ["--extension-origin", origin, "--host", str(self.host), *self.no_browsers()]
        return subprocess.run(
            args, capture_output=True, env={**self.env, **(extra_env or {})}, timeout=10
        )

    def test_installed_host_receives_one_confirmed_observation_then_unpairs_without_deleting_it(self):
        self.check_installed_listing_round_trip("chrome", self.manifest)

    def test_edge_stable_registration_recovers_the_same_listing_and_preserves_it_on_unpair(self):
        manifest = self.home / ".config/microsoft-edge/NativeMessagingHosts" / (HOST + ".json")
        self.check_installed_listing_round_trip("edge", manifest)

    def check_installed_listing_round_trip(self, browser, manifest_path):
        installed = self.command("install", browser)
        self.assertEqual(installed.returncode, 0, installed.stderr)
        self.assertEqual(self.command("install", browser).returncode, 0)
        if browser == "edge":
            self.assertFalse(self.manifest.exists())
            self.assertNotEqual(self.command("install", "chrome").returncode, 0)
        manifest = json.loads(manifest_path.read_bytes())
        self.assertEqual(
            manifest,
            {
                "name": HOST,
                "path": str(self.app / "native-messaging/kareero-listing-host"),
                "type": "stdio",
                "description": "Review a browser listing in Kareero",
                "allowed_origins": [ORIGIN],
            },
        )
        self.assertEqual(
            (self.app / "listing-companion.origin").read_text().strip(), ORIGIN
        )
        operation = str(uuid.uuid4())

        def send(kind, origin=ORIGIN):
            message = {
                "version": 1,
                "kind": kind,
                "operationId": operation,
                "exchangeId": str(uuid.uuid4()),
                "payloadSha256": DIGEST,
            }
            if kind == "SUBMIT":
                message["payload"] = PAYLOAD
            encoded = json.dumps(message).encode()
            result = subprocess.run(
                [manifest["path"], origin],
                input=struct.pack("=I", len(encoded)) + encoded,
                capture_output=True,
                env=self.env,
                timeout=10,
            )
            if result.returncode:
                self.assertEqual(result.stdout, b"")
                return None
            self.assertEqual(
                struct.unpack("=I", result.stdout[:4])[0], len(result.stdout) - 4
            )
            reply = json.loads(result.stdout[4:])
            self.assertEqual(reply["operationId"], operation)
            self.assertEqual(reply["exchangeId"], message["exchangeId"])
            self.assertEqual(reply["payloadSha256"], DIGEST)
            return reply

        self.assertIsNone(send("SUBMIT", OTHER))
        accepted = send("SUBMIT")
        self.assertEqual(accepted["outcome"], "COMMITTED")
        fresh = send("STATUS")
        self.assertEqual(fresh["commitReceiptId"], accepted["commitReceiptId"])
        self.assertEqual(fresh["currentSlot"]["state"], "MATCHING_CURRENT")
        ledger = self.app / "browser-listings.sqlite3"
        prior_digest = hashlib.sha256(ledger.read_bytes()).digest()
        self.assertEqual(self.command("uninstall", browser).returncode, 0)
        for managed in (
            manifest_path,
            Path(manifest["path"]),
            self.app / "listing-companion.origin",
            self.app / "listing-host-install.json",
        ):
            self.assertFalse(managed.exists())
        self.assertEqual(hashlib.sha256(ledger.read_bytes()).digest(), prior_digest)

    def test_existing_unmanaged_or_replaced_files_are_preserved(self):
        self.manifest.parent.mkdir(parents=True)
        self.manifest.write_bytes(b"other registration")
        self.assertNotEqual(self.command("install").returncode, 0)
        self.assertEqual(self.manifest.read_bytes(), b"other registration")
        self.assertFalse((self.app / "listing-companion.origin").exists())
        self.manifest.unlink()
        self.assertEqual(self.command("install").returncode, 0)
        installed = self.manifest.read_bytes()

        def refused():
            self.assertNotEqual(self.command("install").returncode, 0)
            self.assertNotEqual(self.command("uninstall").returncode, 0)
            self.assertTrue((self.app / "listing-companion.origin").is_file())

        replacement = self.manifest.with_suffix(".replacement")
        replacement.write_bytes(installed + b" ")
        replacement.chmod(0o600)
        replacement.replace(self.manifest)
        refused()
        self.assertEqual(self.manifest.read_bytes(), installed + b" ")
        self.manifest.write_bytes(installed)
        self.manifest.chmod(0o640)
        refused()
        self.manifest.unlink()
        elsewhere = self.home / "elsewhere.json"
        elsewhere.write_bytes(installed)
        elsewhere.chmod(0o600)
        self.manifest.symlink_to(elsewhere)
        refused()
        self.assertTrue(self.manifest.is_symlink())
        self.assertEqual(elsewhere.read_bytes(), installed)

    def test_renumbered_files_still_deliver_unpair_and_pair_again(self):
        self.assertEqual(self.command("install").returncode, 0)
        record_path = self.app / "listing-host-install.json"
        renumber_recorded_files(record_path)
        record = record_path.read_bytes()
        self.assertEqual(self.command("install").returncode, 0)
        self.assertEqual(record_path.read_bytes(), record)
        uninstalled = self.command("uninstall")
        self.assertEqual(uninstalled.returncode, 0, uninstalled.stderr)
        self.assertFalse(self.manifest.exists())
        self.assertFalse(record_path.exists())
        self.check_installed_listing_round_trip("chrome", self.manifest)

    def test_a_renumbered_firefox_registration_still_delivers(self):
        manifest = self.home / ".mozilla/native-messaging-hosts" / (HOST + ".json")
        args = ["--browser", "firefox"]

        def tool(*command):
            return subprocess.run(
                [sys.executable, str(TOOL), *command, *args],
                capture_output=True, env=self.env, timeout=10,
            )

        self.assertEqual(tool("install", "--host", str(self.host), *self.no_browsers()).returncode, 0)
        renumber_recorded_files(self.app / "listing-host-install.json")
        message = json.dumps(
            {
                "version": 1,
                "kind": "STATUS",
                "operationId": str(uuid.uuid4()),
                "exchangeId": str(uuid.uuid4()),
                "payloadSha256": DIGEST,
            }
        ).encode()
        result = subprocess.run(
            [json.loads(manifest.read_bytes())["path"], str(manifest), "listing-inbox@kareero.org"],
            input=struct.pack("=I", len(message)) + message,
            capture_output=True, env=self.env, timeout=10,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout[4:])["kind"], "STATUS_RESULT")
        self.assertEqual(tool("uninstall").returncode, 0)

    def test_interrupted_publication_resumes_without_exposing_a_partial_registration(
        self,
    ):
        module_spec = importlib.util.spec_from_file_location(
            "pair_listing_browser", TOOL
        )
        installer = importlib.util.module_from_spec(module_spec)
        module_spec.loader.exec_module(installer)
        actual_link = os.link
        pairing = self.app / "listing-companion.origin"

        def interrupt(source, destination):
            if destination == pairing:
                raise OSError("Interrupted before pairing was published")
            return actual_link(source, destination)

        args = [
            str(TOOL),
            "install",
            "--browser",
            "chrome",
            "--extension-origin",
            ORIGIN,
            "--host",
            str(self.host),
            *self.no_browsers(),
        ]
        with (
            mock.patch.dict(os.environ, self.env, clear=True),
            mock.patch.object(sys, "argv", args),
            mock.patch.object(installer.os, "link", interrupt),
        ):
            with self.assertRaisesRegex(OSError, "Interrupted"):
                installer.main()
        self.assertFalse(self.manifest.exists())
        self.assertFalse(pairing.exists())
        self.assertTrue((self.app / "listing-host-install.json").is_file())
        self.assertEqual(self.command("install").returncode, 0)
        self.assertTrue(self.manifest.is_file())
        self.assertTrue(pairing.is_file())
        self.assertEqual(self.command("uninstall").returncode, 0)

    def test_requires_exact_origin_and_same_explicit_browser_and_configuration(self):
        self.assertNotEqual(
            self.command("install", origin="chrome-extension://*/").returncode, 0
        )
        self.assertFalse(self.app.exists())
        custom = self.home / "browser-configuration"
        env = {"CHROME_CONFIG_HOME": str(custom)}
        self.assertEqual(
            self.command("install", "chromium", extra_env=env).returncode, 0
        )
        registered = custom / "chromium/NativeMessagingHosts" / (HOST + ".json")
        self.assertTrue(registered.is_file())
        self.assertFalse(self.manifest.exists())
        self.assertNotEqual(
            self.command("uninstall", "chrome", extra_env=env).returncode, 0
        )
        self.assertNotEqual(self.command("uninstall", "chromium").returncode, 0)
        self.assertNotEqual(
            self.command("install", "chromium", OTHER, env).returncode, 0
        )
        self.assertTrue(registered.is_file())
        self.assertEqual(
            self.command("uninstall", "chromium", extra_env=env).returncode, 0
        )
        self.assertFalse(registered.exists())


if __name__ == "__main__":
    unittest.main()
