"""Synthetic controls for the installed writing form before the first Save."""

import importlib.util
from pathlib import Path
import sys
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

from installed_applicant_check import CheckFailure, DIRECTION


# The controls exercise snapshots rather than a running AT-SPI bridge.
repository = ModuleType("gi.repository")
repository.GLib = SimpleNamespace(Error=type("GLibError", (Exception,), {}))
spec = importlib.util.spec_from_file_location(
    "applicant_window_control_fixture", Path(__file__).with_name("installed_applicant_window.py"))
driver = importlib.util.module_from_spec(spec)
with patch.dict(sys.modules, {"gi": ModuleType("gi"), "gi.repository": repository,
                              "pyatspi": ModuleType("pyatspi")}):
    spec.loader.exec_module(driver)


CLIENT = (0, 0, 960, 700)
APPLICANT = "Synthetic writing applicant"


def control(name, role="push button", *, identity=None, focused=True, rect=(40, 100, 160, 40),
            value=None, labels=(), checked=False):
    states = {"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"}
    if focused:
        states.add("FOCUSED")
    if role in driver.ENTRIES:
        states.add("EDITABLE")
    if checked:
        states.add("CHECKED")
    return {"name": name, "native_name": name, "labels": labels, "text": value or "",
            "role": role, "states": states, "rect": rect, "value": value,
            "control_identity": identity if identity is not None else (role, name), "description": ""}


def review(*, description=True, visible=True, wording=DIRECTION, **button):
    save = control("Save direction", **button)
    values = ("Review your direction", APPLICANT, wording, "Italian", "across goals")
    if description:
        save["description"] = " ".join(values[1:])
    prose = [{"name": word, "text": word, "role": "paragraph", "states": {"VISIBLE", "SHOWING"},
              "rect": (40, 200 + index * 30, 240, 24)} for index, word in enumerate(values)] if visible else []
    return [save, *prose]


def form():
    label = (("Direction",),)
    return [[control("Add a writing preference")],
            [control("", "entry", labels=label, value="", identity="direction-field")],
            [control("", "entry", labels=label, value=DIRECTION, identity="direction-field")],
            [control("Italian", "check box", labels=(("Italian",),))],
            [control("Italian", "check box", labels=(("Italian",),), checked=True)],
            [control("Review direction")], review(), review()]


class WritingWindowTests(unittest.TestCase):
    def window(self, frames):
        window = driver.Window(None, None, None, None)
        window.active = Mock()
        window.key = Mock()
        # Repeat the last observation on a bounded refusal.
        source = iter(frames)
        window._writing_snapshot = Mock(side_effect=lambda: (next(source, frames[-1]), CLIENT))
        return window

    def exercise(self, window):
        def clock():
            ticks = iter(range(0, 1000))
            return lambda: next(ticks) / 2

        with patch.object(driver, "input_command") as physical, patch.object(driver.time, "sleep"), \
                patch.object(driver.time, "monotonic", side_effect=clock()):
            window.review_direction(DIRECTION)
            return physical.mock_calls

    def test_settles_a_clipped_add_without_more_input_then_checks_the_full_review(self):
        clipped = control("Add a writing preference", rect=(40, 680, 160, 40))
        window = self.window([[clipped], *form()])
        commands = self.exercise(window)
        self.assertEqual(commands, [call("xdotool", "type", "--clearmodifiers", "--delay", "12", DIRECTION)])
        self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])

    def test_does_not_move_or_activate_after_a_clipped_control_loses_focus(self):
        early = [control("Add a writing preference", rect=(40, 680, 160, 40))]
        late = [control("Add a writing preference", focused=False), control("Back")]
        for frames in ([early], [early, late]):
            window = self.window(frames)
            with self.assertRaisesRegex(CheckFailure, "^writing-add$"):
                self.exercise(window)
            window.key.assert_not_called()

    def test_exact_typed_readback_and_same_field_are_required_before_language_input(self):
        frames = form()
        for replacement in (control("Direction", "entry", value=DIRECTION + " ", identity="direction-field"),
                            control("Direction", "entry", value=DIRECTION, identity="replacement"),
                            control("Direction", "entry", value=DIRECTION, identity="direction-field", focused=False)):
            window = self.window([*frames[:2], [replacement]])
            with self.assertRaisesRegex(CheckFailure, "^writing-text$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return")])

    def test_duplicate_and_conflicting_language_bindings_stop_before_space(self):
        prefix = form()[:3]
        for languages in ([control("Italian", "check box"), control("Italian", "check box", focused=False)],
                          [control("Swiss French", "check box", labels=(("Italian",),))],
                          [control("Italian", "check box", labels=(("Italian",), ("Italian",)))],
                          [control("Italian", "entry")]):
            window = self.window([*prefix, languages])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return")])

    def test_language_change_requires_same_focus_and_never_repeats_space(self):
        prefix = form()[:4]
        for result in (control("Italian", "check box"), control("Swiss French", "check box", checked=True),
                       control("Italian", "check box", checked=True, focused=False)):
            window = self.window([*prefix, [result]])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return"), call("space")])

    def test_missing_review_and_save_controls_report_the_first_unverified_stage(self):
        frames = form()
        for prefix, reason, commands in (
                (frames[:5], "writing-review", [call("Return"), call("space")]),
                (frames[:6], "writing-save-confirmation", [call("Return"), call("space"), call("Return")])):
            window = self.window([*prefix, [control("Back")]])
            with self.assertRaisesRegex(CheckFailure, "^" + reason + "$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, commands)

    def test_review_association_requires_both_visible_copy_and_the_save_description(self):
        for last in (review(description=False), review(visible=False)):
            window = self.window([*form()[:6], last])
            with self.assertRaisesRegex(CheckFailure, "^review-association$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])

    def test_save_uses_the_same_confirmed_control_once_without_refocusing(self):
        window = self.window([*form(), review()])
        window.focus = Mock(side_effect=AssertionError("Save must never refocus"))
        window.texts = Mock()
        window.read_direction = Mock(return_value=12)
        self.exercise(window)
        self.assertEqual(window.save_direction(DIRECTION), 12)
        with self.assertRaisesRegex(CheckFailure, "^review-association$"):
            window.save_direction(DIRECTION)
        window.focus.assert_not_called()
        self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return"), call("Return")])

    def test_changed_save_control_or_review_stops_without_refocus_or_retry(self):
        duplicate = review()
        duplicate.append(control("Save direction", identity="second button", focused=False))
        for last in (review(identity="replacement"), review(focused=False), duplicate,
                     review(rect=(40, 680, 160, 40)), review(description=False), review(visible=False),
                     review(wording="Changed direction")):
            window = self.window([*form(), last, review()])
            window.focus = Mock(side_effect=AssertionError("Save must never refocus"))
            self.exercise(window)
            for _ in range(2):
                with self.assertRaisesRegex(CheckFailure, "^review-association$"):
                    window.save_direction(DIRECTION)
            window.focus.assert_not_called()
            self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])

    def test_writing_bus_loss_unowned_or_duplicate_root_and_subtree_failure_are_not_form_refusals(self):
        owner = 101
        root = Mock(childCount=0)
        root.get_process_id.return_value = owner
        other = Mock(childCount=0)
        other.get_process_id.return_value = 205

        def surface(*roots):
            return SimpleNamespace(childCount=len(roots), getChildAtIndex=lambda index: roots[index])

        cases = (
            (Mock(side_effect=driver.GLib.Error("lost bus")), Mock()),
            (Mock(return_value=surface(other)), Mock()),
            (Mock(return_value=surface(root, root)), Mock()),
            (Mock(return_value=surface(root)), Mock(side_effect=driver.GLib.Error("lost subtree"))),
        )
        for desktop, describe in cases:
            window = driver.Window(SimpleNamespace(pid=owner), None, None, None)
            window.active = Mock()
            window.client = Mock(return_value=CLIENT)
            window.key = Mock()
            registry = SimpleNamespace(getDesktop=desktop)
            with patch.object(driver.pyatspi, "Registry", registry, create=True), \
                    patch.object(driver, "belongs", side_effect=lambda pid, expected: pid == expected), \
                    patch.object(driver, "describe", describe), \
                    self.assertRaisesRegex(CheckFailure, "^accessibility-unavailable$"):
                window.review_direction(DIRECTION)
            window.key.assert_not_called()

    def test_failed_writing_text_projection_is_an_accessibility_failure(self):
        node = Mock(childCount=0)
        node.name = "Direction"
        node.get_process_id.return_value = 101
        node.getRoleName.return_value = "text"
        node.queryText.side_effect = driver.GLib.Error("lost text service")
        desktop = SimpleNamespace(childCount=1, getChildAtIndex=lambda _index: node)
        registry = SimpleNamespace(getDesktop=lambda _index: desktop)
        with patch.object(driver.pyatspi, "Registry", registry, create=True), \
                patch.object(driver, "belongs", return_value=True), \
                self.assertRaisesRegex(CheckFailure, "^accessibility-unavailable$"):
            driver.accessibility(101, writing=True)


if __name__ == "__main__":
    unittest.main()
