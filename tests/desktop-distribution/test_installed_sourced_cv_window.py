"""Pure controls for the installed sourced CV journey."""

import importlib.util
from pathlib import Path
import sys
import types
import unittest
from unittest.mock import Mock, patch


class CheckFailure(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise CheckFailure(reason)


def load_driver():
    desktop = types.ModuleType("installed_desktop_window")
    desktop.BUTTONS = ("push button", "button")
    desktop.ENTRIES = ("entry", "text")
    desktop.CHECKBOXES = ("check box",)
    desktop.in_view = lambda node, viewport: "SHOWING" in node["states"]
    desktop.text_values = lambda node: {node["name"], node["text"]} - {""}
    desktop.normalize = lambda value: " ".join(value.split())
    desktop.input_command = Mock()
    checks = types.ModuleType("installed_desktop_package")
    checks.CheckFailure, checks.require = CheckFailure, require
    with patch.dict(sys.modules, {"installed_desktop_window": desktop, "installed_desktop_package": checks}):
        spec = importlib.util.spec_from_file_location("installed_sourced_cv_window",
            Path(__file__).with_name("installed_sourced_cv_window.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


cv = load_driver()
GOAL = "Synthetic warehouse goal"
TITLE = "Synthetic warehouse role"
ORIGINAL = "I checked 12 deliveries on 8 March 2024."
REVISED = "On 8 March 2024, I checked 12 deliveries."
FACTS = [{"id": "00000000-0000-4000-8000-000000000001", "revision": "00000000-0000-4000-8000-000000000003",
          "source": "Warehouse shift note A", "contribution": ORIGINAL + "\n\n" + ORIGINAL},
         {"id": "00000000-0000-4000-8000-000000000002", "revision": "00000000-0000-4000-8000-000000000004",
          "source": "Warehouse shift note B", "contribution": ORIGINAL + "\n\n" + ORIGINAL}]


def publication(posting):
    return {"observation": {"title": TITLE, "organization": "Synthetic employer",
        "sourceUrl": f"https://boards.greenhouse.io/synthetic/jobs/{posting}",
        "identity": {"authority": "greenhouse", "tenant": "synthetic", "postingId": posting}}}


SEED = {"goalTitle": GOAL, "chosen": publication("42"), "namesake": publication("43"), "facts": FACTS}


def node(address, name, role="paragraph", *, focused=False, enabled=True, showing=True, editable=False, text=None):
    states = {"VISIBLE"}
    if enabled:
        states.update(("ENABLED", "SENSITIVE"))
    if showing:
        states.add("SHOWING")
    if role in ("push button", "entry", "check box") or editable:
        states.add("FOCUSABLE")
    if focused:
        states.add("FOCUSED")
    if editable:
        states.add("EDITABLE")
    return {"address": address, "name": name, "role": role, "states": states,
            "text": name if text is None else text, "rect": (10, 10, 100, 25)}


def shortlist_row(index, posting, *, focused=False):
    root = (0, index)
    context = f"{GOAL} · Synthetic employer · {publication(posting)['observation']['sourceUrl']}"
    return [node(root, "", "list item"), node(root + (0,), TITLE, "heading"),
            node(root + (1,), context), node(root + (2,), "Prepare application", "push button", focused=focused)]


def draft(order, revision, revised):
    rows = [node((0, 0), "Campaign CV draft", "heading"), node((0, 1), TITLE, "heading"),
            node((0, 2), f"Goal {GOAL} · Opportunity greenhouse / synthetic / 42"),
            node((0, 3), f"Revision {revision} · Local editor · Saved 12/23/2026, 12:07:00 PM")]
    for rank, fact_index in enumerate(order, 1):
        fact = FACTS[fact_index]
        root = (0, 4, rank)
        rows.extend([node(root, f"CV position {rank}", "list item"),
            node(root + (0,), ORIGINAL + " · " + fact["source"], "heading"),
            node(root + (1,), ORIGINAL), node(root + (2,), f"Edit paragraph 1 · {fact['source']}", "push button"),
            node(root + (3,), REVISED if revised and fact_index == 0 else ORIGINAL),
            node(root + (4,), f"Edit paragraph 2 · {fact['source']}", "push button"),
            node(root + (5,), f"Confirmed source · {fact['source']} · Revision {fact['revision']}")])
    return rows


class SourcedCvControls(unittest.TestCase):
    def test_shortlist_exact_publication_belongs_to_the_focused_row(self):
        first = shortlist_row(0, "43", focused=True)
        second = shortlist_row(1, "42")
        rows = first + second
        self.assertEqual(cv.shortlist_controls(rows, SEED, "chosen"), [second[-1]])
        self.assertEqual(cv.shortlist_controls(rows, SEED, "namesake"), [first[-1]])
        # A copied URL in a sibling must never authorize the wrong button.
        damaged = first + [row for row in second if row["role"] != "paragraph"] + [
            node((0, 2, 0), second[2]["name"])]
        self.assertEqual(cv.shortlist_controls(damaged, SEED, "chosen"), [])
        self.assertEqual(cv.shortlist_controls(rows + shortlist_row(2, "42"), SEED, "chosen"),
                         [second[-1], shortlist_row(2, "42")[-1]])

    def test_field_requires_exact_editable_name_and_does_not_accept_static_caption(self):
        label = node((0, 0), "Your CV wording", "text")
        field = node((0, 1), "Your CV wording", "text", editable=True, focused=True, text=ORIGINAL)
        self.assertEqual(cv.named_controls([label, field], "Your CV wording", cv.ENTRIES), [field])
        self.assertEqual(cv.named_controls([label], "Your CV wording", cv.ENTRIES), [])
        self.assertEqual(cv.named_controls([node((0, 2), "Your CV wording extra", "entry", editable=True)],
                                           "Your CV wording", cv.ENTRIES), [])

    def test_draft_requires_exact_source_occurrence_words_and_rank(self):
        before = draft((0, 1), 1, False)
        after = draft((1, 0), 3, True)
        self.assertEqual(cv.draft_details(before, SEED, (0, 1), 1, False)[0],
                         [cv.opener(fact, paragraph) for fact in FACTS for paragraph in (1, 2)])
        self.assertEqual(cv.draft_details(after, SEED, (1, 0), 3, True)[0],
                         [cv.opener(fact, paragraph) for fact in FACTS[::-1] for paragraph in (1, 2)])
        for rows in (draft((0, 1), 3, True), draft((1, 0), 2, True), draft((1, 0), 3, False),
                     after + [node((0, 5), cv.opener(FACTS[0], 2), "push button")]):
            with self.assertRaises(CheckFailure):
                cv.draft_details(rows, SEED, (1, 0), 3, True)
        swapped = [dict(row, name=REVISED, text=REVISED) if row["address"] == (0, 4, 1, 3) else row
                   for row in after]
        with self.assertRaises(CheckFailure):
            cv.draft_details(swapped, SEED, (1, 0), 3, True)

    def test_readonly_group_cannot_borrow_equal_words_from_another_comparison(self):
        tree = [node((0, 0), "Original paragraph", "heading"), node((0, 1), ORIGINAL),
                node((1, 0), "Current saved wording", "heading"), node((1, 1), REVISED)]
        self.assertEqual(cv.heading_value(tree, "Original paragraph", ORIGINAL, "receipt"), tree[:2])
        with self.assertRaises(CheckFailure):
            cv.heading_value(tree, "Current saved wording", ORIGINAL, "receipt")
        with self.assertRaises(CheckFailure):
            cv.heading_value(tree[:1] + tree[2:], "Original paragraph", REVISED, "receipt")

    def test_ambiguous_named_control_stops_before_keyboard_activation(self):
        field = node((0, 0), "Save CV wording", "push button", focused=True)
        duplicate = node((0, 1), "Save CV wording", "push button")
        window = Mock()
        window.snapshot.return_value = [field, duplicate]
        with self.assertRaises(CheckFailure):
            cv.focus_named(window, "Save CV wording", cv.BUTTONS, "ambiguous")
        window.key.assert_not_called()


if __name__ == "__main__":
    unittest.main()
