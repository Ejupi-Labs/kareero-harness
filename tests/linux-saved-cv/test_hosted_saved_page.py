"""Independent controls for the hosted ARM64 test artifact contract."""

from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class HostedSavedPageTests(unittest.TestCase):
    def test_job_is_opt_in_first_dispatch_and_publishes_only_two_fixed_paths(self):
        workflow = (ROOT / ".github/workflows/check.yml").read_text(encoding="utf-8")
        self.assertIn("      build_saved_page_verifier:", workflow)
        job = workflow.split("\n  saved-page-verifier-arm64:\n", 1)[1]
        job = job.split("\n  windows-arm64:\n", 1)[0]
        for requirement in (
            "github.event_name == 'workflow_dispatch'", "github.repository == 'Ejupi-Labs/kareero-harness'",
            "github.ref == 'refs/heads/feature/verify-original-saved-cv'", "github.run_attempt == 1",
            "inputs.build_saved_page_verifier", "runs-on: ubuntu-26.04-arm", "persist-credentials: false",
            "npm ci", "npm run build", "--no-default-features", "--locked", "--no-run",
            "CARGO_PROFILE_TEST_DEBUG: '0'", "CARGO_PROFILE_TEST_INCREMENTAL: 'false'",
            "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02",
            "if-no-files-found: error", "retention-days: 1", "github.sha", "github.run_id",
        ):
            with self.subTest(requirement=requirement):
                self.assertIn(requirement, job)
        self.assertNotIn("cache:", job)
        self.assertNotIn("secrets.", job)
        self.assertNotIn("self-hosted", job)
        self.assertEqual([line.strip() for line in job.splitlines() if "/saved-page-verifier-artifact/" in line],
                         ["${{ runner.temp }}/saved-page-verifier-artifact/kareero-saved-page-verifier",
                          "${{ runner.temp }}/saved-page-verifier-artifact/manifest.json"])

    def test_selector_listing_is_exact_and_cannot_be_a_test_result(self):
        from hosted_saved_page import SELECTOR, require_selector

        expected = f"{SELECTOR}: test\n\n1 test, 0 benchmarks\n"
        require_selector(expected)
        for value in (expected + expected, expected.replace(SELECTOR, "unrelated::test"),
                      expected.replace("1 test", "0 tests"), f"test {SELECTOR} ... ok\n"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                require_selector(value)
