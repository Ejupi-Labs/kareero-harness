"""Structural controls for the single manual offline history job."""

from pathlib import Path
import re
import unittest


WORKFLOW = Path(__file__).resolve().parents[2] / ".github/workflows/historical-desktop.yml"
SELECTOR = "offline-retained-history"
BRANCH = "refs/heads/feature/retain-the-first-response-on-the-original-search-budget"


class HostedHistoryWorkflow(unittest.TestCase):
    def setUp(self):
        self.workflow = WORKFLOW.read_text(encoding="utf-8")
        match = re.search(rf"(?ms)^  {SELECTOR}:\n(.*?)(?=^  [a-z][a-z-]+:\n|\Z)", self.workflow)
        self.assertIsNotNone(match, "the offline history job is absent")
        self.job = match[1]

    def test_only_first_manual_dispatch_on_the_original_selected_branch(self):
        before_jobs = self.workflow.split("\njobs:\n", 1)[0]
        self.assertEqual(re.findall(r"^  ([a-z_]+):$", before_jobs.split("\non:\n", 1)[1]
                                   .split("\npermissions:", 1)[0], re.M), ["workflow_dispatch"])
        self.assertEqual(before_jobs.count("          - " + SELECTOR + "\n"), 1)
        for fragment in (
            "github.event_name == 'workflow_dispatch'", "github.repository == 'Ejupi-Labs/kareero-harness'",
            "github.ref == '" + BRANCH + "'", "github.run_attempt == 1",
            "inputs.check == '" + SELECTOR + "'", "runs-on: ubuntu-26.04",
            'test "$CHECK_ENVIRONMENT" = github-hosted', 'test "$RUNNER_OS" = Linux',
            'test "$GITHUB_WORKFLOW_SHA" = "$GITHUB_SHA"', 'ref: ${{ github.sha }}',
            "persist-credentials: false", 'rev-parse --verify HEAD', 'HEAD^{tree}',
        ):
            self.assertIn(fragment, self.job)
        self.assertIn("\npermissions:\n  contents: read\n", before_jobs)
        self.assertRegex(self.job, r"timeout-minutes: [2-4][0-9]\b")
        self.assertNotRegex(self.job, r"upload-artifact|contents: write|id-token: write")

    def test_fetch_precedes_isolation_and_repo_code_is_only_unprivileged(self):
        self.assertIn('rustup which --toolchain 1.96.0 cargo', self.job)
        self.assertIn('rustup which --toolchain 1.96.0 rustc', self.job)
        order = ["verify_history.py", " prepare ", "fetch --locked", "/usr/bin/unshare --net",
                 "/usr/bin/mount -o remount,bind,ro", "/usr/bin/setpriv", "--no-new-privs",
                 "/usr/bin/python3 -EsB", " verify "]
        positions = [self.job.index(part, self.job.index(part_before) + len(part_before))
                     for part_before, part in zip(order, order[1:])]
        self.assertEqual(positions, sorted(positions))
        for fragment in ("--clear-groups", "--bounding-set=-all", "--inh-caps=-all", "--ambient-caps=-all",
                         "/usr/bin/env -i", '--cargo-home "$5"', "CARGO_HOME=", 'test "$uid" -ne 0',
                         ">/dev/null 2>&1"):
            self.assertIn(fragment, self.job)
        self.assertNotRegex(self.job, r"sudo\s+(?:python|cargo|bash\s+tests/)")

    def test_reports_only_closed_evidence_after_independent_cleanup(self):
        for fragment in ("mktemp -d", 'trap finish EXIT', 'rm -rf --one-file-system',
                         "retained-panta-history-v1", '"workflowCleanup"', "GITHUB_WORKSPACE",
                         'test ! -e "$scratch" && test ! -L "$scratch"'):
            self.assertIn(fragment, self.job)
        self.assertRegex(self.job, r'--kill-child(?:=SIGKILL)?\b')
        self.assertNotRegex(self.job, r"\bcat\s+.*(?:report|receipt)")


if __name__ == "__main__":
    unittest.main()
