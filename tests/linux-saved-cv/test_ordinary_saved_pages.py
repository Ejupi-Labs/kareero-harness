"""Guard the separate application build and exact native reader controls."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "check.yml"


class OrdinarySavedPageBuild(unittest.TestCase):
    def setUp(self):
        self.workflow = workflow = WORKFLOW.read_text(encoding="utf-8")
        self.assertEqual(workflow.count("\n  ordinary-saved-pages-arm64:\n"), 1)
        self.job = workflow.split("\n  ordinary-saved-pages-arm64:\n")[1]
        self.assertNotRegex(self.job, r"\n  \S")
        self.assertIn("permissions:\n  contents: read\n\njobs:", workflow)

    def test_isolated_target_builds_main_and_its_pull_requests_from_the_event_revision(self):
        # Nothing else builds the optional workspace, so no condition may narrow these events, except for a
        # push to main whose tree already passed as a pull request.
        self.assertIn("\n  push:\n    branches:\n      - main\n", self.workflow)
        self.assertIn("\n  pull_request:\n    branches: [main]\n", self.workflow)
        # The one condition lets a manual start choose another part; otherwise only that answer leaves it out.
        selection = ("    needs: already-checked\n"
                     "    if: >-\n"
                     "      !cancelled() && needs.already-checked.outputs.already_checked != 'true' &&\n"
                     "      (github.event_name != 'workflow_dispatch' || inputs.part == '' || "
                     "inputs.part == 'everything' || inputs.part == 'others')\n")
        self.assertEqual(self.job.count(selection), 1)
        job = self.job.replace(selection, "")
        self.assertNotRegex(job, r"(?m)^    (if|needs):")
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
            self.assertNotIn(denied, job)

    def test_optional_application_build_is_separate_from_the_exact_native_controls(self):
        options = "--manifest-path src-tauri/Cargo.toml --locked --package kareero --lib"
        application = options + " --bin kareero --features cv-inspection-workspace"
        self.assertIn("cargo clippy " + application + " -- -D warnings", self.job)
        self.assertIn("cargo build " + application, self.job)
        self.assertIn("cargo test " + options + " --features cv-inspection-workspace", self.job)
        self.assertIn('-- --exact --test-threads=1 "${controls[@]}"', self.job)
        self.assertIn("set -euo pipefail", self.job)
        self.assertIn('grep -Fqx "test $control ... ok" "$report"', self.job)
        self.assertIn('test "${#controls[@]}" = 25', self.job)
        self.assertIn('(cd tests/linux-saved-cv && python3 -B -m unittest -v test_published_flowing_original test_ordinary_publication.PublishedSampleControls)', self.job)
        self.assertEqual(self.job.count('python3 -B -m unittest'), 2)
        selectors = self.job.split("controls=(\n")[1].split("\n          )")[0].split()
        self.assertEqual(len(set(selectors)), 25)
        self.assertEqual(selectors, [
            "campaign_materials_commands::inspection::pages::tests::closing_the_receipt_revokes_the_pending_check_and_a_returned_page_in_the_same_goal",
            "campaign_materials_commands::inspection::pages::tests::a_cancelled_or_replayed_check_cannot_replace_the_newer_receipt",
            "campaign_materials_commands::inspection::pages::tests::retiring_the_window_does_not_consume_a_write_permission",
            "campaign_materials_commands::inspection::pages::tests::an_older_native_entry_cannot_revoke_a_page_in_the_newer_visit",
            "campaign_materials_commands::inspection::pages::tests::a_view_is_bound_only_once_to_the_original_file_and_reservation",
            "campaign_materials_commands::inspection::pages::tests::both_page_envelopes_are_closed_and_never_admit_setup_or_a_path",
            "campaign_materials::draft_order::tests::section_restore::section_files::saved_binding_tests::bundled_binding_command_only_serves_the_local_main_window",
            "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary_inspection_actor::tests::the_installed_word_exercise_never_replaces_the_controlled_worker_by_default",
            "saved_cv_inspection::installed_toolchain::a_valid_synthetic_selection_cannot_supply_an_installed_worker",
            "saved_cv_inspection::installed_toolchain_tests::passive_selection_binds_all_roles_and_the_conversion_policy",
            "saved_cv_inspection::installed_toolchain_tests::a_live_selection_rejects_replaced_names_ancestors_and_changed_held_bytes",
            "saved_cv_inspection::installed_toolchain_tests::passive_open_refuses_malformed_members_and_unsafe_names",
            "saved_cv_inspection::controlled_render::process::installed_runtime_tests::installed_writer_requires_the_exact_executable_and_all_libraries_from_one_process",
            "saved_cv_inspection::controlled_render::process::installed_runtime_tests::installed_decoder_rejects_an_unqualified_library_alias_or_other_decoder",
            "saved_cv_inspection::controlled_render::process::installed_runtime_tests::held_staged_fonts_reject_added_or_substituted_members_without_crediting_a_read",
            "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::inspection::passages::an_interruption_before_or_during_admission_blocks_the_installed_claim",
            "saved_cv_inspection::native_custody::ordinary::reservation::launch::the_claim_holds_one_selection_even_when_another_has_identical_configuration",
            "saved_cv_inspection::native_custody::ordinary::reservation::pages::tests::a_result_never_replaces_an_existing_destination_even_with_an_empty_directory",
            "saved_cv_inspection::controlled_render::installed::tests::published_result_must_remain_current_through_retirement_and_final_tool_check",
            "saved_cv_inspection::controlled_render::installed::tests::unchanged_authority_cannot_outlive_interruption_or_the_deadline",
            "saved_cv_inspection::controlled_render::installed::tests::only_a_fresh_private_same_device_directory_can_hold_an_attempt",
            "saved_cv_inspection::controlled_render::installed::tests::retirement_never_removes_a_replacement_at_the_same_name",
            "saved_cv_inspection::controlled_render::installed::tests::a_recreated_worker_directory_cannot_be_mounted_or_released",
            "campaign_materials::draft_order::tests::original_processes::only_the_disposable_flowing_campaign_has_a_distinct_issue_and_recovery",
            "campaign_materials::draft_order::tests::original_export_journeys::the_flowing_original_is_reviewed_before_reordering_whole_contributions",
        ])
        self.assertIn('test -z "$(git status --porcelain --ignored)"', self.job)
        command, = [line for line in self.job.splitlines() if line.strip().startswith("cargo test ")]
        self.assertNotIn("--ignored", command)
        self.assertNotIn("--no-run", command)
