"""Pure controls for the additional installed captured-document journey."""

from contextlib import contextmanager, nullcontext
import time
import importlib.util
from pathlib import Path
import sys
import tempfile
import types
import unittest
from unittest.mock import ANY, Mock, call, patch

import installed_form_reader as reader
from installed_inbox_check import CheckFailure as ReaderFailure, SEARCH_STEPS
from test_installed_inbox_window import (
    CheckFailure, FIRST, SECOND, controls, record, require, window as inbox_window,
)



def mock_session(snapshot):
    observer = types.SimpleNamespace(snapshot=snapshot, before_tab=lambda: None, finish=lambda: time.monotonic() + 15)
    return lambda _: nullcontext(observer)

def load_window():
    driver = types.ModuleType("installed_desktop_window")
    driver.BUTTONS = ("push button", "button")
    driver.ENTRIES = ("entry", "text")
    driver.DISCLOSURES = driver.BUTTONS + ("summary", "section")
    driver.SELECTS = ("combo box", "list box")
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
    fixtures.LATER_SEARCH = "laboratoire"
    fixtures.CapturePacketSnapshot = types.SimpleNamespace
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
    def test_saved_search_opens_the_second_confirmation_before_assessment_and_creates_the_fact_in_agent(self):
        driver, receiver, mark = Mock(), object(), Mock()
        with patch.multiple(capture, create_goal=Mock(), confirm_fact=Mock(),
                deliver_and_link=Mock(side_effect=[FIRST, SECOND]), read_linked_application=Mock(),
                earlier_goal=Mock(), save_direct_assessment=Mock(return_value=TIME),
                agent_open=Mock(), select_for_agent=Mock(), expect_unselected_packet=Mock(),
                prepare_packet=Mock(return_value=REVIEW_TIME)):
            stages = Mock()
            for name in ("read_linked_application", "save_direct_assessment", "agent_open", "select_for_agent", "prepare_packet"):
                stages.attach_mock(getattr(capture, name), name)
            self.assertEqual(capture.prepare(driver, receiver, mark, saved_search=True),
                             (FIRST, SECOND, TIME, REVIEW_TIME))
            self.assertEqual(capture.deliver_and_link.call_args_list, [
                call(driver, receiver, FIRST, choose_earlier=True),
                call(driver, receiver, SECOND, FIRST, choose_earlier=True, stop_at_confirmation=True)])
            self.assertEqual(stages.mock_calls, [
                call.read_linked_application(driver, FIRST, SECOND, mark),
                call.save_direct_assessment(driver, FIRST, SECOND), call.agent_open(driver),
                call.select_for_agent(driver, FIRST, SECOND), call.prepare_packet(driver, FIRST, SECOND, mark, first_fact=True)])
            capture.earlier_goal.assert_not_called()
            capture.confirm_fact.assert_not_called()

    def test_linked_application_needs_one_shift_tab_and_one_return_before_the_original_empty_editor(self):
        driver, mark = Mock(), Mock()
        with patch.multiple(capture, linked_focus=Mock(), packet_identity=Mock(), empty_application=Mock(),
                            linked_editor_ready=Mock(return_value=True)):
            capture.read_linked_application(driver, FIRST, SECOND, mark)
            self.assertEqual(driver.key.call_args_list, [call("Shift+Tab", "linked-prepare-focus"),
                                                         call("Return", "linked-original-editor")])
            capture.packet_identity.assert_called_once_with(driver, SECOND, FIRST, "Application packet", reason="linked-original-editor")
            capture.empty_application.assert_called_once_with(driver, capture.require, check_answers=True,
                                                              reason="linked-original-editor")
            driver.click.assert_called_once_with("Back to listing", "linked-listing-return")
            self.assertEqual(mark.call_args_list, [call("linked-prepare-focused"), call("linked-original-editor-opened"),
                                                  call("linked-listing-returned")])
            self.assertEqual(capture.linked_focus.call_args_list[:2], [
                call(driver, "Back Linked to Laboratory research on this device.", "linked-prepare-focus"),
                call(driver, "Prepare or reopen CV and letter", "linked-prepare-focus")])
            returned = capture.linked_focus.call_args_list[-1].args[1]
            self.assertIsNotNone(returned.fullmatch(
                f"Prepare or reopen CV and letter for {SECOND.title}, from your browser, "
                f"Lever public posting · {SECOND.posting_id} · Apr 20, 2026, 8:30 AM UTC · Reference {SECOND.receipt_id}"))
            self.assertIsNone(returned.fullmatch(
                f"Prepare or reopen CV and letter for {FIRST.title}, from your browser, "
                f"Lever public posting · {FIRST.posting_id} · Apr 20, 2026, 8:30 AM UTC · Reference {FIRST.receipt_id}"))

    def test_linked_editor_requires_the_exact_goal_and_excludes_the_other_receipt_before_navigation(self):
        rows = [record("Application packet", role="heading"),
                record("Laboratory research · Browser", role="paragraph"),
                record("Add a career fact"), record("Back to listing")]
        self.assertTrue(capture.linked_editor_ready(rows, FIRST))
        for changed in ([rows[0], record("Other Laboratory research · Browser", role="paragraph"), *rows[2:]],
                        [*rows, record(FIRST.receipt_id, role="paragraph")],
                        [*rows, record("Application packet", role="heading")], rows[:-1]):
            self.assertFalse(capture.linked_editor_ready(changed, FIRST))

    def test_failed_linked_handoff_does_not_find_a_fallback_path_or_mark_a_return(self):
        for boundary, completed in (("focus", []), ("original", [call("linked-prepare-focused")]),
                                    ("return", [call("linked-prepare-focused"), call("linked-original-editor-opened")])):
            with self.subTest(boundary=boundary):
                driver, mark = Mock(), Mock()
                focus = Mock(side_effect={"focus": [None, CheckFailure("focus")],
                                          "original": [None, None],
                                          "return": [None, None, CheckFailure("return")]}[boundary])
                identity = Mock(side_effect=CheckFailure("original") if boundary == "original" else None)
                with patch.multiple(capture, linked_focus=focus, packet_identity=identity, empty_application=Mock(),
                                    linked_editor_ready=Mock(return_value=True)):
                    with self.assertRaises(CheckFailure):
                        capture.read_linked_application(driver, FIRST, SECOND, mark)
                self.assertEqual(mark.call_args_list, completed)
                if boundary in ("focus", "original"):
                    driver.click.assert_not_called()
                else:
                    driver.click.assert_called_once_with("Back to listing", "linked-listing-return")
                if boundary == "focus":
                    driver.key.assert_called_once_with("Shift+Tab", "linked-prepare-focus")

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
                "Include " + capture.CONTRIBUTION, "I approve this motivation for the letter",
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


FILES = (("CV.docx", 1402, "a" * 64), ("Cover letter.docx", 2051, "b" * 64))
VACANCY = f"browser:{SECOND.receipt_id}:{SECOND.operation_id}:{SECOND.digest}"
ORIGINAL = types.SimpleNamespace(selected_vacancy=VACANCY, packet_version=1,
    packet_operation="123e4567-e89b-42d3-a456-426614174021", packet_time=TIME,
    cv=(("title", "Curriculum vitae"), ("body", "Accents & <sample>")),
    letter=(("title", "Application for this job"), ("body", "A different <motivation> & reason")))


def attachment_tree():
    def heading(value):
        return record(value, role="heading")

    def paragraph(value):
        return record(value, role="paragraph")

    def summary(value="SHA-256", **kwargs):
        return record(value, role="unknown", **kwargs)

    return [heading("Review Word attachments"), heading("CV.docx"), paragraph("1,402 bytes"),
            summary(states={"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE", "FOCUSABLE"}),
            paragraph(FILES[0][2]), heading(ORIGINAL.cv[0][1]), paragraph(ORIGINAL.cv[1][1]),
            heading("Cover letter.docx"), paragraph("2 051 bytes"),
            summary(states={"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE", "FOCUSABLE", "FOCUSED"}),
            paragraph(FILES[1][2]), heading(ORIGINAL.letter[0][1]), paragraph(ORIGINAL.letter[1][1]),
            paragraph("Saving creates a new local copy in Kareero’s application data. Nothing is sent."),
            record("Save both Word files"), record("Continue to Gmail in Agent"), record("Back to saved version")]


def reviewed_save_tree(focused):
    rows = attachment_tree()
    rows[1:1] = [
        record("Laboratory research · Browser", role="paragraph"),
        record(SECOND.title, role="heading"),
        record("Captured " + SECOND.observed_at, role="paragraph"),
        record("Receipt " + SECOND.receipt_id, role="paragraph"),
        record("Original listing", role="unknown", states={"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"}),
        record(SECOND.url, role="paragraph"),
        record(capture.SAVED_HEADING, role="heading"),
        record("Saved " + ORIGINAL.packet_time + " · evidence reviewed " + REVIEW_TIME, role="paragraph"),
        record("Saved operation · " + ORIGINAL.packet_operation, role="paragraph"),
        record("These files are generated from saved wording.", role="paragraph"),
    ]
    for index, row in enumerate(rows):
        row["native"] = (27, "42", ":1.27", f"/org/a11y/atspi/accessible/{index}")
    digest = [row for row in rows if row["name"] == "SHA-256"][-1]
    save = next(row for row in rows if row["name"] == capture.REVIEWED_SAVE)
    save["states"].add("FOCUSABLE")
    if focused == "save":
        digest["states"].remove("FOCUSED")
        save["states"].add("FOCUSED")
    return rows, digest, save


def strict_reviewed_rows(rows, *, structural_focus=False, unrelated_focus=False):
    states = {"VISIBLE", "SHOWING"}
    focused = states | {"FOCUSED", "FOCUSABLE"} if structural_focus else states
    structure = [
        dict(record("Kareero", role="application", states=states.copy()), id=0, parent=None, depth=0),
        dict(record("Kareero", role="frame", states=states.copy()), id=1, parent=0, depth=1),
        dict(record("", role="scroll pane", states=focused.copy()), id=2, parent=1, depth=2),
        dict(record("", role="document web", states=focused.copy()), id=3, parent=2, depth=3),
    ]
    for row in structure:
        row["native"] = (17, "42", ":1.17", f"/org/a11y/atspi/accessible/root_{row['id']}")
    if unrelated_focus:
        structure.append(dict(record("", role="scroll pane", states={"VISIBLE", "FOCUSED", "FOCUSABLE"}),
                              id=4, parent=1, depth=2,
                              native=(17, "42", ":1.17", "/org/a11y/atspi/accessible/other_pane")))
    return [*structure, *(dict(row, id=index, parent=3, depth=4) for index, row in enumerate(rows, 5))]


class CapturedAttachmentControls(unittest.TestCase):
    def test_letter_stops_at_the_exact_export_explanation_before_the_one_save_button(self):
        rows = attachment_tree()
        boundary = len(rows) - 4
        expected = capture.attachment_observations(rows, None, ORIGINAL, FILES)
        self.assertIn(("Cover letter.docx", 1), expected)
        for additions in ([record("unexpected text", role="paragraph")], [rows[boundary]], [rows[boundary + 1]]):
            with self.assertRaises(CheckFailure):
                capture.attachment_observations(rows[:boundary] + additions + rows[boundary:], None, ORIGINAL, FILES)
        for dropped in (boundary, boundary + 1):
            with self.assertRaises(CheckFailure):
                capture.attachment_observations(rows[:dropped] + rows[dropped + 1:], None, ORIGINAL, FILES)

    def test_reviewed_export_stops_on_the_first_contradiction_before_the_next_key(self):
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = CheckFailure
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        cases = (
            ("digest conflicts", "digest-focus", False),
            ("digest unrelated focus", "digest-focus", False),
            ("digest clipped", "digest-focus", False),
            ("duplicate save", "save-focus", False),
            ("other posting", "origin", False),
            ("listing closed", "origin", False),
            ("extra paragraph", "origin", False),
            ("disabled save", "save-focus", True),
            ("save clipped", "save-focus", True),
            ("save conflicts", "save-focus", True),
            ("save unrelated focus", "save-focus", True),
            ("save substituted", "save-focus", True),
            ("digest substituted", "digest-focus", True),
            ("operation substituted", "origin", True),
            ("saved time changed", "origin", True),
            ("letter changed", "origin", True),
            ("keyboard window changed", "pre-return-keyboard", True),
        )
        for case, reason, after_tab in cases:
            with self.subTest(case=case):
                before, digest, save = reviewed_save_tree("digest")
                after, next_digest, next_save = reviewed_save_tree("save")
                desktop.input_command = Mock(side_effect=["41", "43"] if case == "keyboard window changed" else None,
                                             return_value="41")
                if case == "digest conflicts":
                    save["states"].add("FOCUSED")
                elif case == "digest clipped":
                    digest["states"].remove("SHOWING")
                elif case == "duplicate save":
                    before.append(dict(save, native=("duplicate", 1)))
                elif case == "other posting":
                    before[6]["name"] = FIRST.url
                elif case == "listing closed":
                    before[6]["states"].clear()
                elif case == "extra paragraph":
                    before.insert(-4, dict(record("unreviewed wording", role="paragraph"), native=("extra", 1)))
                elif case == "disabled save":
                    next_save["states"].remove("ENABLED")
                elif case == "save clipped":
                    next_save["states"].remove("SHOWING")
                elif case == "save conflicts":
                    next_digest["states"].add("FOCUSED")
                elif case == "save substituted":
                    next_save["native"] = ("replacement", 1)
                elif case == "digest substituted":
                    next_digest["native"] = ("replacement", 2)
                elif case == "operation substituted":
                    after[9]["native"] = ("replacement", 3)
                elif case == "saved time changed":
                    after[8]["name"] = after[8]["name"].replace(TIME, REVIEW_TIME)
                elif case == "letter changed":
                    after[-5]["name"] += " edited"
                mark = Mock()
                driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
                driver.client.return_value = (0, 0, 960, 700)
                snapshot = Mock(side_effect=[
                    (strict_reviewed_rows(before, unrelated_focus=case == "digest unrelated focus"),
                     driver.client.return_value),
                    (strict_reviewed_rows(after, unrelated_focus=case == "save unrelated focus"),
                     driver.client.return_value),
                ])
                with patch.dict(sys.modules, {"installed_desktop_window": desktop}), patch.multiple(
                        capture, reviewed_word_session=mock_session(snapshot), read_reviewed_folder=Mock()):
                    with self.assertRaisesRegex(CheckFailure, "^reviewed-word-" + reason + "$"):
                        capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                    capture.read_reviewed_folder.assert_not_called()
                self.assertEqual(driver.key.call_args_list, [call("Tab", "reviewed-word-tab", before_dispatch=ANY)] if after_tab else [])
                self.assertEqual(snapshot.call_count, 2 if after_tab else 1)
                mark.assert_not_called()

    def test_the_pre_mark_wheel_scan_ends_on_the_same_fully_visible_digest_without_keys(self):
        driver = Mock()
        clipped, digest, _ = reviewed_save_tree("digest")
        digest["states"].remove("SHOWING")
        visible, _, _ = reviewed_save_tree("digest")

        def scan(collect, done, reason):
            self.assertEqual(reason, "attachment-digest-control")
            # Shallow wheel snapshots only demonstrate that the existing
            # focus is visible. They carry no native ancestry witness.
            ancestor = record("", role="document web", states={"FOCUSED", "FOCUSABLE"})
            collect([ancestor, *clipped], None)
            self.assertFalse(done())
            collect([ancestor, *visible], None)
            self.assertTrue(done())

        driver.scan.side_effect = scan
        capture.finish_reviewed_pair(driver)
        driver.scan.assert_called_once()
        driver.key.assert_not_called()
        driver.focus.assert_not_called()
        driver.disclose.assert_not_called()

    def test_reviewed_export_requires_one_complete_visible_read_only_path(self):
        path = "/home/synthetic/application-exports/packet-Ab123/Version 1"
        folder = record("Folder path for this visit", role="entry", text=path,
                        states={"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"})
        rows = [record("Saved CV.docx and Cover letter.docx in a new local folder.", role="status bar"),
                record("Folder path for this visit", role="heading"), folder]
        self.assertEqual(capture.reviewed_folder_projection(rows, None), folder)
        for changed in (
                [*rows, folder], rows[:2] + [dict(folder, states=folder["states"] | {"EDITABLE"})],
                rows[:2] + [dict(folder, states=folder["states"] - {"SHOWING"})],
                rows[:2] + [dict(folder, text=path.replace("Version 1", "Version 2"))],
                rows[:2] + [dict(folder, text="file://" + path)],
                rows[:1] + [folder]):
            with self.assertRaises(CheckFailure):
                capture.reviewed_folder_projection(changed, None)

    # Browser receipt and attachment SHA-256 values belong to separate evidence.
    folder_other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))

    def scoped_reviewed_folder_rows(self, status=capture.REVIEWED_RESULT):
        path = "/home/Résumé  and field notes/application-exports/packet-Ab123/Version 1"
        rows, _, save = reviewed_save_tree("save")
        save["name"] = "Word files saved"
        rows = strict_reviewed_rows(rows)

        def add(name, role, parent, **options):
            node = record(name, role=role, **options)
            node.update(id=len(rows) + 1, parent=parent["id"], actual_parent=parent["id"],
                        depth=parent["depth"] + 1, native=(27, "42", ":1.27",
                        f"/org/a11y/atspi/accessible/receipt_{len(rows)}"))
            rows.append(node)
            return node

        section = add("", "section", rows[3])
        for node in rows[4:-1]:
            node.update(parent=section["id"], actual_parent=section["id"], depth=5)
        receipt = add("Word file save result", "section", section)
        saved_action = next(row for row in rows if row["name"] == "Word files saved")
        saved_action.update(parent=receipt["id"], actual_parent=receipt["id"], depth=receipt["depth"] + 1)
        result = add(status, "status bar", receipt)
        if status != capture.REVIEWED_RESULT:
            return rows, receipt, result, None, None
        location = add("", "section", receipt)
        label = add(capture.REVIEWED_FOLDER, "heading", location)
        field = add(capture.REVIEWED_FOLDER, "entry", location, text=path,
                    states={"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"})
        field.update(labelled_by=capture.REVIEWED_FOLDER, label_ids=(label["id"],))
        add("Copy folder path", "push button", receipt)
        return rows, receipt, result, label, field

    def test_reviewed_folder_plan_pins_both_attachment_headings_and_digest_values(self):
        rows, receipt, _, _, _ = self.scoped_reviewed_folder_rows("Saving the two Word files on this device…")
        save = next(row for row in rows if row["name"] == "Word files saved")
        save.update(name=capture.REVIEWED_SAVE, id=max(row["id"] for row in rows) + 1,
                    parent=receipt["id"], actual_parent=receipt["id"], depth=receipt["depth"] + 1)
        operation = next(row for row in rows if row["name"].startswith("Saved operation"))
        summaries = [row for row in rows if row["name"] == "SHA-256"]
        proof = ((operation["native"],), tuple(row["native"] for row in summaries), (save["native"],), None)
        receipt_path, anchors, save_path = capture.folder_receipt_plan(rows, proof)
        self.assertEqual(save_path[:-1], receipt_path)
        self.assertEqual(dict(anchors)[save_path], (save["native"][:2], "push button", None, None))
        leaves = [(role, name) for _, (_, role, name, _) in anchors]
        self.assertIn(("heading", "CV.docx"), leaves)
        self.assertIn(("heading", "Cover letter.docx"), leaves)
        self.assertIn(("paragraph", FILES[0][2]), leaves)
        self.assertIn(("paragraph", FILES[1][2]), leaves)

    def landmark_receipt_plan_fixture(self, role="landmark"):
        rows, receipt, _, _, _ = self.scoped_reviewed_folder_rows("Saving the two Word files on this device…")
        receipt["role"] = role
        save = next(row for row in rows if row["name"] == "Word files saved")
        save.update(name=capture.REVIEWED_SAVE, id=max(row["id"] for row in rows) + 1)
        operation = next(row for row in rows if row["name"].startswith("Saved operation"))
        summaries = [row for row in rows if row["name"] == "SHA-256"]
        proof = ((operation["native"],), tuple(row["native"] for row in summaries), (save["native"],), None)
        return rows, receipt, save, proof

    def test_reviewed_folder_landmark_is_the_unique_original_save_carrier_at_both_boundaries(self):
        before, carrier, _, proof = self.landmark_receipt_plan_fixture()
        route, anchors, save_path = capture.folder_receipt_plan(before, proof)
        self.assertEqual(save_path[:-1], route)
        self.assertEqual(dict(anchors)[route],
                         (carrier["native"][:2], "landmark", "Word file save result", None))
        after, receipt, _, _, field = self.scoped_reviewed_folder_rows()
        receipt["role"] = "landmark"
        observed = capture.reviewed_folder_receipt_projection(after, None, self.folder_other, ORIGINAL)
        self.assertIs(observed, field)

    def test_reviewed_folder_mixed_role_carriers_are_refused_before_return_and_after_save(self):
        for other_role in ("landmark", "panel", "grouping"):
            with self.subTest(other_role=other_role):
                before, carrier, _, proof = self.landmark_receipt_plan_fixture("section")
                before.append(dict(carrier, role=other_role, id=max(row["id"] for row in before) + 1,
                                   native=(*carrier["native"][:3], "/org/a11y/atspi/accessible/other_carrier")))
                with self.assertRaisesRegex(CheckFailure, "^reviewed-word-origin$"):
                    capture.folder_receipt_plan(before, proof)
                after, receipt, _, _, _ = self.scoped_reviewed_folder_rows()
                after.append(dict(receipt, role=other_role, id=max(row["id"] for row in after) + 1,
                                  native=(*receipt["native"][:3], "/org/a11y/atspi/accessible/other_carrier")))
                with self.assertRaisesRegex(CheckFailure, "^reviewed-word-folder-binding$"):
                    capture.reviewed_folder_receipt_projection(after, None, self.folder_other, ORIGINAL)

    def test_reviewed_folder_landmark_cannot_borrow_a_save_from_its_sibling(self):
        before, carrier, save, proof = self.landmark_receipt_plan_fixture()
        capture.folder_receipt_plan(before, proof)
        save.update(parent=carrier["parent"], actual_parent=carrier["parent"], depth=carrier["depth"])
        with self.assertRaisesRegex(CheckFailure, "^reviewed-word-origin$"):
            capture.folder_receipt_plan(before, proof)
        after, receipt, _, _, _ = self.scoped_reviewed_folder_rows()
        receipt["role"] = "landmark"
        save = next(row for row in after if row["name"] == "Word files saved")
        save.update(parent=receipt["parent"], actual_parent=receipt["parent"], depth=receipt["depth"])
        with self.assertRaisesRegex(CheckFailure, "^reviewed-word-folder-field$"):
            capture.reviewed_folder_receipt_projection(after, None, self.folder_other, ORIGINAL)

    def test_reviewed_folder_receipt_reports_the_first_specific_failed_gate(self):
        for fault in ("status", "binding", "field", "literal-text"):
            with self.subTest(fault=fault):
                rows, _, status, label, field = self.scoped_reviewed_folder_rows()
                if fault == "status":
                    status["name"] = "Kareero could not confirm the export."
                elif fault == "binding":
                    next(row for row in rows if row["name"].startswith("Saved operation"))["name"] += "-other"
                elif fault == "field":
                    field["label_ids"] = (label["id"] + 100,)
                else:
                    field["text"] = "relative/application-exports/packet-Ab123/Version 1"
                with self.assertRaisesRegex(CheckFailure, "^reviewed-word-folder-" + fault + "$"):
                    capture.reviewed_folder_receipt_projection(rows, None, self.folder_other, ORIGINAL)

    def test_reviewed_folder_receipt_projects_literal_unicode_and_repeated_spaces_from_original_scope(self):
        rows, _, _, _, field = self.scoped_reviewed_folder_rows()
        result = capture.reviewed_folder_receipt_projection(rows, None, self.folder_other, ORIGINAL)
        self.assertIs(result, field)
        self.assertEqual(result["text"], "/home/Résumé  and field notes/application-exports/packet-Ab123/Version 1")

    def test_reviewed_folder_receipt_rejects_foreign_or_unowned_result_controls(self):
        for fault in ("foreign receipt", "wrong operation", "wrong pair", "status moved", "label moved",
                      "missing label relation", "editable", "wrong owner", "duplicate field", "expired"):
            with self.subTest(fault=fault):
                rows, _, status, label, field = self.scoped_reviewed_folder_rows()
                if fault == "foreign receipt":
                    rows.append(record("Receipt " + self.folder_other.receipt_id, role="paragraph"))
                elif fault == "wrong operation":
                    next(row for row in rows if row["name"].startswith("Saved operation"))["name"] += "-other"
                elif fault == "wrong pair":
                    next(row for row in rows if row["name"] == "Cover letter.docx")["name"] = "Other letter.docx"
                elif fault == "status moved":
                    status.update(parent=3, actual_parent=3, depth=4)
                elif fault == "label moved":
                    label.update(parent=3, actual_parent=3, depth=4)
                elif fault == "missing label relation":
                    field.update(labelled_by="", label_ids=())
                elif fault == "editable":
                    field["states"].add("EDITABLE")
                elif fault == "wrong owner":
                    field["native"] = (19, "42", ":1.19", field["native"][3])
                elif fault == "duplicate field":
                    rows.append(dict(field, id=field["id"] + 20,
                                     native=(*field["native"][:3], "/org/a11y/atspi/accessible/duplicate")))
                else:
                    status["name"] = "Kareero could not confirm the export. Check the saved version again."
                with self.assertRaises(CheckFailure):
                    capture.reviewed_folder_receipt_projection(rows, None, self.folder_other, ORIGINAL)

    def test_reviewed_folder_receipt_pending_does_not_confirm_or_accept_a_malformed_path(self):
        rows, _, _, _, _ = self.scoped_reviewed_folder_rows("Saving the two Word files on this device…")
        self.assertIsNone(capture.reviewed_folder_receipt_projection(rows, None, self.folder_other, ORIGINAL))
        for path in ("relative/application-exports/packet-Ab123/Version 1",
                     "/home/../application-exports/packet-Ab123/Version 1",
                     "/home//application-exports/packet-Ab123/Version 1",
                     "/home/Résumé/application-exports/packet-Ab123/Version 2",
                     "/home/" + "a" * 1024 + "/application-exports/packet-Ab123/Version 1"):
            with self.subTest(path=path):
                rows, _, _, _, field = self.scoped_reviewed_folder_rows()
                field["text"] = path
                with self.assertRaises(CheckFailure):
                    capture.reviewed_folder_receipt_projection(rows, None, self.folder_other, ORIGINAL)

    def test_reviewed_export_uses_one_tab_and_one_return_and_marks_confirmation_after_readback(self):
        found = "/home/synthetic/application-exports/packet-Ab123/Version 1"
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = CheckFailure
        desktop.input_command = Mock(return_value="41")
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        for agrees in (True, False):
            driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
            mark = Mock()
            before, _, _ = reviewed_save_tree("digest")
            after, _, _ = reviewed_save_tree("save")
            driver.client.return_value = (0, 0, 960, 700)
            snapshot = Mock(side_effect=[(strict_reviewed_rows(before, structural_focus=True), driver.client.return_value),
                                         (strict_reviewed_rows(after, structural_focus=True), driver.client.return_value)])
            with self.subTest(agrees=agrees), patch.dict(sys.modules, {"installed_desktop_window": desktop}), patch.multiple(capture,
                    reviewed_word_session=mock_session(snapshot),
                    read_reviewed_folder=Mock(side_effect=None if agrees else CheckFailure("reviewed-word-folder"),
                                              return_value=found)):
                visit = Mock()
                visit.attach_mock(driver.key, "key")
                visit.attach_mock(snapshot, "snapshot")
                if agrees:
                    self.assertEqual(capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark), found)
                else:
                    with self.assertRaisesRegex(CheckFailure, "^reviewed-word-folder$"):
                        capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                self.assertEqual([entry[0] for entry in visit.mock_calls], ["snapshot", "key", "snapshot", "key"])
                self.assertEqual(driver.key.call_args_list,
                                 [call("Tab", "reviewed-word-tab", before_dispatch=ANY), call("Return", "reviewed-word-save", before_dispatch=ANY)])
                driver.focus.assert_not_called()
                driver.disclose.assert_not_called()
                driver.observe.assert_not_called()
                driver.snapshot.assert_not_called()
                self.assertEqual(mark.call_args_list, [call("reviewed-word-save-activated"),
                    *([call("reviewed-word-folder-confirmed")] if agrees else [])])

    def test_scrolled_review_checks_each_original_boundary_control_independently(self):
        client = (0, 0, 960, 700)
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        for focused in ("digest", "save"):
            for fault in (None, "not showing", "clipped", "disabled"):
                with self.subTest(focused=focused, fault=fault):
                    rows, digest, save = reviewed_save_tree(focused)
                    target = digest if focused == "digest" else save
                    rows = strict_reviewed_rows(rows, structural_focus=True)
                    document = next(row for row in rows if row["role"] == "document web")
                    document["states"] = {"VISIBLE", "ENABLED", "SENSITIVE", "FOCUSED", "FOCUSABLE"}
                    document["rect"] = (0, -900, 960, 1600)
                    boundary = next(row for row in rows if row["native"] == target["native"])
                    boundary["states"] = set(boundary["states"])
                    if fault == "not showing":
                        boundary["states"].discard("SHOWING")
                    elif fault == "clipped":
                        boundary["rect"] = (0, 695, 120, 20)
                    elif fault == "disabled":
                        boundary["states"].discard("ENABLED")
                    observer = types.SimpleNamespace(snapshot=Mock(return_value=(rows, client)))
                    driver = Mock()
                    with patch.object(capture, "reviewed_word_viewport", return_value=client):
                        def proof():
                            return capture.reviewed_save_proof(driver, object(), SECOND, other, ORIGINAL, FILES,
                                                               on_save=focused == "save", observer=observer)

                        if fault is None:
                            self.assertEqual(proof()[-1], client)
                        else:
                            with self.assertRaises(CheckFailure):
                                proof()
                    observer.snapshot.assert_called_once_with(
                        "reviewed-word-pre-tab" if focused == "digest" else "reviewed-word-pre-return")
                    driver.key.assert_not_called()

    def test_reviewed_export_retains_one_observer_through_tab_and_requires_retirement_before_return(self):
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = CheckFailure
        desktop.input_command = Mock(return_value="41")
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        for fault in ("none", "first protocol", "second protocol", "failed exit", "hanging reader", "stray child"):
            with self.subTest(fault=fault):
                driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
                driver.client.return_value = (0, 0, 960, 700)
                mark = Mock()
                before, _, _ = reviewed_save_tree("digest")
                after, _, _ = reviewed_save_tree("save")
                observations = [(strict_reviewed_rows(rows), driver.client.return_value) for rows in (before, after)]
                events = []
                prefix = "reviewed-word-pre-tab" if fault == "first protocol" else "reviewed-word-pre-return"
                refusal = prefix + ("-reader-timeout" if fault == "hanging reader" else "-reader-unclassified")

                def snapshot(boundary):
                    events.append(boundary)
                    if (fault == "first protocol" and boundary.endswith("pre-tab")
                            or fault == "second protocol" and boundary.endswith("pre-return")):
                        raise ReaderFailure(refusal)
                    return observations[boundary.endswith("pre-return")]

                def retire():
                    events.append("retire")
                    if fault in ("failed exit", "hanging reader", "stray child"):
                        raise ReaderFailure(refusal)
                    return time.monotonic() + 15

                live = types.SimpleNamespace(snapshot=snapshot, before_tab=lambda: None, finish=retire)

                @contextmanager
                def session(window):
                    self.assertIs(window, driver)
                    events.append("start")
                    try:
                        yield live
                    finally:
                        events.append("exit")

                driver.key.side_effect = lambda name, _, **kwargs: events.append(name)
                with (patch.dict(sys.modules, {"installed_desktop_window": desktop}),
                      patch.object(capture, "reviewed_word_session", side_effect=session, create=True) as launch,
                      patch.object(reader, "read_once", side_effect=observations) as legacy,
                      patch.object(capture, "read_reviewed_folder", return_value="verified folder") as folder):
                    if fault == "none":
                        self.assertEqual(capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark),
                                         "verified folder")
                        self.assertEqual(events, ["start", "reviewed-word-pre-tab", "Tab",
                                                  "reviewed-word-pre-return", "retire", "exit", "Return"])
                        folder.assert_called_once()
                    else:
                        with self.assertRaisesRegex(ReaderFailure, "^" + refusal + "$"):
                            capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                        expected = ["start", "reviewed-word-pre-tab"]
                        if fault != "first protocol":
                            expected += ["Tab", "reviewed-word-pre-return"]
                        if fault in ("failed exit", "hanging reader", "stray child"):
                            expected.append("retire")
                        self.assertEqual(events, [*expected, "exit"])
                        folder.assert_not_called()
                        mark.assert_not_called()
                    launch.assert_called_once_with(driver)
                    legacy.assert_not_called()

    def test_reviewed_export_refuses_if_final_active_check_exhausts_time_or_reader_exits(self):
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = CheckFailure
        desktop.input_command = Mock(return_value="41")
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        before, _, _ = reviewed_save_tree("digest")
        after, _, _ = reviewed_save_tree("save")
        for fault in ("reader exits before Tab", "deadline before Return"):
            with self.subTest(fault=fault):
                driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
                driver.client.return_value = (0, 0, 960, 700)
                mark = Mock()
                now = 0
                live_child = True
                dispatched = []

                def before_tab():
                    if not live_child:
                        raise ReaderFailure("reviewed-word-pre-tab-reader-transport")

                def key(name, reason, *, before_dispatch=None):
                    nonlocal live_child, now
                    if name == "Tab" and fault == "reader exits before Tab":
                        live_child = False
                    if name == "Return" and fault == "deadline before Return":
                        now = 15
                    if before_dispatch is not None:
                        before_dispatch()
                    dispatched.append(name)

                observer = types.SimpleNamespace(
                    snapshot=Mock(side_effect=[(strict_reviewed_rows(rows), driver.client.return_value)
                                               for rows in (before, after)]),
                    before_tab=before_tab, finish=lambda: 15)
                driver.key.side_effect = key
                reason = "reviewed-word-pre-tab-reader-transport" if fault == "reader exits before Tab" else (
                    "reviewed-word-pre-return-reader-timeout")
                with (patch.dict(sys.modules, {"installed_desktop_window": desktop}),
                      patch.object(capture, "reviewed_word_session", return_value=nullcontext(observer)),
                      patch.object(capture.time, "monotonic", side_effect=lambda: now),
                      patch.object(capture, "read_reviewed_folder") as folder,
                      self.assertRaisesRegex(ReaderFailure if fault == "reader exits before Tab" else CheckFailure,
                                             "^" + reason + "$")):
                    capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                self.assertEqual(dispatched, ["Tab"] if fault == "deadline before Return" else [])
                folder.assert_not_called()
                mark.assert_not_called()

    def test_reader_refusal_is_bound_to_the_actual_keyboard_boundary(self):
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = CheckFailure
        desktop.input_command = Mock(return_value="41")
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        before, _, _ = reviewed_save_tree("digest")
        for after_tab, fault in (
            (after_tab, fault) for after_tab in (False, True) for fault in (
                "local-parent", "process-generation", "process-account", "handle-process",
                "handle-generation", "handle-bus", "handle-path", "handle-repeated",
                "role-missing", "reverse-position", "handle-serialized")
        ):
            with self.subTest(after_tab=after_tab, fault=fault):
                boundary = "reviewed-word-pre-return" if after_tab else "reviewed-word-pre-tab"
                refusal = reader.diagnostic_reason(None, boundary, ("reader-fault:" + fault).encode())
                self.assertEqual(refusal, boundary + "-reader-" + fault)
                driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
                driver.client.return_value = (0, 0, 960, 700)
                mark = Mock()

                def receive(stage):
                    if stage == boundary:
                        raise CheckFailure(refusal)
                    self.assertTrue(after_tab)
                    self.assertEqual(stage, "reviewed-word-pre-tab")
                    return strict_reviewed_rows(before, structural_focus=True), driver.client.return_value

                with (patch.dict(sys.modules, {"installed_desktop_window": desktop}),
                      patch.object(capture, "reviewed_word_session", side_effect=mock_session(receive)),
                      self.assertRaisesRegex(CheckFailure, "^" + refusal + "$")):
                    capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                self.assertEqual(driver.key.call_args_list, [call("Tab", "reviewed-word-tab", before_dispatch=ANY)] if after_tab else [])
                mark.assert_not_called()

    def test_an_untitled_owned_window_stops_input_at_either_reviewed_export_boundary(self):
        desktop = types.ModuleType("installed_desktop_window")
        desktop.CheckFailure = ReaderFailure
        other = types.SimpleNamespace(**(vars(FIRST) | {"digest": "c" * 64}))
        before, _, _ = reviewed_save_tree("digest")
        after, _, _ = reviewed_save_tree("save")
        for boundary in ("reviewed-word-pre-tab", "reviewed-word-pre-return"):
            with self.subTest(boundary=boundary):
                driver = Mock(window="0x29", generation="original", process=types.SimpleNamespace(pid=17))
                driver.client.return_value = (0, 0, 960, 700)
                mark = Mock()

                def command(tool, option, *, reason):
                    if (tool, option) == ("xdotool", "getwindowfocus"):
                        return "41"
                    self.assertEqual((tool, option), ("wmctrl", "-lp"))
                    listing = "0x29 0 17 synthetic Kareero"
                    if reason == boundary + "-inventory":
                        listing += "\n0x2a 0 17 synthetic"
                    return listing

                desktop.input_command = command
                with (patch.dict(sys.modules, {"installed_desktop_window": desktop}),
                      patch.object(reader.ReviewedWordReader, "before_tab"),
                      patch.object(reader.ReviewedWordReader, "request", side_effect=[
                          strict_reviewed_rows(before), strict_reviewed_rows(after)]) as read,
                      patch.object(capture, "read_reviewed_folder") as folder):
                    with self.assertRaisesRegex(ReaderFailure, "^" + boundary + "-inventory$"):
                        capture.save_reviewed_word_files(driver, other, SECOND, ORIGINAL, FILES, mark)
                    folder.assert_not_called()
                if boundary == "reviewed-word-pre-tab":
                    driver.key.assert_not_called()
                    read.assert_not_called()
                else:
                    driver.key.assert_called_once_with("Tab", "reviewed-word-tab", before_dispatch=ANY)
                    read.assert_called_once()
                    self.assertEqual(read.call_args.args[0], "reviewed-word-pre-tab")
                mark.assert_not_called()

    def test_attachment_comparison_associates_ordered_full_words_and_bytes_with_each_name(self):
        rows = attachment_tree()
        all_marks = {(name, label) for name, _, _ in FILES for label in ("name", "size", "digest", 0, 1)}
        self.assertEqual(capture.attachment_observations(rows, None, ORIGINAL, FILES), all_marks)
        clipped = list(rows)
        clipped[6] = dict(clipped[6], states={"VISIBLE"})
        self.assertEqual(capture.attachment_observations(clipped, None, ORIGINAL, FILES),
                         all_marks - {("CV.docx", 1)})
        for left, right in ((2, 8), (4, 10), (6, 12), (5, 6), (1, 7)):
            changed = list(rows)
            changed[left], changed[right] = changed[right], changed[left]
            with self.assertRaises(CheckFailure):
                capture.attachment_observations(changed, None, ORIGINAL, FILES)
        for index, value in ((2, "1,403 bytes"), (4, "a" * 63), (6, "Accents & sample"),
                             (10, "B" * 64), (8, "20,51 bytes")):
            changed = list(rows)
            changed[index] = dict(changed[index], name=value)
            with self.assertRaises(CheckFailure):
                capture.attachment_observations(changed, None, ORIGINAL, FILES)
        with self.assertRaises(CheckFailure):
            capture.attachment_observations(rows[:7] + [record("Extra text", role="paragraph")] + rows[7:],
                                            None, ORIGINAL, FILES)

    def test_repeated_digest_summary_is_bound_to_its_own_file_section(self):
        rows = attachment_tree()
        self.assertIs(capture.attachment_digest_control(rows, "CV.docx"), rows[3])
        self.assertIs(capture.attachment_digest_control(rows, "Cover letter.docx"), rows[9])
        hidden = list(rows)
        hidden[3] = dict(rows[3], states={"VISIBLE", "ENABLED", "SENSITIVE"})
        with self.assertRaises(CheckFailure):
            capture.attachment_digest_control(hidden, "CV.docx")
        with self.assertRaises(CheckFailure):
            capture.attachment_digest_control(rows[:4] + [rows[3]] + rows[4:], "CV.docx")
        fallback = list(rows)
        fallback[3] = dict(rows[3], name="", text="\ufffcSHA-256")
        self.assertIs(capture.attachment_digest_control(fallback, "CV.docx"), fallback[3])

    def test_attachment_journey_calls_the_exact_saved_controls_and_one_confirmation(self):
        second = types.SimpleNamespace(**vars(SECOND), vacancy_id=VACANCY)
        driver, mark = Mock(), Mock()
        with patch.multiple(capture, earlier_goal=Mock(), agent_open=Mock(), expect_unselected_packet=Mock(),
                            open_saved_attachment_version=Mock(), packet_identity=Mock(),
                            read_attachment_pair=Mock(), read_session_offer=Mock(),
                            read_confirmed_session=Mock(), verify_no_account=Mock()):
            capture.review_attachments(driver, FIRST, second, ORIGINAL, FILES, mark)
            capture.earlier_goal.assert_called_once_with(driver)
            capture.agent_open.assert_called_once_with(driver)
            capture.expect_unselected_packet.assert_called_once_with(driver, FIRST, second, "capture-agent-selection")
            capture.open_saved_attachment_version.assert_called_once_with(driver, FIRST, second, ORIGINAL)
            capture.read_attachment_pair.assert_called_once_with(driver, ORIGINAL, FILES)
            capture.read_session_offer.assert_called_once_with(driver, second, ORIGINAL)
            capture.read_confirmed_session.assert_called_once_with(driver, second, ORIGINAL, FILES)
            capture.verify_no_account.assert_called_once_with(driver)
            self.assertEqual([item.args[0] for item in driver.click.call_args_list], [
                "Review Word attachments", "Continue to Gmail in Agent", "Use these reviewed documents"])
            self.assertEqual(mark.call_args_list, [call(step) for step in capture.ATTACHMENT_STEPS])
            driver.click.reset_mock()
            mark.reset_mock()
            with self.assertRaises(CheckFailure):
                capture.review_attachments(driver, FIRST, second, ORIGINAL, tuple(reversed(FILES)), mark)
            driver.click.assert_not_called()
            mark.assert_not_called()

    def test_saved_search_requires_the_exact_new_query_and_two_distinct_matching_controls(self):
        inspect = inbox_window.agent_inspect
        rows = [record('Search terms for saved vacancies', role='entry', text='laboratoire'),
                record('Results for · laboratoire', role='paragraph'),
                record('2 saved vacancies matched.', role='heading'),
                record(inspect(FIRST)), record(inspect(SECOND))]
        self.assertTrue(capture.search_results_ready(rows, FIRST, SECOND))
        for invalid in (rows[:-1], rows + [rows[-1]], rows + [record(inspect(FIRST) + ' extra')],
                        [dict(rows[0], text='Technicienne'), *rows[1:]],
                        [rows[0], dict(rows[1], name='Results for · Technicienne'), *rows[2:]],
                        [*rows[:3], dict(rows[3], name=inspect(SECOND)), rows[4]],
                        [*rows[:-1], dict(rows[-1], states={'VISIBLE'})],
                        rows + [record('Selected outside these results', role='heading')]):
            self.assertFalse(capture.search_results_ready(invalid, FIRST, SECOND))

    def test_listing_read_is_bound_to_the_inspected_reference_despite_the_other_agent_selection(self):
        first = types.SimpleNamespace(**dict(vars(FIRST), observed_at=TIME))
        second = types.SimpleNamespace(**dict(vars(SECOND), observed_at=TIME))
        rows = [record('Opportunities', role='heading'), record(first.title, role='heading'),
                record('Reference ' + first.receipt_id, role='paragraph'),
                record('Saved listing loaded.', role='paragraph'), record('Back to saved results'),
                record(capture.saved_search_packet_action(first)), record('Listing details', role='heading'),
                record('The job description was not captured.', role='paragraph')]
        for label, value in (('Goal', capture.GOAL), ('Employer', 'Not captured'), ('Source', 'Lever public posting'),
                             ('Original listing', first.url), ('Public posting ID', first.posting_id),
                             ('Read in the browser', first.observed_at)):
            rows.extend([record(label, role='paragraph'), record(value, role='paragraph')])
        rows += [record('Assessment for the selected vacancy', role='heading'),
                 record('Reference ' + second.receipt_id, role='paragraph')]
        exact = capture.search_listing_marks(rows, None, first, second)
        self.assertIn(('Original listing', 'value'), exact)
        self.assertIn(('Public posting ID', 'value'), exact)
        self.assertIn(('heading', 'Reference ' + first.receipt_id), exact)
        for key in ('Original listing', 'Public posting ID'):
            index = next(i for i, item in enumerate(rows) if item['name'] == key)
            broken = rows[:index + 1] + rows[index + 2:]
            with self.assertRaises(CheckFailure):
                capture.search_listing_marks(broken, None, first, second)
        for broken in ([dict(item, name=second.url) if item['name'] == first.url else item for item in rows],
                       [dict(item, name='Reference ' + second.receipt_id) if item['name'] == 'Reference ' + first.receipt_id else item for item in rows],
                       [dict(item, name=capture.saved_search_packet_action(second)) if item['name'] == capture.saved_search_packet_action(first) else item for item in rows]):
            with self.assertRaises(CheckFailure):
                capture.search_listing_marks(broken, None, first, second)

    def test_saved_search_visits_the_other_listing_first_and_returns_without_any_selection_or_export(self):
        second = types.SimpleNamespace(**vars(SECOND), vacancy_id=VACANCY)
        for fail in (None, inbox_window.agent_inspect(FIRST), 'Review Word attachments'):
            with self.subTest(fail=fail):
                driver, mark = Mock(), Mock()
                driver.snapshot.return_value = [record('Open saved version 1')]
                if fail is not None:
                    def check_focus(name, *_):
                        if name == fail:
                            raise CheckFailure('saved-search-focus')
                    driver.focused_in_view.side_effect = check_focus
                with patch.multiple(capture, earlier_goal=Mock(), read_search_listing=Mock(),
                                    search_results_ready=Mock(return_value=True), packet_identity=Mock(), read_packet=Mock(),
                                    packet_time=Mock(return_value=TIME), read_attachment_pair=Mock(), verify_search_selection=Mock()):
                    if fail is None:
                        capture.review_saved_search(driver, FIRST, second, ORIGINAL, FILES, mark)
                        self.assertEqual(mark.call_args_list, [call(step) for step in SEARCH_STEPS])
                        capture.read_attachment_pair.assert_called_once_with(driver, ORIGINAL, FILES)
                        self.assertEqual([entry.args[1] for entry in capture.read_search_listing.call_args_list], [FIRST, second, second])
                    else:
                        with self.assertRaises(CheckFailure):
                            capture.review_saved_search(driver, FIRST, second, ORIGINAL, FILES, mark)
                        self.assertNotEqual(mark.call_count, len(SEARCH_STEPS))
                    actions = ['Search saved vacancies', 'Search saved vacancies', inbox_window.agent_inspect(FIRST),
                               'Back to saved results', inbox_window.agent_inspect(second), capture.saved_search_packet_action(second),
                               'Open saved version 1', 'Review Word attachments', 'Back to saved version', 'Back to listing',
                               'Back to saved results', 'Back to goal']
                    clicked = [entry.args[0] for entry in driver.click.call_args_list]
                    self.assertEqual(clicked, actions[:len(clicked)])
                    if fail is None:
                        self.assertEqual(clicked, actions)
                    driver.type.assert_called_once_with('Search terms for saved vacancies', 'laboratoire', 'saved-search-query')

    def test_saved_search_export_marker_stays_between_matching_pair_and_return(self):
        driver, mark = Mock(), Mock()
        second = types.SimpleNamespace(**vars(SECOND), vacancy_id=VACANCY)
        driver.snapshot.return_value = [record("Open saved version 1")]
        folder = "/home/synthetic/application-exports/packet-Ab123/Version 1"
        def saved(*args):
            mark("reviewed-word-save-activated")
            mark("reviewed-word-folder-confirmed")
            return folder
        with patch.multiple(capture, earlier_goal=Mock(), read_search_listing=Mock(),
                            search_results_ready=Mock(return_value=True), packet_identity=Mock(), read_packet=Mock(),
                            packet_time=Mock(return_value=TIME), read_attachment_pair=Mock(), verify_search_selection=Mock(),
                            finish_reviewed_pair=Mock(),
                            save_reviewed_word_files=Mock(side_effect=saved)):
            path = Mock()
            path.attach_mock(capture.read_attachment_pair, "read")
            path.attach_mock(capture.finish_reviewed_pair, "finish")
            path.attach_mock(mark, "mark")
            path.attach_mock(capture.save_reviewed_word_files, "save")
            result = capture.review_saved_search(driver, FIRST, second, ORIGINAL, FILES, mark, save_word_files=True)
        self.assertEqual(result, folder)
        steps = [event.args[0] for event in mark.call_args_list]
        index = steps.index("saved-search-word-pair-matched")
        self.assertEqual(steps[index:index + 4], [
            "saved-search-word-pair-matched", "reviewed-word-save-activated",
            "reviewed-word-folder-confirmed", "saved-search-version-returned",
        ])
        self.assertEqual([step for step in steps if not step.startswith("reviewed-word-")], list(SEARCH_STEPS))
        pair = path.mock_calls.index(call.mark("saved-search-word-pair-matched"))
        self.assertEqual(path.mock_calls[pair - 2:pair + 2], [
            call.read(driver, ORIGINAL, FILES), call.finish(driver), call.mark("saved-search-word-pair-matched"),
            call.save(driver, FIRST, second, ORIGINAL, FILES, mark),
        ])

    def test_only_the_additional_mode_continues_after_no_account(self):
        second = types.SimpleNamespace(**vars(SECOND), vacancy_id=VACANCY)
        driver, mark = Mock(), Mock()
        for handback in (False, True):
            with self.subTest(handback=handback), patch.multiple(capture, earlier_goal=Mock(), agent_open=Mock(),
                    expect_unselected_packet=Mock(), open_saved_attachment_version=Mock(), packet_identity=Mock(),
                    read_attachment_pair=Mock(), read_session_offer=Mock(), read_confirmed_session=Mock(),
                    verify_no_account=Mock(), return_to_saved_pair=Mock()):
                parent = Mock()
                parent.attach_mock(capture.verify_no_account, 'no_account')
                parent.attach_mock(capture.return_to_saved_pair, 'handback')
                capture.review_attachments(driver, FIRST, second, ORIGINAL, FILES, mark, handback=handback)
                self.assertEqual(parent.mock_calls, [call.no_account(driver)] +
                    ([call.handback(driver, FIRST, second, ORIGINAL, FILES, mark)] if handback else []))

    def test_handback_checks_focus_before_navigation_and_reads_the_original_pair_again(self):
        second = types.SimpleNamespace(**vars(SECOND), vacancy_id=VACANCY)
        driver, mark = Mock(), Mock()
        driver.snapshot.return_value = []
        with patch.multiple(capture, packet_identity=Mock(), packet_time=Mock(return_value=ORIGINAL.packet_time),
                            read_attachment_pair=Mock()):
            capture.return_to_saved_pair(driver, FIRST, second, ORIGINAL, FILES, mark)
            self.assertEqual([item.args[0] for item in driver.click.call_args_list],
                             ["Review Word attachments", "Back to saved version"])
            driver.key.assert_called_once_with("Return", "attachment-handback-focus")
            self.assertLess(driver.method_calls.index(call.focused_in_view("Return to saved documents", capture.BUTTONS,
                "attachment-handback-focus")), driver.method_calls.index(call.key("Return", "attachment-handback-focus")))
            self.assertLess(driver.method_calls.index(call.focused_in_view("Review Word attachments", capture.BUTTONS,
                "attachment-handback-focus")), driver.method_calls.index(call.click("Review Word attachments", "attachment-handback-pair")))
            capture.read_attachment_pair.assert_called_once_with(driver, ORIGINAL, FILES)
            self.assertEqual(mark.call_args_list, [call(step) for step in capture.HANDBACK_STEPS])
            driver.reset_mock()
            mark.reset_mock()
            driver.focused_in_view.side_effect = CheckFailure("attachment-handback-focus")
            with self.assertRaises(CheckFailure):
                capture.return_to_saved_pair(driver, FIRST, second, ORIGINAL, FILES, mark)
            driver.key.assert_not_called()
            driver.click.assert_not_called()
            mark.assert_not_called()
            driver.focused_in_view.side_effect = None
            capture.packet_time.return_value = "another saved time"
            with self.assertRaisesRegex(CheckFailure, "attachment-handback-version"):
                capture.return_to_saved_pair(driver, FIRST, second, ORIGINAL, FILES, mark)
            driver.click.assert_not_called()

    def test_requires_the_connections_action_in_the_document_review(self):
        from unittest.mock import Mock
        window = Mock()
        window.snapshot.return_value = [record("Open Connections"), record("Go to Connections")]
        capture.verify_no_account(window)
        window.expect.assert_called_once_with("Go to Connections", reason="attachment-no-account")

    def test_no_account_rejects_any_visible_compose_controls_even_if_disabled(self):
        base = [record("Open Connections"), record("Return to saved documents")]
        self.assertTrue(capture.no_mail_form(base))
        for name, role in (("Gmail account", "combo box"), ("Recipient email", "entry"),
                           ("Subject", "entry"), ("Message", "text"), ("Review application", "push button"),
                           ("Write your email", "heading")):
            self.assertFalse(capture.no_mail_form(base + [record(name, role=role, states={"VISIBLE"})]))
        self.assertTrue(capture.no_mail_form(base + [record("Recipient email", role="entry", states=set())]))


if __name__ == "__main__":
    unittest.main()
