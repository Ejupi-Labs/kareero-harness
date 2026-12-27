"""Guard the separate application build and exact native reader controls."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "check.yml"


class OrdinarySavedPageBuild(unittest.TestCase):
    def setUp(self):
        workflow = WORKFLOW.read_text(encoding="utf-8")
        self.assertEqual(workflow.count("\n  ordinary-saved-pages-arm64:\n"), 1)
        self.job = workflow.split("\n  ordinary-saved-pages-arm64:\n")[1]
        self.assertNotRegex(self.job, r"\n  \S")
        self.assertIn("permissions:\n  contents: read\n\njobs:", workflow)

    def test_isolated_target_uses_only_the_reviewed_source(self):
        conditions = self.job.split("    if: >-\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertEqual(" ".join(conditions.split()), (
            "github.event_name == 'push' && github.repository == 'Ejupi-Labs/kareero-harness' && "
            "github.ref == 'refs/heads/feature/view-the-original-saved-word-pages'"
        ))
        for required in ("runs-on: ubuntu-26.04-arm", "timeout-minutes: 50", "ref: ${{ github.sha }}",
                         'test "$(uname -m)" = aarch64', 'test "$(git rev-parse HEAD)" = "$GITHUB_SHA"',
                         "persist-credentials: false", "package-manager-cache: false", "npm ci", "npm run build"):
            self.assertIn(required, self.job)
        self.assertEqual(re.findall(r"^      - uses: (.*)$", self.job, re.M), [
            "actions/checkout@d23441a48e516b6c34aea4fa41551a30e30af803 # v6",
            "actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38 # v6",
        ])
        for denied in ("upload-artifact", "secrets.", "inputs.", "self-hosted", "permissions:", "workflow_dispatch",
                       "actions/cache", "cache: npm", "cargo run", "cargo install", "tauri build", "--all-features"):
            self.assertNotIn(denied, self.job)

    def test_optional_application_build_is_separate_from_the_seven_exact_controls(self):
        options = "--manifest-path src-tauri/Cargo.toml --locked --package kareero --lib"
        application = options + " --bin kareero --features cv-inspection-workspace"
        self.assertIn("cargo clippy " + application + " -- -D warnings", self.job)
        self.assertIn("cargo build " + application, self.job)
        self.assertIn("cargo test " + options + " --features cv-inspection-workspace", self.job)
        self.assertIn('-- --exact --test-threads=1 "${controls[@]}"', self.job)
        self.assertIn("set -euo pipefail", self.job)
        self.assertIn('grep -Fqx "test $control ... ok" "$report"', self.job)
        self.assertIn('test "${#controls[@]}" = 7', self.job)
        self.assertEqual(self.job.split("controls=(\n")[1].split("\n          )")[0].split(), [
            "campaign_materials_commands::inspection::pages::tests::closing_the_receipt_revokes_the_pending_check_and_a_returned_page_in_the_same_goal",
            "campaign_materials_commands::inspection::pages::tests::a_cancelled_or_replayed_check_cannot_replace_the_newer_receipt",
            "campaign_materials_commands::inspection::pages::tests::retiring_the_window_does_not_consume_a_write_permission",
            "campaign_materials_commands::inspection::pages::tests::an_older_native_entry_cannot_revoke_a_page_in_the_newer_visit",
            "campaign_materials_commands::inspection::pages::tests::a_view_is_bound_only_once_to_the_original_file_and_reservation",
            "campaign_materials_commands::inspection::pages::tests::both_page_envelopes_are_closed_and_never_admit_setup_or_a_path",
            "campaign_materials::draft_order::tests::section_restore::section_files::saved_binding_tests::bundled_binding_command_only_serves_the_local_main_window",
        ])
        self.assertIn('test -z "$(git status --porcelain --ignored)"', self.job)
        command, = [line for line in self.job.splitlines() if line.strip().startswith("cargo test ")]
        self.assertNotIn("--ignored", command)
        self.assertNotIn("--no-run", command)
