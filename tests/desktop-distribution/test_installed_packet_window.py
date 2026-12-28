"""Pure controls for the installed window's accessibility evidence."""

import importlib.util
from itertools import count
from pathlib import Path
import re
import sys
import types
import unittest
from unittest.mock import Mock, call, patch

from installed_packet_check import MANUAL_LISTING_BINDING_DETAILS


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason):
    if not condition:
        raise CheckFailure(reason)


def load_window():
    fixtures = types.ModuleType("installed_packet_check")
    fixtures.CheckFailure = CheckFailure
    fixtures.MANUAL_LISTING_BINDING_DETAILS = MANUAL_LISTING_BINDING_DETAILS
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
            "states": set(states), "labelled_by": name, "text": text, "description": "", "selected": ()}


def form_snapshot(field):
    root = dict(record("", "application", states={"VISIBLE"}), id=0, parent=None, depth=0)
    focused = ENABLED | {"FOCUSED", "FOCUSABLE"}
    scroll = dict(record("", "scroll pane", states=focused), id=1, parent=0, depth=1)
    document = dict(record("", "document web", states=focused), id=2, parent=1, depth=2)
    field.update(id=3, parent=2, depth=3)
    return [root, scroll, document, field]

LISTING = "123e4567-e89b-42d3-a456-000000000001"
CROSSED_LISTING = "123e4567-e89b-42d3-a456-000000000002"


def history_projection(label=None, *, reference=LISTING, split=False, loading=False, empty=False, offset=0):
    def node(key, parent, depth, text, role, states=ENABLED):
        return dict(record(text, role, states=states), id=key + offset,
                    parent=None if parent is None else parent + offset, depth=depth)

    tree = [
        node(0, None, 0, "Application", "application"),
        node(1, 0, 1, "Kareero", "frame"),
        node(2, 1, 2, "", "document web"),
        node(3, 2, 3, "", "section"),
        node(4, 3, 4, "Application packet", "heading"),
        node(5, 3, 4, window.TITLE, "heading"),
        node(6, 3, 4, window.GOAL, "paragraph"),
        node(7, 3, 4, f"Entered manually · Listing ID {reference}", "paragraph"),
    ]
    if loading:
        tree.append(node(8, 3, 4, "Loading the listing and saved versions…", "paragraph"))
        return tree
    if empty:
        tree.append(node(8, 3, 4, "Review CV and cover letter", "push button", {"VISIBLE", "FOCUSABLE"}))
        return tree
    if split:
        tree.append(node(8, 2, 3, "", "section"))
    parent, depth = (8, 4) if split else (3, 4)
    tree.extend([
        node(9, parent, depth, "", "section"),
        node(10, 9, depth + 1, "Saved versions", "heading"),
        node(11, 9, depth + 1, "", "list"),
    ])
    if label is not None:
        tree.extend([
            node(12, 11, depth + 2, "", "list item"),
            node(13, 12, depth + 3, label, "push button", ENABLED | {"FOCUSED", "FOCUSABLE"}),
        ])
    return tree


def history_driver(expected):
    driver = window.Window.__new__(window.Window)
    driver.listing_ref = LISTING
    driver.click = Mock()
    driver.type = Mock()
    driver.observe = Mock()
    driver.no_delivery = Mock()
    driver.manual_action = Mock(side_effect=["Assess for this goal", "Prepare application packet"])
    driver.listing_details = Mock()
    driver.read_assessment = Mock()
    driver.read_timestamp = Mock(return_value=expected)
    driver.return_focus = Mock()
    driver.mark = Mock()
    driver.expect = Mock(return_value=record(f"Open assessment from {expected}", "push button"))
    driver.focus = Mock()
    driver.client = Mock(return_value=VIEW)
    driver.key = Mock()
    return driver


SAVE_RESULT = ("Listing saved", "This listing is saved without a goal.", "Choose a saved goal")
LINK_RESULT = ("Listing linked", f"Linked to {window.GOAL} on this device.", "Return to this goal")
MANUAL_SOURCE = f"{window.EMPLOYER} · Entered manually"


def assignment_projection(result, viewport, *, fault=None):
    heading, status, action = result
    left, top, width, height = viewport
    focused = ENABLED | {"FOCUSED", "FOCUSABLE"}

    def node(key, parent, depth, label, role, y=0, size=1, states=ENABLED):
        return dict(record(label, role, rect=(left + 38, top + y, width - 76, size), states=states),
                    id=key, parent=parent, depth=depth)

    rows = [
        node(0, None, 0, "Kareero", "application", states=focused),
        node(1, 0, 1, "Kareero", "frame", states=focused),
        node(2, 1, 2, "", "document web", states=focused),
        node(3, 2, 3, heading, "heading", 134, 54),
        node(4, 2, 3, "", "section"),
        node(5, 4, 4, window.TITLE, "heading", 207, 48),
        node(6, 4, 4, MANUAL_SOURCE, "paragraph", 259, 38),
        node(7, 4, 4, status, "paragraph", 302, 65),
        node(8, 4, 4, f"{action} {status}", "push button", 370, 97, focused),
        node(9, 4, 4, "Review later", "push button", 510, 62, ENABLED | {"FOCUSABLE"}),
    ]
    if fault == "measured compact arrival":
        rows[7]["rect"] = (left + 38, top + 497, 524, 100)
        rows[8]["rect"] = (left + 38, top + 625, 382, 97)
        rows[8]["states"].discard("SHOWING")
    elif fault == "clipped continuation":
        rows[8]["rect"] = (left + 38, top + height - 90, 382, 97)
    elif fault == "no continuation extent":
        rows[8]["rect"] = (left + 38, top + 370, 382, 0)
    elif fault == "no standalone status":
        rows.remove(rows[7])
    elif fault == "crossed status":
        rows[7]["name"] = "Linked to Field visits on this device."
    elif fault == "no focus":
        rows[8]["states"].discard("FOCUSED")
    elif fault == "focus on a second action":
        rows[9]["states"].add("FOCUSED")
    elif fault == "bare accessible button name":
        rows[8]["name"] = action
    elif fault == "duplicate action":
        rows.append(dict(rows[8], id=10, states=ENABLED | {"FOCUSABLE"}))
    elif fault == "stale source":
        rows[6]["name"] = "Linden Lab · Captured in Browser"
    elif fault == "clipped title":
        rows[5]["rect"] = (left + 38, top - 4, width - 76, 48)
    elif fault == "no current heading":
        rows[3]["name"] = "Review listing"
    elif fault == "detached title and source":
        rows.append(node(10, 2, 3, "", "section"))
        rows[5]["parent"] = rows[6]["parent"] = 10
    elif fault == "duplicate source":
        rows.append(dict(rows[6], id=10))
    return rows


def assignment_visit(viewport, *, rejected=None, fault=None, shelf=None):
    driver = window.Window.__new__(window.Window)
    driver.client = Mock(return_value=viewport)
    driver.type = Mock()
    driver.active = Mock()
    if shelf is None:
        driver.disclose = Mock(side_effect=CheckFailure("reached assessment"))
    driver.listing_ref = None
    driver.mark = Mock()
    events = []
    phase = None
    scrolled = False
    samples = count()

    def snapshot():
        if phase == "manual shelf":
            return shelf.snapshot()
        assert phase in (SAVE_RESULT, LINK_RESULT)
        strict = getattr(driver, "_form_observation", False)
        events.append((phase, "owned snapshot" if strict else "ordinary snapshot"))
        if phase == rejected and fault == "lost window ownership":
            raise CheckFailure("window-identity")
        current_fault = fault if phase == rejected and not scrolled else None
        if current_fault == "cues split across snapshots":
            current_fault = ("clipped title", "stale source")[next(samples) % 2]
        rows = assignment_projection(phase, viewport, fault=current_fault)
        if strict:
            return rows
        return [{key: value for key, value in row.items() if key not in ("id", "parent", "depth")}
                for row in rows]

    def expect(name, roles=window.BUTTONS, reason="control-unavailable"):
        if phase is not None:
            return window.Window.expect(driver, name, roles, reason)
        return None

    def observe(*values, reason, **kwargs):
        if phase is not None:
            events.append((phase, "reading scan"))
            return window.Window.observe(driver, *values, reason=reason, **kwargs)
        return None

    def click(name, reason="control-unavailable", roles=window.BUTTONS):
        nonlocal phase, scrolled
        if phase == "manual shelf":
            events.append((phase, name))
            raise CheckFailure("reached assessment")
        if phase is not None:
            return window.Window.click(driver, name, reason, roles)
        if name == "Save listing":
            phase = SAVE_RESULT
        elif name == "Link to selected goal":
            phase = LINK_RESULT
        scrolled = False
        return None

    def key(name, reason):
        nonlocal phase
        if phase == "manual shelf":
            return shelf.key(name, reason)
        assert phase in (SAVE_RESULT, LINK_RESULT) and reason == "listing-link"
        events.append((phase, name))
        if name == "Return":
            phase = "manual shelf" if phase == LINK_RESULT and shelf is not None else None

    def wheel(*_):
        nonlocal scrolled
        events.append((phase, "wheel"))
        scrolled = True

    driver.snapshot = snapshot
    driver.expect = expect
    driver.observe = observe
    driver.click = click
    driver.key = key
    driver.wheel = wheel
    return driver, events


def manual_listing_article(changes=None, *, reference=LISTING, action_reference=LISTING, below=False, shift=0):
    changes = changes or {}
    rows = []

    def add(key, parent, depth, value, role, y, **overrides):
        item = record(value, role, rect=(20, y - shift, 220, 30))
        item.update(id=key, parent=parent, depth=depth, **overrides)
        rows.append(item)

    add(0, None, 0, "Application", "application", 0)
    add(1, 0, 1, "Kareero", "frame", 0)
    add(2, 1, 2, "", "document web", 0)
    add(3, 2, 3, "", "section", 90)
    add(4, 3, 4, "", "article", 90)
    add(5, 4, 5, window.TITLE, "heading", 100)
    rows[-1].update(changes.get("title", {}))
    add(6, 4, 5, "", "description list", 134)
    for index, (term, field, value) in enumerate((
        ("Entry method", "entry-method", "Entered manually"),
        ("Entered in Kareero", "entered", "2 January 2026 UTC"),
        ("Original posting", "address", window.ADDRESS),
        ("Employer", "employer", window.EMPLOYER),
        ("Excerpt", "excerpt", window.EXCERPT),
        ("Source status", "source-status", "Source unverified"),
        ("Listing ID", "reference", reference),
    )):
        y = 140 + 38 * index
        add(7 + index * 2, 6, 6, term, "description term", y)
        change = changes.get(field, {})
        if change is not None:
            key = 8 + index * 2
            add(key, 6, 6, value, "description value", y)
            rows[-1].update(change)
    add(21, 3, 4, "", "section", 370)
    label = f"Assess for this goal for {window.TITLE}, entered manually, listing {action_reference}"
    add(22, 21, 5, label, "push button", 805 if below else 370)
    rows[-1].update(changes.get("assessment", {}))
    return rows


class ManualShelf:
    def __init__(self, fault):
        self.fault = fault
        self.keys = []
        self.focused = False
        self.expanded = fault in ("expanded without rows", "expanded with hidden rows")
        self.action = f"Assess for this goal for {window.TITLE}, entered manually, listing {LISTING}"
        self.prepare = f"Prepare application packet for {window.TITLE}, entered manually, listing {LISTING}"

    def key(self, key, reason):
        self.keys.append(key)
        if key == "Tab":
            if self.fault == "input lost during traversal":
                raise CheckFailure("window-input")
            self.focused = self.fault != "unreachable"
        elif key == "Return":
            if self.fault == "activation refused":
                raise CheckFailure(reason)
            self.expanded = True
        else:
            raise AssertionError(f"Unexpected shelf key {key}")

    def snapshot(self):
        if self.focused and self.fault == "window lost":
            raise CheckFailure("window-identity")
        states = ENABLED | {"FOCUSABLE"}
        if self.focused:
            states |= {"FOCUSED"}
        if self.expanded:
            states |= {"EXPANDED"}
        rect = (10, 680, 500, 35) if self.fault == "clipped" else (10, 10, 500, 35)
        name = "Entered manually, 1 linked"
        if self.focused and self.fault == "changed":
            name = "Entered manually, 2 linked"
        rows = [record(name, "push button", rect=rect, states=states)]
        if not self.expanded or self.fault == "expanded without rows":
            return rows

        row_states = ENABLED - {"VISIBLE", "SHOWING"} if self.fault == "expanded with hidden rows" else ENABLED
        action = self.action if self.fault != "wrong action" else self.action.removesuffix(LISTING) + "unverified"
        changes = {field: None for field, value in window.MANUAL_LISTING_FIELDS if value == self.fault}
        article = manual_listing_article(changes)
        assessment = article[-1]
        assessment.update(name=action, states=row_states)
        article.append(dict(record(self.prepare, "push button", states=row_states), id=23, parent=21, depth=5))
        if self.fault == "duplicate action":
            article.append(dict(assessment, id=24))
        rows[0].update(id=25, parent=2, depth=3)
        return article[:3] + rows + article[3:]


class LinkedManualShelfControls(unittest.TestCase):
    def exercise(self, fault, expected):
        shelf = ManualShelf(fault)
        driver, events = assignment_visit((0, 0, 960, 700), shelf=shelf)
        ticks = count()
        with (patch.object(window.time, "sleep"),
              patch.object(window.time, "monotonic", side_effect=lambda: next(ticks) / 10),
              self.assertRaises(CheckFailure) as refused):
            driver.prepare()
        self.assertEqual(str(refused.exception), expected)
        driver.mark.assert_any_call("listing-linked")
        if expected != "reached assessment":
            self.assertNotIn(call("manual-listing-opened"), driver.mark.call_args_list)
            self.assertNotIn(("manual shelf", shelf.action), events)
        self.assertLessEqual(shelf.keys.count("Return"), 1)
        return shelf, driver, events

    def test_listing_shelf_focus_and_geometry_fail_before_return(self):
        for fault, reason in (("unreachable", "listing-shelf-focus"), ("changed", "listing-shelf-focus"),
                              ("clipped", "listing-shelf-geometry")):
            with self.subTest(fault=fault):
                shelf, _, _ = self.exercise(fault, reason)
                self.assertIn("Tab", shelf.keys)
                self.assertNotIn("Return", shelf.keys)

    def test_listing_shelf_preserves_input_and_identity_refusals(self):
        for fault, reason in (("input lost during traversal", "window-input"), ("window lost", "window-identity")):
            with self.subTest(fault=fault):
                shelf, _, _ = self.exercise(fault, reason)
                self.assertNotIn("Return", shelf.keys)

    def test_listing_shelf_activation_and_row_exposure_are_distinct(self):
        for fault, reason, returns in (
            ("activation refused", "listing-shelf-activation", 1),
            ("expanded without rows", "listing-row-exposure", 0),
            ("expanded with hidden rows", "listing-row-exposure", 0),
        ):
            with self.subTest(fault=fault):
                shelf, _, _ = self.exercise(fault, reason)
                self.assertEqual(shelf.keys.count("Return"), returns)

    def test_listing_shelf_checks_exact_assessment_control_and_ordinary_evidence(self):
        for fault, reason in (("wrong action", "listing-assessment-control"),
                              ("duplicate action", "listing-assessment-control"),
                              (window.EXCERPT, "listing-evidence")):
            with self.subTest(fault=fault):
                shelf, _, _ = self.exercise(fault, reason)
                self.assertEqual(shelf.keys.count("Return"), 1)

    def test_listing_shelf_ordinary_visit_opens_once_and_preserves_listing_identity(self):
        shelf, driver, events = self.exercise(None, "reached assessment")
        self.assertEqual(shelf.keys, ["Tab", "Return"])
        self.assertEqual(driver.listing_ref, LISTING)
        self.assertEqual(events[-1], ("manual shelf", shelf.action))
        driver.mark.assert_any_call("manual-listing-opened")


class ManualListingEvidenceDiagnostics(unittest.TestCase):
    article = staticmethod(manual_listing_article)

    def driver(self, rows):
        driver = object.__new__(window.Window)
        driver.listing_ref = LISTING
        driver.client = Mock(return_value=VIEW)
        driver.snapshot = Mock(side_effect=rows)
        driver.wheel = Mock()
        driver.key = Mock()
        driver.click = Mock()
        return driver

    def refused(self, driver):
        with (patch.object(window.time, "sleep") as pause,
              patch.object(window.time, "monotonic", return_value=0),
              self.assertRaisesRegex(CheckFailure, "^listing-evidence$") as raised):
            driver.listing_details("listing-link", missing_reason="listing-evidence")
        self.assertEqual(raised.exception.reason, "listing-evidence")
        self.assertEqual(str(raised.exception), "listing-evidence")
        self.assertEqual(driver.snapshot.call_args_list, [call()] * 24)
        self.assertEqual(driver.wheel.call_args_list, [call(4, 36, "listing-link")]
                         + [call(5, 2, "listing-link")] * 22)
        self.assertEqual(pause.call_args_list, [call(0.17)] + [call(0.13)] * 22)
        driver.key.assert_not_called()
        driver.click.assert_not_called()
        self.refusal = raised.exception
        return getattr(self.refusal, "manual_listing_diagnostic", None)

    def test_exact_facts_accumulate_across_existing_views_and_flattened_actions(self):
        first = self.article({"excerpt": {"rect": (20, 715, 220, 30)}}, below=True)
        last = self.article(shift=170)
        last[-1].update(parent=3, depth=4)
        value = next(row for row in last if row["name"] == window.EXCERPT)
        value.update(rect=None)
        last.append(dict(record(window.EXCERPT, "static", rect=(20, 120, 220, 30)),
                         id=23, parent=value["id"], depth=7))
        driver = self.driver([first, [], last])
        with patch.object(window.time, "sleep") as pause:
            driver.listing_details("listing-link", missing_reason="listing-evidence")
        self.assertEqual(driver.snapshot.call_args_list, [call()] * 3)
        driver.wheel.assert_called_once_with(4, 36, "listing-link")
        pause.assert_called_once_with(0.17)
        driver.key.assert_not_called()
        driver.click.assert_not_called()

    def test_facts_require_own_exact_pairs_current_visibility_and_full_geometry(self):
        for fault in ("foreign", "reversed", "wrong", "hidden", "clipped", "duplicate", "hidden child",
                      "control child", "contradictory"):
            with self.subTest(fault=fault):
                rows = self.article()
                value = next(row for row in rows if row["name"] == window.EXCERPT)
                at = rows.index(value)
                if fault == "foreign":
                    rows.pop(at)
                    rows.append(dict(value, id=23, parent=2, depth=3))
                elif fault == "reversed":
                    # Keep the orphan value away from the preceding Employer pair.
                    term = rows[at - 1]
                    del rows[at - 1:at + 1]
                    first_term = next(i for i, row in enumerate(rows) if row["role"] == "description term")
                    rows[first_term:first_term] = [value, term]
                elif fault == "wrong":
                    value["name"] += " Extra text."
                elif fault == "hidden":
                    value["states"] = ENABLED - {"SHOWING"}
                elif fault == "clipped":
                    value["rect"] = (20, 685, 220, 30)
                elif fault == "duplicate":
                    rows[at + 1:at + 1] = [dict(rows[at - 1], id=23), dict(value, id=24)]
                elif fault in ("hidden child", "control child"):
                    child = record(window.EXCERPT, "static" if fault == "hidden child" else "push button",
                                   states=ENABLED - {"VISIBLE"} if fault == "hidden child" else ENABLED)
                    rows.append(dict(child, id=23, parent=value["id"], depth=7))
                else:
                    value["text"] = "A contradictory excerpt."
                diagnostic = self.refused(self.driver([rows] * 24))
                cause = "-clipped" if fault == "clipped" else ""
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-excerpt" + cause)
                self.assertEqual(diagnostic, ("excerpt", "clipped") if fault == "clipped" else None)

    def test_positive_identity_conflict_on_final_frame_refuses_earlier_evidence(self):
        early = self.article({"excerpt": {"rect": (20, 715, 220, 30)}}, below=True)
        for conflict in ("different identifier", "duplicate heading", "duplicate action"):
            with self.subTest(conflict=conflict):
                last = self.article(reference=CROSSED_LISTING if conflict == "different identifier" else LISTING)
                if conflict in ("duplicate heading", "duplicate action"):
                    original = last[5] if conflict == "duplicate heading" else last[-1]
                    last.append(dict(original, id=23))
                self.assertIsNone(self.refused(self.driver([early] * 23 + [last])))
                detail = {"different identifier": "identity", "duplicate heading": "article-structure",
                          "duplicate action": "action-ambiguous"}[conflict]
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-" + detail)

    def test_extra_value_in_pair_refuses_even_when_the_first_value_matches(self):
        for label, wrong, detail in (("Listing ID", CROSSED_LISTING, "binding-reference-pair"),
                                     ("Excerpt", "A different excerpt.", "excerpt")):
            with self.subTest(label=label):
                rows = self.article()
                at = next(i for i, row in enumerate(rows) if row["name"] == label) + 1
                rows.insert(at + 1, dict(rows[at], id=23, name=wrong))
                self.assertIsNone(self.refused(self.driver([rows] * 24)))
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-" + detail)

    def test_conflicting_final_field_vetoes_earlier_credit_on_the_same_listing(self):
        early = self.article({"excerpt": {"rect": (20, 715, 220, 30)}})
        for conflict in ("different employer", "duplicate employer term", "changed text child"):
            with self.subTest(conflict=conflict):
                final = self.article()
                at = next(i for i, row in enumerate(final) if row["name"] == "Employer")
                if conflict == "different employer":
                    final[at + 1]["name"] = "Another employer"
                elif conflict == "duplicate employer term":
                    final[at + 2:at + 2] = [dict(final[at], id=23), dict(final[at + 1], id=24)]
                else:
                    value = final[at + 1]
                    final.append(dict(record("Another employer", "static", rect=value["rect"]),
                                      id=23, parent=value["id"], depth=7))
                self.assertIsNone(self.refused(self.driver([early] * 23 + [final])))
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-employer")

    def test_interactive_child_cannot_supply_a_displayed_value(self):
        for role, state in (("text", "EDITABLE"), ("label", "FOCUSABLE")):
            with self.subTest(role=role, state=state):
                rows = self.article()
                value = next(row for row in rows if row["name"] == window.EXCERPT)
                value.update(name="", rect=None)
                rows.append(dict(record(window.EXCERPT, role, states=ENABLED | {state}),
                                 id=23, parent=value["id"], depth=7))
                self.assertIsNone(self.refused(self.driver([rows] * 24)))
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-excerpt")

    def test_collapsed_ownership_paths_cannot_supply_visible_descendant_evidence(self):
        for node in (2, 3, 4, 6, 21):
            with self.subTest(node=node):
                rows = self.article()
                ancestor = next(row for row in rows if row["id"] == node)
                ancestor["states"].add("COLLAPSED")
                self.assertIsNone(self.refused(self.driver([rows] * 24)))
                detail = "node-state" if node in (2, 3, 21) else "article-state"
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-" + detail)

    def test_absent_article_never_supplies_evidence(self):
        rows = [dict(record(window.EXCERPT), id=0, parent=None, depth=0)]
        self.assertIsNone(self.refused(self.driver([rows] * 24)))
        self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding")

    def test_binding_boundaries_come_from_one_snapshot(self):
        for node, change, detail in (
            (22, {"role": "label"}, "action-absent"),
            (22, {"parent": None, "depth": 0}, "owner-missing"),
            (22, {"parent": None}, "ancestry"),
            (4, {"role": "group"}, "article-alternate"),
            (5, {"role": "label"}, "heading-missing"),
            (6, {"role": "group"}, "description-alternate"),
            (19, {"name": "Other term"}, "reference-term-caption-unobserved-with-value"),
            (20, {"role": "label"}, "reference-pair"),
            (20, {"name": ""}, "displayed-text"),
        ):
            with self.subTest(detail=detail):
                rows = self.article()
                next(row for row in rows if row["id"] == node).update(change)
                self.refused(self.driver([[], rows] + [[]] * 22))
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-" + detail)

    def test_flattened_description_requires_an_exact_unique_visible_pair(self):
        for fault, detail in (
            (None, "description-alternate"), ("duplicate", "article-structure"),
            ("foreign", "description-missing"), ("hidden", "description-missing"),
        ):
            with self.subTest(fault=fault):
                rows = [row for row in self.article() if row["id"] != 6]
                for row in rows:
                    if row["parent"] == 6:
                        row.update(parent=4, depth=5)
                term = next(row for row in rows if row["id"] == 19)
                value = next(row for row in rows if row["id"] == 20)
                if fault == "duplicate":
                    at = rows.index(value) + 1
                    rows[at:at] = [dict(term, id=23), dict(value, id=24)]
                elif fault == "foreign":
                    value["name"] = CROSSED_LISTING
                elif fault == "hidden":
                    value["states"] = value["states"] - {"VISIBLE"}
                self.refused(self.driver([rows] * 24))
                self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-" + detail)

    def test_reference_refusal_locates_the_first_unobserved_part_without_a_new_read(self):
        for fault, detail in (
            ("list-empty", "list-empty"),
            ("unknown", "caption-unobserved"),
            ("term-empty", "caption-empty-with-value"),
            ("term-blocked", "caption-state"),
            ("ancestor-blocked", "caption-state"),
            ("caption-fragments", "caption-fragments"),
            ("value-missing", "value-unobserved"),
            ("value-blocked", "value-state"),
            ("value-other", "value-carrier"),
            ("value-fragments", "value-fragments"),
            ("button", "caption-unobserved-with-value"),
            ("editable", "caption-unobserved-with-value"),
            ("other-article", "caption-unobserved-with-value"),
        ):
            with self.subTest(fault=fault):
                rows = self.reference_term_frame("wrapped" if fault == "ancestor-blocked" else "alternate")
                term, value = (next(row for row in rows if row["id"] == key) for key in (19, 20))
                if fault == "list-empty":
                    rows = [row for row in rows if row["parent"] != 6]
                elif fault == "unknown":
                    term["name"] = value["name"] = ""
                elif fault == "term-empty":
                    term.update(name="", role="description term")
                elif fault == "term-blocked":
                    term["states"] = term["states"] - {"VISIBLE"}
                elif fault == "ancestor-blocked":
                    next(row for row in rows if row["id"] == 23)["states"].add("COLLAPSED")
                elif fault == "caption-fragments":
                    term["name"] = "Listing"
                    rows.insert(rows.index(value), dict(term, id=23, name="ID"))
                elif fault == "value-missing":
                    value["name"] = ""
                elif fault == "value-blocked":
                    value["states"] = value["states"] - {"VISIBLE"}
                elif fault == "value-other":
                    value["role"] = "section"
                elif fault == "value-fragments":
                    value.update(role="static", name=LISTING[:18])
                    rows.insert(rows.index(value) + 1, dict(value, id=23, name=LISTING[18:]))
                elif fault == "button":
                    term.update(role="push button")
                elif fault == "editable":
                    term["states"].add("EDITABLE")
                elif fault == "other-article":
                    term.update(parent=3, depth=4)
                driver = self.driver([rows] * 24)
                self.assertIsNone(self.refused(driver))
                self.assertEqual(self.refusal.manual_listing_public_reason,
                                 "listing-evidence-binding-reference-term-" + detail)

    def test_alternate_carriers_cannot_use_an_action_or_an_unrelated_article(self):
        for role in ("link", "toggle button", "status bar", "article", "entry", "check box"):
            for fault, detail in (("role", "value-unobserved"), ("child", "value-unobserved"),
                                  ("fragments", "value-unobserved"), ("no-caption", "caption-unobserved")):
                with self.subTest(role=role, fault=fault):
                    rows = self.reference_term_frame("alternate")
                    value = next(row for row in rows if row["id"] == 20)
                    value.update(role=role, name=LISTING if fault in ("role", "no-caption") else "")
                    if role in ("link", "toggle button"):
                        value["states"].add("FOCUSABLE")
                    if fault == "no-caption":
                        next(row for row in rows if row["id"] == 19).update(role="description term", name="")
                    elif fault == "child":
                        rows.append(dict(record(LISTING, "static"), id=23, parent=20, depth=7))
                    elif fault == "fragments":
                        for key, part in enumerate((LISTING[:18], LISTING[18:]), 23):
                            rows.append(dict(record(part, "static"), id=key, parent=20, depth=7))
                    self.refused(self.driver([rows] * 24))
                    self.assertEqual(self.refusal.manual_listing_public_reason,
                                     "listing-evidence-binding-reference-term-" + detail)

    def test_a_missing_caption_cannot_borrow_a_value_from_another_frame(self):
        first = self.reference_term_frame("alternate")
        next(row for row in first if row["id"] == 19)["name"] = "Other label"
        second = self.reference_term_frame("alternate")
        next(row for row in second if row["id"] == 20)["name"] = ""
        self.refused(self.driver([first, second] + [[]] * 22))
        self.assertEqual(self.refusal.manual_listing_public_reason,
                         "listing-evidence-binding-reference-term-conflict")

    def test_reference_term_carriers_explain_only_a_same_frame_refusal(self):
        for fault, detail in (
            ("alternate", "alternate-adjacent"),
            ("child", "child-adjacent"),
            ("wrapped", "nested-grouped"),
            ("wrapped-child", "child-grouped"),
            ("competing-captions", "disputed"),
            ("value-echo", "alternate-adjacent"),
            ("competing-values", "disputed"),
            ("conflicting-values", "disputed"),
            ("split", "split-adjacent"),
            ("decorated", "decorated-adjacent"),
            ("decorated-child", "decorated-adjacent"),
            ("disagreement", "disagreement-adjacent"),
            ("outside", "alternate-outside"),
            ("different", "disputed"),
            ("duplicate", "disputed"),
        ):
            with self.subTest(fault=fault):
                rows = self.reference_term_frame(fault)
                self.refused(self.driver([rows] * 24))
                self.assertEqual(self.refusal.manual_listing_public_reason,
                                 "listing-evidence-binding-reference-term-" + detail)

    def reference_term_frame(self, fault):
        rows = self.article()
        term, value = (next(row for row in rows if row["id"] == key) for key in (19, 20))

        def leaf(key, parent, depth, text, role="static"):
            return dict(record(text, role), id=key, parent=parent, depth=depth)

        if fault in ("wrapped", "wrapped-child"):
            rows.insert(rows.index(term), leaf(23, 6, 6, "", "group"))
            term.update(parent=23, depth=7)
            value.update(parent=23, depth=7)
            if fault == "wrapped-child":
                term["name"] = ""
                rows.append(leaf(24, 19, 8, "Listing ID"))
        elif fault == "competing-captions":
            term.update(name="", role="section")
            rows.extend((leaf(23, 19, 7, "Listing ID"), leaf(24, 19, 7, "Listing ID")))
        elif fault in ("value-echo", "competing-values", "conflicting-values"):
            term["role"] = "static"
            rows.append(leaf(23, 20, 7, LISTING))
            if fault != "value-echo":
                second = CROSSED_LISTING if fault == "conflicting-values" else LISTING
                rows.append(leaf(24, 20, 7, second))
        elif fault in ("child", "split", "disagreement"):
            term["name"] = "Outdated caption" if fault == "disagreement" else ""
            if fault == "child":
                term["role"] = "section"
            if fault == "split":
                rows.extend((leaf(23, 19, 7, "Listing"), leaf(24, 19, 7, "ID")))
            else:
                rows.append(leaf(23, 19, 7, "Listing ID"))
        elif fault in ("decorated", "decorated-child"):
            text = "\ufffc Lis ting ID"
            if fault == "decorated-child":
                term["name"] = ""
                rows.append(leaf(23, 19, 7, text))
            else:
                term["name"] = text
        else:
            term["role"] = "static"
            if fault == "outside":
                rows.remove(value)
                rows.insert(rows.index(term) - 2, value)
            elif fault == "different":
                value["name"] = CROSSED_LISTING
            elif fault == "duplicate":
                rows.append(dict(value, id=23))
        return rows

    def test_reference_term_detail_disagrees_across_frames_and_yields_to_stronger_binding(self):
        first = self.reference_term_frame("alternate")
        later = self.reference_term_frame("wrapped")
        self.refused(self.driver([first, later] + [[]] * 22))
        self.assertEqual(self.refusal.manual_listing_public_reason,
                         "listing-evidence-binding-reference-term-conflict")
        pair = self.article({"reference": {"role": "label"}})
        self.refused(self.driver([first, later, pair] + [[]] * 21))
        self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-reference-pair")
        wrong = self.article(reference=CROSSED_LISTING)
        self.refused(self.driver([first, wrong] + [[]] * 22))
        self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-identity")
        for heading in ({"name": "Other title"}, {"states": ENABLED - {"VISIBLE"}}):
            frame = self.reference_term_frame("alternate")
            next(row for row in frame if row["id"] == 5).update(heading)
            self.refused(self.driver([frame] * 24))
            self.assertEqual(self.refusal.manual_listing_public_reason,
                             "listing-evidence-binding-reference-term-heading-unverified")

    def test_binding_keeps_first_conflict_after_a_later_healthy_sample(self):
        first = self.article(reference=CROSSED_LISTING)
        later = self.article()
        later.append(dict(later[-1], id=23))
        self.refused(self.driver([first, later] + [self.article()] * 22))
        self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding-identity")
        foreign = self.article(reference=CROSSED_LISTING, action_reference=CROSSED_LISTING)
        self.refused(self.driver([foreign] * 24))
        self.assertEqual(self.refusal.manual_listing_public_reason, "listing-evidence-binding")

    def test_first_missing_field_has_one_bounded_role_or_geometry_cause(self):
        excluded_with_bounds = {"role": "list", "states": ENABLED | {"FOCUSED"}}
        for changes, expected in (
            ({"title": {"rect": (20, 685, 220, 30)}}, ("title", "clipped")),
            ({"employer": excluded_with_bounds, "excerpt": {"rect": None}}, ("employer", "role")),
            ({"address": {"rect": None}}, ("address", "bounds-unavailable")),
            ({"excerpt": {"rect": (20, 702, 220, 30)}}, ("excerpt", "outside")),
            ({"source-status": {"rect": (20, -17, 220, 30)}}, ("source-status", "clipped")),
            ({"entry-method": excluded_with_bounds}, ("entry-method", "role")),
        ):
            with self.subTest(field=expected[0], cause=expected[1]):
                # A visible assessment label can itself contain the title.
                rows = self.article(changes, below=expected[0] == "title")
                self.assertEqual(self.refused(self.driver([rows] * 24)), expected)

    def test_foreign_mismatched_and_duplicate_rows_cannot_supply_a_diagnostic(self):
        changes = {"excerpt": {"rect": (20, 680, 220, 30)}}
        for issue in ("wrong article identifier", "wrong assessment reference", "foreign field", "duplicate action"):
            with self.subTest(issue=issue):
                if issue == "wrong article identifier":
                    rows = self.article(changes, reference=CROSSED_LISTING)
                elif issue == "wrong assessment reference":
                    rows = self.article(changes, action_reference=CROSSED_LISTING)
                elif issue == "foreign field":
                    rows = self.article({"excerpt": None})
                    rows.append(dict(record(window.EXCERPT, "description value", rect=(20, 680, 220, 30)),
                                     id=23, parent=2, depth=3))
                else:
                    rows = self.article(changes)
                    rows.append(dict(next(row for row in rows if row["id"] == 22), id=23))
                self.assertIsNone(self.refused(self.driver([rows] * 24)))

    def test_sampling_and_unobserved_motion_require_direct_evidence_on_the_same_sweep(self):
        missing = {"excerpt": None}
        complete = self.article(missing)
        stationary = self.article(missing, below=True)
        moving = self.article(missing, below=True, shift=160)
        clipped = self.article({"excerpt": {"rect": (20, 689, 220, 30)}})
        outside = self.article({"excerpt": {"rect": (20, 715, 220, 30)}})
        for case, rows, expected in (
            ("sample lost", [complete, [], *([complete] * 22)], ("excerpt", "sampling")),
            ("downward motion unobserved", [stationary] * 24, ("excerpt", "motion-unobserved")),
            ("no below edge evidence", [complete] * 24, None),
            ("observed motion", [stationary, stationary, stationary, *([moving] * 21)], None),
            ("clipped before outside", [clipped, *([outside] * 23)], ("excerpt", "clipped")),
        ):
            with self.subTest(case=case):
                self.assertEqual(self.refused(self.driver(rows)), expected)

    def test_motion_requires_both_anchors_showing_before_and_after_the_step(self):
        missing = {"excerpt": None}
        in_client = self.article(missing)
        showing = self.article(missing, below=True)
        for anchor in ("title", "assessment"):
            stale = self.article({**missing, anchor: {"states": ENABLED - {"SHOWING"}}}, below=True)
            for when, pair in (("before", (stale, showing)), ("after", (showing, stale))):
                with self.subTest(anchor=anchor, when=when):
                    # The stale node retains identical positive bounds and VISIBLE.
                    rows = [in_client, in_client, *pair, *([in_client] * 20)]
                    self.assertIsNone(self.refused(self.driver(rows)))

    def test_equal_anchors_separated_by_lost_samples_do_not_establish_motion(self):
        missing = {"excerpt": None}
        in_client = self.article(missing)
        showing = self.article(missing, below=True)
        stale = self.article({**missing, "assessment": {"states": ENABLED - {"SHOWING"}}}, below=True)
        for gap, expected in ((stale, None), ([], ("excerpt", "sampling"))):
            with self.subTest(gap="stale anchor" if gap else "empty sample"):
                rows = [in_client, in_client, showing, gap, showing, *([in_client] * 19)]
                self.assertEqual(self.refused(self.driver(rows)), expected)

    def test_original_success_and_earlier_window_refusal_leave_no_field_diagnostic(self):
        driver = self.driver([self.article()])
        driver.listing_details("listing-link", missing_reason="listing-evidence")
        driver.snapshot.assert_called_once_with()
        driver.wheel.assert_not_called()
        driver.key.assert_not_called()
        driver.click.assert_not_called()

        driver = self.driver([CheckFailure("window-identity")])
        with self.assertRaisesRegex(CheckFailure, "^window-identity$") as refused:
            driver.listing_details("listing-link", missing_reason="listing-evidence")
        self.assertIsNone(getattr(refused.exception, "manual_listing_diagnostic", None))
        driver.snapshot.assert_called_once_with()
        driver.wheel.assert_not_called()
        driver.key.assert_not_called()
        driver.click.assert_not_called()


class Observations(unittest.TestCase):
    def test_cold_history_requires_the_verified_first_window_timestamp_before_open(self):
        expected = "2026-01-02T03:04:05Z"
        wrong = "2026-01-02T03:05:05Z"
        for label in (f"Open version 1 · {wrong}", "Check this save",
                      "The listing or saved versions could not be verified. Load the packet again or go back."):
            with self.subTest(label=label):
                driver = history_driver(expected)
                tree = history_projection(label if label.startswith("Open version") else None)
                if not label.startswith("Open version"):
                    tree.append(dict(record(label, "paragraph"), id=14, parent=3, depth=4))
                driver.snapshot = Mock(return_value=tree)
                with patch.object(window.time, "sleep", side_effect=AssertionError("terminal result was polled again")):
                    with self.assertRaises(CheckFailure) as refused:
                        driver.reopen_and_export(expected)
                self.assertIn(str(refused.exception), (
                    "reopen-packet-receipt-mismatch", "reopen-packet-history-pending",
                    "reopen-packet-history-unverified",
                ))
                self.assertEqual(driver.click.call_args_list[-1], call("Prepare application packet", "reopen-packet-control"))
                driver.mark.assert_any_call("assessment-returned")
                self.assertNotIn(call("original-packet-reopened"), driver.mark.call_args_list)

    def test_cold_history_requires_exact_same_editor_before_and_after_focus(self):
        expected = "2026-01-02T03:04:05Z"
        label = f"Open version 1 · {expected}"
        good = history_projection(label)
        crossed = history_projection(label, reference=CROSSED_LISTING)
        split = history_projection(label, split=True)
        for observations, focus_count in (([crossed], 0), ([split], 0), ([good, crossed], 1),
                                           ([good, split], 1)):
            with self.subTest(observations=observations):
                driver = history_driver(expected)
                driver.snapshot = Mock(side_effect=observations)
                with self.assertRaisesRegex(CheckFailure, "^reopen-packet-history-identity$"):
                    driver.reopen_and_export(expected)
                self.assertEqual(driver.focus.call_count, focus_count)
                driver.key.assert_not_called()

    def test_cold_history_ready_without_exact_version_is_not_a_timeout(self):
        expected = "2026-01-02T03:04:05Z"
        for empty in (False, True):
            with self.subTest(empty=empty):
                driver = history_driver(expected)
                driver.snapshot = Mock(return_value=history_projection(empty=empty))
                with patch.object(window.time, "sleep", side_effect=AssertionError("ready history was polled again")):
                    with self.assertRaisesRegex(CheckFailure, "^reopen-packet-history-missing$"):
                        driver.reopen_and_export(expected)
                driver.focus.assert_not_called()
                driver.key.assert_not_called()

        driver = history_driver(expected)
        driver.snapshot = Mock(return_value=history_projection(loading=True))
        clock = [0]
        with (patch.object(window.time, "monotonic", side_effect=lambda: clock[0]),
              patch.object(window.time, "sleep", side_effect=lambda _: clock.__setitem__(0, 16))):
            with self.assertRaisesRegex(CheckFailure, "^reopen-packet-history$"):
                driver.reopen_and_export(expected)
        driver.focus.assert_not_called()
        driver.key.assert_not_called()

    def test_exact_cold_history_uses_the_owned_form_reader_and_fresh_local_ancestry(self):
        expected = "2026-01-02T03:04:05Z"
        label = f"Open version 1 · {expected}"
        driver = history_driver(expected)
        del driver.focus
        driver.active = Mock()
        driver.process = types.SimpleNamespace(pid=43)
        driver.descendants = set()
        driver.read_packet = Mock()
        driver.observations = []
        travelling = history_projection(label, offset=40)
        travelling[-1]["states"].remove("FOCUSED")
        travelling[4]["states"].update({"FOCUSED", "FOCUSABLE"})
        original = iter((history_projection(label), travelling, history_projection(label, offset=80),
                         history_projection(label, offset=120)))

        def fresh(observed, require, category):
            self.assertIs(observed, driver)
            self.assertTrue(driver._form_observation)
            self.assertEqual(category, "packet-form-reader")
            return next(original)

        with (patch.object(window, "fresh_snapshot", side_effect=fresh) as stock,
              patch.object(window, "owned_descendants", return_value=set()),
              patch.object(window, "accessibility", side_effect=AssertionError("flat read during history"))):
            driver.reopen_and_export(expected)
        self.assertEqual(stock.call_count, 4)
        self.assertFalse(driver._form_observation)
        self.assertEqual(driver.key.call_args_list, [call("Tab", "reopen-packet-open"),
                                                    call("Return", "reopen-packet-open")])
        driver.mark.assert_any_call("original-packet-reopened")

    def test_cold_history_reader_failure_names_only_the_current_step_and_never_opens(self):
        expected = "2026-01-02T03:04:05Z"
        label = f"Open version 1 · {expected}"
        for index, stage in enumerate(("discovery", "movement", "movement", "final")):
            for failure, detail in (
                ("packet-form-reader-unavailable", ""),
                ("packet-form-reader-final-child-count", "-final-child-count"),
                ("packet-form-reader-forward-parent-opportunities", "-forward-parent-opportunities"),
                ("packet-form-reader-retirement", None), ("window-identity", None),
                ("packet-form-reader-arbitrary", None),
            ):
                with self.subTest(index=index, stage=stage, failure=failure):
                    driver = history_driver(expected)
                    del driver.focus
                    driver.active = Mock()
                    driver.process = types.SimpleNamespace(pid=43)
                    driver.descendants = set()
                    travelling = history_projection(label, offset=40)
                    travelling[-1]["states"].remove("FOCUSED")
                    travelling[4]["states"].update({"FOCUSED", "FOCUSABLE"})
                    projections = [history_projection(label), travelling, history_projection(label, offset=80)]
                    seen = []

                    def fresh(observed, require, category):
                        self.assertIs(observed, driver)
                        self.assertTrue(driver._form_observation)
                        self.assertEqual(driver._form_diagnostic, "manual-history")
                        self.assertEqual(category, "packet-form-reader")
                        position = len(seen)
                        seen.append(position)
                        if position == index:
                            raise CheckFailure(failure)
                        return projections[position]

                    expected_reason = ("reopen-packet-history-reader-" + stage + detail
                                       if detail is not None else failure)
                    with (patch.object(window, "fresh_snapshot", side_effect=fresh),
                          patch.object(window, "owned_descendants", return_value=set()),
                          patch.object(window.time, "sleep") as pause,
                          patch.object(window, "accessibility", side_effect=AssertionError("flat read during history"))):
                        with self.assertRaisesRegex(CheckFailure, "^" + expected_reason + "$"):
                            driver.reopen_and_export(expected)
                    self.assertEqual(seen, list(range(index + 1)))
                    self.assertFalse(driver._form_observation)
                    self.assertIsNone(driver._form_diagnostic)
                    self.assertEqual(driver.key.call_args_list, [call("Tab", "reopen-packet-open")] if index >= 2 else [])
                    self.assertEqual(pause.call_args_list, [call(0.06)] if index >= 2 else [])
                    self.assertNotIn(call("original-packet-reopened"), driver.mark.call_args_list)

    def test_opening_failure_reports_only_fixed_visible_states(self):
        for label, reason in [
            ("Your place was kept. Choose the action again to continue.", "packet-open-moved"),
            ("The listing or saved versions could not be verified. Load the packet again or go back.",
             "packet-open-unverified"),
            ("Loading application packet…", "packet-open-loading"),
            ("Loading the listing and saved versions…", "packet-open-loading"),
            ("Check this save", "packet-open-pending"),
            ("Read save status again", "packet-open-unreadable"),
            ("Load packet", "packet-open-reload"),
            ("A private listing title", "packet-open-editor"),
        ]:
            with self.subTest(reason=reason):
                self.assertEqual(window.opening_failure([record("", text=label)]), reason)
                self.assertEqual(window.opening_failure([record(label, states=set())]), "packet-open-editor")
        self.assertEqual(window.opening_failure([
            record("Load packet"), record("Your place was kept. Choose the action again to continue.")
        ]), "packet-open-moved")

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

    def test_short_manual_save_and_link_prove_one_owned_view_before_reading_or_return(self):
        for viewport in ((30, 42, 600, 480), (30, 42, 960, 700)):
            with self.subTest(viewport=viewport):
                driver, events = assignment_visit(viewport)
                with patch.object(window.time, "sleep"), self.assertRaisesRegex(CheckFailure, "^reached assessment$"):
                    driver.prepare()
                driver.mark.assert_has_calls([call("fact-confirmed"), call("goal-saved"),
                                              call("listing-reviewed"), call("listing-linked")])
                for result in (SAVE_RESULT, LINK_RESULT):
                    seen = [event for stage, event in events if stage == result]
                    self.assertIn("owned snapshot", seen)
                    self.assertNotIn("wheel", seen)
                    self.assertNotIn("Tab", seen)
                    self.assertEqual(seen.count("Return"), 1)
                    self.assertLess(seen.index("owned snapshot"), seen.index("Return"))
                    if "reading scan" in seen:
                        self.assertLess(seen.index("owned snapshot"), seen.index("reading scan"))

    def test_short_manual_result_refuses_unproven_arrival_without_recovery_or_activation(self):
        faults = ("clipped continuation", "no continuation extent", "no standalone status", "crossed status",
                  "no focus", "focus on a second action", "bare accessible button name", "duplicate action",
                  "stale source", "clipped title", "no current heading", "detached title and source",
                  "duplicate source", "cues split across snapshots", "lost window ownership")
        for result in (SAVE_RESULT, LINK_RESULT):
            scenarios = (*faults, "measured compact arrival") if result == SAVE_RESULT else faults
            for fault in scenarios:
                with self.subTest(result=result[0], fault=fault):
                    driver, events = assignment_visit((30, 42, 600, 480), rejected=result, fault=fault)
                    timer = count()
                    reason = "window-identity" if fault == "lost window ownership" else "listing-link"
                    with patch.object(window.time, "sleep"), patch.object(window.time, "monotonic", timer.__next__):
                        with self.assertRaisesRegex(CheckFailure, f"^{reason}$"):
                            driver.prepare()
                    seen = [event for stage, event in events if stage == result]
                    self.assertIn("owned snapshot", seen)
                    self.assertNotIn("reading scan", seen)
                    self.assertNotIn("wheel", seen)
                    self.assertNotIn("Tab", seen)
                    self.assertNotIn("Return", seen)
                    self.assertNotIn(call("listing-linked"), driver.mark.call_args_list)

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

    def test_motivation_entry_distinguishes_the_visible_control_from_retained_text(self):
        name = "Why are you applying?"
        driver = object.__new__(window.Window)
        field = record(name, "entry", states=ENABLED | {"FOCUSED", "FOCUSABLE", "EDITABLE"})
        rows = form_snapshot(field)
        driver.client = Mock(return_value=VIEW)
        driver.active = Mock()
        driver.snapshot = Mock(return_value=rows)
        driver.key = Mock()
        driver.wait = lambda predicate, reason, seconds=15: rows if predicate(rows) else fail(reason)

        def fail(reason):
            raise CheckFailure(reason)

        def enter():
            driver.type(name, window.MOTIVATION, "packet-motivation")

        with patch.object(window, "input_command") as write, patch.object(window.time, "sleep"):
            field["name"] = ""
            with self.assertRaisesRegex(CheckFailure, "^packet-motivation-relation$"):
                enter()
            field["name"] = name
            field["states"].remove("FOCUSED")
            with self.assertRaisesRegex(CheckFailure, "^packet-motivation-focus$"):
                enter()
            field["states"].add("FOCUSED")
            field["rect"] = (100, 670, 500, 35)
            with self.assertRaisesRegex(CheckFailure, "^packet-motivation-clipped$"):
                enter()
            field["rect"] = (100, 500, 500, 35)
            write.assert_not_called()
            write.side_effect = lambda *args, reason: fail(reason)
            with self.assertRaisesRegex(CheckFailure, "^packet-motivation-entry$"):
                enter()
            write.side_effect = None
            field["text"] = "incomplete"
            with self.assertRaisesRegex(CheckFailure, "^packet-motivation-readback$"):
                enter()
            field["text"] = window.MOTIVATION
            enter()
            self.assertEqual(write.call_count, 3)

    def test_select_one_visible_fact_with_space_and_confirm_the_same_control(self):
        name = "Include " + window.CONTRIBUTION
        driver = object.__new__(window.Window)
        field = record(name, "check box", states=ENABLED | {"FOCUSED", "FOCUSABLE"})
        rows = form_snapshot(field)
        driver.client = Mock(return_value=VIEW)
        driver.snapshot = Mock(return_value=rows)
        driver.key = Mock()

        def wait(predicate, reason, seconds=15):
            if predicate(rows):
                return rows
            raise CheckFailure(reason)

        def select():
            driver.toggle(name, "packet-fact-selection")

        driver.wait = wait
        with patch.object(window.time, "sleep"):
            field["name"] = "Include another fact"
            with self.assertRaisesRegex(CheckFailure, "^packet-fact-relation$"):
                select()
            field["name"] = name
            driver.key.reset_mock()
            rows.append(dict(field, id=4))
            with self.assertRaisesRegex(CheckFailure, "^packet-fact-duplicate$"):
                select()
            rows.pop()
            field["rect"] = (100, 689, 16, 16)
            with self.assertRaisesRegex(CheckFailure, "^packet-fact-clipped$"):
                select()
            driver.key.assert_not_called()
            field["rect"] = (100, 300, 16, 16)
            with self.assertRaisesRegex(CheckFailure, "^packet-fact-readback$"):
                select()
            driver.key.assert_called_once_with("space", "packet-fact-key")
            driver.key.reset_mock()

            def change(key, reason):
                self.assertEqual((key, reason), ("space", "packet-fact-key"))
                field["states"].add("CHECKED")
                field["states"].discard("FOCUSED")

            driver.key.side_effect = change
            with self.assertRaisesRegex(CheckFailure, "^packet-fact-readback$"):
                select()
            driver.key.assert_called_once()
            field["states"].add("FOCUSED")
            field["states"].remove("CHECKED")
            driver.key.reset_mock()
            driver.key.side_effect = lambda key, reason: field["states"].add("CHECKED")
            select()
            driver.key.assert_called_once_with("space", "packet-fact-key")

    def test_the_visible_motivation_question_is_not_a_second_editable_answer(self):
        name = "Why are you applying?"
        caption = record(name, "text")
        field = record(name, "entry", states=ENABLED | {"FOCUSABLE", "EDITABLE"})
        other = record(name, "text", states=ENABLED | {"FOCUSED", "EDITABLE"})
        self.assertIs(window.unique_control([caption, field], name, window.ENTRIES), field)
        self.assertEqual(window.controls([caption], name, window.ENTRIES), [])
        for rows in ([field, other], [record(name, "entry", states=ENABLED | {"EDITABLE"})],
                     [record(name, "text", states=ENABLED | {"FOCUSABLE"})]):
            with self.assertRaises(CheckFailure):
                window.unique_control(rows, name, window.ENTRIES)

    def test_packet_editor_preserves_the_explicit_actions_and_their_reasons(self):
        driver = object.__new__(window.Window)
        driver.observations = []
        driver.manual_action = Mock(return_value="exact listing action")
        driver.observe = Mock()
        driver.click = Mock()
        driver.expect = Mock()
        driver.type = Mock()
        driver.toggle = Mock()
        driver.focus = Mock(return_value={"text": window.CONTRIBUTION})
        driver.read_packet = Mock()
        driver.read_timestamp = Mock(return_value="2026-01-02T03:04:05Z")
        driver.no_delivery = Mock()
        driver.return_focus = Mock()

        driver.prepare_packet()

        self.assertEqual(driver.manual_action.call_args_list, [
            call("Prepare application packet", "packet-open-control")])
        self.assertEqual(driver.click.call_args_list, [
            call("exact listing action", "packet-open-control"),
            call("Review CV and cover letter", "packet-preview-action"),
            call("Save reviewed version", "packet-save-action"), call("Back to listing", "return-focus")])
        self.assertEqual(driver.expect.call_args_list, [
            call("Review CV and cover letter", reason="packet-open-editor"),
            call("Save reviewed version", reason="packet-preview-ready"),
            call("Export Word documents", reason="packet-save-ready")])
        driver.observe.assert_called_once_with("Why are you applying?", reason="packet-motivation-question")
        driver.type.assert_called_once_with("Why are you applying?", window.MOTIVATION, "packet-motivation")
        self.assertEqual(driver.toggle.call_args_list, [
            call("Include " + window.CONTRIBUTION, "packet-fact-selection"),
            call("I approve this motivation for the letter", "packet-motivation-approval")])
        self.assertEqual(driver.focus.call_args_list, [
            call("CV wording", window.ENTRIES, "packet-cv-wording"),
            call("Cover letter wording", window.ENTRIES, "packet-letter-wording")])
        self.assertEqual(driver.read_packet.call_args_list, [call(review=True), call()])
        driver.read_timestamp.assert_called_once_with("packet", "packet-save-timestamp")
        driver.no_delivery.assert_called_once_with()
        driver.return_focus.assert_called_once_with("exact listing action")
        self.assertEqual(driver.observations, ["packet-reviewed", "packet-saved", "packet-returned"])

        for values, expected in ((["wrong"], "packet-cv-wording"),
                                 ([window.CONTRIBUTION, "wrong"], "packet-letter-wording")):
            with self.subTest(reason=expected):
                driver.focus.side_effect = [{"text": value} for value in values]
                driver.click.reset_mock()
                driver.observations.clear()
                with self.assertRaisesRegex(CheckFailure, "^" + expected + "$"):
                    driver.prepare_packet()
                self.assertEqual(driver.click.call_args_list, [call("exact listing action", "packet-open-control")])
                self.assertEqual(driver.observations, [])

    def test_document_scan_retains_the_original_positive_marks_and_specific_missing_reason(self):
        cv = [record("CV", "heading"), record(window.CONTRIBUTION)]
        letter = [record("Cover letter", "heading")]
        contribution = record(window.CONTRIBUTION)
        motivation = record(window.MOTIVATION)
        cases = (
            ([], "packet-documents-unseen"),
            (letter + [contribution, motivation], "packet-cv-contribution"),
            (cv + letter, "packet-letter-document"),
            (cv + letter + [contribution], "packet-letter-motivation"),
            (cv + letter + [motivation], "packet-letter-contribution"),
            (cv + letter + [contribution, motivation], None),
        )
        driver = object.__new__(window.Window)
        for rows, expected in cases:
            with self.subTest(reason=expected):
                def scan(collect, done, reason, incomplete_reason):
                    self.assertEqual(reason, "packet-document-scan")
                    collect(rows, VIEW)
                    if not done():
                        raise CheckFailure(incomplete_reason())
                driver.scan = scan
                if expected:
                    with self.assertRaisesRegex(CheckFailure, "^" + expected + "$"):
                        driver.observe_documents()
                else:
                    driver.observe_documents()

        driver.scan = Mock(side_effect=CheckFailure("window-identity"))
        with self.assertRaisesRegex(CheckFailure, "^window-identity$"):
            driver.observe_documents()

    def test_packet_overview_and_disclosure_use_one_scan_each_with_static_reasons(self):
        driver = object.__new__(window.Window)
        driver.observe = Mock()
        driver.observe_documents = Mock()
        driver.disclose = Mock()
        driver.read_packet(review=True)
        self.assertEqual(driver.observe.call_args_list, [
            call("Review both documents", window.TITLE, window.GOAL, window.ADDRESS,
                 window.EXCERPT, "Source unverified", reason="packet-overview-scan",
                 missing_reasons=(("Review both documents", "packet-overview-heading"),
                                  (window.TITLE, "packet-overview-listing"),
                                  (window.GOAL, "packet-overview-listing"),
                                  (window.ADDRESS, "packet-overview-address"),
                                  (window.EXCERPT, "packet-overview-excerpt"),
                                  ("Source unverified", "packet-overview-provenance"))),
            call(window.CONTRIBUTION, window.SOURCE, reason="packet-evidence-scan",
                 missing_reasons=((window.CONTRIBUTION, "packet-evidence-contribution"),
                                  (window.SOURCE, "packet-evidence-source"))),
        ])
        driver.observe_documents.assert_called_once_with()
        driver.disclose.assert_called_once_with("Evidence used in this version", "packet-evidence-disclosure")

        # A missing-text diagnosis is selected only at the end of the same sweep.
        driver = object.__new__(window.Window)
        def scan(collect, done, reason, incomplete_reason):
            self.assertEqual(reason, "packet-evidence-scan")
            collect([record(window.CONTRIBUTION)], VIEW)
            self.assertFalse(done())
            raise CheckFailure(incomplete_reason())
        driver.scan = scan
        with self.assertRaisesRegex(CheckFailure, "^packet-evidence-source$"):
            driver.observe(window.CONTRIBUTION, window.SOURCE, reason="packet-evidence-scan",
                           missing_reasons=((window.CONTRIBUTION, "packet-evidence-contribution"),
                                            (window.SOURCE, "packet-evidence-source")))

    def test_scan_deadline_selects_diagnostic_without_retrying_or_masking_input_failure(self):
        driver = object.__new__(window.Window)
        driver.wheel = Mock()
        driver.snapshot = Mock(return_value=[])
        with patch.object(window.time, "monotonic", side_effect=[0, 24]):
            with self.assertRaisesRegex(CheckFailure, "^packet-cv-contribution$"):
                driver.scan(lambda *_: None, lambda: False, "packet-document-scan",
                            lambda: "packet-cv-contribution")
        driver.snapshot.assert_not_called()
        driver.wheel.assert_not_called()
        with patch.object(window.time, "monotonic", return_value=0):
            driver.wheel.side_effect = CheckFailure("packet-document-scan")
            with self.assertRaisesRegex(CheckFailure, "^packet-document-scan$"):
                driver.scan(lambda *_: None, lambda: False, "packet-document-scan",
                            lambda: "packet-cv-contribution")
        driver.wheel.assert_called_once_with(4, 36, "packet-document-scan")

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
