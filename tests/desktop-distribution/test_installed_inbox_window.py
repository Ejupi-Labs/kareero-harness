"""Pure controls for exact receipt selection in the installed desktop journey."""

import importlib.util
from pathlib import Path
import sys
import types
import unittest
from unittest.mock import Mock, call, patch


TITLE = "Technicienne de laboratoire – Genève"
GOAL = "Laboratory research"
OTHER_GOAL = "Field studies"
FIRST = types.SimpleNamespace(title=TITLE, posting_id="46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d",
    receipt_id="123e4567-e89b-42d3-a456-426614174001", operation_id="123e4567-e89b-42d3-a456-426614174011",
    digest="a" * 64, observed_at="2026-04-20T08:30:45.123Z", url="https://jobs.lever.co/linden-lab/46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d")
SECOND = types.SimpleNamespace(title=TITLE, posting_id="69e4dbac-c7b2-48c0-a225-52e09cbaf655",
    receipt_id="123e4567-e89b-42d3-a456-426614174002", operation_id="123e4567-e89b-42d3-a456-426614174012",
    digest="b" * 64, observed_at="2026-04-20T08:30:45.123Z", url="https://jobs.lever.co/linden-lab/69e4dbac-c7b2-48c0-a225-52e09cbaf655")
ENABLED = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}


class CheckFailure(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise CheckFailure(reason)


def record(name, role="push button", description="", selected=(), states=ENABLED, text=""):
    return {"name": name, "role": role, "description": description, "selected": selected,
            "states": set(states), "text": text, "rect": (10, 10, 400, 40)}


def controls(rows, name, roles):
    return [row for row in rows if row["role"] in roles and {"VISIBLE", "ENABLED", "SENSITIVE"} <= row["states"]
            and (row["name"] == name if isinstance(name, str) else name.fullmatch(row["name"]))]


def load_window():
    driver = types.ModuleType("installed_desktop_window")
    driver.CheckFailure, driver.require, driver.controls = CheckFailure, require, controls
    driver.normalize = lambda text: " ".join(text.split())
    driver.text_values = lambda node: {value for value in (node["name"], node["text"]) if value}
    driver.in_view = lambda node, viewport: "SHOWING" in node["states"]
    driver.visible_text = lambda rows, viewport: " ".join(row["name"] for row in rows if "SHOWING" in row["states"])
    driver.BUTTONS = ("push button", "button")
    driver.ENTRIES = ("entry", "text")
    driver.CHECKBOXES = ("check box",)
    driver.DISCLOSURES = ("unknown", "summary")
    driver.SELECTS = ("combo box", "list box")
    receipts = types.ModuleType("installed_inbox_receipts")
    receipts.A, receipts.B, receipts.TITLE = FIRST, SECOND, TITLE
    receipts.GOAL, receipts.OTHER_GOAL, receipts.CRITERION = GOAL, OTHER_GOAL, "internship"
    receipts.Receiver = receipts.Receipt = object
    with patch.dict(sys.modules, {"installed_desktop_window": driver, "installed_inbox_receipts": receipts}):
        spec = importlib.util.spec_from_file_location("installed_inbox_window",
            Path(__file__).with_name("installed_inbox_window.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


window = load_window()


class ReceiptIdentity(unittest.TestCase):
    def test_saved_search_can_stop_after_the_original_link_or_its_exact_check(self):
        for recovered in (False, True):
            with self.subTest(recovered=recovered):
                driver, receiver = Mock(), Mock()
                receiver.admit.return_value = SECOND
                picker = record("Saved goal", role="combo box", selected={GOAL})
                driver.focus.side_effect = [picker, record("Link to selected goal", description="Destination · " + GOAL)]
                linked = [record("Back " + window.LINKED, states=ENABLED | {"FOCUSED"}), record(window.LINKED, role="paragraph")]
                pending = [record("Check assignment " + window.UNCERTAIN)]
                driver.wait.side_effect = [[picker], pending if recovered else linked, *([linked] if recovered else [])]
                driver.snapshot.return_value = [picker, record("Link to selected goal", description="Destination · " + GOAL)]
                self.assertIs(window.deliver_and_link(driver, receiver, SECOND, FIRST,
                                  choose_earlier=True, stop_at_confirmation=True), SECOND)
                self.assertEqual(receiver.check.call_args_list, [call(SECOND, "MATCHING_CURRENT"), call(SECOND, "EMPTY")])
                self.assertEqual(driver.key.call_args_list, [call("End", "inbox-link"), call("Return", "inbox-link")])
                self.assertEqual(len(driver.click.call_args_list), 3 if recovered else 2)
                driver.return_focus.assert_not_called()

    def test_linked_focus_rejects_duplicate_wrong_or_clipped_focused_controls(self):
        name = "Prepare or reopen CV and letter"
        target = record(name, states=ENABLED | {"FOCUSED", "FOCUSABLE"})
        clipped = dict(target, states=target["states"] - {"SHOWING"})
        unfocused = dict(target, states=target["states"] - {"FOCUSED"})
        wrong = dict(target, name="Assess for this goal")
        for tree, expected in (([target], True), ([clipped], False), ([unfocused], False),
                               ([wrong], False), ([target, unfocused], False), ([target, wrong], False)):
            driver = Mock()
            def wait(predicate, reason, **_):
                require(predicate(tree), reason)
                return tree
            driver.wait.side_effect = wait
            if expected:
                window.linked_focus(driver, name, "linked-prepare-focus")
            else:
                with self.assertRaises(CheckFailure):
                    window.linked_focus(driver, name, "linked-prepare-focus")
            driver.key.assert_not_called()

    def test_direct_assessment_requires_both_posting_and_receipt(self):
        def name(posting, receipt):
            return f"Assess for this goal for {TITLE}, from your browser, Lever public posting · {posting} · Apr 20, 2026, 8:30 AM UTC · Reference {receipt}"

        action = window.direct_action(SECOND)
        self.assertIsNotNone(action.fullmatch(name(SECOND.posting_id, SECOND.receipt_id)))
        for wrong in (name(FIRST.posting_id, FIRST.receipt_id), name(SECOND.posting_id, FIRST.receipt_id),
                      name(FIRST.posting_id, SECOND.receipt_id), name(SECOND.posting_id, SECOND.receipt_id) + " extra"):
            self.assertIsNone(action.fullmatch(wrong))

    def test_agent_actions_distinguish_same_title_by_the_native_receipt(self):
        self.assertEqual(window.agent_inspect(SECOND),
                         f"View browser listing for {TITLE}, from your browser, listing {SECOND.receipt_id}")
        self.assertEqual(window.agent_use(SECOND),
                         f"Use {TITLE}, From your browser, reference {SECOND.receipt_id}")
        self.assertNotEqual(window.agent_inspect(FIRST), window.agent_inspect(SECOND))
        self.assertNotEqual(window.agent_use(FIRST), window.agent_use(SECOND))

    def test_both_assessment_actions_describe_only_the_chosen_reference(self):
        description = f"{TITLE} From your browser Apr 20, 2026, 8:30 AM UTC Reference {SECOND.receipt_id}"
        open_action = record("Open listing assessment", description=description)
        check_action = record("Check saved assessment", description=description)
        self.assertTrue(window.selected_reference([open_action, check_action], SECOND, FIRST))
        for rows in ([open_action], [open_action, check_action, check_action],
                     [open_action, dict(check_action, description=description.replace(SECOND.receipt_id, FIRST.receipt_id))],
                     [open_action, dict(check_action, description=description + " Reference " + FIRST.receipt_id)],
                     [open_action, dict(check_action, description=description.replace("Reference ", ""))]):
            self.assertFalse(window.selected_reference(rows, SECOND, FIRST))

    def test_a_chosen_goal_needs_the_enabled_action_and_exact_destination(self):
        picker = record("Saved goal", role="combo box", selected={GOAL})
        link = record("Link to selected goal", description="Destination · " + GOAL)
        self.assertTrue(window.destination_matches([picker, link]))
        self.assertTrue(window.destination_matches([dict(picker, selected=()), link]))
        for rows in ([picker], [picker, link, link],
                     [dict(picker, selected={OTHER_GOAL}), link],
                     [picker, dict(link, description="Destination · " + OTHER_GOAL)],
                     [picker, dict(link, states={"VISIBLE", "SHOWING"})]):
            self.assertFalse(window.destination_matches(rows))

    def test_foreign_identity_in_visible_evidence_cannot_be_ignored(self):
        known = [record(SECOND.url, role="description value"), record(SECOND.receipt_id, role="paragraph")]
        self.assertFalse(window.foreign_receipt_visible(known, FIRST))
        for identity in (FIRST.url, FIRST.posting_id, FIRST.operation_id, FIRST.receipt_id, FIRST.digest):
            self.assertTrue(window.foreign_receipt_visible(known + [record(identity, role="description value")], FIRST))
        hidden = record(FIRST.url, role="description value", states=set())
        self.assertFalse(window.foreign_receipt_visible(known + [hidden], FIRST))


if __name__ == "__main__":
    unittest.main()
