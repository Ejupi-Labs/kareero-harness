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
from unittest.mock import Mock, patch

import paired_observer as compare
from comparison_package import PackageFailure, PRODUCT_REVISION, PRODUCT_TREE, BRANCH, REPOSITORY


SOURCE = Path(os.environ.get("PAIRED_OBSERVER", Path(__file__).resolve().parents[1])) / "desktop-distribution"
WORKFLOW = ".github/workflows/linux-desktop.yml"
REVISION = "a" * 40


class BindingEventType(str):
    def __str__(self):
        raise AssertionError("event conversion must not dispatch")


@contextmanager
def imports(directory):
    # Use the staged receipt interpreter, including its original file and browser checks.
    with patch.object(sys, "path", [str(directory), *sys.path]), patch.dict(sys.modules):
        for name in tuple(sys.modules):
            if name.startswith(("installed_", "linux_")) or name in ("today_journey", "question_presentation"):
                del sys.modules[name]
        sys.modules["pyatspi"] = ModuleType("pyatspi")
        sys.modules["pyatspi.appevent"] = ModuleType("pyatspi.appevent")
        sys.modules["pyatspi.appevent"].EventType = BindingEventType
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
        self.assertEqual(len(list(self.stage.iterdir())), 17)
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
        for name in ("installed_firefox_popup.py", "installed_inbox_check.py", "today_journey.py", "question_presentation.py"):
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
            self.assertEqual(receipt["schema"], "paired-today-transfer-v3")
            self.assertEqual(receipt["cleanupOwners"], [])
            self.assertIsNone(verify(schema="paired-today-installed-v1"))
            self.assertIsNone(verify(cleanupIncomplete=True, cleanupOwners=["desktop"]))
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
                                        cleanupIncomplete=True, cleanupOwners=["desktop", "manager"]))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="today-inbox-return"))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="unbounded"))
            self.assertIsNone(verify(observations=prefix, outcome="FAIL", reason="today-linked-evidence",
                                     cleanupIncomplete=1))

    def test_cleanup_owner_receipt_matches_its_exact_stage_and_failure(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (check, assets, _, __):
            pins = {k: "5" * n for k, n in check.PIN_LENGTHS.items()}
            browser = {**assets.REVIEWED, **dict.fromkeys(assets.RUNTIME_DIGESTS, "4" * 64),
                       "firefoxVersion": "153.0", "firefoxBuildId": "20261222000000"}
            receipt = check.new_receipt(pins, firefox_assets=browser)

            def verify(stage, owners, *, incomplete=True, status=0):
                observations = list(check.FIREFOX_VISIT[:check.FIREFOX_VISIT.index(stage) + 1])
                views = [{"width": 960, "height": 700}] * int("first-window" in observations)
                data = {**receipt, "outcome": "FAIL", "reason": "scope-retirement",
                        "observations": observations, "viewports": views,
                        "cleanupIncomplete": incomplete, "cleanupOwners": owners}
                return check.checked_result(data, pins, status, firefox_assets=browser)

            for stage, admitted, forbidden in (
                ("first-window", ["desktop", "manager"], ["pairing", "browser", "fixture"]),
                ("native-pairing-verified", ["manager", "pairing"], ["browser", "fixture"]),
                ("fixture-ready", ["browser", "fixture", "pairing"], []),
            ):
                with self.subTest(stage=stage):
                    self.assertIsNotNone(verify(stage, admitted))
                    for owner in forbidden:
                        self.assertIsNone(verify(stage, [owner]))
            for owners, incomplete in (
                ([], True), (["manager"], False), (["manager", "manager"], True),
                (["manager", "unknown"], True), (["manager", True], True),
                (("manager",), True), ({"manager"}, True), ("manager", True), (["manager"], 1),
            ):
                with self.subTest(owners=owners, incomplete=incomplete):
                    self.assertIsNone(verify("fixture-ready", owners, incomplete=incomplete))
            self.assertIsNone(verify("fixture-ready", ["manager"], status=1))
            self.assertIsNone(verify("fixture-ready", ["manager"], status=False))

    def test_unknown_webkit_summary_requires_the_original_manual_label(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, _, desktop, today):
            row = dict(name=today.MANUAL_EMPTY, role="unknown", text="",
                       states={"VISIBLE", "ENABLED", "SENSITIVE", "FOCUSABLE"})
            self.assertEqual(desktop.controls([row], today.MANUAL_EMPTY, desktop.DISCLOSURES), [row])
            other = today.MANUAL_EMPTY + " other"
            self.assertFalse(desktop.controls([{**row, "name": other}], other, desktop.DISCLOSURES))
            self.assertFalse(desktop.controls([row], today.MANUAL_EMPTY, desktop.BUTTONS))

    def test_paired_xpi_cannot_be_substituted_after_staging(self):
        output = Path(self.temp)
        addon = output / "paired"
        addon.mkdir()
        package = addon / "kareero-firefox-paired.xpi"
        package.write_bytes(b"synthetic-paired-build")
        with self.assertRaises(PackageFailure):
            compare.bind_extension(output, create=False)
        pin = compare.bind_extension(output, create=True)
        self.assertEqual(compare.bind_extension(output, create=False), pin)
        with self.assertRaises(PackageFailure):
            compare.bind_extension(output, create=True)
        package.write_bytes(b"synthetic-paired-other")
        with self.assertRaises(PackageFailure):
            compare.bind_extension(output, create=False)

    def test_retirement_keeps_the_first_refusal_and_never_qualifies_an_incomplete_close(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (check, _, desktop, _):
            application = Path(self.temp) / "application"
            application.write_bytes(b"ordinary desktop")

            def manager():
                owner = desktop.Desktop(application, desktop.sha(application.read_bytes()))
                owner.manager = object()
                return owner

            for problem in (False, RuntimeError("unavailable")):
                for place in ("manager", "process", "startup"):
                    with self.subTest(problem=problem, place=place):
                        owner = manager()
                        failed = check.CheckFailure("window-identity")
                        stopped = lambda process: problem
                        if isinstance(problem, Exception):
                            def stopped(process):
                                raise RuntimeError("retirement")
                        with patch.object(desktop, "force_group", side_effect=stopped):
                            with self.assertRaises(check.CheckFailure) as result:
                                if place == "manager":
                                    try:
                                        raise failed
                                    finally:
                                        owner.__exit__(*sys.exc_info())
                                elif place == "startup":
                                    with patch.object(desktop, "require", side_effect=failed):
                                        owner.__enter__()
                                else:
                                    with (patch.object(desktop.subprocess, "Popen", return_value=SimpleNamespace(pid=45)),
                                          patch.object(desktop, "process_start", side_effect=failed)):
                                        with owner.launch():
                                            self.fail("unavailable desktop opened")
                            self.assertIs(result.exception, failed)
                            self.assertIs(owner.cleanup_incomplete, True)
                            expected = "desktop" if place == "process" else "manager"
                            self.assertEqual(set(owner.cleanup_owners), {expected})
            owner = manager()
            with (patch.object(desktop, "force_group", return_value=False),
                  self.assertRaises(check.CheckFailure) as result):
                owner.__exit__(None, None, None)
            self.assertEqual(result.exception.reason, "scope-retirement")
            self.assertIs(owner.cleanup_incomplete, True)

    def test_process_group_retirement_requires_positive_absence_within_original_budget(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, __, desktop, ___):
            pid = 45
            for error, gone in ((None, False), (ProcessLookupError(), True)):
                with patch.object(desktop.os, "killpg", side_effect=error) as probe:
                    self.assertIs(desktop.group_gone(pid), gone)
                    probe.assert_called_once_with(pid, 0)
            with (patch.object(desktop.os, "killpg", side_effect=PermissionError()),
                  self.assertRaises(PermissionError)):
                desktop.group_gone(pid)

            for retires in (True, False):
                with self.subTest(retires=retires):
                    now = [0.0]
                    process = Mock(pid=pid)
                    process.wait.return_value = 0

                    def advance(seconds):
                        self.assertGreater(seconds, 0)
                        now[0] += seconds
                        self.assertLessEqual(now[0], 6)

                    def group_signal(owner, signal):
                        self.assertEqual(owner, pid)
                        if signal == 0 and retires and now[0] >= 0.1:
                            raise ProcessLookupError

                    clock = SimpleNamespace(monotonic=lambda: now[0], sleep=advance)
                    with (patch.object(desktop, "time", clock),
                          patch.object(desktop.os, "killpg", side_effect=group_signal) as groups):
                        self.assertIs(desktop.force_group(process), retires)
                    self.assertTrue(any(call.args == (pid, 0) for call in groups.call_args_list))
                    self.assertLessEqual(sum(call.kwargs["timeout"] for call in process.wait.call_args_list), 6)

    def test_projection_preserves_every_index_and_drops_incomplete_walks(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, _, desktop, _):
            def node(*children):
                return SimpleNamespace(childCount=len(children), getChildAtIndex=children.__getitem__,
                                       get_process_id=lambda: 17)
            leaf = node()
            root = node(node(), node(leaf))
            registry = SimpleNamespace(getDesktop=lambda _: node(root))
            with (patch.object(desktop.pyatspi, "Registry", registry, create=True),
                  patch.object(desktop, "belongs", return_value=True),
                  patch.object(desktop, "describe", side_effect=lambda n: {"role": "paragraph"})):
                observed = desktop.accessibility(17)
                self.assertEqual([row["path"] for row in observed], [(0,), (0, 0), (0, 1), (0, 1, 0)])
                root.getChildAtIndex(1).getChildAtIndex = lambda _: (_ for _ in ()).throw(RuntimeError("lost row"))
                self.assertEqual(desktop.accessibility(17), [])

    def test_only_the_original_web_details_container_can_supply_disclosure_state(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, _, desktop, _):
            for role, tags, expected in (
                ("details", [], True), ("details", ["tag:div"], False),
                ("panel", ["tag:details"], True), ("section", ["tag:details", "xml-roles:group"], True),
                ("section", ["tag:details", "xml-roles:button"], False),
                ("button", ["tag:details"], False), ("group", ["xml-roles:group"], False),
                ("group", ["tag:summary"], False), ("panel", ["tag:details", "tag:details"], False),
            ):
                with self.subTest(role=role, tags=tags):
                    self.assertIs(desktop.exact_details(role, tags), expected)

    def test_anonymous_panel_requires_explicit_article_semantics(self):
        compare.stage_sources(SOURCE, self.stage)
        with imports(self.stage) as (_, _, desktop, _):
            for attributes, expected in (([], False), (["tag:section"], False), (["tag:article"], True),
                                         (["xml-roles:article"], True), (["xml-roles:article other"], False),
                                         (["tag:article", "xml-roles:button"], False),
                                         (["tag:article", "tag:other"], False)):
                with self.subTest(attributes=attributes):
                    node = SimpleNamespace(getAttributes=lambda: attributes)
                    self.assertIs(desktop.exact_article(node, "section"), expected)
