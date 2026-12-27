"""Offline admission, staged-source and receipt controls for the Today comparison."""

from contextlib import contextmanager
import importlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import patch

import paired_observer as compare
from comparison_package import PackageFailure, PRODUCT_REVISION, PRODUCT_TREE, BRANCH, REPOSITORY


SOURCE = Path(os.environ.get("PAIRED_OBSERVER", Path(__file__).resolve().parents[1])) / "desktop-distribution"
WORKFLOW = ".github/workflows/linux-desktop.yml"
REVISION = "a" * 40


@contextmanager
def imports(directory):
    # Use the staged receipt interpreter, including its original file and browser checks.
    with patch.object(sys, "path", [str(directory), *sys.path]), patch.dict(sys.modules):
        for name in tuple(sys.modules):
            if name.startswith(("installed_", "linux_")) or name == "today_journey":
                del sys.modules[name]
        sys.modules["pyatspi"] = ModuleType("pyatspi")
        sys.modules["gi.repository"] = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        yield tuple(importlib.import_module(name) for name in (
            "installed_inbox_check", "installed_firefox_assets", "installed_desktop_window", "today_journey"))


class ComparisonControls(unittest.TestCase):
    def setUp(self):
        self.temp = self.enterContext(tempfile.TemporaryDirectory())
        self.stage = Path(self.temp) / "observer"

    def test_only_the_reviewed_manual_workflow_can_compare(self):
        ref = "refs/heads/" + BRANCH
        env = dict(GITHUB_REPOSITORY=REPOSITORY, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF=ref,
                   GITHUB_SHA=REVISION, GITHUB_WORKFLOW_SHA=REVISION, GITHUB_RUN_ATTEMPT="1",
                   GITHUB_WORKFLOW_REF=REPOSITORY + "/" + WORKFLOW + "@" + ref,
                   RUNNER_ENVIRONMENT="github-hosted", GITHUB_RUN_ID="101")
        event = {"ref": BRANCH, "repository": {"full_name": REPOSITORY}}
        self.assertEqual(compare.admit_event(env, event), REVISION)
        for key in env:
            with self.subTest(key=key), self.assertRaises(PackageFailure):
                compare.admit_event({**env, key: "wrong"}, event)
        for wrong in ({}, {"ref": "main"}, {"repository": {"full_name": "owner/fork"}}):
            with self.assertRaises(PackageFailure):
                compare.admit_event(env, {**event, **wrong} if wrong else wrong)

    def test_stage_is_closed_over_pinned_files_and_exact_edits(self):
        compare.stage_sources(SOURCE, self.stage)
        compare.verify_stage(self.stage)
        self.assertEqual(len(list(self.stage.iterdir())), 16)
        driver = (self.stage / "run_installed_inbox.sh").read_text()
        self.assertEqual(subprocess.run(["bash", "-n"], input=driver, text=True).returncode, 0)
        self.assertIn("verify-stage", driver)
        self.assertIn("PrivateNetwork=yes", driver)
        self.assertIn("NoNewPrivileges=yes", driver)
        self.assertIn("today_journey.py", driver)
        self.assertNotIn("recover-a-firefox-listing-in-the-chosen-goal", driver)
        with self.assertRaises(PackageFailure):
            compare.stage_sources(SOURCE, self.stage)
        file = self.stage / "unknown.py"
        file.write_text("pass")
        with self.assertRaises(PackageFailure):
            compare.verify_stage(self.stage)
        file.unlink()
        for name in ("installed_firefox_popup.py", "installed_inbox_check.py", "today_journey.py"):
            target = self.stage / name
            actual = target.read_bytes()
            target.unlink()
            target.write_bytes(actual + b"\n")
            with self.assertRaises(PackageFailure):
                compare.verify_stage(self.stage)
            target.write_bytes(actual)
        missing = self.stage / "installed_firefox_listing.py"
        missing.unlink()
        with self.assertRaises(PackageFailure):
            compare.verify_stage(self.stage)
        missing.symlink_to(SOURCE / missing.name)
        with self.assertRaises(PackageFailure):
            compare.verify_stage(self.stage)

    def test_rejects_changed_input_and_ambiguous_substitution(self):
        with self.assertRaises(PackageFailure):
            compare.adapt("installed_firefox_assets.py", b"unreviewed")
        for value in ("none", "first first"):
            with self.assertRaises(PackageFailure):
                compare.replace_one(value, "first", "second")

    def test_four_desktop_lifetimes_and_one_real_browser_receipt(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (check, assets, desktop, today):
            self.assertEqual(assets.REVIEWED["extensionRevision"], compare.EXTENSION[0])
            self.assertEqual(assets.REVIEWED["extensionTree"], compare.EXTENSION[1])
            self.assertEqual(check.FIREFOX_VISIT[4:-1], today.STEPS)
            self.assertEqual(check.FIREFOX_VISIT.count("firefox-send-activated"), 1)
            self.assertTrue(today.EXTRA_FAILURES <= check.FIREFOX_FAILURES)
            self.assertNotIn("firefox-original-editor-opened", check.FIREFOX_VISIT)
            pins = {k: "5" * n for k, n in check.PIN_LENGTHS.items()}
            pins.update(sourceRevision=PRODUCT_REVISION, tree=PRODUCT_TREE)
            browser = {**assets.REVIEWED, **dict.fromkeys(assets.RUNTIME_DIGESTS, "4" * 64),
                       "firefoxVersion": "153.0", "firefoxBuildId": "20261222000000"}
            receipt = check.new_receipt(pins, firefox_assets=browser)
            receipt.update(reason="complete", outcome="PASS", permissionReturn="fresh-read",
                           recordsSha256="b" * 64, observations=list(check.FIREFOX_VISIT),
                           viewports=[{"width": 960, "height": 700}] * 4)

            def verify(status=0, **changes):
                return check.checked_result({**receipt, **changes}, pins, status, firefox_assets=browser)

            self.assertEqual(verify(), receipt)
            self.assertEqual(receipt["schema"], "paired-today-installed-v1")
            self.assertIsNone(verify(cleanupIncomplete=True))
            self.assertIsNone(verify(status=97))
            self.assertIsNone(verify(viewports=receipt["viewports"][:-1]))
            self.assertIsNone(verify(browser={**browser, "extensionRevision": "b" * 40}))
            self.assertIsNone(verify(recordsSha256=None))
            for missing in ("firefox-send-activated", "deferred-with-focus", "first-records-verified",
                            "pending-after-restart", "linked-to-earlier-goal", "only-owner-changed",
                            "newer-goal-empty", "original-listing-reopened", "pairing-removed"):
                with self.subTest(missing=missing):
                    self.assertIsNone(verify(observations=[s for s in check.FIREFOX_VISIT if s != missing]))
            prefix = list(check.FIREFOX_VISIT[:check.FIREFOX_VISIT.index("original-listing-reopened")])
            self.assertIsNotNone(verify(observations=prefix, outcome="FAIL", reason="today-linked-evidence",
                                        cleanupIncomplete=True))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="today-inbox-return"))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="unbounded"))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="today-linked-evidence",
                                     cleanupIncomplete=1))

    def test_unknown_webkit_summary_requires_the_original_manual_label(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, _, desktop, today):
            row = dict(name=today.MANUAL_EMPTY, role="unknown", text="",
                       states={"VISIBLE", "ENABLED", "SENSITIVE", "FOCUSABLE"})
            self.assertEqual(desktop.controls([row], today.MANUAL_EMPTY, desktop.DISCLOSURES), [row])
            other = today.MANUAL_EMPTY + " other"
            self.assertFalse(desktop.controls([{**row, "name": other}], other, desktop.DISCLOSURES))
            self.assertFalse(desktop.controls([row], today.MANUAL_EMPTY, desktop.BUTTONS))
