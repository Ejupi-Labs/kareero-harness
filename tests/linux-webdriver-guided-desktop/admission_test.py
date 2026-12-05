"""Check artifact custody, phase admission and receipt projection."""

from contextlib import closing
from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

import admission
import evidence as ev
import project
from live import RUNTIME_ARCHIVE_SHA, RUNTIME_ELF_SHA


class AdmissionTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.log = Path(directory.name) / "scope.log"
        self.args = SimpleNamespace(driver=Path("tauri-driver"), app_sha="a" * 64, seed_sha="b" * 64,
                                    driver_sha="c" * 64, native_sha="d" * 64, webkit_sha="e" * 64)
        self.interface = {
            "schema": admission.SCHEMA, "outcome": "PASS", "phase": "COMPLETE",
            "revision": ev.REVISION, "tree": ev.TREE, "savedDom": "GOAL_PRESENT", "architecture": "x86_64",
            "transport": "TAURI_DRIVER", "appSha256": self.args.app_sha, "seedSha256": self.args.seed_sha,
            "nativeSha256": self.args.native_sha, "driverSha256": self.args.driver_sha,
            "webkitLibrarySha256": self.args.webkit_sha, "fixtureGoalSha256": "f" * 64,
            "guidedControl": True, "coldRead": True, "normalClose": True, "loopbackOnly": True,
            "modelListenerClosed": True, "modelPosts": 0,
            "ax": "HEADING_SHOWING",
        }

    def write(self, entry, close=True):
        self.log.write_bytes(b"private host output\n" + ev.canonical(entry) + b"\n" +
                             (b"WEBDRIVER_DISPLAY_CLOSED\n" if close else b""))

    def test_exact_interface_admits_with_no_posts(self):
        self.write(self.interface)
        self.assertEqual(admission.require_interface(self.log, self.args), self.interface)

    def test_interface_refuses_incomplete_or_different_artifacts(self):
        for changed in ({"outcome": "INCOMPLETE"}, {"modelPosts": 1}, {"modelPosts": False},
                        {"modelListenerClosed": False},
                        {"driverSha256": "9" * 64}, {"architecture": "aarch64"},
                        {"webkitLibrarySha256": "9" * 64}, {"coldRead": False}, {"extra": "withheld"}):
            with self.subTest(changed=changed):
                self.write({**self.interface, **changed})
                with self.assertRaises((AssertionError, KeyError, ValueError)):
                    admission.require_interface(self.log, self.args)

    def test_listener_closure_receipt_is_required(self):
        interface = self.interface.copy()
        del interface["modelListenerClosed"]
        self.write(interface)
        with self.assertRaises(AssertionError):
            admission.require_interface(self.log, self.args)

    def test_interface_refuses_absent_or_duplicate_handback_and_receipts(self):
        self.write(self.interface, close=False)
        with self.assertRaises(ValueError):
            admission.require_interface(self.log, self.args)
        for extra in (b"WEBDRIVER_DISPLAY_CLOSED\n", ev.canonical(self.interface) + b"\n"):
            self.write(self.interface)
            with self.log.open("ab") as stream:
                stream.write(extra)
            with self.assertRaises((AssertionError, ValueError)):
                admission.require_interface(self.log, self.args)

    def test_failure_projects_only_closed_diagnostics(self):
        self.write({**self.interface, "outcome": "INCOMPLETE", "phase": "SAVED_GOAL_VISIBLE",
                    "savedDom": "STORE_UNAVAILABLE", "other": "private text"}, close=False)
        diagnosis = admission.incomplete(self.log)
        self.assertEqual(diagnosis["phase"], "SAVED_GOAL_VISIBLE")
        self.assertEqual(diagnosis["savedDom"], "STORE_UNAVAILABLE")
        self.assertNotIn("other", diagnosis)

    def live_receipt(self):
        result = {key: "1" * 64 for key in project.DIGESTS}
        return {**result, **project.IDENTITY, "phase": "COMPLETE", "outcome": "PASS", "modelPosts": 1,
                "coldRead": True, "normalClose": True, "workerClosed": True, "loopbackOnly": True,
                "reviewVisible": True, "turnStatus": "COMPLETE",
                "modelSha256": ev.MODEL_SHA, "runtimeArchiveSha256": RUNTIME_ARCHIVE_SHA,
                "runtimeElfSha256": RUNTIME_ELF_SHA,
                "appSha256": self.args.app_sha, "driverSha256": self.args.driver_sha,
                "nativeSha256": self.args.native_sha, "seedSha256": self.args.seed_sha,
                "webkitLibrarySha256": self.args.webkit_sha, "interfaceSha256": ev.digest(self.interface),
                "nativeTool": "PASS", "replyCold": "PASS"}

    def projection(self, status=0):
        return project.project(self.log, status, "2" * 64, "3" * 64, self.interface)

    def test_live_success_requires_close_and_matching_separate_state(self):
        result = self.live_receipt()
        self.write(result)
        self.assertEqual(self.projection()["outcome"], "PASS")
        self.assertEqual(self.projection(status=1)["phase"], "SCOPE_EXIT")
        self.write(result, close=False)
        self.assertEqual(self.projection()["outcome"], "INCOMPLETE")
        for changed in ({"fixtureGoalSha256": self.interface["fixtureGoalSha256"]},
                        {"driverSha256": "9" * 64}, {"interfaceSha256": "9" * 64},
                        {"modelSha256": "9" * 64}, {"workerClosed": False}, {"reviewVisible": False}):
            with self.subTest(changed=changed):
                self.write({**result, **changed})
                with self.assertRaises(AssertionError):
                    self.projection()

    def test_live_failure_hides_extra_fields(self):
        self.write({**project.IDENTITY, "phase": "TURN", "outcome": "INCOMPLETE",
                    "sentinel": "private"}, close=False)
        self.assertEqual(self.projection(status=1)["phase"], "TURN")
        self.assertNotIn("sentinel", self.projection(status=1))

    def test_ledger_creation_is_distinct_from_ambiguous_sessions(self):
        profile = self.log.parent
        path = profile / "goal-agent.sqlite3"
        with closing(sqlite3.connect(path)) as db, db:
            db.execute("CREATE TABLE sessions (goal_id TEXT, revision INTEGER, state TEXT)")
        with self.assertRaises(FileNotFoundError):
            ev.saved_turn(profile, "goal", ())
        with closing(sqlite3.connect(path)) as db, db:
            db.executemany("INSERT INTO sessions VALUES (?, 1, '{}')", [("goal",), ("other",)])
        with self.assertRaises(ValueError):
            ev.saved_turn(profile, "goal", ())


if __name__ == "__main__":
    unittest.main()
