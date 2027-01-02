"""Pair a browser which is installed as a Snap or a Flatpak, in invented systems and homes."""

import importlib.util
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


TOOLS = Path(__file__).resolve().parents[2] / "tools"
TOOL = TOOLS / "pair_listing_browser.py"
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
PACKAGES = (("chrome", "Flatpak", "com.google.Chrome"), ("chromium", "Snap", "chromium"),
            ("chromium", "Flatpak", "org.chromium.Chromium"), ("edge", "Flatpak", "com.microsoft.Edge"),
            ("firefox", "Snap", "firefox"), ("firefox", "Flatpak", "org.mozilla.firefox"))
CONFIRMED = "The connection is confirmed when a first listing arrives in the Browser inbox."


def load(name, path):
    with patch.object(sys, "path", [str(TOOLS), *sys.path]), patch.object(sys, "dont_write_bytecode", True):
        spec = importlib.util.spec_from_file_location(name, path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


def put(path, text="", mode=0o600):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(mode)


@unittest.skipUnless(sys.platform == "linux" and platform.machine() in ("x86_64", "aarch64"),
                     "Linux desktop registration")
class SandboxedBrowsers(unittest.TestCase):
    def setUp(self):
        self.tool = load("pair_listing_browser", TOOL)
        self.start()

    def start(self):
        """A new home and a new system, both empty, and a PATH of their own."""
        root = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="sandboxed-"))).resolve()
        self.home, self.system, self.commands = root / "home", root / "system", root / "commands"
        self.home.mkdir(mode=0o700)
        self.commands.mkdir()
        self.env = {"HOME": str(self.home), "PATH": str(self.commands), "PYTHONDONTWRITEBYTECODE": "1"}
        self.host = root / "kareero-listing-host"
        # An inert header. No test starts it.
        machine = 62 if platform.machine() == "x86_64" else 183
        self.host.write_bytes(b"\x7fELF\x02\x01" + bytes(12) + machine.to_bytes(2, "little"))
        self.host.chmod(0o700)

    def package(self, kind, name, below=None):
        below = below or self.system / ("snap" if kind == "Snap" else "var/lib/flatpak/app")
        (below / name / "current").mkdir(parents=True)

    def firefox(self, folder, version=None):
        put(folder / "libxul.so")
        if version:
            put(folder / "platform.ini", f"[Build]\nMilestone={version}\n")

    def run_tool(self, *args):
        return subprocess.run([sys.executable, "-B", str(TOOL), *args], env=self.env, text=True,
                              capture_output=True, timeout=20)

    def pair(self, browser, *more):
        origin = [] if browser == "firefox" else ["--extension-origin", ORIGIN]
        return self.run_tool("install", "--browser", browser, "--host", str(self.host), *origin,
                             "--system-root", str(self.system), *more)

    def files(self):
        return {path: path.read_bytes() if path.is_file() else None for path in self.home.rglob("*")}

    def says(self, words, *parts):
        for number, part in enumerate(parts):
            self.assertTrue(part in words, f"expected sentence {number} is not there")

    def paired(self, done, *parts):
        self.assertEqual(done.returncode, 0, "pairing failed")
        self.says(done.stderr, *parts)
        self.assertTrue(done.stderr.endswith(CONFIRMED + "\n"), "the last sentence is another")

    def test_a_browser_which_is_only_in_a_sandbox_is_refused_and_nothing_is_written(self):
        for browser, kind, name in PACKAGES:
            with self.subTest(browser=browser, kind=kind):
                self.start()
                self.package(kind, name)
                done = self.pair(browser)
                self.assertEqual((done.returncode, done.stdout), (1, ""))
                self.assertTrue(self.files() == {}, "the home folder changed")
                shown = browser.capitalize()
                self.says(done.stderr, f"Nothing was paired. The only {shown} found on this computer is a {kind},",
                          {"chrome": "Install Google Chrome from https://www.google.com/chrome/ as a deb or rpm",
                           "chromium": "Use Google Chrome instead. Install Google Chrome",
                           "edge": "Install Microsoft Edge from" if platform.machine() == "x86_64"
                                   else "Use Google Chrome instead.",
                           "firefox": "Mozilla's own package (deb or rpm), not the Snap or the Flatpak"}[browser])
                self.assertFalse("Unpair" in done.stderr, "there is nothing to unpair")
                self.assertTrue(done.stderr.endswith(
                    f"If you use another {shown}, which is neither a Snap nor a Flatpak, "
                    "run this command again with --not-sandboxed.\n"), "the way on is not the last thing")

    def test_both_kinds_are_named(self):
        self.package("Snap", "firefox")
        self.package("Flatpak", "org.mozilla.firefox")
        self.says(self.pair("firefox").stderr,
                  "The only copies of Firefox found on this computer are a Snap and a Flatpak,")

    def test_a_package_is_found_in_each_of_its_places(self):
        self.env["XDG_DATA_HOME"] = str(self.home / "data")
        self.env["FLATPAK_USER_DIR"] = str(self.home / "chosen")
        for kind, below in (("Snap", self.system / "var/lib/snapd/snap"),
                            ("Flatpak", self.home / ".local/share/flatpak/app"),
                            ("Flatpak", self.home / "data/flatpak/app"), ("Flatpak", self.home / "chosen/app")):
            with self.subTest(kind=kind, below=below.parent.name):
                name = "firefox" if kind == "Snap" else "org.mozilla.firefox"
                self.package(kind, name, below)
                self.says(self.pair("firefox").stderr, f"is a {kind},")
                (below / name / "current").rmdir()
        self.paired(self.pair("firefox"))

    def test_with_an_ordinary_copy_too_pairing_works_and_names_its_folder(self):
        cases = (("firefox", "usr/lib/firefox"), ("firefox", "usr/lib64/firefox"),
                 ("firefox", "usr/lib/firefox-esr"), ("firefox", "usr/lib/firefox-beta"),
                 ("firefox", "usr/lib/firefox-devedition"), ("firefox", "usr/lib/firefox-nightly"),
                 ("firefox", "opt/firefox"), ("chrome", "opt/google/chrome"), ("edge", "opt/microsoft/msedge"),
                 ("chromium", "usr/lib/chromium"), ("chromium", "usr/lib64/chromium-browser"))
        programs = {"opt/google/chrome": "chrome", "opt/microsoft/msedge": "msedge",
                    "usr/lib/chromium": "chromium", "usr/lib64/chromium-browser": "chromium-browser"}
        for browser, folder in cases:
            with self.subTest(folder=folder):
                self.start()
                for _, kind, name in (entry for entry in PACKAGES if entry[0] == browser):
                    self.package(kind, name)
                if browser == "firefox":
                    self.firefox(self.system / folder, "162.0.2")
                else:
                    put(self.system / folder / programs[folder])
                self.paired(self.pair(browser), f"{browser.capitalize()} in {self.system / folder} is paired.",
                            f"send listings from the {browser.capitalize()} in {self.system / folder}.")

    def test_a_firefox_of_path_counts_and_the_command_which_starts_the_snap_does_not(self):
        self.package("Snap", "firefox")
        put(self.commands / "firefox", "#!/bin/sh\n", 0o700)
        self.assertEqual(self.pair("firefox").returncode, 1)
        (self.commands / "firefox").unlink()
        folder = self.home.with_name("unpacked")
        self.firefox(folder, "162.0.2")
        put(folder / "firefox", "", 0o700)
        for command in ("firefox", "firefox-esr", "firefox-beta", "firefox-devedition", "firefox-nightly"):
            with self.subTest(command=command):
                (self.commands / command).symlink_to(folder / "firefox")
                self.paired(self.pair("firefox"), f"Firefox in {folder} is paired.")
                (self.commands / command).unlink()

    def test_a_firefox_which_is_too_old_for_the_add_on_is_not_a_copy_to_use(self):
        self.package("Flatpak", "org.mozilla.firefox")
        old = self.system / "usr/lib/firefox-esr"
        self.firefox(old, "140.12.0")
        done = self.pair("firefox")
        self.assertEqual(done.returncode, 1)
        self.says(done.stderr, f"the Firefox in {old} is older than 153,", "Install Firefox 153 or newer",
                  "If you use another Firefox 153 or newer,")
        self.firefox(self.system / "usr/lib/firefox", "153.0")
        self.paired(self.pair("firefox"), f"Firefox in {self.system / 'usr/lib/firefox'} is paired.")

    def test_an_old_firefox_without_a_sandboxed_one_pairs_as_before(self):
        self.firefox(self.system / "usr/lib/firefox-esr", "140.12.0")
        done = self.pair("firefox")
        self.assertEqual((done.returncode, done.stderr), (0, CONFIRMED + "\n"))

    def test_not_sandboxed_pairs_and_unpairing_never_looks(self):
        for browser, kind, name in PACKAGES:
            with self.subTest(browser=browser, kind=kind):
                self.start()
                self.package(kind, name)
                self.paired(self.pair(browser, "--not-sandboxed"),
                            f"Paired for the {browser.capitalize()} you use outside a Snap or Flatpak.",
                            f"does not support the {kind} found on this computer yet.")
                done = self.run_tool("uninstall", "--browser", browser)
                self.assertEqual((done.returncode, done.stderr), (0, ""))

    def test_a_refusal_with_a_pairing_says_that_it_was_not_changed(self):
        cases = (("firefox", "firefox", "Then add Kareero Listing Inbox to that Firefox. You do not need to pair again."),
                 ("chrome", "chrome", "Unpair the paired Chrome first, with --browser chrome."),
                 ("chromium", "chromium", "Unpair the paired Chromium first, with --browser chromium."),
                 ("firefox", "chrome", "Unpair the paired Chrome first, with --browser chrome."))
        for asked, recorded, advice in cases:
            with self.subTest(asked=asked, recorded=recorded):
                self.start()
                self.assertEqual(self.pair(recorded).returncode, 0)
                for browser, kind, name in PACKAGES:
                    if browser == asked:
                        self.package(kind, name)
                before = self.files()
                done = self.pair(asked)
                self.assertEqual(done.returncode, 1)
                self.says(done.stderr, "The existing pairing was not changed.", advice)
                self.assertFalse("Nothing was paired" in done.stderr, "a pairing exists")
                self.assertTrue(self.files() == before, "a file changed")

    def test_one_supported_entry_changes_only_that_package(self):
        self.package("Snap", "firefox")
        self.package("Snap", "chromium")
        table = {**self.tool.SANDBOXED_PACKAGES, ("firefox", "Snap"): ("firefox", True)}
        with patch.object(self.tool, "SANDBOXED_PACKAGES", table), patch.dict(os.environ, self.env, clear=True):
            self.assertIsNone(self.tool.sandboxed_browser("firefox", self.system))
            self.assertTrue(self.tool.sandboxed_browser("chromium", self.system)["only"], "chromium changed")

    def test_no_edge_is_advised_on_arm64(self):
        with patch.object(self.tool.platform, "machine", lambda: "aarch64"):
            words = self.tool.next_steps("edge", None)
        self.says(words, "Use Google Chrome instead.", "pair it with --browser chrome and the ID shown there.")
        self.assertFalse("Microsoft" in words, "Microsoft offers none there")

    def test_a_manager_which_does_not_know_the_option_is_not_given_it(self):
        manager = load("linux_install", TOOLS / "distribution/linux_install.py")
        self.package("Snap", "firefox")
        record = {"browser": "firefox", "manifestPath": str(
            self.home / ".mozilla/native-messaging-hosts/com.ejupilabs.kareero.listing.json")}
        for text, carried in (("--not-sandboxed", True), ("an earlier manager", False)):
            with self.subTest(carried=carried):
                put(self.commands / "manager", text)
                with patch.dict(os.environ, self.env, clear=True):
                    command = manager.pairing_commands(record, self.commands / "manager", self.system)[1]
                self.assertEqual(" --not-sandboxed" in command, carried)


if __name__ == "__main__":
    unittest.main()
