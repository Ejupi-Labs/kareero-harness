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
FACTS = [{"id": f"00000000-0000-4000-8000-{index:012}", "revision": f"00000000-0000-4000-8000-{index+4:012}",
          "source": "Warehouse shift note " + letter, "contribution": ORIGINAL + "\n\n" + ORIGINAL}
         for index, letter in enumerate("ABCD", 1)]
VIEW = (0, 0, 960, 480)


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
    if role in (*cv.BUTTONS, "entry", "check box") or editable:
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


def draft(order, revision):
    rows = [node((0, 0), "Campaign CV draft", "heading"), node((0, 1), TITLE, "heading"),
            node((0, 2), f"Goal {GOAL} · Opportunity greenhouse / synthetic / 42"),
            node((0, 3), f"Revision {revision} · Local editor · Saved 12/23/2026, 12:07:00 PM"),
            node((0, 4), "", "list")]
    rows[0]["rect"] = (10, -31, 170, 30)
    for rank, fact_index in enumerate(order):
        fact = FACTS[fact_index]
        root = (0, 4, rank)
        label = ORIGINAL + " · " + fact["source"]
        rows.extend([node(root, "", "list item"),
            node(root + (0,), label, "heading"),
            node(root + (1,), ORIGINAL), node(root + (2,), "Edit paragraph 1 · " + label, "push button"),
            node(root + (3,), ORIGINAL), node(root + (4,), "Edit paragraph 2 · " + label, "push button"),
            node(root + (5,), f"Confirmed source · {fact['source']} · Revision {fact['revision']}")])
    return rows


def saved():
    rows = draft(cv.AFTER, 2)
    rows.insert(4, node((0, 3, 0), cv.SAVED, "status bar"))
    rows.append(node((0, 5), cv.SAVED))
    for index, name in enumerate((cv.UNDO, cv.SAVE, cv.RESTORE, cv.CHECK, cv.HISTORY)):
        rows.append(node((0, 6, index), name, "push button", focused=name == cv.CHECK, enabled=index >= 2))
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

    def test_exact_picker_context_is_in_the_same_item(self):
        title = TITLE + " · Synthetic employer · greenhouse / synthetic / "
        action = node((0, 0, 0), "Review documents for this vacancy", "button")
        for posting in ("42", "43"):
            item = node((0, 0), "", "list item", text="• " + title + posting + "\ufffc")
            tree = [item, action, node((0, 1), title + "42")]
            if posting == "42":
                self.assertEqual(cv.direct_picker_controls(tree, SEED), [action])
            else:
                with self.assertRaises(CheckFailure):
                    cv.direct_picker_controls(tree, SEED)

    def test_observed_marker_and_inline_action_belong_to_the_selected_publication(self):
        title = cv.picker_name(publication("42")["observation"])
        item = node((0,), title, "list item", text="\ufffc" + title + "\ufffc")
        marker = node((0, 0), "•", "text")
        action = node((0, 1), "Review documents for this vacancy", "button")
        self.assertEqual(cv.direct_picker_controls([item, marker, action], SEED), [action])
        for before in ([], [dict(marker, address=(1, 0))], [dict(marker, address=(0, 0, 0))],
                       [marker, marker], [dict(marker, text="Different")], [dict(marker, role="entry")]):
            with self.subTest(before=before), self.assertRaises(CheckFailure):
                cv.direct_picker_controls([item, *before, action], SEED)
        for changed in (dict(action, address=(1, 1)), dict(action, address=(0, 1, 0)), dict(action, text="Different")):
            with self.subTest(action=changed), self.assertRaises(CheckFailure):
                cv.direct_picker_controls([item, marker, changed], SEED)

    def test_exact_caption_cannot_override_a_conflicting_picker_identity(self):
        title = cv.picker_name(publication("42")["observation"])
        action = node((0, 1), "Review documents for this vacancy", "button")
        caption = node((0, 0), title, "text")
        for value in (cv.picker_name(publication("43")["observation"]), title + "\ufffc\ufffc",
                      "\ufffc" + title, title + " other"):
            with self.subTest(value=value), self.assertRaises(CheckFailure):
                cv.direct_picker_controls([node((0,), title, "list item", text=value), caption, action], SEED)

    def test_original_and_reordered_draft_bind_eight_occurrences(self):
        for order, revision in ((cv.BEFORE, 1), (cv.AFTER, 1), (cv.AFTER, 2)):
            rows = draft(order, revision)
            groups = cv.draft_details(rows, SEED, order, revision)
            self.assertEqual(len([key for key in groups if key.startswith("paragraph-")]), 8)
        for rows in (draft(cv.BEFORE, 2), draft(cv.AFTER, 1), draft((1, 0, 3, 2), 2),
                     draft(cv.AFTER, 2) + [node((0, 4, 4), "", "list item")]):
            with self.assertRaises(CheckFailure):
                cv.draft_details(rows, SEED, cv.AFTER, 2)

    def test_a_later_paragraph_source_or_parent_cannot_change(self):
        for address, changes in (((0, 4, 2, 3), {"text": "Other words"}),
                                 ((0, 4, 3, 5), {"text": "Different source", "name": ""}),
                                 ((0, 4, 1, 4), {"name": cv.opener(FACTS[2], 2)}),
                                 ((0, 4, 0, 1), {"address": (0, 4, 1, 20)})):
            tree = draft(cv.AFTER, 2)
            next(row for row in tree if row["address"] == address).update(changes)
            with self.assertRaises(CheckFailure):
                cv.draft_details(tree, SEED, cv.AFTER, 2)

    def test_save_owns_focus_with_heading_already_above_the_client(self):
        tree = draft(cv.AFTER, 1)
        for i, name in enumerate((cv.UNDO, cv.SAVE, cv.CHECK)):
            tree.append(node((0, 5, i), name, "push button", focused=name == cv.SAVE))
        cv.before_save(tree, VIEW, SEED)
        for rect in (None, (10, -29, 100, 30), (10, -2147483648, 100, 30)):
            with self.assertRaises(CheckFailure):
                cv.before_save([dict(tree[0], rect=rect), *tree[1:]], VIEW, SEED)
        with self.assertRaises(CheckFailure):
            cv.before_save(tree, (0, 0, 960, 481), SEED)
        with self.assertRaises(CheckFailure):
            cv.before_save(tree + [node((0, 8), "Another owner", "button", focused=True)], VIEW, SEED)

    def test_shared_announcement_cannot_replace_the_local_receipt(self):
        tree = saved()
        cv.settled(tree, VIEW, SEED)
        for wrong in (tree[:-6] + tree[-5:], tree + [node((0, 8), "Saving order…")],
                      tree[:-6] + [node((0, 5), cv.SAVED, showing=False)] + tree[-5:],
                      tree + [node((0, 8), cv.CHECK, "push button")]):
            with self.assertRaises(CheckFailure):
                cv.settled(wrong, VIEW, SEED)

    def test_each_neighbor_has_its_real_availability(self):
        for index in range(-5, 0):
            tree = saved()
            tree[index]["states"].symmetric_difference_update({"SENSITIVE", "ENABLED"})
            with self.assertRaises(CheckFailure):
                cv.settled(tree, VIEW, SEED)

    def test_directional_tabs_only_then_measure_the_same_action(self):
        window, sampler = Mock(), Mock()
        window.client.return_value = VIEW
        window.snapshot.return_value = saved()
        visits = []
        def wait(predicate, reason, seconds):
            name = (cv.RESTORE, cv.CHECK, cv.HISTORY, cv.CHECK)[len(visits)]
            tree = [node((0,), name, "push button", focused=True)]
            self.assertTrue(predicate(tree))
            visits.append(name)
            return tree
        window.wait.side_effect = wait
        cv.return_to_check(window, SEED, sampler)
        self.assertEqual([call.args[0] for call in window.key.call_args_list],
                         ["shift+Tab", "Tab", "Tab", "shift+Tab"])
        self.assertEqual(len(visits), 4)
        sampler.returned.assert_called_once_with(window)

    def test_one_move_one_sampler_and_direct_reopen_with_the_same_publication(self):
        seed = types.SimpleNamespace(receipt=dict(SEED, validUntil=2_000_000_000))
        window, sampler, steps = Mock(), Mock(), []
        window.client.return_value = VIEW
        label = ORIGINAL + " · Warehouse shift note A"
        initial = draft(cv.BEFORE, 1)
        initial.append(node((0, 4, 0, 6), "Move down " + label, "push button", focused=True))
        moved = draft(cv.AFTER, 1)
        moved.append(node((0, 5), label + " moved to position 2 of 4. Unsaved order."))
        for i, name in enumerate((cv.UNDO, cv.SAVE, cv.CHECK)):
            moved.append(node((0, 6, i), name, "push button", focused=name == cv.SAVE))
        window.snapshot.return_value = initial
        visits = []

        def opened(actual, receipt, phase, mark, order, revision):
            self.assertIs(actual, window)
            self.assertIs(receipt, seed.receipt)
            visits.append((phase, order, revision))

        def key(value, reason):
            self.assertEqual(value, "Return")
            self.assertIs(window.snapshot.return_value, initial)
            window.snapshot.return_value = moved

        def save(actual):
            self.assertIs(actual, window)
            self.assertIs(actual.snapshot.return_value, moved)
            actual.snapshot.return_value = saved()

        def wait(predicate, reason, seconds):
            current = window.snapshot.return_value
            self.assertTrue(predicate(current))
            return current

        window.wait.side_effect = wait
        window.key.side_effect = key
        sampler.save.side_effect = save
        with patch.object(cv, "open_draft", opened), patch.object(cv, "return_to_check") as travel, \
                patch.object(cv.time, "time", return_value=1_900_000_000):
            cv.prepare(window, seed, steps.append, sampler)
            cv.reopen(window, seed, steps.append)
        self.assertEqual(visits, [("direct", (0, 1, 2, 3), 1), ("cold", (1, 0, 2, 3), 2)])
        self.assertEqual(steps, ["direct-order-reviewed", "direct-order-saved", "direct-check-returned"])
        window.key.assert_called_once_with("Return", "sourced-cv-order-move")
        sampler.save.assert_called_once_with(window)
        travel.assert_called_once_with(window, seed.receipt, sampler)

    def test_reading_does_not_use_the_stock_pointer_sweep(self):
        window = Mock()
        window.snapshot.return_value = [node((0,), TITLE)]
        collect = Mock()
        with patch.object(cv.time, "sleep"):
            cv.scan(window, collect, lambda: collect.call_count == 3, "read")
        self.assertEqual([call.args[0] for call in window.key.call_args_list], ["Home"] + ["Down"] * 4)
        window.scan.assert_not_called()
        window.wheel.assert_not_called()

    def test_ambiguous_named_control_stops_before_keyboard_activation(self):
        field = node((0, 0), cv.SAVE, "push button", focused=True)
        duplicate = node((0, 1), cv.SAVE, "push button")
        window = Mock()
        window.snapshot.return_value = [field, duplicate]
        with self.assertRaises(CheckFailure):
            cv.focus_named(window, cv.SAVE, cv.BUTTONS, "ambiguous")
        window.key.assert_not_called()


if __name__ == "__main__":
    unittest.main()
