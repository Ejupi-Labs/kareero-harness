"""Bound the private observer and authorize form actions only on matching live fields."""

import json
import subprocess
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

from test_installed_desktop_window import load_window as captured_window
import installed_form_reader as reader
from test_installed_packet_window import load_window as entered_window
import installed_packet_question as question


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def choice(name="Include a confirmed fact", **changes):
    row = {"name": name, "labelled_by": name, "role": "check box", "text": "",
           "rect": [10, 10, 200, 30],
           "states": {"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE", "FOCUSED"}}
    row.update(changes)
    return row


class FormReaderTests(unittest.TestCase):
    def test_bounds_and_closed_private_reply(self):
        row = choice(states=["VISIBLE", "FOCUSED"])
        data = json.dumps([row]).encode()
        self.assertEqual(reader.decode_rows(data)[0]["states"], {"VISIBLE", "FOCUSED"})
        for invalid in (b"", b"[]", b"{?}", b"x" * (reader.MAX_REPLY + 1),
                        json.dumps([dict(row, extra=True)]).encode(),
                        json.dumps([dict(row, states=["unknown"])]).encode()):
            with self.assertRaises((ValueError, TypeError)):
                reader.decode_rows(invalid)

    def test_child_receives_only_native_identity_and_is_reaped_on_success(self):
        window = Mock()
        window.process.pid = 123
        window.generation = "42"
        row = choice(states=["VISIBLE"])
        child = Mock(pid=456)
        child.wait.return_value = 0
        child.poll.return_value = 0

        def start(args, **kwargs):
            self.assertEqual(args[:2], ["/usr/bin/python3", "-EsB"])
            self.assertEqual(Path(args[2]).name, "installed_form_reader.py")
            self.assertEqual(args[3:], ["123", "42"])
            self.assertIsNotNone(kwargs["stdout"])
            self.assertTrue(kwargs["start_new_session"])
            kwargs["stdout"].write(json.dumps([row]).encode())
            return child

        with patch.object(reader.subprocess, "Popen", side_effect=start), \
                patch.object(reader, "group_gone", return_value=True):
            self.assertEqual(reader.fresh_snapshot(window, require)[0]["name"], row["name"])
        self.assertEqual(window.active.call_count, 2)
        self.assertEqual(child.wait.call_count, 1)

    def test_reader_timeout_terminates_and_reaps_the_child_without_using_output(self):
        window = Mock()
        window.process.pid = 123
        window.generation = "42"
        child = Mock(pid=456)
        child.poll.return_value = None
        child.wait.side_effect = [subprocess.TimeoutExpired("reader", 8), -9]
        with patch.object(reader.subprocess, "Popen", return_value=child), \
                patch.object(reader.os, "killpg") as kill, \
                patch.object(reader, "group_gone", return_value=True):
            with self.assertRaisesRegex(ValueError, "form-reader-unavailable"):
                reader.fresh_snapshot(window, require)
        kill.assert_called_once_with(child.pid, reader.signal.SIGKILL)
        self.assertEqual(child.wait.call_count, 2)
        self.assertEqual(window.active.call_count, 2)

    def test_exact_choice_with_missing_state_wins_over_a_different_focused_checkbox(self):
        window = Mock()
        heard = choice("I approve this motivation for the letter")
        target = choice(states={"FOCUSABLE", "ENABLED", "SENSITIVE"})
        window.snapshot.return_value = [heard, target]
        with patch.object(question.time, "sleep"), self.assertRaisesRegex(ValueError, "^packet-fact-state$"):
            question.reach_field(window, target["name"], ("check box",), "packet-fact", require)
        window.focused_in_view.assert_not_called()

    def test_identify_the_observed_stop_without_accepting_any_other_choice(self):
        approval = choice("I approve this motivation for the letter")
        empty = ("Which project or job supports this application? Add and confirm it in Career profile, "
                 "then return to this listing.")
        for rows, expected in (
                ([choice(empty, role="paragraph", states={"VISIBLE"})], "empty-list"),
                ([choice(role="label", states={"VISIBLE"})], "caption-only"),
                ([choice("Include a different contribution")], "include-changed"),
                ([choice("")], "next-unnamed"),
                ([choice("Review CV and cover letter", role="push button")], "next-review"),
                ([choice("Unrelated private fact")], "next-choice"),
                ([choice("Unrelated private control", role="entry")], "next-other"),
                ([], "next-unfocused")):
            for reason in ("packet-fact", "capture-fact"):
                window = Mock()
                window.snapshot.side_effect = [[approval]] + [rows] * 24
                with self.subTest(expected=expected, reason=reason), patch.object(question.time, "sleep"), \
                        self.assertRaisesRegex(ValueError, "^" + reason + "-" + expected + "$"):
                    question.reach_field(window, choice()["name"], ("check box",), reason, require)
                window.focused_in_view.assert_not_called()
                self.assertEqual([call.args[0] for call in window.key.call_args_list], ["Tab"] * 24)

    def test_report_the_traversal_deadline_independently_of_an_unknown_checkbox(self):
        window = Mock()
        window.snapshot.return_value = [choice("Private choice")]
        with patch.object(question.time, "monotonic", side_effect=[0, 29]), \
                self.assertRaisesRegex(ValueError, "^capture-fact-deadline$"):
            question.reach_field(window, choice()["name"], ("check box",), "capture-fact", require)
        window.key.assert_not_called()
        window.focused_in_view.assert_not_called()

    def test_offscreen_contribution_is_reached_before_visibility_is_required(self):
        window = Mock()
        target = choice()
        other = choice("Other choice")
        window.snapshot.side_effect = [[other], [target]]
        window.focused_in_view.return_value = target
        with patch.object(question.time, "sleep"):
            self.assertIs(question.reach_field(window, target["name"], ("check box",), "packet-fact", require), target)
        window.key.assert_called_once_with("Tab", "packet-fact-focus")
        window.focused_in_view.assert_called_once_with(target["name"], ("check box",), "packet-fact-clipped")

    def test_refuse_missing_conflicting_names_roles_states_and_duplicate_fields(self):
        for rows, reason in (
                ([choice(labelled_by="")], "relation"),
                ([choice(name="", labelled_by="Include a confirmed fact")], "relation"),
                ([choice(labelled_by="Another label")], "relation"),
                ([choice(role="entry")], "role"),
                ([choice(states={"FOCUSED", "VISIBLE"})], "state"),
                ([choice(), choice()], "duplicate")):
            window = Mock()
            window.snapshot.return_value = rows
            with patch.object(question.time, "sleep"), self.assertRaisesRegex(ValueError, "packet-fact-" + reason):
                question.reach_field(window, "Include a confirmed fact", ("check box",), "packet-fact", require)
            window.focused_in_view.assert_not_called()

    def test_require_the_named_answer_itself_to_own_the_keyboard(self):
        target = choice(question.QUESTION, role="entry")
        target["states"].add("EDITABLE")
        target["states"].remove("FOCUSABLE")
        window = Mock()
        window.snapshot.return_value = [target, choice("Another control")]
        with self.assertRaisesRegex(ValueError, "packet-motivation-focus"):
            question.reach_answer(window, ("entry", "text"), "packet-motivation", require)
        window.key.assert_not_called()
        window.focused_in_view.assert_not_called()

    def test_recheck_the_same_focused_field_before_entering_any_answer(self):
        target = choice(question.QUESTION, role="entry")
        target["states"].add("EDITABLE")
        stale = {**target, "states": target["states"] - {"FOCUSABLE"}}

        def wait(ready, reason, seconds):
            self.assertFalse(ready([stale, choice("Another control")]))
            self.assertFalse(ready([target, choice("Another control")]))
            self.assertTrue(ready([target]))
            return [target]

        for driver, prefix in ((entered_window(), "packet"), (captured_window(), "capture-packet")):
            with self.subTest(driver=driver.__name__):
                window = Mock()
                window.client.return_value = (0, 0, 480, 300)
                window.wait.side_effect = wait
                self.assertIs(driver.Window.focused_in_view(
                    window, target["name"], ("entry", "text"), prefix + "-motivation-clipped"), target)
                window.key.assert_not_called()
