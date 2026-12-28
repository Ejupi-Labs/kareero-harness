"""First dispatch, exact inputs and ordinary account for the local receiver visit."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import comparison_package as package
import paired_observer as paired
import local_observer as local


class LocalComparison(unittest.TestCase):
    def test_only_the_original_manual_event_can_run_this_comparison(self):
        ref = "refs/heads/feature/read-the-installed-browser-item-under-its-original-goal"
        revision = "9" * 40
        event = {"ref": ref, "repository": {"full_name": package.REPOSITORY}}
        env = dict(GITHUB_SHA=revision, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF=ref,
                   GITHUB_REPOSITORY=package.REPOSITORY, GITHUB_WORKFLOW_SHA=revision,
                   GITHUB_WORKFLOW_REF=package.REPOSITORY + "/" + paired.WORKFLOW + "@" + ref,
                   GITHUB_RUN_ATTEMPT="1", GITHUB_RUN_ID="129", RUNNER_ENVIRONMENT="github-hosted")
        self.assertEqual(paired.admit_event(env, event, local=True), revision)
        with self.assertRaises(package.PackageFailure):
            paired.admit_event(env, event)
        changes = {"GITHUB_SHA": package.PRODUCT_REVISION, "GITHUB_WORKFLOW_SHA": "7" * 40,
                   "GITHUB_REF": "refs/heads/" + package.BRANCH, "GITHUB_RUN_ATTEMPT": "2",
                   "GITHUB_EVENT_NAME": "push", "RUNNER_ENVIRONMENT": "self-hosted"}
        for key, changed in changes.items():
            with self.subTest(key=key), self.assertRaises(package.PackageFailure):
                paired.admit_event({**env, key: changed}, event, local=True)

    def test_dispatch_has_its_own_scope_without_browser_or_side_effects(self):
        script_dir = Path(__file__).resolve().parent
        workflow = (script_dir.parents[1] / paired.WORKFLOW).read_text()
        other, visit = workflow.split("  installed-local-listing:\n")
        job, browser = visit.split("  paired-today:\n")
        self.assertEqual(other.count("github.ref != 'refs/heads/" + package.LOCAL_BRANCH + "'"), 3)
        self.assertNotIn(package.LOCAL_BRANCH, browser)
        for value in (package.LOCAL_BRANCH, package.PRODUCT_REVISION, paired.LOCAL_OBSERVER[0],
                      "github.event_name == 'workflow_dispatch'", "github.run_attempt == 1",
                      "local_observer.py admit", "test_local_workflow", "test_local_desktop", "test_local_listing"):
            self.assertIn(value, job)
        self.assertEqual(job.count("persist-credentials: false"), 3)
        path = script_dir / "run_local_listing.sh"
        subprocess.run(["bash", "-n", path], check=True)
        launch = path.read_text()
        for forbidden in ("-FirefoxDelivery", "git fetch", "xpi", "RUNNER_ENVIRONMENT=", "upload-artifact",
                          "GITHUB_SHA=", "GITHUB_EVENT_PATH=", "continue-on-error", "secrets.", "|| true"):
            self.assertNotIn(forbidden, job + launch)
        self.assertLess(job.index("test_local_workflow"), job.index("sudo apt-get"))
        self.assertEqual(launch.count("local_observer.py build"), 1)
        self.assertLess(launch.index("local_observer.py stage"), launch.index("run_installed_inbox.sh"))
        self.assertGreater(launch.index("local_observer.py verify-stage"), launch.index("run_installed_inbox.sh"))

    def test_original_and_staged_files_are_both_closed_sets(self):
        source = Path(os.environ["PAIRED_OBSERVER"]) / "desktop-distribution" if "PAIRED_OBSERVER" in os.environ else (
            Path(__file__).resolve().parent.parent / "desktop-distribution")
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp) / "driver"
            local.stage_sources(source, stage)
            local.verify_stage(stage)
            self.assertEqual(set(local.EXPECTED), set(paired.ORIGINAL) | {
                "today_journey.py", "local_desktop.py", "local_listing.py"})
            shell = stage / "run_installed_inbox.sh"
            subprocess.run(["bash", "-n", shell], check=True)
            body = shell.read_text()
            for item in ("PrivateNetwork=yes", "PrivateTmp=yes", "NoNewPrivileges=yes", "ProtectSystem=strict",
                         "userdel", "local_desktop.py", "local_listing.py",
                         "today_journey.py", "summarize", "recover"):
                self.assertIn(item, body)
            for forbidden in ("--firefox", "xpi", "firefox-assets", "serve-listing-preview"):
                self.assertNotIn(forbidden, body)
            for name in ("installed_inbox_receipts.py", "installed_firefox_listing.py", "installed_inbox_check.py"):
                self.assertEqual((stage / name).read_bytes(), (source / name).read_bytes())
            unexpected = stage / "unused"
            unexpected.touch()
            with self.assertRaises(package.PackageFailure):
                local.verify_stage(stage)
            unexpected.unlink()
            file = stage / "local_listing.py"
            file.chmod(0o600)
            file.write_bytes(file.read_bytes() + b"# changed")
            with self.assertRaises(package.PackageFailure):
                local.verify_stage(stage)
