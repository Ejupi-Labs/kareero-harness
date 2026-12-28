"""Verify the comparison remains confined to the manual branch."""

from pathlib import Path
import subprocess
import unittest

from comparison_package import BRANCH, PRODUCT_REVISION, REPOSITORY
from paired_observer import OBSERVER, EXTENSION, WORKFLOW

ROOT = Path(__file__).resolve().parents[2]


class ComparisonWorkflow(unittest.TestCase):
    def test_isolated_manual_checkout_is_not_an_ordinary_qualification(self):
        source = (ROOT / WORKFLOW).read_text()
        self.assertIn("permissions:\n  contents: read\n", source)
        self.assertEqual(source.count("  paired-today:\n"), 1)
        ordinary, job = source.split("  paired-today:\n")
        self.assertEqual(ordinary.count("github.ref != 'refs/heads/" + BRANCH + "'"), 3)
        for required in ("github.event_name == 'workflow_dispatch'", "github.run_attempt == 1",
                         "github.repository == '" + REPOSITORY + "'",
                         "github.ref == 'refs/heads/" + BRANCH + "'", "runs-on: ubuntu-26.04",
                         "ref: " + PRODUCT_REVISION, "ref: " + OBSERVER[0],
                         "path: comparison", "path: product", "path: observer", "paired_observer.py admit"):
            self.assertIn(required, job)
        self.assertIn("test_firefox_decision", job)
        self.assertEqual(job.count("persist-credentials: false"), 3)
        self.assertEqual(job.count("run_comparison.sh"), 1)
        self.assertNotIn("upload-artifact", job)
        self.assertNotIn("secrets.", job)
        self.assertNotIn("continue-on-error", job)
        self.assertNotIn("github.event.inputs", job)
        self.assertLess(job.index("paired_observer.py admit"), job.index("sudo apt-get"))
        self.assertLess(job.index("unittest"), job.index("run_comparison.sh"))

    def test_rebuild_once_and_preserve_the_real_event(self):
        path = ROOT / "tests" / "paired-today" / "run_comparison.sh"
        self.assertEqual(subprocess.run(["bash", "-n", path]).returncode, 0)
        script = path.read_text()
        for pin in (*EXTENSION, PRODUCT_REVISION):
            self.assertIn(pin, script)
        for forbidden in ("GITHUB_SHA=", "GITHUB_EVENT_PATH=", "git push", "curl ", "|| true", "tee ", "set -x"):
            self.assertNotIn(forbidden, script)
        for expected in ("GIT_CONFIG_NOSYSTEM=1", "-c credential.helper=", "GIT_TERMINAL_PROMPT=0",
                         "https://github.com/Ejupi-Labs/kareero-browser-extension.git", "-FirefoxDelivery",
                         "trap cleanup EXIT", "paired_observer.py verify-stage"):
            self.assertIn(expected, script)
        self.assertEqual(script.count("run_installed_inbox.sh"), 1)
        self.assertEqual(script.count("for visit in review driver; do"), 1)
        self.assertIn('bash "$output/$visit/run_installed_inbox.sh"', script)
        self.assertIn('if [[ $status != 0 ]]; then exit "$status"; fi', script)
        self.assertEqual(script.count("comparison_package.py"), 1)
        self.assertLess(script.index("paired_observer.py admit"), script.index("comparison_package.py"))
        self.assertLess(script.index("comparison_package.py"), script.index("paired_observer.py stage"))
        self.assertLess(script.index("paired_observer.py stage"), script.index("run_installed_inbox.sh"))
        self.assertLess(script.index("run_installed_inbox.sh"), script.index("paired_observer.py verify-stage"))
