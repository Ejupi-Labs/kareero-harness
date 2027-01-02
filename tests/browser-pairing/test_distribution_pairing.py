"""Exercise the installed Linux management command with a built native receiver and an owned profile."""
import contextlib
import fcntl
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import stat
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

            # So that the browsers of this computer do not count.
            no_browsers = ["--system-root", str(scratch / "no-system")]
            run([sys.executable, "-B", manager, "install", *no_browsers])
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
                    pair = [sys.executable, "-B", installed, "pair", "--browser", browser, *no_browsers]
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


LISTING = {"schemaVersion": 1, "source": {"kind": "odoo-recruitment", "origin": "http://127.0.0.1:18669",
           "listingId": "1", "originalUrl": "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
           "title": "Kareero Fixture — Synthetic Research Associate", "employer": None,
           "excerpt": "Synthetic vacancy for the local Kareero recruitment fixture.", "observedAt": "2026-11-30T12:00:00Z"}
LISTING_SHA256 = hashlib.sha256(
    json.dumps(LISTING, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
KEPT = "Its receiver, the program which passes your listings to Kareero, is now the one of this release."
NOT_RENEWED = "does not use this release of Kareero yet."


def two_releases(scratch, built_host):
    """The release of this source with the built receiver, and an earlier one whose
    receiver differs by one byte and whose manager never touches a pairing."""
    programs = scratch / "programs"
    programs.mkdir()
    for name in ("kareero", "kareero-cli", "kareero-listing-host", "kareero-connection-secret"):
        (programs / name).symlink_to(built_host)
    spec = importlib.util.spec_from_file_location("package_unix", ROOT / "tools/distribution/package_unix.py")
    package = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(package)
    with patch.object(package, "check_linux_desktop_dbus"), patch.object(package, "verify_linux_package_program"):
        archive = package.linux_archive(ROOT, programs, scratch, package.revision(ROOT, pinned=True), "0.1.0")
    releases = []
    for name in ("earlier", "current"):
        with tarfile.open(archive, "r:gz") as tar:
            tar.extractall(scratch / name, filter="data")
        releases.append(next((scratch / name).iterdir()))
    earlier = releases[0]
    release = json.loads((earlier / "release.json").read_bytes())
    release.update(format=2, revision="b" * 40)
    for name in ("LICENSE", "SOURCE.json", "INSTALL.txt"):
        del release["files"][name]
        (earlier / name).unlink()
    manager = (earlier / "linux_install.py").read_text().replace(
        '\nif __name__ == "__main__":', '\nrenew_or_report_pairing = lambda *_, **__: None\n\nif __name__ == "__main__":')
    (earlier / "linux_install.py").write_text(manager)
    (earlier / "kareero-listing-host").write_bytes(built_host.read_bytes() + b"\0")
    for name in ("linux_install.py", "kareero-listing-host"):
        data = (earlier / name).read_bytes()
        release["files"][name] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
    (earlier / "release.json").write_text(json.dumps(release))
    return releases


@unittest.skipUnless(sys.platform == "linux", "The installed manager targets Linux.")
class PairedReceiverFollowsTheRelease(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        built_host = Path(os.environ["KAREERO_TEST_LISTING_HOST"]).resolve(strict=True)
        scratch = Path(cls.enterClassContext(tempfile.TemporaryDirectory(prefix="paired-releases-")))
        cls.earlier, cls.current = two_releases(scratch, built_host)

    def start(self, browser="chrome", config="config", pair=True):
        """The earlier release in a new home, with a paired browser and one sent listing."""
        root = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="paired-home-"))).resolve()
        self.browser = browser
        self.use(root / "home", config)
        self.home.mkdir(mode=0o700)
        self.install(self.earlier)
        if not pair:
            return
        origin = [] if browser == "firefox" else ["--extension-origin", ORIGIN]
        self.manage("pair", "--browser", browser, *origin)
        self.operation = str(uuid.uuid4())
        self.receipt = self.send("SUBMIT")["commitReceiptId"]

    def use(self, home, config="config"):
        self.home = home
        self.env = {"HOME": str(home), "PATH": os.defpath, "XDG_DATA_HOME": str(home / "data"),
                    "XDG_CONFIG_HOME": str(home / config), "PYTHONDONTWRITEBYTECODE": "1"}
        self.app = home / "data/com.ejupilabs.kareero"
        self.record = self.app / "listing-host-install.json"
        self.copy = self.app / "native-messaging/kareero-listing-host"
        folder = (home / ".mozilla/native-messaging-hosts" if self.browser == "firefox"
                  else home / config / "google-chrome/NativeMessagingHosts")
        self.manifest = folder / (HOST + ".json")

    def no_browsers(self):
        """So that the browsers of this computer do not count."""
        return ["--system-root", str(self.home / "system")]

    def run_manager(self, program, *args):
        looked = [] if args[0] == "unpair" else self.no_browsers()
        done = subprocess.run([sys.executable, "-B", program, *args, *looked], env=self.env,
                              capture_output=True, text=True, timeout=30)
        self.assertEqual(done.returncode, 0, "the manager failed")
        self.assertNotIn("Traceback", done.stderr)
        # The last line is the receipt, also after the words of pairing and unpairing.
        self.assertIn("revision", json.loads(done.stdout.splitlines()[-1]))
        return done.stderr

    def manage(self, *args):
        """The installed manager. Returns what it says beside its receipt."""
        return self.run_manager(self.home / ".local/bin/kareero-distribution", *args)

    def install(self, release):
        return self.run_manager(release / "linux_install.py", "install")

    def send(self, kind):
        request = {"version": 1, "kind": kind, "operationId": self.operation, "exchangeId": str(uuid.uuid4()),
                   "payloadSha256": LISTING_SHA256, **({"payload": LISTING} if kind == "SUBMIT" else {})}
        body = json.dumps(request).encode()
        args = [str(self.manifest), ADDON] if self.browser == "firefox" else [ORIGIN]
        receiver = json.loads(self.manifest.read_bytes())["path"]
        done = subprocess.run([receiver, *args], env=self.env, input=struct.pack("=I", len(body)) + body,
                              capture_output=True, timeout=20)
        self.assertEqual(done.returncode, 0, "the receiver refused")
        return json.loads(done.stdout[4:])

    def has_receiver_of(self, release):
        self.assertTrue(self.copy.read_bytes() == (release / "kareero-listing-host").read_bytes(),
                        "the paired copy is not the receiver of that release")

    def still_confirmed(self):
        self.assertEqual(self.send("STATUS")["commitReceiptId"], self.receipt)

    def pairing_files(self):
        return [(path.stat().st_ino, path.stat().st_mtime_ns)
                for path in (self.record, self.app / "listing-companion.origin", self.copy, self.manifest)]

    def paste(self, words):
        """Run the printed commands in a shell which knows only HOME and PATH."""
        lines = [line.strip() for line in words.splitlines() if line.startswith("  ")]
        self.assertEqual(len(lines), 2)
        for line in lines:
            done = subprocess.run(["bash", "-c", line], env={"HOME": str(self.home), "PATH": os.defpath},
                                  capture_output=True, text=True, timeout=30)
            self.assertEqual(done.returncode, 0, "a printed command failed")

    def move_listed_files_and_pair(self, words):
        self.assertIn("move these files to another folder", words)
        listed = [Path(line.strip()) for line in words.splitlines() if line.startswith("  ")]
        aside = self.home / "moved"
        aside.mkdir()
        for number, path in enumerate(listed):
            shutil.move(path, aside / str(number))
        origin = [] if self.browser == "firefox" else ["--extension-origin", ORIGIN]
        self.manage("pair", "--browser", self.browser, *origin)
        self.has_receiver_of(self.current)
        return listed

    def warned(self, words, reason):
        self.assertIn(f"{self.browser.capitalize()} {NOT_RENEWED}", words)
        self.assertIn("Kareero itself is ready to use.", words)
        self.assertIn("Reason: " + reason, words)
        self.assertNotIn("run the command again", words)
        self.assertNotIn("path without links", words)

    def refused_by_firefox(self, words, reason):
        self.assertIn("Firefox cannot send listings to Kareero:", words)
        self.assertIn("Reason: " + reason, words)
        self.assertNotIn(" pair ", words)

    def refuses(self):
        """Whether the paired Firefox receiver gets no further than its start."""
        receiver = json.loads(self.manifest.read_bytes())["path"]
        done = subprocess.run([receiver, str(self.manifest), ADDON], env=self.env, input=b"",
                              capture_output=True, timeout=20)
        return done.returncode != 0

    def test_update_and_rollback_give_the_receiver_of_the_active_release(self):
        for browser in ("chrome", "firefox"):
            with self.subTest(browser=browser):
                self.start(browser)
                self.has_receiver_of(self.earlier)
                untouched = (self.manifest.stat().st_ino, self.manifest.read_bytes())
                words = self.install(self.current)
                self.assertEqual(words, f"Kareero kept the {browser.capitalize()} pairing. {KEPT}\n")
                self.has_receiver_of(self.current)
                self.still_confirmed()
                written = self.pairing_files()
                self.assertEqual(self.install(self.current), "")
                self.assertEqual(self.manage("status"), "")
                self.assertTrue(self.pairing_files() == written, "a pairing which is right was written")
                self.assertIn(KEPT, self.manage("rollback"))
                self.has_receiver_of(self.earlier)
                self.still_confirmed()
                # The earlier manager switches forward and leaves the pairing.
                self.assertEqual(self.manage("rollback"), "")
                written = self.pairing_files()
                words = self.manage("status")
                self.warned(words, "The pairing has the receiver of another release.")
                self.assertTrue(self.pairing_files() == written, "status wrote")
                self.assertTrue((self.manifest.stat().st_ino, self.manifest.read_bytes()) == untouched,
                                "the registration changed")
                self.paste(words)
                self.has_receiver_of(self.current)
                self.still_confirmed()
                self.assertEqual(self.manage("status"), "")

    def sandboxed_only(self, browser):
        """Install this browser in the invented system as a Snap or a Flatpak only."""
        kind, name = (("snap", "firefox") if browser == "firefox" else ("var/lib/flatpak/app", "com.google.Chrome"))
        (self.home / "system" / kind / name / "current").mkdir(parents=True)
        # Without the commands of this computer.
        self.env["PATH"] = str(self.home / "no commands")

    def test_a_paired_browser_which_is_only_in_a_sandbox_is_named_and_nothing_changes(self):
        for browser, kind, advice in (("chrome", "Flatpak", "Unpair the paired Chrome first, with --browser chrome."),
                                      ("firefox", "Snap", "You do not need to pair again.")):
            with self.subTest(browser=browser):
                self.start(browser)
                self.install(self.current)
                written = self.pairing_files()
                self.sandboxed_only(browser)
                told = (f"The only {browser.capitalize()} found on this computer is a {kind},",
                        "Listings from it may never arrive.", advice, "nothing has to change.")
                for words in (self.install(self.current), self.manage("status")):
                    self.assertTrue(all(part in words for part in told), "the package was not named")
                self.assertTrue(self.pairing_files() == written, "a file was written")
                self.assertTrue(all(part in self.manage("rollback") for part in told), "rollback was silent")

    def test_the_commands_for_a_sandboxed_browser_work_and_a_refusal_ends_with_its_advice(self):
        self.start("firefox")
        self.install(self.current)
        self.sandboxed_only("firefox")
        pair = [sys.executable, "-B", str(self.home / ".local/bin/kareero-distribution"), "pair",
                "--browser", "firefox", *self.no_browsers()]
        done = subprocess.run(pair, env=self.env, capture_output=True, text=True, timeout=30)
        self.assertEqual((done.returncode, done.stdout), (1, ""))
        self.assertTrue(done.stderr.startswith("The existing pairing was not changed."), "another refusal")
        self.assertTrue(done.stderr.endswith("run this command again with --not-sandboxed.\n"),
                        "something follows the advice")
        self.manage("pair", "--browser", "firefox", "--not-sandboxed")
        self.manifest.unlink()
        words = self.manage("status")
        self.assertTrue("--not-sandboxed" in words, "the printed pair command would refuse")
        self.assertFalse("You do not need to pair again." in words, "pairing was just advised")
        self.paste(words)
        self.has_receiver_of(self.current)
        self.still_confirmed()

    def test_without_a_paired_browser_nothing_is_said_or_created(self):
        self.start(pair=False)
        self.assertEqual(self.install(self.current), "")
        self.assertEqual(self.manage("status"), "")
        self.assertFalse(self.app.exists())

    def test_a_pairing_which_cannot_be_renewed_is_left_and_the_printed_commands_work(self):
        cases = ("changed copy", "missing registration", "shared folder", "data folder in use")
        for browser, case in [("chrome", case) for case in cases] + [("firefox", "changed copy")]:
            with self.subTest(browser=browser, case=case):
                self.start(browser)
                held = contextlib.ExitStack()
                self.addCleanup(held.close)
                if case == "changed copy":
                    with self.copy.open("ab") as stream:
                        stream.write(b" ")
                    reason = f"An installed path was replaced or changed; leaving it untouched: {self.copy}"
                elif case == "missing registration":
                    self.manifest.unlink()
                    reason = f"A file of the pairing is missing: {self.manifest}"
                elif case == "shared folder":
                    self.manifest.parent.chmod(0o777)
                    reason = f"{self.manifest.parent} is shared"
                else:
                    lock = os.open(self.app, os.O_RDONLY)
                    held.callback(os.close, lock)
                    fcntl.flock(lock, fcntl.LOCK_EX)
                    reason = "Kareero is using its data folder. Close Kareero."
                before = {path: path.read_bytes() for path in (self.record, self.copy)}
                words = self.install(self.current)
                self.warned(words, reason)
                self.assertTrue(all(path.read_bytes() == data for path, data in before.items()), "changed")
                # Status names a wrong file; it takes no lock and changes no folder.
                self.warned(self.manage("status"), reason if case in ("changed copy", "missing registration")
                            else "The pairing has the receiver of another release.")
                held.close()
                if case == "changed copy":
                    self.copy.rename(self.home / "moved")
                elif case == "shared folder":
                    command = next(line for line in words.splitlines() if "chmod go-w" in line)
                    command = command[command.index("chmod go-w"):]
                    subprocess.run(["bash", "-c", command], check=True, env={"PATH": os.defpath})
                self.paste(words)
                self.has_receiver_of(self.current)
                self.still_confirmed()
                self.assertEqual(self.manage("status"), "")

    def test_a_linked_folder_is_named_and_the_printed_commands_work_without_it(self):
        for browser, linked in (("chrome", "config"), ("firefox", ".mozilla")):
            with self.subTest(browser=browser):
                self.start(browser)
                folder, moved = self.home / linked, self.home / "other disk"
                folder.rename(moved)
                folder.symlink_to(moved)
                reason = f"{folder} is a link."
                words = self.install(self.current)
                self.warned(words, reason)
                self.warned(self.manage("status"), reason)
                folder.unlink()
                moved.rename(folder)
                self.paste(words)
                self.has_receiver_of(self.current)
                self.still_confirmed()
                # Behind a link, Chrome keeps working and Firefox does not.
                written = self.pairing_files()
                folder.rename(moved)
                folder.symlink_to(moved)
                if browser == "chrome":
                    self.assertEqual(self.install(self.current), "")
                    self.assertEqual(self.manage("status"), "")
                    continue
                self.assertTrue(self.refuses(), "the receiver did not refuse")
                self.refused_by_firefox(self.install(self.current), reason)
                self.refused_by_firefox(self.manage("status"), reason)
                folder.unlink()
                moved.rename(folder)
                self.assertTrue(self.pairing_files() == written, "a pairing which is right was written")
                self.still_confirmed()

    def test_a_shared_folder_of_a_right_pairing_is_named_for_firefox_only(self):
        for browser in ("chrome", "firefox"):
            with self.subTest(browser=browser):
                self.start(browser)
                self.install(self.current)
                folder = self.manifest.parent
                folder.chmod(0o777)
                if browser == "chrome":
                    self.assertEqual(self.install(self.current), "")
                    self.assertEqual(self.manage("status"), "")
                    continue
                for folder in (folder, self.app, self.copy.parent):
                    with self.subTest(folder=folder.name):
                        folder.chmod(0o777)
                        self.assertTrue(self.refuses(), "the receiver did not refuse")
                        for words in (self.install(self.current), self.manage("status")):
                            self.refused_by_firefox(words, f"{folder} is shared")
                            self.assertIn("chmod go-w", words)
                        self.assertEqual(stat.S_IMODE(folder.stat().st_mode), 0o777)
                        folder.chmod(0o700)
                        self.assertEqual(self.manage("status"), "")
                # A group of the person's own may write to other folders, never to this one.
                self.app.chmod(0o770)
                self.assertTrue(self.refuses(), "the receiver did not refuse")
                for words in (self.install(self.current), self.manage("status")):
                    self.assertIn("Firefox cannot send listings to Kareero:", words)
                    self.assertIn(str(self.app), words)
                    self.assertNotIn(" pair ", words)
                self.app.chmod(0o700)
                self.still_confirmed()

    def test_every_browser_is_told_about_a_data_folder_which_its_receiver_refuses(self):
        for browser in ("chrome", "firefox"):
            with self.subTest(browser=browser):
                self.start(browser)
                self.install(self.current)
                told = f"{browser.capitalize()} cannot send listings to Kareero:"
                written = self.pairing_files()
                for mode, reason in ((0o770, str(self.app)), (0o777, f"{self.app} is shared")):
                    self.app.chmod(mode)
                    self.assertTrue(self.refuses(), "the receiver did not refuse")
                    for words in (self.install(self.current), self.manage("status")):
                        self.assertIn(told, words)
                        self.assertIn("The pairing is kept, and Kareero itself is ready to use.", words)
                        self.assertIn(reason, words)
                        self.assertNotIn(" pair ", words)
                    self.assertEqual(stat.S_IMODE(self.app.stat().st_mode), mode)
                moved = self.home / "other disk"
                self.app.chmod(0o700)
                self.app.rename(moved)
                self.app.symlink_to(moved)
                self.assertTrue(self.refuses(), "the receiver did not refuse")
                for words in (self.install(self.current), self.manage("status")):
                    self.assertIn(told, words)
                    self.assertIn(f"Reason: {self.app} is a link.", words)
                    self.assertIn("The pairing is kept.", words)
                    self.assertNotIn("ready to use", words)
                self.app.unlink()
                moved.rename(self.app)
                self.assertTrue(self.pairing_files() == written, "a pairing which is right was written")
                self.assertEqual(self.manage("status"), "")
                self.still_confirmed()

    def test_a_renewal_which_changes_the_copy_still_names_a_folder_which_firefox_refuses(self):
        self.start("firefox")
        release = self.current
        with patch.object(sys, "path", [str(release), *sys.path]), patch.dict(sys.modules), \
                patch.object(sys, "dont_write_bytecode", True):
            sys.modules.pop("pair_listing_browser", None)
            spec = importlib.util.spec_from_file_location("linux_install", release / "linux_install.py")
            manager = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(manager)
            # Only the group of this person may write, on whichever computer this runs.
            private = patch.object(sys.modules["pair_listing_browser"], "only_owner_writes",
                                   lambda _, metadata: not metadata.st_mode & 0o002)
            self.app.chmod(0o770)
            for action, receiver in (("install", self.current), ("rollback", self.earlier)):
                with self.subTest(action=action):
                    said = []
                    with private, patch.object(manager, "say", lambda *lines: said.extend(lines)), \
                            patch.dict(os.environ, self.env, clear=True), \
                            patch.object(sys, "argv", ["linux_install.py", action, *self.no_browsers()]), \
                            contextlib.redirect_stdout(io.StringIO()):
                        manager.main()
                    self.has_receiver_of(receiver)
                    self.assertTrue(self.refuses(), "the receiver did not refuse")
                    self.assertEqual(len(said), 3)
                    self.assertIn(KEPT, said[0])
                    self.assertIn("Firefox cannot send listings to Kareero:", said[1])
                    self.assertIn(str(self.app), said[2])

    def test_a_data_folder_copied_to_another_home_gets_the_files_to_move(self):
        self.start()
        registration = (self.manifest.stat().st_ino, self.manifest.read_bytes())
        old_manifest, old_app = self.manifest, self.app
        home = self.home.with_name("another home")
        home.mkdir(mode=0o700)
        (home / "data").mkdir(mode=0o700)
        shutil.copytree(old_app, home / "data" / old_app.name)
        self.use(home)
        words = self.install(self.current)
        self.warned(words, "The browser's registration does not fit")
        self.assertNotIn("kareero-distribution", words)
        listed = self.move_listed_files_and_pair(words)
        self.assertCountEqual(listed, [self.record, self.app / "listing-companion.origin", self.copy])
        self.assertTrue((old_manifest.stat().st_ino, old_manifest.read_bytes()) == registration,
                        "the other home's browser was registered again")

    def test_links_of_an_installation_in_another_data_folder_are_named_and_left(self):
        self.start(pair=False)
        links = sorted((self.home / ".local/bin").iterdir())
        targets = [os.readlink(link) for link in links]
        former = self.env["XDG_DATA_HOME"]
        self.env["XDG_DATA_HOME"] = str(self.home / "moved data")

        def refused():
            done = subprocess.run([sys.executable, "-B", str(self.current / "linux_install.py"), "install",
                                   *self.no_browsers()], env=self.env, capture_output=True, text=True, timeout=30)
            self.assertEqual((done.returncode, done.stdout), (1, ""))
            return done.stderr

        words = refused()
        self.assertIn(f"The Kareero installation in {former}/kareero-programs, which is in another data folder,",
                      words)
        self.assertIn("The installer removes none of them.", words)
        self.assertIn(f"set XDG_DATA_HOME to {former} in this terminal instead.", words)
        self.assertCountEqual([line.strip() for line in words.splitlines() if line.startswith("  ")],
                              [str(link) for link in links])
        self.assertTrue([os.readlink(link) for link in links] == targets, "a link changed")
        for link in links:
            link.unlink()
        self.install(self.current)
        # Any other link stays a different program.
        cli = self.home / ".local/bin/kareero-cli"
        cli.unlink()
        cli.symlink_to("/bin/true")
        self.assertIn(f"A different program owns {cli}.", refused())
        cli.unlink()
        menu = self.home / "moved data/applications/com.ejupilabs.kareero.desktop"
        menu.write_bytes(menu.read_bytes() + b"Hidden=true\n")
        move = "Move it to another folder, then run the installer again."
        self.assertIn(f"A different desktop entry exists: {menu}. {move}", refused())
        entry = menu.read_bytes()
        target = self.home / "managed elsewhere"
        target.write_bytes(entry)
        for shape, said in (("link", "A link is where a file belongs"),
                            ("folder", "A folder is where a file belongs"),
                            ("too large", "Expected a bounded regular file")):
            with self.subTest(shape=shape):
                menu.unlink()
                if shape == "link":
                    menu.symlink_to(target)
                elif shape == "folder":
                    menu.mkdir()
                else:
                    menu.write_bytes(bytes(8193))
                self.assertIn(f"{said}: {menu}. {move}", refused())
                self.assertTrue(os.path.lexists(menu), "the entry was moved")
                self.assertTrue(target.read_bytes() == entry, "the link was followed")
                if shape == "folder":
                    menu.rmdir()
                    menu.write_bytes(entry)

    def test_status_names_a_missing_copy(self):
        self.start()
        self.install(self.current)
        self.copy.unlink()
        words = self.manage("status")
        self.warned(words, f"A file of the pairing is missing: {self.copy}")
        self.paste(words)
        self.has_receiver_of(self.current)

    def test_an_error_output_which_cannot_be_written_changes_neither_code_nor_json(self):
        manager = self.current / "linux_install.py"
        for renewable in (True, False):
            for output in ("closed", "full", "unread"):
                with self.subTest(renewable=renewable, output=output):
                    self.start()
                    if not renewable:
                        self.manifest.unlink()
                    command = [sys.executable, "-B", str(manager), "install", *self.no_browsers()]
                    read, write = os.pipe()
                    os.close(read)
                    with open("/dev/full", "wb") as full, open(write, "wb") as unread:
                        if output == "closed":
                            command = ["bash", "-c", 'exec "$@" 2>&-', "bash", *command]
                        done = subprocess.run(command, env=self.env, stdout=subprocess.PIPE, timeout=30,
                                              stderr={"closed": None, "full": full, "unread": unread}[output])
                    self.assertEqual(done.returncode, 0)
                    self.assertEqual(len(done.stdout.splitlines()), 1)
                    self.assertIn("revision", json.loads(done.stdout))

    def test_the_printed_commands_reach_a_pairing_below_another_configuration_folder(self):
        outside = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="paired-config-"))).resolve()
        for config in ("chosen folder", str(outside / "chosen folder")):
            with self.subTest(outside=config.startswith("/")):
                self.start(config=config)
                self.env["CHROME_CONFIG_HOME"] = self.env.pop("XDG_CONFIG_HOME")
                with self.copy.open("ab") as stream:
                    stream.write(b" ")
                words = self.install(self.current)
                self.assertIn("CHROME_CONFIG_HOME=", words)
                self.copy.rename(self.home / "moved")
                self.paste(words)
                self.has_receiver_of(self.current)
                self.still_confirmed()

    def test_a_rollback_which_meets_a_shared_folder_keeps_the_earlier_release(self):
        self.start()
        self.install(self.current)
        self.manifest.parent.chmod(0o777)
        words = self.manage("rollback")
        self.warned(words, f"{self.manifest.parent} is shared")
        self.manifest.parent.chmod(0o700)
        self.paste(words)
        self.has_receiver_of(self.earlier)

    def test_a_renamed_home_and_an_unreadable_record_list_the_files_to_move(self):
        for browser in ("chrome", "firefox"):
            with self.subTest(browser=browser, case="renamed home"):
                self.start(browser)
                renamed = self.home.with_name("renamed")
                self.home.rename(renamed)
                self.use(renamed)
                # The links of the installation still name the old home.
                for folder in (self.home / ".local/bin", self.home / "data/applications"):
                    shutil.rmtree(folder)
                words = self.install(self.current)
                listed = self.move_listed_files_and_pair(words)
                self.assertIn(self.record, listed)
            with self.subTest(browser=browser, case="unreadable record"):
                self.start(browser)
                self.record.write_bytes(b"{")
                words = self.install(self.current)
                self.assertIn(f"Your browser {NOT_RENEWED}", words)
                listed = self.move_listed_files_and_pair(words)
                self.assertCountEqual(listed, [self.record, self.app / "listing-companion.origin",
                                               self.copy, self.manifest])
        self.record.write_bytes(b"{")
        self.env["XDG_CONFIG_HOME"] = "relative"
        self.assertIn(f"Your browser {NOT_RENEWED}", self.manage("status"))


@unittest.skipUnless(sys.platform == "linux", "The installed manager targets Linux.")
class ManagerReportsEveryFaultOfAPairing(unittest.TestCase):
    def test_a_fault_of_any_kind_is_said_and_does_not_stop_the_installation(self):
        tools = ROOT / "tools"
        with patch.object(sys, "path", [str(tools), *sys.path]):
            spec = importlib.util.spec_from_file_location("linux_install", tools / "distribution/linux_install.py")
            manager = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(manager)
        said = []
        with tempfile.TemporaryDirectory() as work:
            app = Path(work)
            with (patch.object(manager, "read_record", side_effect=RuntimeError("unforeseen")),
                  patch.object(manager, "say", lambda *lines: said.extend(lines)),
                  patch.dict(os.environ, {"HOME": work})):
                manager.renew_or_report_pairing(app, app / "receiver", app / "manager", change=True)
        self.assertIn(f"Your browser {NOT_RENEWED}", said[0])
        self.assertEqual(said[1], "Reason: unforeseen")


if __name__ == "__main__":
    unittest.main()
