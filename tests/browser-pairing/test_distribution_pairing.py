"""Exercise the installed Linux management command with a built native receiver and an owned profile."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
import uuid
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
HOST = "com.ejupilabs.kareero.listing"
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
ADDON = "listing-inbox@kareero.org"


@unittest.skipUnless(sys.platform == "linux", "The installed manager targets Linux.")
class InstalledBrowserPairing(unittest.TestCase):
    def test_explicit_browser_choices_preserve_the_database_and_accept_only_their_native_arguments(self):
        self.assertNotEqual(os.getuid(), 0, "Use a dedicated non-root test account.")
        built_host = Path(os.environ["KAREERO_TEST_LISTING_HOST"]).resolve(strict=True)
        with tempfile.TemporaryDirectory(prefix="distribution-browser-pair-") as work:
            scratch = Path(work)
            programs = scratch / "programs"
            programs.mkdir()
            # Only the receiver is executed in this focused distribution test.
            for name in ("kareero", "kareero-cli", "kareero-listing-host", "kareero-connection-secret"):
                (programs / name).symlink_to(built_host)
            spec = importlib.util.spec_from_file_location("package_unix", ROOT / "tools/distribution/package_unix.py")
            package = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(package)
            # The receiver cannot answer desktop or CLI package identity queries.
            # Inspect both staged copies before the archive builder removes them.
            checked = []
            receiver_bytes = built_host.read_bytes()
            revision = package.revision(ROOT, pinned=True)

            def inspect_program(binary, product, rev, enabled):
                self.assertEqual(product, ROOT)
                self.assertEqual(rev, revision)
                self.assertIs(enabled, False)
                self.assertTrue(binary.is_file())
                self.assertFalse(binary.is_symlink())
                self.assertFalse(binary.samefile(built_host))
                self.assertEqual(binary.read_bytes(), receiver_bytes)
                checked.append(binary.name)

            with (
                patch.object(package, "check_linux_desktop_dbus") as inspect_desktop,
                patch.object(package, "verify_linux_package_program", side_effect=inspect_program),
            ):
                archive = package.linux_archive(ROOT, programs, scratch, revision, "0.1.0")
            inspect_desktop.assert_called_once_with(receiver_bytes)
            self.assertCountEqual(checked, ["kareero", "kareero-cli"])
            extracted = scratch / "extracted"
            with tarfile.open(archive, "r:gz") as tar:
                tar.extractall(extracted, filter="data")
            manager = next(extracted.glob("*/linux_install.py"))
            home = scratch / "home"
            home.mkdir(mode=0o700)
            env = {"HOME": str(home), "PATH": os.defpath, "XDG_DATA_HOME": str(home / "data"),
                   "XDG_CONFIG_HOME": str(home / "config"), "PYTHONDONTWRITEBYTECODE": "1"}

            def run(args, *, success=True, frame=None):
                out = subprocess.run(args, env=env, input=frame, capture_output=True, timeout=15)
                self.assertEqual(out.returncode == 0, success, out.stderr.decode(errors="replace"))
                return out.stdout

            run([sys.executable, "-B", manager, "install"])
            installed = home / ".local/bin/kareero-distribution"
            app = Path(env["XDG_DATA_HOME"]) / "com.ejupilabs.kareero"
            app.mkdir(mode=0o700, exist_ok=True)
            data = app / "goals.sqlite3"
            data.write_bytes(b"Synthetic retained file outside browser pairing scope.")
            data.chmod(0o600)
            baseline = (data.stat().st_ino, data.read_bytes())
            locations = {
                "chrome": home / "config/google-chrome/NativeMessagingHosts",
                "chromium": home / "config/chromium/NativeMessagingHosts",
                "edge": home / "config/microsoft-edge/NativeMessagingHosts",
                "firefox": home / ".mozilla/native-messaging-hosts",
            }
            for browser, directory in locations.items():
                with self.subTest(browser=browser):
                    manifest = directory / (HOST + ".json")
                    self.assertFalse(manifest.exists())
                    pair = [sys.executable, "-B", installed, "pair", "--browser", browser]
                    origin = ["--extension-origin", ORIGIN]
                    mozilla = browser == "firefox"
                    run(pair + (origin if mozilla else []), success=False)
                    self.assertFalse(manifest.exists())
                    run(pair + ([] if mozilla else origin))
                    descriptor = json.loads(manifest.read_bytes())
                    self.assertEqual(descriptor["allowed_extensions" if mozilla else "allowed_origins"],
                                     [ADDON] if mozilla else [ORIGIN])
                    self.assertNotIn("allowed_origins" if mozilla else "allowed_extensions", descriptor)
                    receiver = Path(descriptor["path"])
                    self.assertTrue(receiver.is_relative_to(app))
                    self.assertEqual(hashlib.sha256(receiver.read_bytes()).digest(),
                                     hashlib.sha256(built_host.read_bytes()).digest())
                    request = {"kind": "STATUS", "version": 1, "exchangeId": str(uuid.uuid4()),
                               "operationId": str(uuid.uuid4()), "payloadSha256": "a" * 64}
                    body = json.dumps(request).encode()
                    frame = struct.pack("=I", len(body)) + body
                    args = [str(manifest), ADDON] if mozilla else [ORIGIN]
                    wrong = [ORIGIN] if mozilla else [str(manifest), ADDON]
                    run([receiver, *wrong], success=False, frame=frame)
                    reply = run([receiver, *args], frame=frame)
                    self.assertEqual(struct.unpack("=I", reply[:4])[0], len(reply) - 4)
                    response = json.loads(reply[4:])
                    self.assertEqual(response["kind"], "STATUS_RESULT")
                    for key in ("exchangeId", "operationId", "payloadSha256"):
                        self.assertEqual(response[key], request[key])
                    run([sys.executable, "-B", installed, "unpair", "--browser", browser])
                    self.assertFalse(manifest.exists())
                    self.assertFalse(receiver.exists())
                    self.assertEqual((data.stat().st_ino, data.read_bytes()), baseline)
                    for other in locations.values():
                        self.assertFalse((other / (HOST + ".json")).exists())


if __name__ == "__main__":
    unittest.main()
