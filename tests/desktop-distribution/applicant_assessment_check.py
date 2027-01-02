"""Prove a registered Linux applicant can read earlier decisions after a full exit."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import time
from uuid import UUID


PARENT = "applicant_enrollment_review::owner::consent::tests::settlement::"
CASES = {
    "two-goals": PARENT + "personal_opening::first_selected_person_saves_and_recovers_opening_assessments_under_both_goals",
    "fresh-reader": PARENT + "personal_opening_restart::retained_opening_receipts_reopen_after_the_original_process_has_exited",
    "late-names": PARENT + "original_preparation::conflicting_names_withhold_the_pending_verified_opening_reply",
}
CHECKS = {
    "two-goals": "KAREERO_ACCOUNT_CHECK two-goals originals=4",
    "fresh-reader": "KAREERO_ACCOUNT_CHECK fresh-reader receipts=3 originals=4",
    "late-names": "KAREERO_ACCOUNT_CHECK late-names refused=8 unrelated=4 originals=4",
}
COMMANDS = (
    "strict_versioned_command_joins_the_literal_wire_corpus_without_opening_rejected_input",
    "verified_genesis_and_multiple_reads_share_one_exact_pane",
    "first_durable_pending_recovers_without_an_operation_identifier_or_second_save",
    "lost_closed_reply_discovers_the_exact_change_and_keeps_old_receipts_passive",
    "withdrawal_checks_its_own_source_and_add_starts_a_new_direction_after_conflict",
    "early_and_delayed_attempt_retirement_cannot_displace_the_newer_pane",
    "retirement_winning_before_native_open_admission_touches_no_store",
    "retired_admitted_open_suppresses_its_late_reply_and_newer_open_qualifies",
    "retirement_after_durable_commit_withholds_response_and_new_visit_discovers_it",
    "same_label_selection_and_return_to_original_never_revive_a_visit",
    "restored_original_route_does_not_readmit_a_pane_that_lost_continuity",
    "document_replacement_invalidates_previous_visit_without_displacing_a_fresh_one",
    "native_command_read_shares_custody_and_mutation_requires_exclusive_custody",
)
SETUP = (
    "explicit_fresh_confirmation_prepares_empty_writing_and_replay_stays_passive",
    "cancelled_and_existing_enrollment_never_authorize_writing_genesis",
    "competing_check_and_withdrawal_between_holds_never_prepare_writing",
    "writing_failure_preserves_fresh_enrollment_and_never_licenses_a_retry",
)
COEXISTENCE = (
    "new_namespace_preserves_existing_assessments_and_other_authority_denials",
    "new_namespace_keeps_the_existing_assessment_directory_capacity_boundary",
)
WRITING = PARENT + "writing_current_person::"
CASES.update({name: WRITING + "writing_command::" + name for name in COMMANDS})
CASES.update({name: WRITING + "store_initialization::" + name for name in (*SETUP, *COEXISTENCE)})
CASES["writing-return"] = (WRITING + "writing_command::restart::"
                           "lost_writing_reply_recovers_the_original_source_after_writer_exit")
CHECKS.update({name: "KAREERO_WRITING_CHECK " + name for name in (*SETUP, *COEXISTENCE, *COMMANDS)})
CHECKS["writing-return"] = "KAREERO_WRITING_CHECK fresh-reader confirmed=1 sources=1"
WRITING_FACTS = "each_fact_of_the_writing_pair_refuses_in_its_own_answer"
CASES[WRITING_FACTS] = WRITING + "store_initialization::" + WRITING_FACTS
CHECKS[WRITING_FACTS] = "KAREERO_WRITING_CHECK " + WRITING_FACTS
LETTER_CUSTODY = (
    "writing_claim_orders_withdrawal_and_reopens_the_original_source_without_effects",
    "writing_claim_refuses_crossed_request_proof_and_owner_before_releasing_any_historical_body",
)
LETTER_MATERIAL = (
    "the_same_letter_and_word_file_survive_a_direction_change_and_a_new_review_session",
    "a_changed_direction_precedes_the_material_operation_and_does_not_claim_a_result",
)
LETTER_INPUTS = "exact_command_returns_only_counts_or_refusal_under_an_original_applicant"
LETTER_CATALOGUE = (
    "a_graphical_reservation_in_another_goal_holds_only_the_conflicting_letter",
    "a_photo_reservation_holds_only_the_conflicting_letter",
)
LOCAL_LETTER_CASES = (*LETTER_CUSTODY, *LETTER_MATERIAL, LETTER_INPUTS, *LETTER_CATALOGUE)
CASES[LETTER_INPUTS] = "campaign_materials::letter_input_check::tests::ordinary::" + LETTER_INPUTS
CASES.update({name: WRITING + "local_letter_preparation::" + name for name in LETTER_CUSTODY})
CASES.update({name: "campaign_materials::prepared_letter::tests::" + name for name in LETTER_MATERIAL})
CASES.update({name: "campaign_materials::catalogue::local_letter_access::" + name
              for name in LETTER_CATALOGUE})
# These tests emit fixture entry markers, not completion messages. Publish the
# sanitized completion only after the external proof accepts the exact test.
CHECKS.update({name: "KAREERO_LOCAL_LETTER_CHECK " + name for name in LOCAL_LETTER_CASES})
SETTLEMENT = "applicant_enrollment_review::owner::consent::tests::settlement::"
# Each of these reports its own completion and is accepted only with it.
RENUMBERED = {
    SETTLEMENT: ("a_renumbered_disk_keeps_the_applicant_verified_after_a_restart",),
    PARENT + "personal_opening::": (
        "saved_opening_assessments_stay_readable_after_a_disk_renumbering",),
    WRITING + "store_initialization::setup::": (
        "a_renumbered_disk_keeps_the_writing_storage_usable",
        "a_renumbered_disk_lets_an_interrupted_setup_finish",),
    WRITING + "store_initialization::direction_history::finish_interrupted::": (
        "a_renumbered_disk_keeps_saved_directions_readable_changeable_and_withdrawable",
        "a_renumbered_disk_lets_a_stopped_save_finish",
        "a_renumbered_disk_does_not_admit_copied_storage",
        "a_renumbered_disk_does_not_admit_another_applicants_storage",),
}
PERSONAL_LETTERS = {
    "campaign_materials::letter_draft::tests::local_access::": (
        "a_saved_personal_letter_and_its_edit_are_named_and_refused_for_sending",
        "a_personal_letter_and_its_edit_end_with_the_details_which_are_no_input_of_its_preparation",
        "a_personal_letter_which_fits_only_without_its_details_is_refused_before_anything_is_kept",
        "a_new_personal_letter_takes_the_saved_details_and_none_which_cannot_be_read",),
}
for prefix, names in (*RENUMBERED.items(), *PERSONAL_LETTERS.items()):
    CASES.update({name: prefix + name for name in names})
    CHECKS.update({name: "KAREERO_ACCOUNT_CHECK " + name for name in names})
LETTER_OWNER_ENTRY = (
    "WRITING_CURRENT_PERSON_FIXTURE_ENTERED",
    "STORE_WRITING_FIXTURE_ENTERED",
    "LOCAL_LETTER_MATERIAL_OWNER_FIXTURE_ENTERED",
)
LETTER_CUSTODY_ENTRY = "LOCAL_LETTER_WRITING_CUSTODY_FIXTURE_ENTERED"
COMPANY_OWNER = PARENT + "company_shelf::"
FOLLOW_RETRY = (
    "KAREERO_COMPANY_SHELF_CHECK exact retry refusal=1 recovered=1",
    "KAREERO_COMPANY_SHELF_CHECK exact retry winner=1 extra_receipt=0",
)
COMPANY_DRAFT_FOLLOWS = "company-draft-follows"
COMPANY_SHELF = ("company-direct", "company-existing", "company-settled", "company-reader", COMPANY_DRAFT_FOLLOWS)
CASES["company-direct"] = (COMPANY_OWNER +
                           "review_an_official_source_and_recover_its_actual_follow_from_the_selected_goal")
CHECKS["company-direct"] = "KAREERO_COMPANY_SHELF_CHECK direct saved=1 returned=1"
CASES["company-existing"] = (COMPANY_OWNER +
                             "existing_writing_and_report_effects_keep_their_original_owner_after_company_extension")
CASES["company-settled"] = (COMPANY_OWNER +
                            "previously_settled_applicant_has_direct_company_navigation_without_a_company_write")
CASES["company-reader"] = (COMPANY_OWNER +
                           "projection::original_company_reader_requires_reconciled_lifecycle_and_current_goal")
CHECKS["company-existing"] = "KAREERO_COMPANY_SHELF_CHECK existing originals=2 revisions=3"
CHECKS["company-settled"] = "KAREERO_COMPANY_SHELF_CHECK settled passive=1"
CHECKS["company-reader"] = "KAREERO_COMPANY_SHELF_CHECK reader scoped=1"
CASES[COMPANY_DRAFT_FOLLOWS] = (
    COMPANY_OWNER + "writer::source_check::installed_draft::tests::"
    "installed_company_follow_uses_the_admitted_original_owner_and_first_confirmation"
)
CHECKS[COMPANY_DRAFT_FOLLOWS] = "KAREERO_COMPANY_SHELF_CHECK draft original=1 peer=1"
BESIDE_LEFT_FOLDER = "a_follow_refused_beside_a_left_folder_is_not_saved_and_offered_again"
COMPANY_WRITES = (
    "explicit_follow_provisions_one_original_and_a_later_owner_read_recovers_it",
    "rolled_back_first_follow_leaves_an_unconfirmed_original_and_never_replays",
    "settled_unused_company_namespace_recovers_one_exact_follow_after_reply_loss",
    "withdraw_after_company_migration_start",
    "withdraw_after_company_migration_settlement",
    "withdraw_after_company_provisioning_start",
    "withdraw_after_company_directory_creation",
    "withdraw_after_company_main_creation",
    "actual_follow_reuses_only_exact_identity_and_keeps_each_original_receipt",
    "competing_follow_reviews_preserve_one_original_and_its_private_reason",
    "followed_companies_are_read_and_saved_after_the_disk_is_renumbered",
    "saves_stopped_inside_a_transaction_are_readable_again_at_the_next_start",
    "a_start_keeps_every_recorded_journal_and_recovers_each_store_by_itself",
    "set_up_abandons_each_stopped_first_follow_and_a_later_follow_saves",
    "set_up_continues_after_stops_of_the_folder_the_files_and_the_action_itself",
    "finish_completes_a_saved_first_follow_without_following_again",
    "finish_undoes_a_stopped_later_save_and_a_damaged_ready_list_offers_nothing",
    "a_full_company_log_offers_no_further_set_up",
    BESIDE_LEFT_FOLDER,
)
CASES.update({name: COMPANY_OWNER + "writer::" + name for name in COMPANY_WRITES})
CHECKS.update({name: "KAREERO_COMPANY_WRITE_CHECK " + name for name in COMPANY_WRITES})
SOURCE_OWNER = COMPANY_OWNER + "writer::source_check::"
NAMED_PAGE = "only_the_current_detail_can_update_the_original_official_page"
WEBSITE_HANDOFF = "KAREERO_COMPANY_SHELF_CHECK website exact=1 crossed=0 withdrawn=0"
SOURCE_PROCESS_CASES = (
    "source_check_rejects_stale_evidence_held_by_another_process",
    "first_source_check_can_commit_before_a_later_check",
)
COMPANY_PAGE_FACTS = "each_fact_of_a_company_page_guard_refuses_in_its_own_answer"
NOTE_EDITOR_FACTS = "each_fact_of_a_note_editor_refuses_in_its_own_answer"
PAGE_SAVE_FACTS = "each_fact_of_a_company_page_save_refuses_in_its_own_answer"
WATCH_SHORTAGE = "a_shortage_of_file_watches_says_what_was_written"
TURNS = "a_company_command_which_arrives_during_another_waits_its_turn"
SELECTED_EMPLOYER = "only_the_selected_company_can_be_excluded_and_restored_under_the_original_goal"
COLD_EMPLOYER = "KAREERO_EMPLOYER_STORE_CHECK cold=1 originals=3 active=1 closed=1"
SOURCE_CHECKS = {
    SELECTED_EMPLOYER: "KAREERO_EMPLOYER_STORE_CHECK selected=1 withdrawn=1 restored=1 remaining=1",
    "existing_source_check_keeps_the_original_follow_and_retains_changed_evidence":
        "KAREERO_COMPANY_SHELF_CHECK source original=1 history=1",
    "source_check_rejects_an_intervening_writer_even_when_its_status_is_identical":
        "KAREERO_COMPANY_SHELF_CHECK source same=1 roundtrip=1",
    **{name: "KAREERO_COMPANY_WRITE_CHECK " + name for name in SOURCE_PROCESS_CASES},
    NAMED_PAGE: "KAREERO_COMPANY_SHELF_CHECK source named=1 withdrawn=1",
    COMPANY_PAGE_FACTS: "KAREERO_COMPANY_WRITE_CHECK " + COMPANY_PAGE_FACTS,
    NOTE_EDITOR_FACTS: "KAREERO_COMPANY_WRITE_CHECK " + NOTE_EDITOR_FACTS,
    PAGE_SAVE_FACTS: "KAREERO_COMPANY_WRITE_CHECK " + PAGE_SAVE_FACTS,
    WATCH_SHORTAGE: "KAREERO_COMPANY_WRITE_CHECK " + WATCH_SHORTAGE,
    TURNS: "KAREERO_COMPANY_WRITE_CHECK " + TURNS,
}
CASES.update({name: SOURCE_OWNER + ("processes::" if name in SOURCE_PROCESS_CASES else "") + name
              for name in SOURCE_CHECKS})
CASES.update({name: SOURCE_OWNER + "held_pair::" + name
              for name in (COMPANY_PAGE_FACTS, NOTE_EDITOR_FACTS, PAGE_SAVE_FACTS, WATCH_SHORTAGE, TURNS)})
CHECKS.update(SOURCE_CHECKS)
COMPANY_CASES = (*COMPANY_SHELF, *COMPANY_WRITES, *SOURCE_CHECKS)
DISCOVERY_FEATURE = "protected-employer-discovery"
# Cargo emits the package features in this order, including the dependency.
DISCOVERY_FEATURES = (DISCOVERY_FEATURE, "verified-employer-openings")
OPENING_CASES = (
    "unchanged_text_refreshes_and_withdraws_the_verified_opening",
    "legacy_shelf_stays_writable_without_opening_evidence",
    "missing_or_substituted_company_openings_refuse_cold_reuse",
)
OPENING_REVIEW = "the_approved_page_stays_with_its_own_job_without_exposing_a_second_source"
ENROLLED_DISCOVERY = "discovery_joins_the_real_enrolled_company_and_policy_owners"
DISCOVERY_CONFIRMED = "PROTECTED_EMPLOYER_DISCOVERY_ENROLLED_OWNER_CONFIRMED"
CAMPAIGN_MARKERS = {
    "an_original_campaign_approval_cannot_resume_after_reinstatement": "PROTECTED_CAMPAIGN_REVIEW_RETAINED",
    "an_exclusion_after_claim_keeps_both_reservations_without_contact": "PROTECTED_CAMPAIGN_CONTACT_PREVENTED",
    "a_later_exclusion_preserves_the_original_application_arrival": "PROTECTED_CAMPAIGN_CONTACT_OBSERVED",
}
CAMPAIGN_CASES = tuple(CAMPAIGN_MARKERS)
OPTED_IN_CASES = (*OPENING_CASES, OPENING_REVIEW, ENROLLED_DISCOVERY, *CAMPAIGN_CASES)
CASES.update({name: SOURCE_OWNER + "openings::" + name for name in OPENING_CASES})
CASES[OPENING_REVIEW] = "saved_goal_entries::feature::company_follow::tests::" + OPENING_REVIEW
CASES[ENROLLED_DISCOVERY] = "saved_goal_entries::feature::tests::employer_discovery::" + ENROLLED_DISCOVERY
CHECKS.update({name: "KAREERO_COMPANY_WRITE_CHECK " + name for name in OPENING_CASES})
CHECKS[OPENING_REVIEW] = "KAREERO_COMPANY_WRITE_CHECK verified-opening=1 private=1"
CHECKS[ENROLLED_DISCOVERY] = DISCOVERY_CONFIRMED
CASES.update({name: "saved_goal_entries::feature::tests::employer_discovery::deferred_application::" + name for name in CAMPAIGN_CASES})
CHECKS.update(CAMPAIGN_MARKERS)
PRIVATE_EXPERIENCE_CASES = (
    "private_experience_first_save_and_editor_revisions_are_independent",
    "private_experience_missing_or_substituted_witness_never_provisions",
    "private_experience_is_read_and_saved_after_the_disk_is_renumbered",
    "private_note_set_up_completes_every_stop_of_a_first_save",
    "private_note_set_up_completes_a_stopped_first_transaction",
    "a_stopped_later_note_save_is_finished_only_by_the_person",
    "private_note_set_up_is_never_offered_for_a_store_it_cannot_prove",
)
EXPERIENCE_OWNER = "applicant_enrollment_bootstrap::linux::anchor::report_store::experience_store::tests::"
CASES.update({name: EXPERIENCE_OWNER + name for name in PRIVATE_EXPERIENCE_CASES})
CHECKS.update({name: "KAREERO_PRIVATE_EXPERIENCE_CHECK " + name for name in PRIVATE_EXPERIENCE_CASES})
REPORT_STOPPED_CASES = (
    "report_set_up_completes_every_stop_of_a_first_save",
    "report_set_up_completes_a_stopped_first_transaction",
    "a_stopped_later_report_save_is_finished_only_by_the_person",
    "report_set_up_is_never_offered_for_a_store_it_cannot_prove",
)
REPORT_STOPPED_OWNER = "saved_goal_entries::application_history::tests::stopped_reports::"
CASES.update({name: REPORT_STOPPED_OWNER + name for name in REPORT_STOPPED_CASES})
CHECKS.update({name: "KAREERO_REPORT_STOPPED_CHECK " + name for name in REPORT_STOPPED_CASES})
EXACT_OWNER_CASES = (*OPTED_IN_CASES, *PRIVATE_EXPERIENCE_CASES, *REPORT_STOPPED_CASES)
REINSTATEMENT_TRANSACTION = "deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision"
RETIRED_VISITS = (SELECTED_EMPLOYER, REINSTATEMENT_TRANSACTION, *OPTED_IN_CASES, *PRIVATE_EXPERIENCE_CASES,
                  *REPORT_STOPPED_CASES)
COMPOUND_EMPLOYER_CASES = (SELECTED_EMPLOYER, REINSTATEMENT_TRANSACTION, ENROLLED_DISCOVERY, *CAMPAIGN_CASES)
ENROLLED_EMPLOYER_CASES = (
    "the_unused_employer_owner_survives_review_without_creating_a_policy",
    "the_employer_store_is_separate_and_rejects_replaced_request_history_or_journal",
    "the_exclusion_owner_requires_its_own_selection_and_only_a_review_reads_the_company",
)
EMPLOYER_STORE_OWNER = "applicant_enrollment_bootstrap::linux::anchor::report_store::exclusion_store::"
EMPLOYER_TRANSACTION_CASES = {
    "original_account_reopens_the_pending_request_and_anchors_its_exact_successor": "tests",
    "an_unsettled_original_stays_checkable_across_a_read_and_blocks_a_second_stage": "tests",
    REINSTATEMENT_TRANSACTION: "transaction_tests",
    "each_fact_of_a_decision_write_refuses_in_its_own_answer": "transaction_tests",
    "a_stopped_later_decision_save_gives_back_the_earlier_decisions_at_the_next_start":
        "transaction_tests",
}
EMPLOYER_STORAGE = (*ENROLLED_EMPLOYER_CASES, *EMPLOYER_TRANSACTION_CASES)
COMPANY_FAILURE_CASES = (*COMPANY_CASES, *EMPLOYER_TRANSACTION_CASES, *OPTED_IN_CASES)
CASES.update({name: PARENT + "protected_exclusions::" + name for name in ENROLLED_EMPLOYER_CASES})
CASES.update({name: EMPLOYER_STORE_OWNER + module + "::" + name
              for name, module in EMPLOYER_TRANSACTION_CASES.items()})
CHECKS.update({name: "KAREERO_EMPLOYER_STORE_CHECK " + name for name in EMPLOYER_STORAGE})
REPORT_OWNER = PARENT + "personal_reports::"
REPORT_STORAGE = (
    "fresh_confirmation_proves_unused_report_storage_without_initializing_it",
    "report_purpose_lends_only_its_original_writing_owner_and_never_assessment_access",
    "a_lost_or_replaced_unused_witness_cannot_be_rebuilt_by_open_or_save",
    "deliberate_first_use_commits_the_two_original_names_and_never_recreates_a_missing_file",
    "a_consumed_unused_witness_cannot_return_to_first_use_after_its_prefix_is_restored",
    "lost_original_posting_during_first_use_holds_before_any_report_file_can_be_created",
    "recorded_applications_are_read_and_changed_after_the_disk_is_renumbered",
    "a_change_between_two_checks_of_one_answer_is_refused_in_that_answer",
    "each_fact_of_a_first_report_save_refuses_in_its_own_answer",
)
CASES.update({name: REPORT_OWNER + name for name in REPORT_STORAGE})
CHECKS.update({name: "KAREERO_REPORT_STORAGE_CHECK " + name for name in REPORT_STORAGE})
REPORT_RETURN = ("report-writer", "report-reader", "report-editor", "report-verifier",
                 "report-retainer", "report-resolver", "report-retrier", "report-witness")
CASES["report-writer"] = REPORT_OWNER + "save_reports_from_the_actual_selected_goal"
CASES["report-reader"] = REPORT_OWNER + "read_reports_from_the_actual_selected_goal_in_a_new_process"
CASES["report-editor"] = REPORT_OWNER + "change_one_report_on_the_actual_selected_goal"
CASES["report-verifier"] = REPORT_OWNER + "read_the_original_and_its_changes_in_a_new_process"
CHECKS["report-writer"] = "KAREERO_PERSONAL_APPLICATION_CHECK writer originals=2 namesakes=1"
CHECKS["report-reader"] = "KAREERO_PERSONAL_APPLICATION_CHECK reader originals=2 namesakes=1"
CHECKS["report-editor"] = "KAREERO_PERSONAL_APPLICATION_CHECK editor originals=2 revisions=3 namesakes=1 responses=1"
CHECKS["report-verifier"] = "KAREERO_PERSONAL_APPLICATION_CHECK verifier originals=2 revisions=3 namesakes=1 responses=1"
CASES["report-retainer"] = REPORT_OWNER + "retain_the_interrupted_personal_report"
CASES["report-resolver"] = REPORT_OWNER + "resolve_the_interrupted_personal_report_after_restart"
CASES["report-retrier"] = REPORT_OWNER + "retry_the_verified_personal_report_after_restart"
CASES["report-witness"] = REPORT_OWNER + "read_the_recovered_personal_report_after_restart"
CHECKS["report-retainer"] = "KAREERO_PERSONAL_APPLICATION_CHECK retainer originals=3 reports=2 namesakes=1"
CHECKS["report-resolver"] = "KAREERO_PERSONAL_APPLICATION_CHECK resolver originals=3 reports=2 namesakes=1"
CHECKS["report-retrier"] = "KAREERO_PERSONAL_APPLICATION_CHECK retrier originals=3 reports=3 namesakes=1 responses=2"
CHECKS["report-witness"] = "KAREERO_PERSONAL_APPLICATION_CHECK witness originals=3 reports=3 namesakes=1 responses=2"
ACCEPTED_RETURN = ("mail-writer", "mail-reader")
ACCEPTED_OWNER = REPORT_OWNER + "accepted_campaign_mail::"
CASES["mail-writer"] = ACCEPTED_OWNER + "save_the_accepted_campaign_email_from_the_selected_goal"
CASES["mail-reader"] = ACCEPTED_OWNER + "read_the_accepted_campaign_email_in_a_new_process"
CHECKS["mail-writer"] = "KAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK writer originals=1 namesakes=1 replies=2"
CHECKS["mail-reader"] = "KAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK reader originals=1 namesakes=1 replies=2"
ACCEPTED_EVIDENCE = "accepted-campaign-mail-evidence.json"
# The second registered applicant uses ordinary History in the opt-in build.
# The separate protected stores have no ordinary reply ledger.
EMPLOYER_RETURN = ("restored-writer", "restored-reader")
CASES["restored-writer"] = ACCEPTED_OWNER + "restore_the_selected_employer_after_recording_the_interview"
CASES["restored-reader"] = ACCEPTED_OWNER + "return_to_the_original_interview_after_restoring_the_employer"
CHECKS["restored-writer"] = CHECKS["mail-writer"] + " restored=1"
CHECKS["restored-reader"] = CHECKS["mail-reader"] + " restored=1"
RESTORED_WRITER_STAGES = (
    "accepted-original", "followed-publishers", "selected-excluded", "active-history",
    "renewed-history", "reinstated", "closed-originals",
)
RESTORED_WRITER_MARKER = b"KAREERO_RESTORED_WRITER_STAGE "
RESTORED_WRITER_LIMIT = 540
REPORT_STEPS = {
    "report-writer": ("enrollment", "unused_witness", "campaign", "applicant", "history", "empty",
                      "offer", "invalid_date", "first_save", "first_check", "replay", "conflict",
                      "second_offer", "second_save", "retained_pair", "original_email", "sibling_email", "namesake",
                      "unrelated", "handoff"),
    "report-reader": ("handoff", "applicant", "history", "retained_pair", "first_check", "second_check",
                      "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-editor": ("handoff", "applicant", "history", "originals", "correction_offer",
                      "correction_save", "correction_check", "withdrawal_offer", "withdrawal_check",
                      "earlier_correction", "responses", "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-verifier": ("handoff", "applicant", "history", "chain", "correction_check", "withdrawal_check",
                        "originals", "responses", "original_email", "sibling_email", "namesake", "unrelated", "complete"),
    "report-retainer": ("handoff", "applicant", "history", "retained", "shortlist", "namesake", "complete"),
    "report-resolver": ("handoff", "applicant", "history", "fenced", "shortlist", "namesake", "complete"),
    "report-retrier": ("handoff", "applicant", "history", "recovered", "responses", "shortlist", "namesake", "complete"),
    "report-witness": ("handoff", "applicant", "history", "committed", "responses", "shortlist", "namesake", "complete"),
}
REPORT_PROGRESS = "KAREERO_REPORT_PROGRESS"
# The company shelf fixture calls only the four ordinary report helpers.
COMPANY_EXISTING_REPORT_ROLES = ("report-writer", "report-reader", "report-editor", "report-verifier")
COMPANY_EXISTING_PROGRESS = tuple(
    (case.removeprefix("report-"), step)
    for case in COMPANY_EXISTING_REPORT_ROLES for step in REPORT_STEPS[case]
    if step not in ("enrollment", "unused_witness", "handoff", "complete")
)
COMPANY_FIXTURE_SOURCE = "src/applicant_enrollment_review/owner/consent/tests/settlement/company_shelf"
# Only these checked fixture files can supply a bounded line number. Keep
# checkout paths, compiler output, payloads and process IDs private.
EMPLOYER_FIXTURE_SOURCE = "src/applicant_enrollment_bootstrap/linux/anchor/report_store/exclusion_store/"
COMPANY_PANIC_SOURCES = {
    COMPANY_FIXTURE_SOURCE + "/writer/source_check/employer_restart.rs": ("employer-restart", 1024, (SELECTED_EMPLOYER,)),
    EMPLOYER_FIXTURE_SOURCE + "tests.rs": ("employer-original", 1024, tuple(
        case for case, module in EMPLOYER_TRANSACTION_CASES.items() if module == "tests")),
    EMPLOYER_FIXTURE_SOURCE + "transaction_tests.rs": ("employer-transaction", 1024, tuple(
        case for case, module in EMPLOYER_TRANSACTION_CASES.items() if module == "transaction_tests")),
    "src/saved_goal_entries/feature/company_records/employer_tests.rs": ("employer-choice", 512, (SELECTED_EMPLOYER,)),
    "src/saved_goal_entries/feature/company_records/tests.rs": ("company-website", 1024, (NAMED_PAGE,)),
    "src/saved_goal_entries/feature/company_follow/tests.rs": ("company-retry", 1024,
                                                           ("company-direct", BESIDE_LEFT_FOLDER, OPENING_REVIEW)),
    "src/saved_goal_entries/feature/tests/employer_discovery.rs": ("employer-discovery", 1024, (ENROLLED_DISCOVERY,)),
    "src/saved_goal_entries/feature/tests/employer_discovery/deferred_application.rs": ("campaign-application", 1024, CAMPAIGN_CASES),
    COMPANY_FIXTURE_SOURCE + ".rs": ("company-fixture", 512, COMPANY_CASES),
    COMPANY_FIXTURE_SOURCE + "/projection.rs": ("company-projection", 1024, ("company-reader",)),
    "src/saved_goal_entries/feature/tests/company_shelf.rs": ("company-wire", 512, ("company-reader",)),
    COMPANY_FIXTURE_SOURCE + "/writer.rs": ("company-writer", 4096, COMPANY_WRITES),
    COMPANY_FIXTURE_SOURCE + "/writer/source_check.rs": ("source-check", 1024, tuple(SOURCE_CHECKS)),
    COMPANY_FIXTURE_SOURCE + "/writer/source_check/processes.rs": ("source-process", 1024, SOURCE_PROCESS_CASES),
    COMPANY_FIXTURE_SOURCE + "/writer/source_check/openings.rs": ("company-openings", 1024, OPENING_CASES),
    "src/saved_goal_entries/application_history/tests.rs": ("report-fixture", 1200, ("company-existing",)),
    "src/saved_goal_entries/application_history/tests/report_revisions_visit.rs":
        ("report-revisions", 512, ("company-existing",)),
    "src/saved_goal_entries/feature/company_records/employer_tests/renumbered_visit/overlapping_visit.rs":
        ("company-turn", 512, (TURNS,)),
}

EMPLOYER_RETURN_PANIC_SOURCES = {
    "src/saved_goal_entries/feature/company_follow/tests.rs":
        ("employer-follow", 1024, ("restored-writer",)),
    "src/saved_goal_entries/feature/company_records/employer_tests.rs":
        ("employer-decision", 1024, EMPLOYER_RETURN),
    "src/saved_goal_entries/application_history/tests/accepted_campaign_mail.rs":
        ("accepted-mail-history", 768, EMPLOYER_RETURN),
    ("src/applicant_enrollment_review/owner/consent/tests/settlement/personal_reports/"
     "accepted_campaign_mail.rs"): ("registered-accepted-mail", 256, EMPLOYER_RETURN),
}

# These tests fail without an account, so a pass is the proof and they report nothing else.
SETUP_ACCOUNT = {
    WRITING: (
        "absent_original_is_held_without_bootstrap",
        "another_config_route_does_not_inherit_the_original",
        "committed_but_unpublished_original_is_held_without_recovery",
        "completed_old_return_remains_a_success_value_after_retirement",
        "different_workspace_or_busy_original_is_held",
        "first_settled_original_is_eligible_without_reading_writing_contents",
        "historical_original_is_held_when_distinct_same_name_applicant_is_selected",
        "incomplete_publication_is_held_without_repair",
        "independently_settled_original_is_eligible_after_cold_reopening",
        "moved_and_restored_original_during_projection_cannot_release_eligible",
        "retired_visit_does_not_open_and_existing_return_conflates_held",
        "returning_to_original_with_later_selection_is_held",
        "same_named_replacement_writing_root_is_held_without_repair",
        "stale_leave_and_old_completion_preserve_new_visit_and_page_replacement_stops_open",
        "suspension_while_original_custody_is_held_preserves_new_visit_and_cleans_up",
        "suspension_winning_before_native_opener_never_opens_the_settlement",
    ),
    WRITING + "protected_operation::": (
        "account_writer_winning_before_candidate_use_never_opens_the_settlement",
        "different_same_name_selection_after_completed_use_withholds_old_delivery",
        "different_same_name_selection_wins_before_admission",
        "directory_reader_winning_before_protected_mutation_does_not_change_advisory_eligibility",
        "directory_writer_winning_before_protected_read_does_not_change_advisory_eligibility",
        "original_applicant_with_new_generation_after_completed_use_withholds_old_delivery",
        "page_replacement_refuses_old_queued_and_completed_uses_without_reopening_them",
        "protected_mutation_excludes_even_shared_writing_custody_after_registry_close",
        "protected_read_keeps_account_and_control_after_registry_close_and_shares_only_writing_reads",
        "retirement_after_completed_use_withholds_delivery_and_preserves_a_newer_visit",
        "retirement_during_candidate_use_releases_custody_without_reviving_the_old_visit",
        "retirement_winning_before_candidate_admission_never_enters_protected_data",
        "returning_to_the_same_applicant_with_a_new_generation_wins_before_admission",
        "uncontended_candidate_enters_current_original_and_leaves_every_store_unchanged",
    ),
    WRITING + "store_initialization::": (
        "closed_genesis_without_settled_owner_never_qualifies_as_empty",
        "displaced_complete_owner_and_pair_do_not_authorize_another_initialization",
        "explicit_initialization_creates_a_closed_original_pair_and_cold_empty",
        "hard_linked_original_candidates_never_gain_custody",
        "incoherent_initial_head_is_unavailable_without_repair",
        "interrupted_prepared_pair_never_qualifies_as_empty_or_reusable_creation",
        "interrupted_reservation_never_qualifies_as_empty_or_reusable_creation",
        "lost_reservation_does_not_authorize_another_initialization",
        "missing_or_replaced_settlement_and_pair_are_never_reported_empty",
        "movement_and_restoration_during_read_and_before_release_withhold_empty",
        "passive_open_and_check_never_create_a_store",
        "same_named_replacement_cannot_initialize_the_original_namespace",
        "shared_or_contended_custody_cannot_initialize",
        "symlink_namespace_cannot_open_or_adopt_an_unrelated_target",
        "temporary_movement_during_an_assessment_visit_retires_first_use",
        "unconfirmed_named_applicant_cannot_create_a_namespace",
        "unqualified_existing_pair_and_unsupported_witness_are_never_adopted",
    ),
    WRITING + "store_initialization::setup::": (
        "a_second_setup_during_creation_changes_nothing",
        "applicant_confirmed_without_storage_sets_it_up_once",
        "setup_finishes_an_interrupted_first_enrollment_preparation",
        "setup_finishes_cut_short_and_partly_removed_leftovers",
        "setup_never_follows_a_linked_storage_name",
        "setup_refuses_storage_that_is_not_this_applicants_unfinished_creation",
        "setup_retries_after_each_of_its_own_interruptions",
    ),
}
SAVE_ACCOUNT = {
    WRITING + "store_initialization::direction_history::": (
        "actual_direction_changes_preserve_prior_assessments_and_authority_denials",
        "another_same_named_selection_cannot_read_or_change_a_saved_direction",
        "cold_check_after_withdrawal_reopens_original_source_and_receipt_without_writes",
        "competing_revisions_italian_wins_then_swiss_french_is_reapplied",
        "competing_revisions_swiss_french_wins_then_italian_is_reapplied",
        "exact_first_save_records_one_operation_one_revision_and_readable_source",
        "exact_unicode_scalar_limit_and_line_feed_are_preserved",
        "interrupted_closed_successor_recovers_the_exact_receipt_and_source",
        "interrupted_durable_intent_is_checkable_but_has_no_effective_direction",
        "invalid_wording_or_language_never_records_a_reusable_intent",
        "read_access_and_real_contenders_never_admit_a_direction_mutation",
        "retired_completion_cannot_publish_but_its_exact_settlement_remains_checkable",
        "revise_withdraw_and_replay_keep_original_outcomes_separate_from_current_head",
    ),
    WRITING + "store_initialization::direction_history::finish_interrupted::": (
        "finishing_keeps_a_journal_beside_an_emptied_database",
        "finishing_refuses_a_database_that_the_history_does_not_describe",
        "finishing_that_stops_again_can_be_repeated",
        "history_entry_cut_short_by_a_failed_write_is_finished",
        "save_stopped_before_its_request_is_witnessed_is_finished",
        "save_stopped_before_its_request_reaches_storage_is_discarded",
        "save_stopped_before_its_result_is_witnessed_is_finished",
        "save_stopped_before_its_result_reaches_storage_is_finished",
        "save_stopped_between_its_transactions_is_finished",
        "save_stopped_inside_a_transaction_is_restored_and_finished",
        "stopped_revision_restores_earlier_sources_and_applies_the_confirmed_change",
    ),
    WRITING + "store_initialization::direction_history::reopen_history::": (
        "a_witnessed_pending_intent_blocks_a_second_mutation",
        "first_pending_is_discovered_without_an_operation_identifier",
        "interruption_after_intent_pair_commit_is_unavailable_without_repair",
        "interruption_after_successor_pair_commit_is_unavailable_without_repair",
        "interruption_before_intent_pair_commit_is_unavailable_without_repair",
        "interruption_before_successor_pair_commit_is_unavailable_without_repair",
        "missing_corrupt_or_displaced_history_witness_never_confers_authority",
        "original_pair_rollback_cannot_erase_pending_intent_with_unchanged_head",
        "same_original_pair_rollback_cannot_restore_an_earlier_active_direction",
        "settled_lost_reply_is_discovered_and_checked_without_an_operation_identifier",
        "withdrawn_source_and_add_keep_distinct_history_on_cold_discovery",
    ),
    WRITING + "writing_command::": (
        "a_confirmed_applicant_sets_up_missing_storage_and_keeps_what_is_saved",
        "an_interrupted_save_is_finished_only_by_its_own_command",
    ),
}
ENROLLMENT_ACCOUNT = {
    "applicant_enrollment_bootstrap::linux::tests::": (
        "journal_admission_rejects_an_unrelated_held_empty_registry_in_a_passive_comparison",
    ),
    "applicant_enrollment_review::owner::consent::tests::": (
        "a_busy_original_registry_prevents_even_the_journal_start_until_the_same_person_continues",
        "a_cooperating_workspace_holder_stops_the_child_until_the_same_person_continues",
        "a_profile_is_needed_until_confirmed_and_unverified_once_its_receipt_fails",
        "admitted_named_pair_finishes_before_a_waiting_withdrawal_without_releasing_its_reply",
        "binding_admitted_before_withdrawal_commits_once_without_releasing_the_retired_reply",
        "cold_start_preserves_the_original_durable_registry_without_authorizing_its_peer",
        "cold_start_preserves_the_original_registry_attempt_without_replacing_the_person",
        "deliberate_named_confirmation_lends_the_original_frozen_presentation_once",
        "first_same_name_contender_wins_the_original_scope",
        "losing_the_real_registry_watch_after_journal_creation_withholds_the_pair_record",
        "losing_the_real_registry_watch_before_journal_admission_preserves_the_original",
        "moving_and_restoring_the_workspace_before_registry_admission_preserves_the_reservation",
        "moving_the_workspace_after_registry_admission_attributes_only_the_original_file",
        "named_confirmation_binds_the_original_registry_to_its_frozen_applicant",
        "named_confirmation_orders_withdrawal_after_admission_and_withholds_the_retired_reply",
        "named_confirmation_prepares_only_its_original_empty_registry_pair",
        "named_confirmation_refuses_a_substituted_and_restored_workspace",
        "named_enrollment_rejects_a_valid_frame_for_a_different_registry_reservation",
        "named_enrollment_withholds_initialization_after_journal_content_is_changed_and_restored",
        "named_enrollment_withholds_initialization_after_main_content_is_changed_and_restored",
        "named_first_use_replays_the_owned_receipt_after_back_and_holds_a_fresh_owner",
        "named_first_use_withdrawal_between_leaves_holds_the_original_preparation",
        "named_pair_interruption_after_workspace_reservation_stays_held_on_the_original",
        "named_review_is_distinct_and_cannot_prepare_even_with_internal_references",
        "real_account_review_and_withdrawal_leave_the_isolated_application_untouched",
        "second_same_name_contender_wins_the_original_scope",
        "the_confirmed_person_prepares_only_the_original_child_and_two_empty_files",
        "the_journal_holds_the_original_registry_at_start_creation_and_durable_record",
        "withdrawal_after_config_sync_stops_control_admission",
        "withdrawal_after_control_sync_stops_original_reservation",
        "withdrawal_before_binding_admission_preserves_only_the_original_provisional_effects",
        "withdrawing_the_person_after_registry_admission_stops_the_journal",
        "withdrawing_the_person_before_registry_admission_leaves_the_original_child_empty",
        "withheld_committed_response_recovers_scope_until_owning_page_is_replaced",
    ),
    "applicant_enrollment_review::owner::consent::tests::fault_cases::": (
        "cold_start_after_binding_header_sync_preserves_commit_but_holds_owner",
        "cold_start_after_named_prebinding_interrupt_leaves_original_held",
        "cold_start_before_binding_header_invalidation_holds_the_original",
        "identical_confirmation_during_binding_returns_pending_and_then_exact_receipt",
        "indistinguishable_legacy_and_lost_enrollment_hold_old_scope_then_allow_only_new_identity",
        "physically_replacing_and_restoring_control_withholds_warm_original",
        "physically_replacing_and_restoring_journal_withholds_warm_original",
        "physically_replacing_and_restoring_registry_main_withholds_warm_original",
        "restoring_a_substituted_pair_at_the_binding_header_cut_cannot_settle",
    ),
    "applicant_enrollment_review::owner::consent::tests::refused_confirmation::": (
        "a_held_lock_stores_nothing_and_the_review_can_be_confirmed_or_replaced",
        "a_refused_file_watch_stores_nothing_and_the_same_review_can_be_confirmed",
        "a_refused_review_claims_nothing_after_another_owner_set_up",
        "a_repeated_confirmation_refuses_another_workspace",
        "a_setup_made_between_admission_and_lock_holds_the_other_review",
        "check_confirms_an_unanswered_enrollment_without_preparing_writing_storage",
        "check_finds_nothing_stored_after_only_the_application_folder_was_made",
        "check_says_unfinished_after_a_refusal_which_followed_the_first_write",
    ),
    SETTLEMENT: (
        "a_completed_predecessor_lends_the_first_selection_on_a_new_process_without_check",
        "a_warm_only_enrollment_cannot_lend_first_selected_public_custody",
        "admitted_completion_finishes_without_releasing_the_retired_response",
        "admitted_publication_finishes_without_completion_after_withdrawal",
        "admitted_staging_finishes_without_publishing_after_withdrawal",
        "closed_named_enrollment_publishes_exact_independent_settlement_once",
        "failed_settlement_publication_preserves_the_known_warm_result",
        "first_selected_public_reader_holds_originals_and_both_parent_routes",
        "fresh_return_checks_only_the_deliberately_chosen_original",
        "fresh_return_holds_a_committed_predecessor_without_independent_settlement",
        "fresh_return_holds_a_visible_publication_without_completion",
        "incomplete_or_extended_settlement_frames_do_not_verify",
        "interruption_after_registry_close_preserves_one_commit_without_evidence",
        "interruption_after_rename_before_parent_sync_leaves_no_completion",
        "interruption_after_verified_completion_preserves_the_exact_published_evidence",
        "interruption_during_completion_leaves_an_unproved_publication",
        "interruption_during_staging_leaves_only_the_staged_body",
        "lost_returning_writing_root_retires_the_choice_even_after_restoration",
        "older_queued_eligibility_cannot_replace_the_new_pages_choice_in_either_worker_order",
        "ordinary_return_rejects_each_contradictory_namespace_binding_under_b",
        "physical_settlement_copy_cannot_replace_the_original_evidence",
        "visible_completion_can_attest_parent_sync_with_fresh_custody_after_interruption",
        "withdrawal_after_parent_sync_preserves_the_uncompleted_publication",
        "withdrawal_before_publication_preserves_the_staged_body",
        "withdrawal_before_staging_leaves_the_closed_original_without_evidence",
    ),
    SETTLEMENT + "original_preparation::": (
        "a_late_original_publication_pending_name_withholds_the_warm_reply",
        "a_late_registry_shm_name_withholds_the_warm_reply",
        "a_late_registry_wal_name_withholds_the_warm_reply",
        "a_late_settlement_staging_name_withholds_the_verified_warm_reply",
        "an_original_digest_change_during_warm_reply_withholds_the_receipt",
        "an_original_settlement_change_during_warm_reply_withholds_the_receipt",
        "conflicting_names_withhold_the_active_original_selection",
        "conflicting_names_withhold_the_cold_original_projection",
        "exact_preparation_bytes_are_required_for_the_original_warm_and_cold_receipt",
        "failed_publication_keeps_only_the_intact_verified_warm_original",
        "unrelated_sibling_changes_preserve_the_verified_warm_reply",
    ),
    "campaign_materials::catalogue::local_letter_access::": (
        "a_personal_letter_keeps_its_position_between_graphical_rows_in_the_mixed_page",
        "a_personal_letter_without_custody_is_a_redacted_row_and_a_valid_cursor",
    ),
    "campaign_materials::letter_draft::tests::local_access::": (
        "an_exact_personal_save_receipt_cannot_be_read_unqualified",
        "personal_and_ordinary_letters_stay_readable_in_every_storage_layout",
    ),
}
ACCOUNT_PARTS = {"setup": SETUP_ACCOUNT, "saves": SAVE_ACCOUNT, "enrollment": ENROLLMENT_ACCOUNT}
PLAIN_CASES = tuple(name for suites in ACCOUNT_PARTS.values() for names in suites.values() for name in names)
for suites in ACCOUNT_PARTS.values():
    for prefix, names in suites.items():
        CASES.update({name: prefix + name for name in names})
CHECKS.update({name: "KAREERO_ACCOUNT_TEST " + name for name in PLAIN_CASES})

CHECK_SIGNALS = ("KAREERO_ACCOUNT_CHECK", "KAREERO_WRITING_CHECK", "KAREERO_LOCAL_LETTER_CHECK",
                 "KAREERO_REPORT_STORAGE_CHECK", "KAREERO_PERSONAL_APPLICATION_CHECK",
                 "KAREERO_EMPLOYER_STORE_CHECK",
                 "KAREERO_COMPANY_SHELF_CHECK", "KAREERO_COMPANY_WRITE_CHECK",
                 "KAREERO_ACCEPTED_CAMPAIGN_MAIL_CHECK", "KAREERO_PRIVATE_EXPERIENCE_CHECK",
                 "KAREERO_REPORT_STOPPED_CHECK",
                 DISCOVERY_CONFIRMED, *CAMPAIGN_MARKERS.values())
REPORT_EVIDENCE = "ordinary-report-receipts.json"
WRITING_EVIDENCE = "writing-direction-restart-evidence.json"
OLDER_ITEM = b"synthetic existing saved item"
APPLICATION = "com.ejupilabs.kareero"
EVIDENCE = "personal-opening-restart-evidence.json"


class CheckFailed(Exception):
    pass


def require(condition):
    if not condition:
        raise CheckFailed()


def select_binary(lines, manifest, features=()):
    matches = []
    for line in lines:
        event = json.loads(line)
        if (event.get("reason") == "compiler-artifact"
                and event["manifest_path"] == str(manifest)
                and event["target"]["name"] == "kareero_lib"
                and event["profile"]["test"] is True and event.get("executable")):
            matches.append(event)
    require(len(matches) == 1)
    require(matches[0].get("features") == list(features))
    return Path(matches[0]["executable"])


ACCOUNT_REASON = '#[ignore = "needs an isolated account"]'


def account_tests(sources):
    """Name every test which the sources ignore for lack of an isolated account."""
    found = set()
    for path in sorted(sources.rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        if ACCOUNT_REASON not in text:
            continue
        parts = path.relative_to(sources).with_suffix("").parts
        module = "::".join(parts[:-1] if parts[-1] == "mod" else parts)
        for after in text.split(ACCOUNT_REASON)[1:]:
            name = re.search(r"\bfn\s+(\$?\w+)", after)
            require(name is not None)
            if not name[1].startswith("$"):
                found.add(module + "::" + name[1])
                continue
            # A macro writes this test once for each of its uses.
            macros = re.findall(r"macro_rules!\s+(\w+)", text.rsplit(name[0], 1)[0])
            require(macros)
            uses = re.findall(rf"(?m)^\s*{macros[-1]}!\(\s*(\w+)", text)
            require(uses)
            found.update(module + "::" + use for use in uses)
    return found


def unlisted_account_tests(sources):
    def listed(test):
        # A module written inside a file stands between the file's module and the test.
        module, name = test.rsplit("::", 1)
        return any(selector.startswith(module + "::") and selector.endswith("::" + name)
                   for selector in CASES.values())

    return sorted(test for test in account_tests(sources) if not listed(test))


def check_inventory(selector, listing):
    require([line for line in listing.splitlines() if line.endswith((": test", ": benchmark"))]
            == [selector + ": test"])


def check_observations(lines):
    expected = []
    for directory, name, refused in (
        ("control", "original.pending", True),
        ("control", "applicant-settlement.pending", True),
        ("registry", "applicant-registry.sqlite3-wal", True),
        ("registry", "applicant-registry.sqlite3-shm", True),
        ("control", "synthetic-unrelated-sibling", False),
        ("registry", "synthetic-unrelated-sibling", False),
    ):
        for transient in ("true", "false"):
            expected.append(f"{name} in {directory}: transient={transient}, withheld={str(refused).lower()}")
    require(Counter(line for line in lines if "transient=" in line) == Counter(expected))


def check_local_letter_entry(case, lines, result):
    selector = CASES[case]
    header = f"---- {selector} stdout ----"
    require(lines.count(header) == 1)
    start = lines.index(header)
    finish = lines.index(result)
    require(lines.index(f"test {selector} ... ok") < start < finish)
    expected = (*LETTER_OWNER_ENTRY, LETTER_CUSTODY_ENTRY) if case in LETTER_CUSTODY else LETTER_OWNER_ENTRY
    known = (*LETTER_OWNER_ENTRY, LETTER_CUSTODY_ENTRY, "WRITING_COMMAND_FIXTURE_ENTERED")
    # Match the entire marker line, in emitted order, once, in the selected
    # test's captured output. An appended line or a different fixture cannot
    # rescue a successful libtest result from an early return.
    observations = [(index, line) for index, line in enumerate(lines) if line.startswith(known)]
    require(tuple(line for _, line in observations) == expected)
    require(all(start < index < finish for index, _ in observations))


def check_report_progress(case, lines, start, finish, complete):
    role = case.removeprefix("report-")
    expected = [f"{REPORT_PROGRESS} {role} {step}" for step in REPORT_STEPS[case]]
    markers = [(index, line) for index, line in enumerate(lines) if REPORT_PROGRESS in line]
    seen = [line for _, line in markers]
    require(seen and seen == expected[:len(seen)] and (not complete or len(seen) == len(expected)))
    require(all(start < index < finish for index, _ in markers))
    return REPORT_STEPS[case][len(seen) - 1]


def failed_case_capture(case, output):
    # Attribute diagnostics only to a complete, exact one-test failure record.
    require(isinstance(output, str) and len(output) <= 1024 * 1024)
    lines = output.splitlines()
    selector = CASES[case]
    header = f"---- {selector} stdout ----"
    failed = f"test {selector} ... FAILED"
    results = [line for line in lines if line.startswith("test result:")]
    headings = [line for line in lines if line.startswith("---- ") and line.endswith(" ----")]
    tests = [line for line in lines if line.startswith("test ") and not line.startswith("test result:")]
    summaries = [index for index, line in enumerate(lines) if line == "failures:"]
    require(lines.count("running 1 test") == 1 and tests == [failed] and headings == [header]
            and len(results) == 1 and results[0].startswith(
                "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; ")
            and len(summaries) == 2)
    start, finish, result = lines.index(header), summaries[1], lines.index(results[0])
    require(re.fullmatch(r"test result: FAILED\. 0 passed; 1 failed; 0 ignored; 0 measured; "
                         r"[0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s", results[0]))
    prefix = [line for line in lines[:start] if line]
    # The pinned libtest prints two empty success headings with --show-output.
    if case == SELECTED_EMPLOYER or case in (*EMPLOYER_TRANSACTION_CASES, *OPTED_IN_CASES, *EMPLOYER_RETURN):
        require("successes:" not in "\n".join(lines[start:]))
        if prefix == ["running 1 test", failed, "successes:", "successes:", "failures:"]:
            prefix = ["running 1 test", failed, "failures:"]
    require(prefix == ["running 1 test", failed, "failures:"]
            and lines.index(failed) < summaries[0] < start < finish < result
            and [line.strip() for line in lines[finish + 1:result] if line.strip()] == [selector]
            and not any(lines[result + 1:]))
    require(not any(signal in line for line in lines for signal in CHECK_SIGNALS))
    if case == SELECTED_EMPLOYER:
        reserved = ("EMPLOYER_RESTART_ORIGINALS", "EMPLOYER_RESTART_READ_COMPLETE")
        require(not any(marker in line for line in lines for marker in reserved))
    return lines, start, finish


def report_failure_step(case, output):
    try:
        lines, start, finish = failed_case_capture(case, output)
        return check_report_progress(case, lines, start, finish, complete=False)
    except CheckFailed:
        return None


def company_existing_progress(lines, start, finish, *, complete):
    expected = [f"{REPORT_PROGRESS} {role} {step}" for role, step in COMPANY_EXISTING_PROGRESS]
    observed = [(index, line) for index, line in enumerate(lines) if REPORT_PROGRESS in line]
    seen = [line for _, line in observed]
    require(seen == expected[:len(seen)] and (not complete or len(seen) == len(expected)))
    require(all(start < index < finish for index, _ in observed))
    return COMPANY_EXISTING_PROGRESS[len(seen) - 1] if seen else None


def company_panic_location(case, lines, start, finish):
    candidates = [(index, line) for index, line in enumerate(lines) if " panicked at " in line]
    if len(candidates) != 1 or not start < candidates[0][0] < finish:
        return None
    selector = re.escape(CASES[case])
    header = re.fullmatch(
        rf"thread '{selector}'(?: \([1-9][0-9]{{0,8}}\))? panicked at "
        r"(src(?:-tauri/src)?/[a-z_/.]+):([1-9][0-9]{0,3}):([1-9][0-9]{0,2}):",
        candidates[0][1],
    )
    if header is None:
        return None
    path, line, column = header.groups()
    sources = EMPLOYER_RETURN_PANIC_SOURCES if case in EMPLOYER_RETURN else COMPANY_PANIC_SOURCES
    source = sources.get(path.removeprefix("src-tauri/"))
    if source is None:
        return None
    label, maximum, cases = source
    number = int(line)
    return (label, number) if case in cases and number <= maximum and int(column) <= 256 else None


def employer_return_failure_location(case, output):
    try:
        lines, start, finish = failed_case_capture(case, output)
        require(not any(REPORT_PROGRESS in line or "EMPLOYER_CHILD_FAILURE" in line for line in lines))
        return company_panic_location(case, lines, start, finish)
    except CheckFailed:
        return None


def child_failure_location(case, lines, start, finish, markers):
    require(case == SELECTED_EMPLOYER and len(markers) == 1)
    at = markers[0]
    parent = company_panic_location(case, lines, start, finish)
    require(parent is not None and parent[0] == "employer-restart")
    panic = next(index for index, line in enumerate(lines) if " panicked at " in line)
    require(start < at < panic < finish - 1 and not any(lines[at + 1:panic])
            and lines[panic + 1] == "an exact employer restart child failed")
    match = re.fullmatch(r"EMPLOYER_CHILD_FAILURE (writer|reader) "
                         r"(employer-choice|employer-restart|source-check) ([1-9][0-9]{0,3})", lines[at])
    require(match is not None and int(match[3]) <= 1024)
    return (match[1], "failed"), (match[2], int(match[3]))


def company_failure_evidence(case, output):
    if case not in COMPANY_FAILURE_CASES:
        return None, None
    try:
        lines, start, finish = failed_case_capture(case, output)
        if case == "company-existing":
            progress = company_existing_progress(lines, start, finish, complete=False)
        else:
            require(not any(REPORT_PROGRESS in line for line in lines))
            progress = None
        markers = [index for index, line in enumerate(lines) if "EMPLOYER_CHILD_FAILURE" in line]
        if markers:
            return child_failure_location(case, lines, start, finish, markers)
        return progress, company_panic_location(case, lines, start, finish)
    except CheckFailed:
        return None, None


def check_output(case, output):
    require(isinstance(output, str))
    lines = output.splitlines()
    require(lines.count("running 1 test") == 1)
    require(lines.count(f"test {CASES[case]} ... ok") == 1)
    results = [line for line in lines if line.startswith("test result:")]
    require(len(results) == 1 and results[0].startswith(
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "))
    require(not any("EMPLOYER_CHILD_FAILURE" in line for line in lines))
    for role, marker in ((ENROLLED_DISCOVERY, DISCOVERY_CONFIRMED), *CAMPAIGN_MARKERS.items()):
        if case != role:
            require(not any(marker in line for line in lines))
    draft_follows = CHECKS[COMPANY_DRAFT_FOLLOWS]
    require([line for line in lines if draft_follows in line]
            == ([draft_follows] if case == COMPANY_DRAFT_FOLLOWS else []))
    signals = [line for line in lines if line.startswith(CHECK_SIGNALS)]
    if case in LOCAL_LETTER_CASES:
        require(not signals)
        check_local_letter_entry(case, lines, results[0])
    elif case in ("company-direct", BESIDE_LEFT_FOLDER):
        require(signals == [*FOLLOW_RETRY, CHECKS[case]])
    elif case == NAMED_PAGE:
        require(signals == [WEBSITE_HANDOFF, CHECKS[case]])
    elif case == SELECTED_EMPLOYER:
        require(signals == [CHECKS[case], COLD_EMPLOYER])
    elif case in PLAIN_CASES:
        require(not signals)
    elif case in EXACT_OWNER_CASES:
        require([line for line in lines if any(signal in line for signal in CHECK_SIGNALS)]
                == [CHECKS[case]]
                and lines.index("running 1 test") < lines.index(f"test {CASES[case]} ... ok"))
    else:
        require(signals == [CHECKS[case]])
    if case in EMPLOYER_RETURN:
        require([line for line in lines if any(signal in line for signal in CHECK_SIGNALS)] == [CHECKS[case]])
    if case in (*REPORT_RETURN, *ACCEPTED_RETURN, *EMPLOYER_RETURN, *REPORT_STORAGE, *EMPLOYER_STORAGE,
                *COMPANY_CASES, *EXACT_OWNER_CASES):
        header = f"---- {CASES[case]} stdout ----"
        require(lines.count(header) == 1
                and lines.index(f"test {CASES[case]} ... ok") < lines.index(header)
                < lines.index(CHECKS[case]) < lines.index(results[0]))
        if case in ("company-direct", BESIDE_LEFT_FOLDER):
            require(lines.index(header) < lines.index(FOLLOW_RETRY[0])
                    < lines.index(FOLLOW_RETRY[1]) < lines.index(CHECKS[case]))
        if case == NAMED_PAGE:
            require(lines.index(header) < lines.index(WEBSITE_HANDOFF) < lines.index(CHECKS[case]))
        if case == SELECTED_EMPLOYER:
            require(lines.index(CHECKS[case]) < lines.index(COLD_EMPLOYER) < lines.index(results[0]))
        if case in (*REPORT_RETURN, *ACCEPTED_RETURN, *EMPLOYER_RETURN,
                    *EMPLOYER_STORAGE, *COMPANY_CASES, *EXACT_OWNER_CASES):
            require([line for line in lines if line.startswith("---- ") and line.endswith(" ----")] == [header])
            require([line for line in lines if line.startswith("test ") and not line.startswith("test result:")]
                    == [f"test {CASES[case]} ... ok"])
        if case in REPORT_RETURN:
            check_report_progress(case, lines, lines.index(header), lines.index(CHECKS[case]), complete=True)
        if case == "company-existing":
            # Enrollment and handoff markers belong only to the independent restart.
            company_existing_progress(lines, lines.index(header), lines.index(CHECKS[case]), complete=True)
    if case not in REPORT_RETURN and case != "company-existing":
        require(not any(REPORT_PROGRESS in line for line in lines))
    if case in COMMANDS or case in SETUP or case in COEXISTENCE:
        require(lines.count("WRITING_CURRENT_PERSON_FIXTURE_ENTERED") == 1)
    if case in COMMANDS or case in COEXISTENCE:
        require(lines.count("STORE_WRITING_FIXTURE_ENTERED") == 1)
    if case in COMMANDS or case == "writing-return":
        require(lines.count("WRITING_COMMAND_FIXTURE_ENTERED") == 1)
    if case in COMMANDS:
        require(any(line.startswith("WRITING_COMMAND_BOUNDARY_REACHED action=") for line in lines))
    if case == "late-names":
        check_observations(lines)


def check_directory(path, owner):
    info = path.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == owner
            and stat.S_IMODE(info.st_mode) == 0o700 and path.resolve(strict=True) == path)
    return info


def check_home_identity(home, uid, expected_identity):
    info = check_directory(home, uid)
    require(f"{info.st_dev}:{info.st_ino}" == expected_identity)
    directory = os.open(home, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    try:
        require(os.path.samestat(info, os.fstat(directory)) and not os.listdir(directory))
        require(os.path.samestat(info, home.lstat()))
    finally:
        os.close(directory)


def require_readable_ancestor(path):
    # The native path walk opens every directory for reading, including ancestors.
    try:
        directory = os.open(path, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    except OSError:
        raise CheckFailed() from None
    try:
        info = os.fstat(directory)
        require(info.st_uid == 0 and not info.st_mode & 0o022 and os.access(path, os.X_OK))
    finally:
        os.close(directory)


def checked_home(expected_identity):
    import pwd
    uid = os.geteuid()
    account = pwd.getpwuid(uid)
    home = Path(account.pw_dir)
    require(uid == os.getuid() != 0 and account.pw_name == "kareero-check"
            and account.pw_shell == "/usr/sbin/nologin" and os.environ["HOME"] == str(home))
    require(home.name == "home" and home.parent.parent == Path("/var/lib")
            and re.fullmatch(r"kareero-assessment\.[a-zA-Z0-9]{10}", home.parent.name))
    for ancestor in home.parents:
        require_readable_ancestor(ancestor)
    check_home_identity(home, uid, expected_identity)
    return home


def prepare_case(home, case):
    require(case.parent == home and case.name.startswith("kareero-account-review-"))
    check_directory(case, os.geteuid())
    require(not any(case.iterdir()))
    for directory in ("config", "cache", "data", "state", "runtime", "tmp"):
        (case / directory).mkdir(mode=0o700)
    profile = case / "data" / APPLICATION
    profile.mkdir(mode=0o700)
    for path, data in ((case / "owned-test-case", b"Synthetic native account review\n"),
                       (profile / "old-saved-item", OLDER_ITEM)):
        with path.open("xb") as f:
            os.fchmod(f.fileno(), 0o600)
            f.write(data)
    return {
        "PATH": "/usr/bin:/bin", "HOME": str(home), "LANG": "C.UTF-8",
        "KAREERO_ACCOUNT_REVIEW_CASE": str(case), "KAREERO_TEST_OWNER_DIRECTORY": str(case / "tmp"),
        "TMPDIR": str(case / "tmp"), "XDG_RUNTIME_DIR": str(case / "runtime"),
        **{f"XDG_{key.upper()}_HOME": str(case / key) for key in ("config", "cache", "data", "state")},
    }


def read_record(path, *, max_bytes=1024 * 1024):
    try:
        meta = path.lstat()
    except FileNotFoundError:
        raise CheckFailed() from None
    require(stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1 and meta.st_uid == os.geteuid()
            and stat.S_IMODE(meta.st_mode) == 0o600 and 0 < meta.st_size <= max_bytes)
    return json.loads(path.read_bytes())


def check_writing_record(path):
    data = read_record(path)
    require(set(data) == {"applicant", "change", "revision", "receipt", "writer_document",
                          "writer_visit", "enrollment_hashes", "protected_hashes"})
    require(set(data["applicant"]) == {"operationId", "applicantId", "enrollmentGeneration", "selectionGeneration"})
    require(all(UUID(value).int != 0 for value in data["applicant"].values()))
    document, visit = UUID(data["writer_document"]), UUID(data["writer_visit"])
    require(document.int != 0 and visit.int != 0 and document != visit)
    require(all(isinstance(data[key], dict) and data[key] for key in ("change", "revision")))
    require(data["receipt"] == {"change": data["change"], "revision": data["revision"]})
    originals = data["enrollment_hashes"]
    require(isinstance(originals, list) and len(originals) == 5
            and all(re.fullmatch(r"[a-f0-9]{64}", digest) for digest in originals))
    protected = data["protected_hashes"]
    require(isinstance(protected, dict) and protected)
    for record in protected.values():
        require(set(record) == {"device", "inode", "mode", "links", "sha256"})
        require(all(type(record[key]) is int for key in ("device", "inode", "mode", "links")))
        require(record["sha256"] is None or re.fullmatch(r"[a-f0-9]{64}", record["sha256"]))


def check_evidence(path):
    data = read_record(path)
    # The native reader validates receipt contents, byte hashes and original file identity.
    require(set(data) == {"goals", "receipts", "profile_hashes", "record_hashes"})
    require(isinstance(data["goals"], list) and len(data["goals"]) == 2
            and len({UUID(goal) for goal in data["goals"]}) == 2)
    require(isinstance(data["receipts"], list) and len(data["receipts"]) == 3
            and all(isinstance(item, dict) and item for item in data["receipts"]))
    profiles, records = data["profile_hashes"], data["record_hashes"]
    require(isinstance(profiles, list) and len(profiles) == 3
            and isinstance(records, dict) and len(records) == 3)
    require(all(re.fullmatch(r"[a-f0-9]{64}", digest) for digest in [*profiles, *records.values()]))


def check_report_record(path):
    data = read_record(path)
    require(path.lstat().st_size <= 64 * 1024 and isinstance(data, dict)
            and set(data) == {"goal", "campaign", "assessment", "namesake_assessment",
                              "campaign_attempt", "requests", "receipts", "unrelated"})
    keys = [data[key] for key in ("goal", "campaign", "assessment", "namesake_assessment")]
    require(all(isinstance(key, str) and UUID(key).int != 0 for key in keys) and len(set(keys)) == 4)
    attempt = data["campaign_attempt"]
    require(isinstance(attempt, str) and re.fullmatch(
        r"[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}", attempt))
    require(all(UUID(attempt) != UUID(key) for key in keys))
    hashes = data["unrelated"]
    require(isinstance(hashes, dict) and "profile/old-saved-item" in hashes
            and {"profile/goal-agent.sqlite3", "profile/goal-vacancies.sqlite3",
                 "profile/campaign-document-packets.sqlite3"}.issubset(hashes)
            and any(key.startswith("config/") for key in hashes)
            and all(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{64}", value) for value in hashes.values()))
    requests, receipts = data["requests"], data["receipts"]
    require(all(isinstance(items, list) and len(items) == 2 for items in (requests, receipts)))
    request_ids, report_ids = set(), set()
    for index, (channel, date) in enumerate((("unknown", None), ("email", "2024-02-29"))):
        request, receipt = requests[index], receipts[index]
        require(isinstance(request, dict) and isinstance(receipt, dict))
        request_id = request.get("requestId")
        require(isinstance(request_id, str) and UUID(request_id).int != 0
                and request == dict(requestId=request_id, reportedChannel=channel, applicationDate=date)
                and receipt.get("kind") == "committed_original" and receipt.get("requestId") == request_id)
        posting = receipt.get("posting")
        require(isinstance(posting, dict) and posting.get("sourceUrl") and posting == receipts[0]["posting"])
        report = receipt.get("report")
        require(isinstance(report, dict) and isinstance(report.get("reportId"), str)
                and UUID(report["reportId"]).int != 0 and report.get("reportedChannel") == channel
                and "applicationDate" in report and report["applicationDate"] == date
                and report.get("revision") == 1 and report.get("withdrawn") is False)
        request_ids.add(request_id)
        report_ids.add(report["reportId"])
    require(len(request_ids) == len(report_ids) == 2)
    require(all(UUID(attempt) != UUID(key) for key in request_ids | report_ids))


def check_accepted_mail_record(path):
    data = read_record(path, max_bytes=4096)
    names = ("goal", "campaign", "assessment", "namesakeAssessment", "attempt", "reportId",
             "reportRequest", "withdrawalRequest")
    require(isinstance(data, dict) and set(data) == {*names, "stateDigest"})
    ids = [data[key] for key in names]
    require(all(isinstance(value, str) for value in ids) and len(set(ids)) == len(names))
    for value in ids:
        try:
            identifier = UUID(value)
        except ValueError:
            raise CheckFailed() from None
        require(identifier.int != 0 and str(identifier) == value)
    require(UUID(data["attempt"]).version == 4 and isinstance(data["stateDigest"], str)
            and re.fullmatch(r"[a-f0-9]{64}", data["stateDigest"]))


def prove_report_return(home, binary):
    prove_history_return(home, binary, REPORT_RETURN, REPORT_EVIDENCE, check_report_record,
                         "Personal application restart")


def prove_accepted_mail_return(home, binary):
    prove_history_return(home, binary, ACCEPTED_RETURN, ACCEPTED_EVIDENCE, check_accepted_mail_record,
                         "Accepted Campaign email restart")


def prove_history_return(home, binary, roles, evidence, validate, journey):
    # Each journey owns a fresh registered case. Publish only a fixed diagnostic
    # after cleanup. The caller releases its success records together.
    failures = (OSError, CheckFailed, subprocess.SubprocessError, ValueError, TypeError, KeyError)
    stage = "launch failed"
    diagnostic = None
    try:
        with tempfile.TemporaryDirectory(prefix="kareero-account-review-", dir=home) as name:
            try:
                root = Path(name)
                environment = prepare_case(home, root)
                old = root / "data" / APPLICATION / "old-saved-item"
                handoff = root / evidence
                unrelated = {EVIDENCE, WRITING_EVIDENCE, REPORT_EVIDENCE, ACCEPTED_EVIDENCE} - {evidence}
                for role in roles:
                    stage = role.rsplit("-", 1)[1] + " launch failed"
                    selector = CASES[role]
                    listing = invoke(binary, root, environment, ["--list", "--ignored", "--exact", selector])
                    check_inventory(selector, listing)
                stage = "writer handoff failed"
                require(not os.path.lexists(handoff))

                def run(role):
                    nonlocal stage
                    label = role.rsplit("-", 1)[1]
                    stage = label + " launch failed"
                    arguments = [CASES[role], "--ignored", "--exact", "--show-output", "--test-threads=1"]
                    if role in REPORT_RETURN:
                        print("Starting native history role", role, flush=True)
                    try:
                        output = invoke(binary, root, environment, arguments)
                    except subprocess.CalledProcessError as error:
                        stage = label + " observation failed"
                        if role in REPORT_RETURN and error.returncode == 101:
                            step = report_failure_step(role, error.output)
                            if step is not None:
                                stage = label + " last step " + step
                        elif (role in EMPLOYER_RETURN and isinstance(error, EmployerVisitFailed)
                              and error.cmd[1:] == arguments):
                            _, location = error.evidence
                            if location is not None:
                                source, line = location
                                stage = f"{label} native failed panic {source} line {line}"
                        raise CheckFailed() from None
                    except subprocess.TimeoutExpired as error:
                        timed = (*REPORT_RETURN, *EMPLOYER_RETURN)
                        stage = label + (" native timeout" if role in timed else " observation failed")
                        if (role == "restored-writer" and isinstance(error, RestoredWriterTimeout)
                                and error.cmd == [str(binary), *arguments]
                                and exact_restored_writer(error.cmd, error.timeout)
                                and error.stage in RESTORED_WRITER_STAGES):
                            stage += " after " + error.stage
                        raise CheckFailed() from None
                    except UnicodeError:
                        stage = label + " observation failed"
                        raise CheckFailed() from None
                    stage = label + " observation failed"
                    check_output(role, output)
                    original.seek(0)
                    require(os.path.samestat(os.fstat(original.fileno()), old.lstat())
                            and old.lstat().st_nlink == 1 and original.read() == OLDER_ITEM)
                    require(not any(os.path.lexists(root / item) for item in unrelated))

                with old.open("rb") as original:
                    run(roles[0])
                    stage = "writer handoff failed"
                    validate(handoff)
                    with handoff.open("rb") as pending:
                        snapshot = pending.read()
                        # Each process exits before the next starts. Every reader
                        # must recover the actual state from native History.
                        for role in roles[1:]:
                            run(role)
                            stage = role.rsplit("-", 1)[1] + " handoff failed"
                            require(os.path.samestat(os.fstat(pending.fileno()), handoff.lstat()))
                            validate(handoff)
                            require(handoff.read_bytes() == snapshot)
            except failures:
                diagnostic = stage
            stage = "cleanup failed"
        require(not os.path.lexists(root) and not any(home.iterdir()))
    except failures:
        diagnostic = stage
    if diagnostic is not None:
        print(journey + " " + diagnostic, flush=True)
        raise CheckFailed()


class UnretiredVisit(Exception):
    """Stop the complete service before any other case may be admitted."""


def require_retired_group(leader):
    deadline = time.monotonic() + 2
    while True:
        try:
            os.killpg(leader, 0)
        except ProcessLookupError:
            return
        except OSError:
            raise UnretiredVisit() from None
        if time.monotonic() >= deadline:
            raise UnretiredVisit()
        time.sleep(0.02)


class EmployerVisitFailed(subprocess.CalledProcessError):
    """Keep the original output inside the retired visit."""

    def __init__(self, status, command, output):
        super().__init__(status, command)
        self.evidence = (None, None)
        if status != 101 or len(output) > 1024 * 1024 or len(command) < 2:
            return
        case = next((name for name in (*RETIRED_VISITS, *EMPLOYER_RETURN)
                     if CASES[name] == command[1]), None)
        if case not in (*COMPANY_FAILURE_CASES, *EMPLOYER_RETURN):
            return
        try:
            if case in EMPLOYER_RETURN:
                if command[2:] == ["--ignored", "--exact", "--show-output", "--test-threads=1"]:
                    self.evidence = None, employer_return_failure_location(case, output.decode("utf-8"))
            else:
                self.evidence = company_failure_evidence(case, output.decode("utf-8"))
        except UnicodeError:
            pass


def exact_restored_writer(command, limit):
    return (limit == RESTORED_WRITER_LIMIT and len(command) == 6
            and Path(command[0]).name == "assessment-tests-protected-employer-discovery"
            and command[1:] == [CASES["restored-writer"], "--ignored", "--exact",
                                "--show-output", "--test-threads=1"])


def restored_writer_progress(output, *, complete=False):
    if type(output) is not bytes or not 0 < len(output) <= 512 or not output.endswith(b"\n"):
        return None
    lines = output[:-1].split(b"\n")
    expected = [RESTORED_WRITER_MARKER + stage.encode("ascii") for stage in RESTORED_WRITER_STAGES]
    if lines != expected[:len(lines)] or (complete and len(lines) != len(expected)):
        return None
    return RESTORED_WRITER_STAGES[len(lines) - 1]


class RestoredWriterTimeout(subprocess.TimeoutExpired):
    """Retain only a validated stage after the exact writer has retired."""

    def __init__(self, command, limit, stage):
        super().__init__(command, limit)
        self.stage = stage


def employer_visit(command, directory, environment, limit):
    # A fixture can own a fresh reader or writer. Retire its private process
    # group before disposing of the account directories.
    restored_writer = exact_restored_writer(command, limit)
    # Keep direct native milestones separate from the test harness transcript.
    # No other role has an additional output channel or a new receipt shape.
    errors = subprocess.PIPE if restored_writer else subprocess.STDOUT
    with subprocess.Popen(command, cwd=directory, env=environment, start_new_session=True,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=errors) as child:
        try:
            output, milestones = child.communicate(timeout=limit)
        except subprocess.TimeoutExpired as error:
            try:
                # The unreaped leader still reserves this process-group ID.
                if child.returncode is None:
                    try:
                        os.killpg(child.pid, 9)
                    except ProcessLookupError:
                        pass
                child.wait(timeout=5)
            except (OSError, subprocess.SubprocessError):
                raise UnretiredVisit() from None
            require_retired_group(child.pid)
            if restored_writer:
                stage = restored_writer_progress(error.stderr)
                if stage is not None:
                    raise RestoredWriterTimeout(command, limit, stage) from None
            raise subprocess.TimeoutExpired(command, limit) from None
        require_retired_group(child.pid)
        if child.returncode:
            # The captured output can contain private child diagnostics.
            raise EmployerVisitFailed(child.returncode, command, output)
        if restored_writer:
            require(restored_writer_progress(milestones, complete=True) is not None)
        return output.decode("utf-8")


def test_flags(case):
    # One case needs only the protected build. Every other needs the account,
    # so its test is ignored until it is asked for.
    return [] if case == OPENING_REVIEW else ["--ignored"]


def visit_arguments(case):
    return [CASES[case], *test_flags(case), "--exact", "--show-output", "--test-threads=1"]


def invoke(binary, directory, environment, arguments):
    # This one visit keeps both writing revisions and all four application
    # roles in the same process, across the company store extension.
    combined = visit_arguments("company-existing")
    # The standalone editor verifies both changes, the original receipts and
    # their same-title neighbour after the writer and reader have exited.
    editor = visit_arguments("report-editor")
    # One case records, reads, changes and reads again in its child.
    renumbered = visit_arguments("recorded_applications_are_read_and_changed_after_the_disk_is_renumbered")
    page_saves = visit_arguments(PAGE_SAVE_FACTS)
    shortage = visit_arguments(WATCH_SHORTAGE)
    limit = 120
    if arguments == combined:
        limit = 360
    elif arguments == editor:
        limit = 240
    elif arguments == renumbered:
        limit = 360
    elif arguments == page_saves:
        # Every refused save opens its own visit, so this case runs long.
        limit = 240
    elif arguments == shortage:
        # Every refused save opens its own visit, and the time differs by more
        # than a factor of two between computers.
        limit = 360
    elif arguments == visit_arguments("a_full_company_log_offers_no_further_set_up"):
        # Every attempt of a full log is stopped and set up.
        limit = 360
    elif arguments[1:] == ["--ignored", "--exact", "--show-output", "--test-threads=1"] and (
            arguments[0] in (CASES["restored-writer"], CASES["restored-reader"])):
        # The writer follows one employer, excludes it, restores it, and
        # reopens the original application at each decision.
        limit = RESTORED_WRITER_LIMIT if arguments[0] == CASES["restored-writer"] else 120
        return employer_visit([str(binary), *arguments], directory, environment, limit)
    else:
        case = next((name for name in RETIRED_VISITS if arguments == visit_arguments(name)), None)
        if case in COMPOUND_EMPLOYER_CASES:
            started = time.monotonic()
            try:
                return employer_visit([str(binary), *arguments], directory, environment, 540)
            finally:
                print(f"Applicant proof elapsed {case} {time.monotonic() - started:.3f}s", flush=True)
        if case is not None:
            if case in REPORT_STOPPED_CASES:
                # Each stop needs a new History entry and a new report save.
                limit = 540
            elif case == "private_note_set_up_completes_every_stop_of_a_first_save":
                # Every stop is completed, used and read again.
                limit = 360
            return employer_visit([str(binary), *arguments], directory, environment, limit)
    return subprocess.run(
        [str(binary), *arguments], cwd=directory, env=environment, check=True, timeout=limit,
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    ).stdout


CASE_FAILURES = (OSError, CheckFailed, subprocess.SubprocessError, ValueError, TypeError, KeyError)


def prove_case(home, binary, case):
    company = case in COMPANY_FAILURE_CASES
    stage = "prepare failed"
    diagnostic = None
    try:
        with tempfile.TemporaryDirectory(prefix="kareero-account-review-", dir=home) as name:
            try:
                root = Path(name)
                environment = prepare_case(home, root)
                old = root / "data" / APPLICATION / "old-saved-item"
                selector = CASES[case]
                stage = "inventory failed"
                check_inventory(selector, invoke(binary, root, environment,
                                                 ["--list", *test_flags(case), "--exact", selector]))
                stage = "artifact failed"
                evidence = root / EVIDENCE
                writing = root / WRITING_EVIDENCE
                require(not os.path.lexists(evidence) and not os.path.lexists(writing))
                with old.open("rb") as original:
                    stage = "launch failed"
                    try:
                        output = invoke(binary, root, environment, visit_arguments(case))
                    except subprocess.CalledProcessError as error:
                        if not company:
                            raise
                        stage = "native failed"
                        if isinstance(error, EmployerVisitFailed):
                            progress, location = error.evidence
                        else:
                            progress, location = (company_failure_evidence(case, error.output)
                                                  if error.returncode == 101 else (None, None))
                        diagnostic = stage, progress, location
                        raise CheckFailed() from None
                    except subprocess.TimeoutExpired:
                        stage = "native timeout"
                        raise CheckFailed() from None
                    except UnicodeError:
                        stage = "observation failed"
                        raise CheckFailed() from None
                    stage = "observation failed"
                    check_output(case, output)
                    stage = "artifact failed"
                    require(os.path.samestat(os.fstat(original.fileno()), old.lstat())
                            and old.lstat().st_nlink == 1 and original.read() == OLDER_ITEM)
                require(not any(os.path.lexists(root / item) for item in (REPORT_EVIDENCE, ACCEPTED_EVIDENCE)))
                if case == "fresh-reader":
                    check_evidence(evidence)
                else:
                    require(not os.path.lexists(evidence))
                if case == "writing-return":
                    check_writing_record(writing)
                else:
                    require(not os.path.lexists(writing))
            except CASE_FAILURES:
                if not company:
                    raise
                if diagnostic is None:
                    diagnostic = stage, None, None
            stage = "cleanup failed"
        require(not os.path.lexists(root) and not any(home.iterdir()))
    except CASE_FAILURES:
        if not company:
            raise
        diagnostic = stage, None, None
    if diagnostic is not None:
        phase, progress, location = diagnostic
        message = f"Company assessment {case} {phase}"
        if phase == "native failed":
            if progress is None:
                message += " last unknown"
            else:
                role, step = progress
                message += f" last {role} {step}"
            if location is None:
                message += " panic unknown"
            else:
                source, line = location
                message += f" panic {source} line {line}"
        print(message, flush=True)
        raise CheckFailed()


def prove_part_cases(home, binary, part):
    original_home = home.lstat()
    failed = False

    def readmit_home():
        check_directory(home, os.geteuid())
        require(os.path.samestat(original_home, home.lstat()) and not any(home.iterdir()))

    for case in CASES:
        if case not in PART_CASES[part]:
            continue
        print("Checking", case, flush=True)
        try:
            prove_case(home, binary, case)
        except CASE_FAILURES:
            if case not in COMPANY_CASES and case not in PLAIN_CASES:
                raise
            if case in PLAIN_CASES:
                print("Failed", case, flush=True)
            failed = True
            # Proceed only after the failed case's disposal and positive fresh
            # admission of the original owned, empty home.
            readmit_home()
        else:
            if case in ("company-direct", BESIDE_LEFT_FOLDER):
                for signal in FOLLOW_RETRY:
                    print(signal, flush=True)
            if case == NAMED_PAGE:
                print(WEBSITE_HANDOFF, flush=True)
            print(CHECKS[case], flush=True)
            if case == SELECTED_EMPLOYER:
                print(COLD_EMPLOYER, flush=True)
    if failed:
        readmit_home()
        raise CheckFailed()


def prove_personal_history(home, binary):
    print("Checking personal application restart", flush=True)
    prove_report_return(home, binary)
    for case in REPORT_RETURN:
        print(CHECKS[case], flush=True)


def prove_history_cases(home, binary):
    prove_personal_history(home, binary)
    print("Checking accepted Campaign email restart", flush=True)
    prove_accepted_mail_return(home, binary)
    for case in ACCEPTED_RETURN:
        print(CHECKS[case], flush=True)


# Each hosted part runs one of these lists in its own private service. Together
# they name every case exactly once.
PART_CASES = {
    "records": ("two-goals", "fresh-reader", "late-names", *COMMANDS, *SETUP, *COEXISTENCE,
                "writing-return", WRITING_FACTS, *LOCAL_LETTER_CASES,
                *(name for names in (*RENUMBERED.values(), *PERSONAL_LETTERS.values()) for name in names),
                *REPORT_STORAGE, *REPORT_STOPPED_CASES),
    "company": (*(case for case in COMPANY_CASES if case != SELECTED_EMPLOYER), *PRIVATE_EXPERIENCE_CASES),
    "employer": (SELECTED_EMPLOYER, *EMPLOYER_STORAGE),
    "history": (*REPORT_RETURN, *ACCEPTED_RETURN),
    "protected": OPTED_IN_CASES,
    "reinstatement": EMPLOYER_RETURN,
    **{part: tuple(name for names in suites.values() for name in names)
       for part, suites in ACCOUNT_PARTS.items()},
}
# These parts install only the protected discovery program.
DISCOVERY_PARTS = ("protected", "reinstatement")


# These controls need the non-default binary but do not claim enrollment.
# No selector, result, or process group is shared with the applicant cases.
PROTECTED_UNITS = (
    "goal_agent::store::protected_application::tests::original_history_and_the_controlled_profile_never_adopt_one_another",
    "goal_agent::store::protected_application::tests::a_replaced_file_or_a_version_number_with_incomplete_tables_cannot_claim",
    "goal_agent::store::protected_application::tests::the_final_original_file_check_and_commit_share_the_writer",
    "goal_agent::delivery::protected_application::local_transport::tests::counts_the_guarded_transfer_and_verified_arrival_separately",
    "goal_agent::delivery::protected_application::local_transport::tests::dropped_transfer_proves_no_local_arrival_but_an_open_channel_does_not",
    "goal_agent::delivery::protected_application::local_transport::tests::mismatched_claim_or_transport_data_never_produces_a_sender",
    "goal_agent::delivery::protected_application::local_transport::tests::receiver_checks_transferred_bytes_even_after_sender_preparation",
    "goal_agent::delivery::protected_application::local_transport::tests::an_arrival_can_be_dropped_or_consumed_only_for_its_original_attempt",
    "campaign::verify::public_openings::reviewed_application_tests::the_application_requires_its_exact_assessed_publication_even_among_current_ties",
    "campaign::verify::public_openings::reviewed_application_tests::campaign_and_company_age_must_each_pass_at_the_final_second",
    "campaign::verify::public_openings::reviewed_application_tests::the_final_cut_refuses_an_expired_campaign_even_when_both_observations_and_ties_are_fresh",
)


def prove_protected_unit(home, binary, selector):
    require(selector in PROTECTED_UNITS and binary == home.parent / "assessment-tests-protected-employer-discovery")
    with tempfile.TemporaryDirectory(prefix="kareero-account-review-", dir=home) as directory:
        root = Path(directory)
        environment = prepare_case(home, root)
        listing = employer_visit([str(binary), "--list", "--exact", selector], root, environment, 120)
        check_inventory(selector, listing)
        output = employer_visit([str(binary), selector, "--exact", "--test-threads=1"], root, environment, 120)
        lines = [line for line in output.splitlines() if line]
        require(len(lines) == 3 and lines[:2] == ["running 1 test", f"test {selector} ... ok"]
                and re.fullmatch(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                                 r"[0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s", lines[2]))
    require(not os.path.lexists(root) and not any(home.iterdir()))


def prove_opening_cases(home, binary):
    original_home = home.lstat()
    identity = f"{original_home.st_dev}:{original_home.st_ino}"
    for selector in PROTECTED_UNITS:
        check_home_identity(home, os.geteuid(), identity)
        print("Checking protected unit", selector, flush=True)
        prove_protected_unit(home, binary, selector)
        check_home_identity(home, os.geteuid(), identity)
        print("KAREERO_PROTECTED_UNIT_CHECK", selector, flush=True)
    for case in OPTED_IN_CASES:
        check_directory(home, os.geteuid())
        require(os.path.samestat(original_home, home.lstat()) and not any(home.iterdir()))
        print("Checking", case, flush=True)
        prove_case(home, binary, case)
        print(CHECKS[case], flush=True)
    check_home_identity(home, os.geteuid(), identity)


def prove_reinstatement_case(home, binary):
    original_home = home.lstat()
    identity = f"{original_home.st_dev}:{original_home.st_ino}"
    check_home_identity(home, os.geteuid(), identity)
    print("Checking original interview after employer reinstatement", flush=True)
    prove_history_return(home, binary, EMPLOYER_RETURN, ACCEPTED_EVIDENCE, check_accepted_mail_record,
                         "Restored employer application restart")
    check_home_identity(home, os.geteuid(), identity)
    for case in EMPLOYER_RETURN:
        print(CHECKS[case], flush=True)


def main():
    arguments = sys.argv[1:]
    if arguments in (["select"], ["select", DISCOVERY_FEATURE]):
        manifest = Path("src-tauri/Cargo.toml").resolve(strict=True)
        unlisted = unlisted_account_tests(manifest.parent / "src")
        for selector in unlisted:
            print("No hosted part runs the account test", selector, file=sys.stderr)
        require(not unlisted)
        binary = select_binary(sys.stdin, manifest, DISCOVERY_FEATURES if len(arguments) == 2 else ())
        require(binary.is_absolute() and binary.resolve(strict=True) == binary
                and binary.parent == manifest.parent / "target/debug/deps"
                and re.fullmatch(r"kareero_lib-[a-f0-9]+", binary.name)
                and binary.is_file() and os.access(binary, os.X_OK))
        print(binary)
        return
    require(len(arguments) == 3 and arguments[0] == "prove"
            and arguments[1] in PART_CASES and re.fullmatch(r"[0-9]+:[0-9]+", arguments[2]))
    _, part, expected_identity = arguments
    os.umask(0o077)
    home = checked_home(expected_identity)
    program = "assessment-tests"
    if part in DISCOVERY_PARTS:
        program += "-" + DISCOVERY_FEATURE
    binary = home.parent / program
    if part == "history":
        prove_history_cases(home, binary)
    elif part == "protected":
        prove_opening_cases(home, binary)
    elif part == "reinstatement":
        prove_reinstatement_case(home, binary)
    else:
        prove_part_cases(home, binary, part)
    require(checked_home(expected_identity) == home)


if __name__ == "__main__":
    try:
        main()
    except (OSError, CheckFailed, UnretiredVisit, subprocess.SubprocessError, ValueError, TypeError, KeyError):
        sys.exit("Applicant assessment proof failed. No case data published.")
