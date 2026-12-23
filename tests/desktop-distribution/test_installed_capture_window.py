"""Pure controls for the additional installed captured-document journey."""

import importlib.util
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import Mock, call, patch

from test_installed_inbox_window import (
    CheckFailure, FIRST, SECOND, controls, record, require, window as inbox_window,
)


def load_window():
    driver = types.ModuleType("installed_desktop_window")
    driver.BUTTONS = ("push button", "button")
    driver.ENTRIES = ("entry", "text")
    driver.VISIBLE_TEXT_ROLES = {"heading", "paragraph", "label", "text", "status bar"}
    driver.controls, driver.require = controls, require
    driver.in_view = lambda node, viewport: "SHOWING" in node["states"]
    driver.text_values = lambda node: {node["name"], node["text"]} - {""}
    driver.visible_text = lambda rows, viewport: " ".join(
        row["name"] for row in rows if "SHOWING" in row["states"])
    receipts = types.ModuleType("installed_inbox_receipts")
    receipts.A, receipts.B = FIRST, SECOND
    receipts.Receipt = receipts.Receiver = object
    receipts.GOAL, receipts.OTHER_GOAL = "Laboratory research", "Field studies"
    fixtures = types.ModuleType("installed_capture_records")
    fixtures.CONTRIBUTION = "I catalogued four sample trays."
    fixtures.SOURCE = "Training register"
    fixtures.MOTIVATION = "I want to bring my careful sample handling to this role."
    dependencies = {"installed_desktop_window": driver, "installed_inbox_receipts": receipts,
                    "installed_capture_records": fixtures, "installed_inbox_window": inbox_window}
    with patch.dict(sys.modules, dependencies):
        spec = importlib.util.spec_from_file_location("installed_capture_window",
            Path(__file__).with_name("installed_capture_window.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


capture = load_window()
TIME = "2026-04-20T08:31:45.123456Z"
REVIEW_TIME = "2026-04-20T08:31:44.983Z"


class CapturedWindowControls(unittest.TestCase):
    def test_direct_packet_action_requires_the_public_posting_and_exact_receipt(self):
        def name(posting, receipt):
            return (f"Prepare or reopen CV and letter for {SECOND.title}, from your browser, "
                    f"Lever public posting · {posting} · Apr 20, 2026, 8:30 AM UTC · Reference {receipt}")

        action = capture.direct_packet_action(SECOND)
        self.assertIsNotNone(action.fullmatch(name(SECOND.posting_id, SECOND.receipt_id)))
        for crossed in (name(SECOND.posting_id, FIRST.receipt_id),
                        name(FIRST.posting_id, SECOND.receipt_id),
                        name(SECOND.posting_id, SECOND.receipt_id) + " extra"):
            self.assertIsNone(action.fullmatch(crossed))
        self.assertIsNone(action.fullmatch(name(SECOND.posting_id, SECOND.receipt_id)
                                           .replace("Prepare or reopen CV and letter", "Assess for this goal")))

    def test_documents_must_show_the_contribution_in_each_named_document_and_the_letter_motivation(self):
        rows = [record("Evidence used in this version", role="heading"),
                record(capture.CONTRIBUTION, role="paragraph"),
                record("CV", role="heading"),
                record(capture.CONTRIBUTION, role="paragraph"),
                record("Cover letter", role="heading"),
                record(capture.MOTIVATION, role="paragraph"),
                record(capture.CONTRIBUTION, role="paragraph")]
        expected = {"cv-contribution", "letter-contribution", "letter-motivation"}
        self.assertEqual(capture.document_marks(rows, None), expected)
        clipped = dict(rows[6], states={"VISIBLE"})
        self.assertEqual(capture.document_marks(rows[:6] + [clipped], None), expected - {"letter-contribution"})
        self.assertEqual(capture.document_marks(rows[:5] + [rows[6]], None), expected - {"letter-motivation"})
        self.assertEqual(capture.document_marks(rows[:3] + rows[4:], None), expected - {"cv-contribution"})
        self.assertEqual(capture.document_marks(rows[:5] + [record("Saved versions", role="heading"),
                                                             rows[5], rows[6]], None), {"cv-contribution"})

    def test_packet_time_uses_the_saved_time_from_the_visible_version_not_the_review_time(self):
        version = record(f"Saved {TIME} · evidence reviewed {REVIEW_TIME}", role="paragraph")
        rows = [version, record(REVIEW_TIME, role="paragraph"),
                record(f"Latest · {REVIEW_TIME}", role="paragraph")]
        self.assertEqual(capture.saved_packet_times(rows, None), {TIME})
        self.assertEqual(capture.saved_packet_times([dict(version, states={"VISIBLE"})], None), set())

    def test_history_requires_one_explicit_original_version_and_its_own_saved_date(self):
        open_version = record("Open saved version 1")
        exact = [open_version, record(f"Latest · {TIME}", role="text")]
        self.assertTrue(capture.original_history(exact))
        for rows in ([open_version, open_version], [open_version, record("Open saved version 2")],
                     [record("Open saved version 2")], [record("Start a new version")],
                     [open_version, record("Open saved version 0")],
                     [open_version, record("Open saved version 2", states={"VISIBLE"})]):
            self.assertFalse(capture.original_history(rows))

    def test_review_and_save_click_only_the_original_packet_actions(self):
        driver, mark = Mock(), Mock()
        driver.focus.return_value = {"text": capture.CONTRIBUTION}
        with patch.multiple(capture, packet_identity=Mock(), read_packet=Mock(),
                            packet_time=Mock(return_value=TIME)):
            self.assertEqual(capture.prepare_packet(driver, FIRST, SECOND, mark), TIME)
            self.assertEqual([item.args[0] for item in driver.click.call_args_list][1:],
                             ["Review CV and cover letter", "Save reviewed version", "Back to listing"])
            self.assertIsNotNone(driver.click.call_args_list[0].args[0].fullmatch(
                f"Prepare or reopen CV and letter for {SECOND.title}, from your browser, "
                f"Lever public posting · {SECOND.posting_id} · Apr 20, 2026, 8:30 AM UTC · Reference {SECOND.receipt_id}"))
            driver.type.assert_called_once_with("Why are you applying?", capture.MOTIVATION, "capture-packet-motivation")
            self.assertEqual([item.args[0] for item in driver.toggle.call_args_list], [
                "I approve this motivation for the letter", "Include " + capture.CONTRIBUTION,
                "I confirm my revised wording matches this fact"])
            self.assertEqual(mark.call_args_list, [call(step) for step in (
                "packet-opened", "packet-wording-approved", "packet-reviewed", "packet-saved", "packet-returned")])

    def test_visible_destinations_match_both_files_in_one_export_directory(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            folder = root / "application-exports" / "packet-sample" / "Version 1"
            folder.mkdir(parents=True)
            cv, letter = folder / "CV.docx", folder / "Cover letter.docx"
            cv.touch()
            with self.assertRaises(CheckFailure):
                capture.export_confirmation(root)
            letter.touch()
            self.assertEqual(capture.export_confirmation(root),
                             f"Files saved on this device. CV: {cv} · Cover letter: {letter}")
            (folder.parent.parent / "packet-another").mkdir()
            with self.assertRaises(CheckFailure):
                capture.export_confirmation(root)

    def test_cold_packet_refuses_different_saved_time_before_export_and_restores_agent_focus(self):
        for actual_time in (TIME, REVIEW_TIME):
            driver, mark = Mock(), Mock()
            driver.snapshot.return_value = [record("Open saved version 1")]
            with patch.multiple(capture, expect_unselected_packet=Mock(), packet_identity=Mock(),
                                export_confirmation=Mock(return_value="exact destinations"),
                                read_packet=Mock(), packet_time=Mock(return_value=actual_time)):
                if actual_time != TIME:
                    with self.assertRaises(CheckFailure):
                        capture.reopen_packet(driver, FIRST, SECOND, TIME, mark)
                    self.assertNotIn("Export Word documents", [item.args[0] for item in driver.click.call_args_list])
                    mark.assert_not_called()
                else:
                    self.assertEqual(capture.reopen_packet(driver, FIRST, SECOND, TIME, mark), TIME)
                    self.assertEqual([item.args[0] for item in driver.click.call_args_list], [
                        "Prepare or reopen CV and letter", "Open saved version 1",
                        "Export Word documents", "Back to agent session"])
                    driver.observe.assert_any_call("exact destinations", reason="capture-packet-export")
                    driver.return_focus.assert_called_once_with("Prepare or reopen CV and letter")
                    self.assertEqual(mark.call_args_list, [call(step) for step in (
                        "original-packet-reopened", "word-export-confirmed", "packet-returned-to-agent")])

    def test_first_window_is_direct_only_and_cold_window_enters_exact_agent_selection(self):
        driver, receiver = Mock(), object()
        mark = Mock()
        with patch.multiple(capture, confirm_fact=Mock(), create_goal=Mock(),
                deliver_and_link=Mock(side_effect=[FIRST, SECOND]), earlier_goal=Mock(),
                save_direct_assessment=Mock(return_value=TIME), prepare_packet=Mock(return_value=REVIEW_TIME),
                agent_open=Mock(), select_for_agent=Mock(), later_goal_empty=Mock(),
                reopen_saved_assessment=Mock(return_value=TIME), reopen_packet=Mock(return_value=REVIEW_TIME)):
            result = capture.prepare(driver, receiver, mark)
            self.assertEqual(result, (FIRST, SECOND, TIME, REVIEW_TIME))
            capture.confirm_fact.assert_called_once_with(driver)
            self.assertEqual(capture.create_goal.call_count, 2)
            capture.save_direct_assessment.assert_called_once_with(driver, FIRST, SECOND)
            capture.prepare_packet.assert_called_once_with(driver, FIRST, SECOND, mark)
            capture.agent_open.assert_not_called()
            capture.select_for_agent.assert_not_called()
            mark.reset_mock()
            self.assertEqual(capture.reopen(driver, FIRST, SECOND, TIME, REVIEW_TIME, mark), (TIME, REVIEW_TIME))
            capture.later_goal_empty.assert_called_once_with(driver)
            capture.agent_open.assert_called_once_with(driver)
            capture.select_for_agent.assert_called_once_with(driver, FIRST, SECOND)
            capture.reopen_saved_assessment.assert_called_once_with(driver, FIRST, SECOND, TIME)
            capture.reopen_packet.assert_called_once_with(driver, FIRST, SECOND, REVIEW_TIME, mark)
            capture.prepare_packet.assert_called_once()
            capture.save_direct_assessment.assert_called_once()


if __name__ == "__main__":
    unittest.main()
