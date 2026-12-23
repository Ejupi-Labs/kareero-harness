"""A local document editor must accept typing only in the applicant's named answer."""

import unittest
from itertools import count
from unittest.mock import Mock, patch

import installed_packet_question as question


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


IDENTITIES = count()


def field(name="Why are you applying?", focused=False):
    states = {"VISIBLE", "ENABLED", "SENSITIVE", "EDITABLE", "FOCUSABLE"}
    if focused:
        states.add("FOCUSED")
    return {"role": "text", "states": states, "name": name, "labelled_by": name, "text": "",
            "id": next(IDENTITIES), "parent": None, "depth": 0}


def container(role, parent=None, focused=True):
    row = field(role, focused)
    row["role"] = role
    row["states"].discard("EDITABLE")
    if not focused:
        row["states"].discard("FOCUSABLE")
    if parent is not None:
        row.update(parent=parent["id"], depth=parent["depth"] + 1)
    return row


def inside_document(target):
    scroll = container("scroll pane")
    bridge = container("panel", scroll, focused=False)
    document = container("document web", bridge)
    target.update(parent=document["id"], depth=document["depth"] + 1)
    return [scroll, bridge, document, target]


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
        static = container("panel", focused=False)
        for rows, reason in (([self.caption], "state"), ([field()], "focus"), ([static], "control")):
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

    def test_exact_focused_answer_inside_focused_web_document_and_scroll_pane(self):
        self.window.snapshot.return_value = inside_document(self.answer)
        for reason in ("packet-motivation", "capture-packet-motivation"):
            self.assertIs(self.visit(reason), self.answer)
            self.window.key.assert_not_called()

    def test_refuse_competing_field_sibling_container_other_root_and_interactive_ancestor(self):
        for problem in ("field", "sibling", "root", "editable-ancestor", "interactive-ancestor", "broken", "duplicate"):
            with self.subTest(problem=problem):
                self.window.reset_mock()
                rows = inside_document(self.answer)
                if problem == "field":
                    rows.append(field("Different answer", True))
                elif problem == "sibling":
                    rows.append(container("scroll pane", rows[0]))
                elif problem == "root":
                    rows.append(container("document web"))
                elif problem == "editable-ancestor":
                    rows[2]["states"].add("EDITABLE")
                elif problem == "interactive-ancestor":
                    rows[2]["role"] = "push button"
                elif problem == "broken":
                    self.answer["parent"] = 99999
                else:
                    rows.append({**rows[1]})
                self.window.snapshot.return_value = rows
                with self.assertRaisesRegex(ValueError, "packet-motivation-focus"):
                    self.visit()
                self.window.key.assert_not_called()
                self.window.focused_in_view.assert_not_called()

    def test_structural_only_or_currently_unfocused_navigation_can_reach_the_answer(self):
        for focused in (True, False):
            self.window.reset_mock()
            containing = container("scroll pane", focused=focused)
            document = container("document web", containing, focused=focused)
            self.window.snapshot.side_effect = [[containing, document], inside_document(self.answer)]
            self.assertIs(self.visit(), self.answer)
            self.window.key.assert_called_once_with("Tab", "packet-motivation-focus")

    def test_competing_current_controls_refuse_traversal_before_any_key(self):
        self.window.snapshot.return_value = [field("Name (optional)", True), field("Other field", True), self.answer | {"states": self.answer["states"] - {"FOCUSED"}}]
        with self.assertRaisesRegex(ValueError, "packet-motivation-focus"):
            self.visit()
        self.window.key.assert_not_called()

    def test_return_from_the_confirmed_fact_via_approval_to_the_named_answer(self):
        for reason in ("packet-motivation", "capture-packet-motivation"):
            choice = dict(field("Include a confirmed fact", True), role="check box")
            choice["states"].add("CHECKED")
            approval = dict(field("I approve this motivation for the letter", True), role="check box")
            self.window.reset_mock()
            self.window.snapshot.side_effect = [inside_document(choice), inside_document(approval), inside_document(self.answer)]
            self.assertIs(self.visit(reason), self.answer)
            self.assertEqual([call.args for call in self.window.key.call_args_list],
                             [("shift+Tab", reason + "-focus")] * 2)

    def test_exact_named_answer_without_editable_state_is_not_an_unrelated_field(self):
        self.window.snapshot.return_value = [field("Name (optional)"), self.caption]
        with self.assertRaisesRegex(ValueError, "packet-motivation-state"):
            self.visit()
        self.window.focused_in_view.assert_not_called()

    def test_reject_a_wrong_role_and_a_name_conflicting_with_the_label_relation(self):
        for answer, detail in ((dict(self.answer, role="check box"), "role"),
                               (dict(self.answer, name="Name (optional)", labelled_by=question.QUESTION), "relation")):
            self.window.snapshot.return_value = [answer]
            with self.assertRaisesRegex(ValueError, "packet-motivation-" + detail):
                self.visit()
            self.window.focused_in_view.assert_not_called()

    def test_editable_name_is_read_after_invalidating_the_readers_cached_properties(self):
        node = Mock()
        node.name = ""
        node.clear_cache.side_effect = lambda: setattr(node, "name", question.QUESTION)
        self.assertEqual(question.form_name(node, "entry", ("entry",)), question.QUESTION)
        node.clear_cache.assert_called_once_with()
        node.reset_mock()
        question.form_name(node, "heading", ("entry",))
        node.clear_cache.assert_not_called()
