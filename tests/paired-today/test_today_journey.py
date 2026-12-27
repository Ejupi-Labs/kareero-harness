"""Offline controls for the installed Today comparison."""

from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import today_journey as journey


VISIBLE = {"VISIBLE", "SHOWING"}
ACTION = VISIBLE | {"ENABLED", "SENSITIVE", "FOCUSABLE"}
STAMP = "2026-10-05T12:00:00Z"


def row(name, role, states=VISIBLE, **fields):
    return {"name": name, "text": "", "role": role, "states": states,
            "description": "", "rect": (10, 10, 80, 20), **fields}


class TodayControls(unittest.TestCase):
    def today(self, focused=True):
        return [
            row("Saved work", "heading"),
            row("Browser inbox", "push button", ACTION | ({"FOCUSED"} if focused else set())),
            row("Check for a listing sent to this device. You choose whether to link it to a goal.", "paragraph"),
            row("Listings", "push button", ACTION),
            row("Enter a vacancy or link one to a goal.", "paragraph"),
        ]

    def test_inbox_requires_its_visible_help_and_separate_manual_control(self):
        rows = self.today()
        rows[1]["description"] = rows[2]["name"]
        self.assertIs(journey.today_inbox(rows), rows[1])
        for bad in (rows[:1] + rows[2:], rows + [rows[1]], rows[:3], rows[:2] + rows[3:]):
            with self.subTest(count=len(bad)):
                self.assertIsNone(journey.today_inbox(bad))
        rows[1]["description"] = rows[4]["name"]
        self.assertIsNone(journey.today_inbox(rows))

    def test_inbox_return_checks_real_focus_without_moving_it(self):
        window = Mock()
        rows = self.today()
        rows[1]["description"] = rows[2]["name"]
        window.wait.side_effect = lambda predicate, *_: rows if predicate(rows) else self.fail("unproven return")
        window.client.return_value = (0, 0, 960, 700)
        journey.return_to_inbox(window)
        window.key.assert_not_called()
        window.focus.assert_not_called()
        predicate = window.wait.call_args.args[0]
        rows[1]["states"] = ACTION
        self.assertFalse(predicate(rows))

    def test_browser_and_manual_shelves_are_distinct_and_exact(self):
        browser = row("From your browser, 1 linked", "toggle button", ACTION)
        manual = row("Entered manually, No manually entered listings linked to this goal.", "toggle button", ACTION)
        rows = [row(journey.GOAL, "heading"), browser, manual]
        self.assertEqual(journey.goal_shelves(rows, earlier=True), (browser, manual))
        for bad in ([row(journey.OTHER_GOAL, "heading"), browser, manual],
                    rows + [manual], rows[:2], rows + [row(journey.OTHER_GOAL, "heading")]):
            self.assertIsNone(journey.goal_shelves(bad, earlier=True))
        empty = dict(browser, name="From your browser, No browser listings linked to this goal.")
        self.assertEqual(journey.goal_shelves([row(journey.OTHER_GOAL, "heading"), empty, manual],
                                              earlier=False), (empty, manual))


class FourVisitControls(unittest.TestCase):
    def test_closed_record_ownership_and_no_newer_shortcut(self):
        calls = []
        windows = [Mock() for _ in range(4)]
        desktop = Mock(past_processes=[])
        record = SimpleNamespace(records_sha256="a" * 64)

        @contextmanager
        def launch():
            window = windows[len(desktop.past_processes)]
            window.viewport = {"width": 960, "height": 700}
            yield window
            desktop.past_processes.append(len(desktop.past_processes) + 1)

        @contextmanager
        def lifecycle(*_):
            yield

        def verify(workspace, goals=None, stamp=None, *, linked=False, expected=None):
            calls.append((len(desktop.past_processes), goals, stamp, linked, expected))
            return ("original goals", record if stamp else None)

        desktop.launch.side_effect = launch
        firefox = Mock()
        firefox.send_once.return_value = STAMP
        firefox.observations = []
        firefox.dismiss_receipt.side_effect = lambda: firefox.observations.extend(journey.FIREFOX_STEPS[:-1])
        firefox.close.side_effect = lambda: firefox.observations.append(journey.FIREFOX_STEPS[-1])
        receipt = {"observations": [], "viewports": [], "package": {"receiverSha256": "b" * 64}}

        helpers = {
            "FirefoxSession": Mock(return_value=firefox), "paired": lifecycle, "fixture": lifecycle,
            "verify_closed": verify, "create_goal": Mock(), "return_to_desktop": Mock(),
            "waiting_item": Mock(), "return_to_inbox": Mock(), "confirm_earlier_goal": Mock(),
            "later_goal_empty": Mock(), "earlier_goal": Mock(), "reopen_original_listing": Mock(),
        }
        with patch.multiple(journey, **helpers):
            journey.prove_firefox(desktop, Path("stage"), Path("firefox"), Path("home"),
                                  Path("workspace"), receipt)
        self.assertEqual(calls, [
            (1, None, None, False, None),
            (2, "original goals", STAMP, False, None),
            (3, "original goals", STAMP, True, record),
            (4, "original goals", STAMP, True, record),
        ])
        self.assertEqual(receipt["observations"], list(journey.STEPS))
        self.assertEqual(receipt["recordsSha256"], record.records_sha256)
        self.assertEqual(helpers["waiting_item"].call_args_list[0].args, (windows[1], STAMP))
        self.assertEqual(helpers["waiting_item"].call_args_list[1].args, (windows[2], STAMP))
        helpers["return_to_inbox"].assert_called_once_with(windows[1])
        helpers["confirm_earlier_goal"].assert_called_once_with(windows[2])
        helpers["reopen_original_listing"].assert_called_once_with(windows[3], STAMP)
        firefox.send_once.assert_called_once_with()
        firefox.retire.assert_called_once_with()
        for window in windows:
            window.close.assert_called_once_with()
        windows[2].key.assert_not_called()


if __name__ == "__main__":
    unittest.main()
