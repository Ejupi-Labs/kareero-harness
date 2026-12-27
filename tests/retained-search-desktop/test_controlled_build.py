"""An ordinary workflow, archive or user session cannot stand in for the trial."""

import json
from pathlib import Path
import re
import unittest

import controlled_build as trial


class ScopeTests(unittest.TestCase):
    def setUp(self):
        self.revision = "a" * 40
        self.env = {
            "GITHUB_REPOSITORY": "Ejupi-Labs/kareero-harness", "GITHUB_REF_TYPE": "branch",
            "GITHUB_REF": "refs/heads/feature/retain-the-first-response-on-the-original-search-budget",
            "GITHUB_WORKFLOW_REF": "Ejupi-Labs/kareero-harness/.github/workflows/historical-desktop.yml@"
                                   "refs/heads/feature/retain-the-first-response-on-the-original-search-budget",
            "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_RUN_ATTEMPT": "1",
            "GITHUB_SHA": self.revision, "GITHUB_WORKFLOW_SHA": self.revision,
            "KAREERO_HISTORICAL_CHECK": "installed-retained-search",
            "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64", "CHECK_ENVIRONMENT": "github-hosted",
        }
        self.counts = dict(windows=4, charges=1, polls=1, arrivals=1, effects=2, references=1)
        self.success = dict(origin="agent", outcome="PASS", counts=self.counts)

    def test_only_the_first_explicit_manual_job_on_the_original_event_is_eligible(self):
        self.assertEqual(trial.admit(self.env), self.revision)
        for key in self.env:
            with self.subTest(key=key):
                for replacement in ("", "other", "2", "0" * 40):
                    with self.assertRaises(trial.TrialFailure):
                        trial.admit({**self.env, key: replacement})
                with self.assertRaises(trial.TrialFailure):
                    trial.admit({k: v for k, v in self.env.items() if k != key})

    def test_same_commit_is_not_enough_for_a_default_job_or_another_branch(self):
        for change in (dict(GITHUB_REF="refs/heads/main"), dict(GITHUB_EVENT_NAME="pull_request"),
                       dict(KAREERO_HISTORICAL_CHECK="guided-arm64"), dict(GITHUB_RUN_ATTEMPT="01"),
                       dict(GITHUB_SHA="a" * 39, GITHUB_WORKFLOW_SHA="a" * 39)):
            with self.assertRaises(trial.TrialFailure):
                trial.admit({**self.env, **change})

    def test_original_window_and_complete_exact_counts_are_mandatory(self):
        raw = json.dumps(self.success).encode()
        self.assertEqual(trial.read_result(raw, "agent", 0), self.counts)
        for status in (1, 70, -9):
            with self.assertRaises(trial.TrialFailure):
                trial.read_result(raw, "agent", status)
        for changed in (dict(origin="opportunities"), dict(outcome="INCOMPLETE"), dict(other="payload"),
                        dict(counts={**self.counts, "unexpected": 1}),
                        *(dict(counts={**self.counts, key: value}) for key in self.counts
                          for value in (0, True, 1.0, "1", self.counts[key] + 1))):
            with self.assertRaises(trial.TrialFailure):
                trial.read_result(json.dumps({**self.success, **changed}).encode(), "agent", 0)

    def test_malformed_or_consumed_scope_cannot_print_untrusted_data(self):
        for raw in (b"", b" ", b'{"outcome":"PASS","outcome":"PASS"}', b'{"reason":"private"}',
                    b" " * 2049 + json.dumps(self.success).encode(), b"\xff", b"[]",
                    json.dumps(self.success).encode().replace(b'"polls": 1', b'"polls": 0, "polls": 1')):
            with self.assertRaises(trial.TrialFailure) as error:
                trial.read_result(raw, "agent", 0)
            self.assertNotIn("private", str(error.exception))

    def test_account_exit_rejects_all_unconfirmed_results_and_reports_only_closed_reasons(self):
        raw = json.dumps(self.success).encode("ascii")
        for code, phase, reason in (
            (61, "desktop-start", "supervisor-unavailable"),
            (62, "desktop-start", "session-unavailable"),
            (63, "reader-result", "missing-report"),
            (64, "reader-result", "unverified-report"),
            (65, "desktop-start", "session-timeout"),
            (66, "retirement", "report-cleanup-unconfirmed"),
            (70, "retirement", "account-cleanup-unconfirmed"),
            (71, "preparation", "account-guard"),
            (72, "preparation", "account-creation"),
            (73, "preparation", "session-staging"),
            (74, "desktop-start", "service-unavailable"),
            (124, "retirement", "account-cleanup-unconfirmed"),
            (-9, "retirement", "account-cleanup-unconfirmed"),
        ):
            for payload in (b"", b"private", raw):
                with self.subTest(code=code), self.assertRaises(trial.TrialFailure) as error:
                    trial.account_result(payload, "agent", code)
                self.assertEqual(error.exception.args, (phase, reason))

    def test_desktop_output_cannot_be_a_receipt_or_repair_a_wrong_exit(self):
        success = json.dumps(self.success).encode("ascii") + b"\n"
        failure = json.dumps(dict(origin="agent", outcome="INCOMPLETE", phase="account",
                                  reason="account-unavailable")).encode("ascii") + b"\n"
        for raw, status in ((success, 1), (failure, 0), (success + success, 0),
                            (success.replace(b'"agent"', b'"opportunities"'), 0),
                            (b"desktop\n" + success, 0), (b"not an object", 1), (b"", 0)):
            with self.assertRaises(trial.TrialFailure) as error:
                trial.account_result(raw, "agent", status)
            self.assertEqual(error.exception.args, ("reader-result", "invalid-receipt"))
        self.assertEqual(trial.account_result(success, "agent", 0), self.counts)
        with self.assertRaises(trial.TrialFailure) as error:
            trial.account_result(failure, "agent", 1)
        self.assertEqual(error.exception.args, ("account", "account-unavailable"))

    def test_account_timeout_leaves_time_for_retirement_and_never_credits_a_reply(self):
        import subprocess
        from unittest.mock import patch
        with patch.object(trial.subprocess, "run", side_effect=subprocess.TimeoutExpired("private", 800)) as run:
            with self.assertRaises(trial.TrialFailure) as error:
                trial.launch_account(["agent", "archive", "revision", "tree", "package", "image"])
        self.assertEqual(error.exception.args, ("retirement", "account-cleanup-unconfirmed"))
        command = run.call_args.args[0]
        self.assertEqual(command[:5], ["timeout", "--signal=TERM", "--kill-after=45s", "720s", "bash"])
        self.assertEqual(run.call_args.kwargs["timeout"], 800)

    def test_private_network_also_isolates_filesystem_services_before_launch(self):
        from unittest.mock import patch
        import installed_trial
        runner = Path(__file__).with_name("run_account.sh").read_text()
        self.assertIn("--property=TemporaryFileSystem=/run:ro", runner)
        with patch.object(installed_trial.os, "listdir", return_value=[]):
            installed_trial.require_private_services()
        for names in (["dbus"], ["systemd"], ["user"], ["ordinary-service"]):
            with patch.object(installed_trial.os, "listdir", return_value=names):
                with self.assertRaises(installed_trial.TrialFailure):
                    installed_trial.require_private_services()

    def test_rehearsal_is_an_explicit_separate_job_with_no_archive_publication(self):
        root = Path(__file__).resolve().parents[2]
        workflow = (root / ".github/workflows/historical-desktop.yml").read_text()
        header, tail = workflow.split("\n  installed-retained-search:\n")
        job = re.split(r"(?m)^  [a-zA-Z_][a-zA-Z0-9_-]*:\s*$", tail, maxsplit=1)[0]
        self.assertIn("          - installed-retained-search\n", header)
        self.assertFalse(header.split("options:\n", 1)[1].startswith("          - installed-retained-search\n"))
        for token in ("github.event_name == 'workflow_dispatch'", "github.run_attempt == 1",
                      "inputs.check == 'installed-retained-search'", "persist-credentials: false",
                      "python3 -B tests/retained-search-desktop/controlled_build.py"):
            self.assertIn(token, job)
        env, steps = job.split("    steps:\n")
        self.assertNotIn("runner.environment", env)
        self.assertEqual(steps.count("          CHECK_ENVIRONMENT: ${{ runner.environment }}"), 2)
        self.assertIn("dbus-update-activation-environment", (root / "tests/retained-search-desktop/installed_trial.py").read_text())
        for token in ("upload-artifact", "actions/cache", "secrets.", "contents: write"):
            self.assertNotIn(token, job)
        runner = (root / "tests/retained-search-desktop/run_account.sh").read_text()
        for guard in ("--uid=", "--gid=", "PrivateNetwork=yes", "PrivateTmp=yes", "ProtectHome=yes",
                      "KillMode=control-group", "NoNewPrivileges=yes", "ProtectSystem=strict", "MemoryMax=",
                      "TasksMax=", "RuntimeMaxSec=660s", "env -i", "userdel", "isolated_report.py",
                      "exec 3>&1 1>/dev/null", "head -c 1025 >&3", "trap cleanup EXIT"):
            self.assertIn(guard, runner)
        self.assertNotIn("$stage/installed_trial.py", runner)
        relay = (root / "tests/retained-search-desktop/isolated_report.py").read_text()
        for guard in ("/usr/bin/xvfb-run", "-nolisten tcp", "/usr/bin/dbus-run-session", "isolated-bus",
                      "stdout=subprocess.DEVNULL", "stderr=subprocess.DEVNULL"):
            self.assertIn(guard, relay)
