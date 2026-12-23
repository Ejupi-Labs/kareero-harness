"""A local document editor must accept typing only in the applicant's named answer."""

import unittest
from unittest.mock import Mock, patch

import installed_packet_question as question


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def field(name="Why are you applying?", focused=False):
    states = {"VISIBLE", "ENABLED", "SENSITIVE", "EDITABLE", "FOCUSABLE"}
    if focused:
        states.add("FOCUSED")
    return {"role": "text", "states": states, "name": name, "text": ""}


class QuestionTests(unittest.TestCase):
    def setUp(self):
        self.window = Mock()
        self.caption = field()
        self.caption["states"] -= {"EDITABLE", "FOCUSABLE"}
        self.answer = field(focused=True)
        self.window.focused_in_view.return_value = self.answer
        self.sleep = patch.object(question.time, "sleep")
        self.sleep.start()
        self.addCleanup(self.sleep.stop)

    def visit(self, reason="packet-motivation"):
        return question.reach_answer(self.window, ("entry", "text"), reason, require)

    def test_tab_may_expose_the_answer_after_the_question_is_already_visible(self):
        for reason in ("packet-motivation", "capture-packet-motivation"):
            self.window.reset_mock()
            self.window.snapshot.side_effect = [
                [self.caption, field("Name (optional)", True)], [self.caption, self.answer],
            ]
            self.assertIs(self.visit(reason), self.answer)
            self.window.key.assert_called_once_with("Tab", reason + "-focus")
            self.window.focused_in_view.assert_called_once_with(
                "Why are you applying?", ("entry", "text"), reason + "-clipped",
            )

    def test_a_second_editable_answer_never_wins_on_focus_alone(self):
        self.window.snapshot.return_value = [self.caption, self.answer, field()]
        with self.assertRaisesRegex(ValueError, "packet-motivation-duplicate"):
            self.visit()
        self.window.key.assert_not_called()

    def test_static_copy_or_a_similar_question_is_never_an_answer(self):
        self.window.snapshot.return_value = [self.caption, field("Why are you applying? More", True)]
        with self.assertRaisesRegex(ValueError, "packet-motivation-name"):
            self.visit()
        self.window.focused_in_view.assert_not_called()
        self.assertTrue(0 < self.window.key.call_count <= 24)
        self.assertTrue(all(call.args[0] == "Tab" for call in self.window.key.call_args_list))

    def test_a_missing_editable_state_or_absent_focus_refuses_input(self):
        for rows, reason in (([self.caption], "state"), ([field()], "focus"), ([], "control")):
            self.window.snapshot.return_value = rows
            with self.assertRaisesRegex(ValueError, "capture-packet-motivation-" + reason):
                self.visit("capture-packet-motivation")
            self.window.focused_in_view.assert_not_called()

    def test_the_first_exact_focus_must_be_wholly_visible_before_typing(self):
        self.window.snapshot.return_value = [self.answer]
        self.window.focused_in_view.side_effect = ValueError("packet-motivation-clipped")
        with self.assertRaisesRegex(ValueError, "packet-motivation-clipped"):
            self.visit()
        self.window.key.assert_not_called()
