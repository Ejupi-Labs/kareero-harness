"""Pure controls for the installed window's accessibility evidence."""

import importlib.util
from pathlib import Path
import re
import sys
import types
import unittest
from unittest.mock import patch


class CheckFailure(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise CheckFailure(reason)


def load_window():
    fixtures = types.ModuleType("installed_packet_check")
    fixtures.CheckFailure = CheckFailure
    fixtures.require = require
    fixtures.sha = lambda value: value
    fixtures.GOAL = "Laboratory work"
    fixtures.TITLE = "Research assistant"
    fixtures.EMPLOYER = "Linden Lab"
    fixtures.ADDRESS = "https://jobs.example.invalid/roles/sample"
    fixtures.EXCERPT = "This is an internship."
    fixtures.CONTRIBUTION = "I mapped three synthetic river basins."
    fixtures.SOURCE = "Practice notebook"
    fixtures.MOTIVATION = "I want to bring my field measurements to your research team."
    gi = types.ModuleType("gi")
    repository = types.ModuleType("gi.repository")
    repository.GLib = types.SimpleNamespace(Error=RuntimeError)
    with patch.dict(sys.modules, {"installed_packet_check": fixtures,
                                  "pyatspi": types.ModuleType("pyatspi"),
                                  "gi": gi, "gi.repository": repository}):
        spec = importlib.util.spec_from_file_location(
            "installed_packet_window", Path(__file__).with_name("installed_packet_window.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


window = load_window()
VIEW = (0, 0, 1000, 700)
ENABLED = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}


def record(name, role="paragraph", rect=(10, 10, 500, 35), states=ENABLED, text=""):
    return {"name": name, "role": role, "rect": rect,
            "states": set(states), "text": text, "description": "", "selected": ()}


class Observations(unittest.TestCase):
    def test_exact_focusable_webkit_summary_is_only_a_disclosure(self):
        manual = "Entered manually, 1 linked"
        evidence = "Evidence used in this version"
        linked = record(manual, "unknown", states=ENABLED | {"FOCUSABLE"})
        summary = record("", "unknown", states=ENABLED | {"FOCUSED"}, text="\ufffc" + evidence)
        for label, node in [(manual, linked), (evidence, summary)]:
            with self.subTest(label=label):
                self.assertIs(window.unique_control([node], label, window.DISCLOSURES), node)
                self.assertEqual(window.controls([node], label, window.BUTTONS), [])
                for other in (dict(node, states=ENABLED),
                              dict(node, states=(ENABLED - {"SENSITIVE"}) | {"FOCUSABLE"}),
                              dict(node, name="Another goal", text=label),
                              dict(node, name="", text=label + " from yesterday"),
                              dict(node, role="paragraph")):
                    self.assertEqual(window.controls([other], label, window.DISCLOSURES), [])
                with self.assertRaises(CheckFailure):
                    window.unique_control([node, dict(node)], label, window.DISCLOSURES)
        for other in ("Entered manually, 2 linked", "Artwork notice", "Save listing"):
            node = record(other, "unknown", states=ENABLED | {"FOCUSABLE"})
            self.assertEqual(window.controls([node], other, window.DISCLOSURES), [])

    def test_assignment_feedback_accepts_only_the_expected_outcome_and_one_action(self):
        status = "Linked to Laboratory work on this device."
        action = "Return to this goal"
        pattern = window.assignment_action(action, status)
        bare = record(action, "push button")
        named = record(action + " " + status, "push button")
        for expected in [bare, named]:
            self.assertEqual(window.unique_control([expected], pattern, window.BUTTONS), expected)
        for invalid in (
            [bare, named],
            [record(action + " Linked to Field visits on this device.", "push button")],
            [record(action + " " + status[:-1] + "!", "push button")],
            [record(action + " " + status, "paragraph")],
        ):
            with self.assertRaises(CheckFailure):
                window.unique_control(invalid, pattern, window.BUTTONS)

    def test_scoped_dynamic_control_requires_full_match_and_unique_visible_target(self):
        pattern = re.compile(r"Assess for this goal for Research assistant, entered manually, listing [0-9a-f-]{36}")
        label = "Assess for this goal for Research assistant, entered manually, listing " + "a" * 36
        rows = [record(label, "push button"),
                record("Prefix " + label, "push button"),
                record(label, "paragraph"),
                record(label, "push button", states={"ENABLED", "SENSITIVE"})]
        self.assertEqual(window.unique_control(rows, pattern, window.BUTTONS), rows[0])
        with self.assertRaises(CheckFailure):
            window.unique_control(rows + [record(label, "push button")], pattern, window.BUTTONS)

    def test_visibility_uses_rectangle_and_role_in_active_client(self):
        rows = [record("Actual wording"),
                record("Below viewport", rect=(10, 700, 500, 35)),
                record("Clipped", rect=(950, 10, 500, 35)),
                record("Hidden", states={"VISIBLE"}),
                record("Container aggregation", "document web"),
                record("Visible text field", "entry", text="typed")]
        self.assertEqual(window.visible_text(rows, VIEW), "Actual wording Visible text field typed")

    def test_both_document_sections_have_independent_visible_evidence(self):
        rows = [record("CV", "heading"),
                record(window.CONTRIBUTION),
                record(window.CONTRIBUTION),
                record("Cover letter", "heading"),
                record(window.MOTIVATION),
                record(window.CONTRIBUTION, rect=(10, 800, 500, 35))]
        self.assertEqual(window.document_marks(rows, VIEW), {"cv-contribution", "letter-motivation"})
        rows[-1]["rect"] = (10, 20, 500, 35)
        self.assertEqual(window.document_marks(rows, VIEW), {
            "cv-contribution", "letter-motivation", "letter-contribution"})

    def test_saved_timestamp_requires_the_specific_visible_receipt(self):
        first = "2026-01-02T03:04:05.123456789Z"
        later = "2026-01-02T03:05:06Z"
        rows = [record("Saved on this device " + first),
                record("Current source observed " + later),
                record("Saved " + later + " · evidence reviewed " + first,
                       rect=(10, 740, 500, 35))]
        self.assertEqual(window.timestamp_matches(rows, VIEW, "assessment"), {first})
        self.assertEqual(window.timestamp_matches(rows, VIEW, "packet"), set())
        rows[-1]["rect"] = (10, 25, 500, 35)
        self.assertEqual(window.timestamp_matches(rows, VIEW, "packet"), {later})

    def test_prohibited_controls_include_disabled_but_exclude_hidden_content(self):
        rows = [record("Review application", "push button", states={"VISIBLE", "SHOWING"}),
                record("Use this version in agent session", "push button",
                       states={"ENABLED", "SENSITIVE"}),
                record("Export Word documents", "push button")]
        self.assertEqual(window.prohibited_controls(rows), {"Review application"})
        rows[1]["states"].add("VISIBLE")
        self.assertEqual(window.prohibited_controls(rows),
                         {"Review application", "Use this version in agent session"})


if __name__ == "__main__":
    unittest.main()
