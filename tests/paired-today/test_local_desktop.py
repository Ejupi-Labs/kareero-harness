"""Offline controls for the installed receiver-only return through Today."""

from contextlib import ExitStack, contextmanager
from copy import deepcopy
from pathlib import Path
import sys
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

import installed_inbox_check as installed
import local_desktop as local

with patch.dict(sys.modules, {"pyatspi": ModuleType("pyatspi"),
                              "gi.repository": SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))}):
    import today_journey as journey


PINS = {key: "1" * width for key, width in installed.PIN_LENGTHS.items()}
PINS.update(sourceRevision="68b67a1b28b5b8fd290140325d3bf48920d6f43e",
            tree="c9a5b61aca6f84efa80c7e3a01c5f7b5f0be98f5")


class ReceiverVisit(unittest.TestCase):
    def completed(self):
        value = local.new_result(PINS)
        value.update(observations=list(local.STEPS), outcome="PASS", reason="complete",
                     viewports=[dict(width=960, height=700) for _ in range(4)], recordsSha256="7" * 64)
        return value

    def test_requires_a_distinct_exact_return_without_browser_or_permissions(self):
        result = self.completed()
        self.assertEqual(local.validate(result, PINS, 0), result)
        self.assertEqual(set(local.SHELF_FAILURES), journey.EXTRA_FAILURES)
        for key, bad in (
            ("schema", "paired-today-installed-v2"), ("browser", {}), ("permissionReturn", "granted"),
            ("recordsSha256", None), ("viewports", result["viewports"][:3]), ("reason", "today-inbox"),
            ("cleanupOwners", ["pairing"]), ("cleanupIncomplete", 0), ("outcome", "FAIL"),
            ("observations", result["observations"][:-1]),
            ("observations", [*result["observations"], "firefox-local-delivery-allowed"]),
            ("package", {**PINS, "tree": "0" * 40}),
        ):
            with self.subTest(key=key):
                self.assertIsNone(local.validate({**result, key: bad}, PINS, 0))
        for status in (True, False, 1, 96):
            self.assertIsNone(local.validate(result, PINS, status))
        for i in range(len(local.STEPS) - 1):
            value = deepcopy(result)
            value["observations"][i:i+2] = reversed(value["observations"][i:i+2])
            self.assertIsNone(local.validate(value, PINS, 0))

    def test_ownership_and_pairing_failures_stay_with_their_completed_prefix(self):
        result = self.completed()
        at_fourth = local.STEPS.index("newer-goal-empty") + 1
        result.update(observations=list(local.STEPS[:at_fourth]), outcome="FAIL",
                      reason="today-saved-shelves-browser-missing", cleanupIncomplete=True,
                      cleanupOwners=["pairing", "manager"])
        self.assertEqual(local.validate(result, PINS, 0), result)
        for key, bad in (
            ("observations", result["observations"][:-1]), ("cleanupOwners", ["pairing", "pairing"]),
            ("cleanupOwners", ["browser"]), ("cleanupOwners", []), ("cleanupIncomplete", False),
            ("reason", "today-inbox-return"), ("reason", "firefox-handoff-state"),
            ("reason", "a control name"), ("recordsSha256", None)
        ):
            self.assertIsNone(local.validate({**result, key: bad}, PINS, 0))
        result.update(observations=list(local.STEPS[:local.STEPS.index("native-pairing-verified")]),
                      reason="unexpected-failure", viewports=result["viewports"][:1], recordsSha256=None,
                      cleanupOwners=["pairing"])
        self.assertEqual(local.validate(result, PINS, 0), result)
        result["observations"].pop()
        self.assertIsNone(local.validate(result, PINS, 0))

    def test_manual_diagnostic_receipts_match_only_the_original_failure_prefix(self):
        completed = self.completed()
        boundary = local.STEPS.index("newer-goal-empty") + 1
        for reason in (
            "today-manual-shelf-guidance-missing", "today-manual-shelf-guidance-duplicate",
            "today-manual-shelf-guidance-owner", "today-manual-shelf-browser-exposed",
            "today-manual-shelf-browser-early",
        ):
            with self.subTest(reason=reason):
                result = dict(completed, observations=list(local.STEPS[:boundary]), outcome="FAIL", reason=reason)
                self.assertEqual(local.validate(result, PINS, 0), result)
                fewer = dict(result, observations=list(local.STEPS[:boundary - 1]))
                later = dict(result, observations=list(local.STEPS[:boundary + 1]))
                crossed = dict(result, observations=[*local.STEPS[:boundary - 1], "original-listing-reopened"])
                self.assertIsNone(local.validate(fewer, PINS, 0))
                self.assertIsNone(local.validate(later, PINS, 0))
                self.assertIsNone(local.validate(crossed, PINS, 0))
                self.assertIsNone(local.validate(dict(completed, reason=reason), PINS, 0))
        unknown = dict(completed, observations=list(local.STEPS[:boundary]), outcome="FAIL",
                       reason="today-manual-shelf-guidance-arbitrary")
        self.assertIsNone(local.validate(unknown, PINS, 0))

    def test_original_delivery_and_distinct_goals_survive_four_processes(self):
        desktop = Mock(past_processes={1, 2, 3, 4})
        windows = [Mock(viewport={"width": 960, "height": 700}) for _ in range(4)]
        delivery = SimpleNamespace(stamp="2026-10-10T09:00:00.000Z")
        send = Mock(return_value=delivery)
        verify = Mock()
        original = SimpleNamespace(records_sha256="7" * 64)
        goals = ("earlier", "later")
        verify.side_effect = [(goals, None)] + [(goals, original)] * 3

        @contextmanager
        def launch():
            yield windows[launch.count]
            launch.count += 1
        launch.count = 0
        desktop.launch = launch

        @contextmanager
        def paired(home, workspace, digest):
            self.assertEqual((home, workspace, digest), (Path("home"), Path("data"), PINS["receiverSha256"]))
            yield send

        value = local.new_result(PINS)
        value["observations"].extend(local.STEPS[:3])
        with ExitStack() as stack:
            controls = {name: stack.enter_context(patch.object(journey, name)) for name in (
                "create_goal", "waiting_item", "return_to_inbox", "confirm_earlier_goal", "later_goal_empty",
                "earlier_goal", "reopen_original_listing")}
            stack.enter_context(patch.object(local, "paired_local", paired))
            stack.enter_context(patch.object(local, "verify_local_closed", verify))
            local.prove_return(desktop, Path("home"), Path("data"), value, journey)
        self.assertEqual(value["observations"], list(local.STEPS[:-1]))
        self.assertEqual(value["recordsSha256"], original.records_sha256)
        self.assertEqual(verify.call_args_list, [call(Path("data")), call(Path("data"), goals, delivery),
            call(Path("data"), goals, delivery, linked=True, expected=original),
            call(Path("data"), goals, delivery, linked=True, expected=original)])
        send.assert_called_once_with()
        self.assertEqual(controls["create_goal"].call_args_list,
                         [call(windows[0], journey.GOAL), call(windows[0], journey.OTHER_GOAL)])
        self.assertEqual(controls["waiting_item"].call_args_list,
                         [call(windows[1], delivery.stamp), call(windows[2], delivery.stamp)])
        windows[1].click.assert_called_once_with("Review later", "inbox-defer")
        controls["confirm_earlier_goal"].assert_called_once_with(windows[2])
        for name in ("later_goal_empty", "earlier_goal"):
            controls[name].assert_called_once_with(windows[3])
        controls["reopen_original_listing"].assert_called_once_with(windows[3], delivery.stamp, local_diagnostics=True)
        for window in windows:
            window.close.assert_called_once_with()
        windows[3].click.assert_not_called()

    def test_cleanup_of_a_failed_pairing_preserves_the_original_failure(self):
        error = installed.CheckFailure("unexpected-failure")
        error.cleanup_incomplete = True
        value = local.new_result(PINS)
        with patch.object(local, "paired_local", side_effect=error):
            with self.assertRaises(installed.CheckFailure) as failed:
                with local.registration(Path("home"), Path("data"), value):
                    self.fail("no local registration was granted")
        self.assertIs(failed.exception, error)
        self.assertEqual(value["cleanupOwners"], ["pairing"])
        self.assertIs(value["cleanupIncomplete"], True)
