"""A paired browser gets the receiver of another release. Inert programs under temporary homes."""

import fcntl
import importlib.util
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
import unittest
import unittest.mock

TOOL = Path(__file__).resolve().parents[2] / "tools" / "pair_listing_browser.py"
NAME = "com.ejupilabs.kareero.listing.json"
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
BROWSERS = ("chrome", "firefox")
KINDS = ("executable", "pairing", "manifest")


@unittest.skipUnless(sys.platform == "linux" and platform.machine() in ("x86_64", "aarch64"),
                     "Linux desktop registration")
class ReceiverRenewal(unittest.TestCase):
    def setUp(self):
        spec = importlib.util.spec_from_file_location("pair_listing_browser", TOOL)
        self.tool = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.tool)
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        machine = 62 if platform.machine() == "x86_64" else 183
        header = b"\x7fELF\x02\x01" + bytes(12) + machine.to_bytes(2, "little")
        self.old = self.program("old", header + b"old")
        self.new = self.program("new", header + b"new")

    def program(self, release, data):
        path = self.root / release / "kareero-listing-host"
        path.parent.mkdir(mode=0o700)
        path.write_bytes(data)
        path.chmod(0o700)
        return path

    def cli(self, home, *args, **settings):
        env = {"HOME": str(home), "PATH": os.defpath, "PYTHONDONTWRITEBYTECODE": "1",
               "XDG_DATA_HOME": str(home / "data"), **settings}
        return subprocess.run([sys.executable, TOOL, *args], env=env, text=True,
                              capture_output=True, timeout=20)

    def paired(self, browser="chrome", name="home", **settings):
        home = self.root / name
        home.mkdir(mode=0o700)
        origin = [] if browser == "firefox" else ["--extension-origin", ORIGIN]
        done = self.cli(home, "install", "--browser", browser, "--host", str(self.old), *origin,
                        "--system-root", str(self.root / "no-system"), **settings)
        self.assertEqual(done.returncode, 0, "pairing the fixture failed")
        self.home, self.browser = home, browser
        self.app = home / "data" / "com.ejupilabs.kareero"
        self.record = self.app / "listing-host-install.json"
        self.paths = {"executable": self.app / "native-messaging" / "kareero-listing-host",
                      "pairing": self.app / "listing-companion.origin",
                      "manifest": Path(done.stdout.strip())}
        return home

    def files(self):
        """Every file and link below the home, with its mode and bytes."""
        found = {}
        for path in sorted(self.home.rglob("*")):
            if path.is_symlink():
                found[path] = ("link", os.readlink(path))
            elif path.is_file():
                found[path] = (stat.S_IMODE(path.stat().st_mode), path.read_bytes())
        return found

    def restore(self, files):
        for path in self.files():
            path.unlink()
        for path, (mode, data) in files.items():
            path.write_bytes(data)
            path.chmod(mode)

    def identities(self, *kinds):
        return [(self.paths[kind].stat().st_ino, self.paths[kind].stat().st_mtime_ns) for kind in kinds]

    def refused(self, words, host=None, app=None):
        before = self.files()
        with self.assertRaisesRegex(self.tool.RegistrationError, words):
            self.tool.renew(app or self.app, host or self.new)
        self.assertTrue(self.files() == before, "a refused renewal changed a file")

    def test_only_the_copy_and_the_record_change_and_a_second_run_writes_nothing(self):
        for browser in BROWSERS:
            with self.subTest(browser=browser):
                self.paired(browser, name=browser)
                kept = self.identities("pairing", "manifest")
                before = json.loads(self.record.read_bytes())
                self.assertIs(self.tool.renew(self.app, self.new), True)
                after = json.loads(self.record.read_bytes())
                self.assertTrue(self.paths["executable"].read_bytes() == self.new.read_bytes(), "wrong receiver")
                self.assertEqual(stat.S_IMODE(self.paths["executable"].stat().st_mode), 0o700)
                self.assertTrue(self.identities("pairing", "manifest") == kept, "another file was written")
                self.assertTrue(after["id"] != before["id"], "the record kept its identifier")
                self.assertTrue(after["files"]["executable"] != before["files"]["executable"], "old identity")
                for record in (before, after):
                    del record["id"], record["files"]["executable"]
                self.assertTrue(after == before, "another part of the record changed")
                self.assertFalse(any(path.name.startswith(".kareero") for path in self.home.rglob(".*.install-*")))
                kept = self.identities(*KINDS), self.record.stat().st_ino
                self.assertIs(self.tool.renew(self.app, self.new), False)
                self.assertTrue((self.identities(*KINDS), self.record.stat().st_ino) == kept, "written twice")
                self.assertEqual(self.cli(self.home, "uninstall", "--browser", browser).returncode, 0)

    def test_a_changed_file_mode_or_link_is_refused_and_left(self):
        self.paired()
        intact = self.files()
        for kind in KINDS:
            path = self.paths[kind]
            mode = stat.S_IMODE(path.stat().st_mode)
            for change in ("bytes", "mode", "link"):
                with self.subTest(kind=kind, change=change):
                    if change == "bytes":
                        with path.open("ab") as stream:
                            stream.write(b" ")
                    elif change == "mode":
                        path.chmod(mode | 0o044)
                    else:
                        target = self.root / "elsewhere"
                        path.rename(target)
                        path.symlink_to(target)
                    before = self.files()
                    with self.assertRaises((self.tool.RegistrationError, OSError)):
                        self.tool.renew(self.app, self.new)
                    self.assertTrue(self.files() == before, "a refused renewal changed a file")
                    self.restore(intact)
        self.new.chmod(0o722)
        self.refused("trusted native")

    def test_a_linked_or_shared_folder_of_the_registration_is_refused(self):
        self.paired()
        folder = self.paths["manifest"].parent
        folder.chmod(0o777)
        self.refused("is shared")
        folder.chmod(0o700)
        moved = self.home / "moved"
        folder.rename(moved)
        folder.symlink_to(moved)
        self.refused("is a link")
        with self.assertRaisesRegex(self.tool.RegistrationError, "is a link"):
            self.tool.refuse_linked_folders(self.paths)

    def test_a_linked_or_shared_data_folder_or_folder_of_the_copy_is_refused(self):
        self.paired()
        for folder in (self.app, self.paths["executable"].parent):
            with self.subTest(folder=folder.name):
                folder.chmod(0o777)
                self.refused("is shared")
                folder.chmod(0o700)
                moved = self.home / "moved"
                folder.rename(moved)
                folder.symlink_to(moved)
                self.refused("is a link")
                folder.unlink()
                moved.rename(folder)

    def test_a_pairing_which_is_right_is_left_without_a_word(self):
        self.paired()
        written = self.files()
        folder = self.paths["manifest"].parent
        lock = os.open(self.app, os.O_RDONLY)
        self.addCleanup(os.close, lock)
        fcntl.flock(lock, fcntl.LOCK_EX)
        self.assertIs(self.tool.renew(self.app, self.old), False)
        moved = self.home / "moved"
        folder.rename(moved)
        folder.symlink_to(moved)
        self.assertIs(self.tool.renew(self.app, self.old), False)
        folder.unlink()
        moved.rename(folder)
        self.assertTrue(self.files() == written, "a pairing which is right was changed")

    def test_a_write_which_fails_leaves_no_hidden_file(self):
        self.paired()
        before = self.files()
        real = self.tool.write_new
        for failing in ("kareero-listing-host", "listing-host-install.json"):
            def write(path, data, mode):
                written = real(path, data, mode)
                if path.name.startswith("." + failing):
                    raise OSError("no space")
                return written

            with self.subTest(failing=failing), unittest.mock.patch.object(self.tool, "write_new", write):
                with self.assertRaisesRegex(OSError, "no space"):
                    self.tool.renew(self.app, self.new)
                self.assertTrue(self.files() == before, "a failed write left a file")

    def test_a_record_or_copy_which_cannot_be_read_is_named_in_words(self):
        self.paired()
        intact = self.record.read_bytes()
        value = json.loads(intact)
        badly_typed = {**value, "files": {**value["files"], "executable": [0, 0, 7]}}
        for data in (b"{", b"\xff", self.tool.json_bytes({**value, "id": "x"}), self.tool.json_bytes(badly_typed)):
            with self.subTest(data=len(data)):
                self.record.write_bytes(data)
                self.refused("The record of the pairing is damaged: .*listing-host-install.json")
        self.record.write_bytes(intact)
        copy = self.paths["executable"]
        copy.unlink()
        copy.mkdir()
        self.refused("A folder is where a file belongs: .*kareero-listing-host")

    def test_a_link_in_place_of_a_file_and_an_impossible_path_are_said_in_words(self):
        self.paired()
        for name, path in (("copy", self.paths["executable"]), ("record", self.record)):
            with self.subTest(name=name):
                target = self.root / "elsewhere"
                path.rename(target)
                path.symlink_to(target)
                self.refused(f"A link is where a file belongs: .*{path.name}")
                path.unlink()
                target.rename(path)
        value = json.loads(self.record.read_bytes())
        for character, shown in (("\0", r"\\x00"), ("\ud800", r"\\ud800")):
            with self.subTest(shown=shown):
                self.record.write_bytes(self.tool.json_bytes({**value, "manifestPath": character + value["manifestPath"]}))
                self.refused("listing-host-install.json, names a registration at a path which no file can have: " + shown)
        registration = value["manifestPath"]
        for fault, changed in (("no file can have", "/" + "a" * 256 + registration),
                               ("is not a full path", registration.lstrip("/")),
                               ("is not a full path", "/.." + registration),
                               ("no file can have", "/" + "/".join("a" * 250 for _ in range(17)) + registration),
                               ("is not written in its plain form", "/" + registration),
                               ("is not written in its plain form", "/." + registration),
                               ("is not written in its plain form",
                                registration.replace("/google-chrome/", "//google-chrome/"))):
            with self.subTest(fault=fault):
                self.record.write_bytes(self.tool.json_bytes({**value, "manifestPath": changed}))
                self.refused(f"listing-host-install.json, names a registration at a path which {fault}.*: ")

    def test_a_registration_path_is_judged_as_a_whole_and_as_pairing_writes_it(self):
        self.paired()
        value = json.loads(self.record.read_bytes())
        # The longest path whose hidden file Linux still takes, and one byte more.
        tail = "/google-chrome/NativeMessagingHosts/" + NAME
        longest = self.tool.PATH_BYTES - 1 - len(".") - len(".install-") - len(value["id"])
        for length, accepted in ((longest, True), (longest + 1, False)):
            with self.subTest(accepted=accepted):
                filler = "/a" * ((length - len(tail)) // 2)
                path = filler + "a" * ((length - len(tail)) % 2) + tail
                self.assertEqual(len(path), length)
                self.record.write_bytes(self.tool.json_bytes({**value, "manifestPath": path}))
                if accepted:
                    self.assertEqual(self.tool.read_record(self.record)["manifestPath"], path)
                    with self.assertRaisesRegex(self.tool.RegistrationError, "A file of the pairing is missing"):
                        self.tool.renew(self.app, self.new)
                else:
                    self.refused("names a registration at a path which no file can have: ")
        # A setting may begin with two slashes, and pairing then records them.
        home = self.paired(name="doubled", CHROME_CONFIG_HOME="/" + str(self.root / "set"))
        recorded = json.loads(self.record.read_bytes())["manifestPath"]
        self.assertTrue(recorded.startswith("//"), "the setting was rewritten")
        settings = {"HOME": str(home), "CHROME_CONFIG_HOME": "/" + str(self.root / "set")}
        with unittest.mock.patch.dict(os.environ, settings):
            self.assertIs(self.tool.renew(self.app, self.new), True)

    def test_the_folder_of_the_old_copy_is_flushed_before_the_record_is_replaced(self):
        self.paired()
        copy = self.paths["executable"]
        calls = []
        unlink, flush, replace = Path.unlink, self.tool.flush_directory, os.replace

        def removing(path, *args, **kwargs):
            calls.append(("remove", path))
            unlink(path, *args, **kwargs)

        def flushing(path):
            calls.append(("flush", path))
            flush(path)

        def replacing(source, target):
            calls.append(("replace", target))
            replace(source, target)

        with (unittest.mock.patch.object(Path, "unlink", removing),
              unittest.mock.patch.object(self.tool, "flush_directory", flushing),
              unittest.mock.patch.object(self.tool.os, "replace", replacing)):
            self.assertIs(self.tool.renew(self.app, self.new), True)
        removed, replaced = calls.index(("remove", copy)), calls.index(("replace", self.record))
        self.assertLess(removed, replaced)
        self.assertTrue(("flush", copy.parent) in calls[removed:replaced], "no flush between removal and record")

    def test_a_copied_data_folder_and_another_registration_text_are_refused(self):
        self.paired()
        copy = self.home / "copied" / "com.ejupilabs.kareero"
        copy.parent.mkdir(mode=0o700)
        shutil.copytree(self.app, copy)
        self.refused("does not fit", app=copy)
        manifest = self.paths["manifest"]
        manifest.write_bytes(manifest.read_bytes().replace(b"Review a browser listing", b"Other words"))
        record = json.loads(self.record.read_bytes())
        record["files"]["manifest"][2] = self.tool.hashlib.sha256(manifest.read_bytes()).hexdigest()
        self.record.write_bytes(self.tool.json_bytes(record))
        self.refused("does not fit")

    def test_a_missing_copy_is_written_and_a_missing_registration_is_refused(self):
        self.paired()
        self.paths["executable"].unlink()
        self.assertIs(self.tool.renew(self.app, self.old), True)
        self.assertTrue(self.paths["executable"].read_bytes() == self.old.read_bytes(), "wrong receiver")
        for kind in ("manifest", "pairing"):
            with self.subTest(kind=kind):
                saved = self.files()
                self.paths[kind].unlink()
                self.refused("A file of the pairing is missing")
                self.restore(saved)

    def test_nothing_paired_creates_nothing(self):
        app = self.root / "nobody" / "com.ejupilabs.kareero"
        self.assertIs(self.tool.renew(app, self.new), False)
        self.assertFalse(app.parent.exists())

    def test_the_data_folder_is_waited_for_and_not_for_ever(self):
        self.paired()
        lock = os.open(self.app, os.O_RDONLY)
        self.addCleanup(os.close, lock)
        fcntl.flock(lock, fcntl.LOCK_EX)
        self.refused("Close Kareero")
        release = threading.Timer(0.1, fcntl.flock, (lock, fcntl.LOCK_UN))
        release.start()
        self.addCleanup(release.join)
        self.assertIs(self.tool.renew(self.app, self.new), True)

    def test_the_registration_is_found_without_the_setting_of_the_pairing(self):
        config = self.root / "set elsewhere"
        self.paired(CHROME_CONFIG_HOME=str(config))
        self.assertTrue(self.paths["manifest"].is_relative_to(config))
        self.assertIs(self.tool.renew(self.app, self.new), True)

    def test_a_damaged_identity_is_refused_by_renewal_pairing_and_unpairing(self):
        self.paired()
        intact = self.record.read_bytes()
        for key, value in (("id", 7), ("browser", ["chrome"]), ("origin", 7), ("manifestPath", 7),
                           ("manifestPath", str(self.home / "other.json"))):
            with self.subTest(key=key, value=type(value).__name__):
                self.record.write_bytes(self.tool.json_bytes({**json.loads(intact), key: value}))
                self.refused("Invalid installation identity")
                for action in (["install", "--host", str(self.old), "--extension-origin", ORIGIN,
                                "--system-root", str(self.root / "no-system")], ["uninstall"]):
                    done = self.cli(self.home, *action, "--browser", "chrome")
                    self.assertEqual(done.returncode, 1)
                    self.assertTrue(done.stderr.strip() == "Invalid installation identity.", "another refusal")

    def stopped(self, operations, host):
        """Renew in a process which dies before one of its file operations, as if it was killed."""
        child = os.fork()
        if child == 0:
            code = 1
            try:
                count = 0

                def counted(name, real):
                    def call(*args, **kwargs):
                        nonlocal count
                        if name != "open" or args[1] & os.O_CREAT:
                            if count == operations:
                                os._exit(77)
                            count += 1
                        return real(*args, **kwargs)
                    return call

                for name in ("open", "link", "unlink", "replace", "fsync", "fchmod"):
                    setattr(os, name, counted(name, getattr(os, name)))
                self.tool.renew(self.app, host)
                code = 0
            finally:
                os._exit(code)
        status = os.waitstatus_to_exitcode(os.waitpid(child, 0)[1])
        self.assertIn(status, (0, 77))
        return status == 77

    def heals(self):
        """From the files as they are, unpairing and a further renewal both give a working state."""
        stopped = self.files()
        # Unpairing removes all but the hidden files which were still being prepared.
        record = self.tool.read_record(self.record)
        paths = {**self.paths}
        self.tool.uninstall(self.record, paths, record)
        self.assertFalse(any(os.path.lexists(path) for path in (self.record, *paths.values())), "left behind")
        for host in (self.new, self.old):
            self.restore(stopped)
            self.tool.renew(self.app, host)
            self.assertTrue(self.paths["executable"].read_bytes() == host.read_bytes(), "wrong receiver")
            record = self.tool.read_record(self.record)
            self.assertTrue(all(current for current, _ in self.tool.check_inventory(paths, record).values()))
        self.restore(stopped)

    def test_a_stop_before_any_file_operation_and_a_second_stop_can_be_healed(self):
        for browser in BROWSERS:
            with self.subTest(browser=browser):
                self.paired(browser, name=browser)
                intact = self.files()
                first = 0
                while True:
                    self.restore(intact)
                    if not self.stopped(first, self.new):
                        break
                    self.heals()
                    once = self.files()
                    for host in (self.new, self.old):
                        second = 0
                        while self.stopped(second, host):
                            self.heals()
                            self.restore(once)
                            second += 1
                        self.restore(once)
                    first += 1
                # Writing two files, removing the old copy, the rename and the link.
                self.assertGreater(first, 10)


if __name__ == "__main__":
    unittest.main()
