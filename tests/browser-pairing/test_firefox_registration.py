"""Exercise Mozilla registration with inert fixture bytes under a temporary home."""

import json
import os
from pathlib import Path
import platform
import stat
import subprocess
import sys
import tempfile
import time
import unittest


TOOL = Path(__file__).resolve().parents[2] / "tools" / "pair_listing_browser.py"
NAME = "com.ejupilabs.kareero.listing"
EXTENSION_ID = "listing-inbox@kareero.org"


@unittest.skipUnless(sys.platform == "linux" and platform.machine() in ("x86_64", "aarch64"),
                     "Linux desktop registration")
class FirefoxRegistration(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.env = {
            "HOME": str(self.home),
            "PATH": os.defpath,
            "PYTHONDONTWRITEBYTECODE": "1",
            "XDG_DATA_HOME": str(self.home / "owned-data"),
            "XDG_CONFIG_HOME": str(self.home / "other-config"),
        }
        self.manifest = self.home / ".mozilla" / "native-messaging-hosts" / (NAME + ".json")
        self.fixture = self.home / "kareero-listing-host"
        # This is an inert header for testing the installer. No test executes it.
        machine = 62 if platform.machine() == "x86_64" else 183
        self.fixture.write_bytes(b"\x7fELF\x02\x01" + bytes(12) + machine.to_bytes(2, "little"))
        self.fixture.chmod(0o700)

    def cli(self, *args):
        return subprocess.run([sys.executable, TOOL, *args], env=self.env, text=True,
                              capture_output=True, timeout=10)

    def install(self):
        return self.cli("install", "--browser", "firefox", "--host", str(self.fixture),
                        "--system-root", str(self.home / "no-system"))

    def test_explicit_pair_uses_only_the_paired_addon_and_normal_mozilla_path(self):
        self.assertFalse(self.manifest.exists())
        setup = self.install()
        self.assertEqual(setup.returncode, 0, setup.stderr)
        self.assertEqual(Path(setup.stdout.strip()), self.manifest)
        descriptor = json.loads(self.manifest.read_text())
        self.assertEqual(descriptor["allowed_extensions"], [EXTENSION_ID])
        self.assertNotIn("allowed_origins", descriptor)
        self.assertEqual((descriptor["name"], descriptor["type"]), (NAME, "stdio"))
        installed = Path(descriptor["path"])
        app = self.home / "owned-data" / "com.ejupilabs.kareero"
        self.assertTrue(installed.is_relative_to(app))
        self.assertEqual(installed.read_bytes(), self.fixture.read_bytes())
        self.assertEqual(stat.S_IMODE(self.manifest.stat().st_mode), 0o600)
        before = (self.manifest.stat().st_ino, installed.stat().st_ino)
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual((self.manifest.stat().st_ino, installed.stat().st_ino), before)
        history = app / "browser-listings.sqlite3"
        history.write_bytes(b"synthetic retained history")
        competing = self.cli("install", "--browser", "chrome", "--host", str(self.fixture),
                             "--extension-origin", "chrome-extension://abcdefghijklmnopabcdefghijklmnop/")
        self.assertNotEqual(competing.returncode, 0)
        self.assertEqual(json.loads(self.manifest.read_bytes()), descriptor)
        self.assertEqual(self.cli("uninstall", "--browser", "firefox").returncode, 0)
        self.assertFalse(installed.exists())
        self.assertFalse(self.manifest.exists())
        self.assertEqual(history.read_bytes(), b"synthetic retained history")

    def test_existing_unmanaged_mozilla_registration_is_left_intact(self):
        self.manifest.parent.mkdir(parents=True, mode=0o700)
        foreign = self.home / "foreign.json"
        foreign.write_bytes(b"unmanaged fixture")
        self.manifest.symlink_to(foreign)
        refused = self.install()
        self.assertNotEqual(refused.returncode, 0)
        self.assertTrue(f"already exists: {self.manifest}. Nothing was replaced." in refused.stderr,
                        "the file in the way is not named")
        self.assertTrue(self.manifest.is_symlink())
        self.assertEqual(foreign.read_bytes(), b"unmanaged fixture")

    def test_a_registration_of_another_data_folder_is_named_with_what_moving_it_ends(self):
        self.assertEqual(self.install().returncode, 0)
        first = self.home / "owned-data" / "com.ejupilabs.kareero"
        written = self.manifest.read_bytes()
        self.env["XDG_DATA_HOME"] = str(self.home / "second data")
        ends = "Moving it stops that installation from receiving listings from this browser."
        refused = self.install()
        self.assertEqual(refused.returncode, 1)
        self.assertIn(f"{self.manifest}. Nothing was replaced.", refused.stderr)
        self.assertIn(f"the Kareero installation whose data folder is {first}. {ends}", refused.stderr)
        self.assertTrue(self.manifest.read_bytes() == written, "the registration changed")
        receiver = first / "native-messaging" / "kareero-listing-host"
        other = json.dumps({"path": "/bin/true"}).encode()
        for case, data in (("receiver gone", written), ("another program", other), ("not JSON", b"{"),
                           ("a list", b"[]"), ("deeply nested", b"[" * 8000)):
            with self.subTest(case=case):
                if case == "receiver gone":
                    receiver.unlink()
                self.manifest.write_bytes(data)
                refused = self.install()
                self.assertEqual(refused.returncode, 1)
                self.assertIn(f"{self.manifest}. Nothing was replaced. Move that file to another folder,",
                              refused.stderr)
                self.assertNotIn(ends, refused.stderr)

    def test_two_data_roots_serialize_publication_and_removal_of_the_same_manifest(self):
        wrapper = """
import fcntl, os, runpy, sys
from pathlib import Path
tool, registry, trace, park, *args = sys.argv[1:]
sys.argv = [tool, *args]
flock = fcntl.flock
def observed(fd, flags):
    shared = flags == fcntl.LOCK_EX and os.path.samefile('/proc/self/fd/'+str(fd), registry)
    if shared: Path(trace+'-requested').touch()
    result = flock(fd, flags)
    if shared:
        Path(trace+'-acquired').touch()
        if park == 'yes' and sys.stdin.readline() != 'go\\n': raise RuntimeError('missing release')
    return result
fcntl.flock = observed
runpy.run_path(tool, run_name='__main__')
"""
        def start(root, action, name, park):
            trace = self.home / name
            args = [sys.executable, "-c", wrapper, str(TOOL), str(self.manifest.parent),
                    str(trace), "yes" if park else "no", action, "--browser", "firefox"]
            if action == "install":
                args.extend(["--host", str(self.fixture), "--system-root", str(self.home / "no-system")])
            child = subprocess.Popen(args, env={**self.env, "XDG_DATA_HOME": str(root)}, text=True,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            def cleanup():
                if child.poll() is None:
                    child.kill()
                child.communicate(timeout=5)
            self.addCleanup(cleanup)
            return child

        def observed(name, phase, child):
            mark = self.home / (name + "-" + phase)
            deadline = time.monotonic() + 5
            while not mark.exists() and child.poll() is None and time.monotonic() < deadline:
                time.sleep(0.01)
            self.assertTrue(mark.exists(), f"{name} did not reach {phase}")

        root_a, root_b = self.home / "a", self.home / "b"
        def race(action, expected, first_name, second_name):
            first = start(root_a, action, first_name, True)
            observed(first_name, "acquired", first)
            second = start(root_b, "install", second_name, False)
            observed(second_name, "requested", second)
            self.assertFalse((self.home / (second_name + "-acquired")).exists())
            _, error = first.communicate("go\n", timeout=5)
            self.assertEqual(first.returncode, 0, error)
            _, error = second.communicate(timeout=5)
            self.assertEqual(second.returncode, expected, error)

        race("install", 1, "first-pair", "competing-pair")
        self.assertFalse((root_b / "com.ejupilabs.kareero/listing-host-install.json").exists())
        self.assertTrue(Path(json.loads(self.manifest.read_text())["path"]).is_relative_to(root_a))
        race("uninstall", 0, "remove-first", "pair-second")
        self.assertTrue(Path(json.loads(self.manifest.read_text())["path"]).is_relative_to(root_b))
        self.assertFalse((root_a / "com.ejupilabs.kareero/listing-host-install.json").exists())


if __name__ == "__main__":
    unittest.main()
