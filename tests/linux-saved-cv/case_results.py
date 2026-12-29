"""Fixed parent allowlist and strict native libtest result validation."""

import re

BIRTH = "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::tests::"
MATERIALS = "campaign_materials::draft_order::tests::original_processes::"
CASES = (
    BIRTH + "prospective_birth_and_cold_verification",
    BIRTH + "materials_callback_requires_complete_birth_and_unchanged_control_inventory",
    BIRTH + "materials_callback_holds_both_parents_and_refuses_observed_loss",
    BIRTH + "fresh_workspace_authority_is_issued_to_the_creator_and_requires_a_writer",
    MATERIALS + "campaign_and_panta_retain_each_original_across_new_processes",
    MATERIALS + "earlier_files_and_an_exclusive_create_winner_do_not_become_originals",
    MATERIALS + "replacements_and_incomplete_records_stay_unconfirmed_after_restart",
    MATERIALS + "interrupted_materials_do_not_publish_or_repair_their_own_evidence",
)


def require_parent_result(output: bytes, selector: str, returncode: int) -> None:
    if selector not in CASES or returncode != 0 or len(output) > 65536:
        raise ValueError("parent selection or termination refused")
    lines = [line for line in output.decode("ascii").splitlines() if line]
    if len(lines) != 3 or lines[:2] != ["running 1 test", f"test {selector} ... ok"]:
        raise ValueError("expected one successful parent")
    if not re.fullmatch(
        r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
        r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s",
        lines[2],
    ):
        raise ValueError("unexpected parent summary")
