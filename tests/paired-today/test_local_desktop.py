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
from test_today_journey import ACTION, STAMP, row

with patch.dict(sys.modules, {"pyatspi": ModuleType("pyatspi"),
                              "gi.repository": SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))}):
    import today_journey as journey


PINS = {key: "1" * width for key, width in installed.PIN_LENGTHS.items()}
PINS.update(sourceRevision="9ad59a9a8096bb68375f125e82878dae915fe491",
            tree="d0bb0b4aaec9c61c6e50145b980a37d948da3a80")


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

    def test_read_only_destination_refusals_only_match_their_exact_prefix(self):
        completed = self.completed()
        for prior, reason in (
            ("original-listing-reopened", "today-assessment-open"),
            ("assessment-opened", "today-assessment-return"),
            ("assessment-returned", "today-packet-open"),
            ("packet-opened", "today-packet-return"),
        ):
            with self.subTest(reason=reason):
                boundary = local.STEPS.index(prior) + 1
                failed = dict(completed, observations=list(local.STEPS[:boundary]), outcome="FAIL", reason=reason)
                self.assertEqual(local.validate(failed, PINS, 0), failed)
                for crossed in (boundary - 1, boundary + 1):
                    self.assertIsNone(local.validate(dict(failed, observations=list(local.STEPS[:crossed])), PINS, 0))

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
            protected = stack.enter_context(patch.object(local, "protected_application_state", return_value=()))
            readers = stack.enter_context(patch.object(local, "open_saved_readers", side_effect=lambda window, item, mark,
                reader: [mark(step) for step in local.STEPS[22:26]]))
            local.prove_return(desktop, Path("home"), Path("data"), value, journey)
        self.assertEqual(protected.call_args_list, [call(Path("data")), call(Path("data"))])
        self.assertEqual(readers.call_count, 1)
        self.assertEqual(readers.call_args.args[:2], (windows[3], delivery))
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
        controls["later_goal_empty"].assert_called_once_with(windows[3], delivery.stamp)
        controls["earlier_goal"].assert_called_once_with(windows[3])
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


class ReaderControls(unittest.TestCase):
    receipt = "22222222-2222-4222-8222-222222222222"
    browser = row("Browser", "toggle button", path=(0, 0), native_owner="browser")

    def destination(self, route):
        assess = route == "assessment"
        rows = [self.browser, row("", "section", path=(0, 1), native_owner=route),
                row("Assess for this goal" if assess else "Application packet", "heading", path=(0, 1, 0)),
                row("Back to vacancy" if assess else "Back to listing", "push button",
                    ACTION, path=(0, 1, 1), native_owner=(route, "back"))]
        if assess:
            rows.extend([row("Original posting for this assessment", "heading", path=(0, 1, 2)),
                         row("", "description list", path=(0, 1, 3))])
            for i, (term, value) in enumerate((
                ("Goal", journey.GOAL), ("Vacancy", journey.TITLE), ("Employer", journey.EMPLOYER),
                ("Browser source", "odoo-recruitment"), ("Original listing", journey.ADDRESS),
                ("Read in the browser", STAMP),
            )):
                rows.extend((row(term, "term", path=(0, 1, 3, 2*i)),
                             row(value, "definition", path=(0, 1, 3, 2*i+1))))
        else:
            rows.extend(row(value, role, path=(0, 1, index)) for index, (value, role) in enumerate((
                (journey.GOAL + " · Browser", "paragraph"), (journey.TITLE, "heading"),
                (journey.EMPLOYER + " · Captured " + STAMP, "paragraph"),
                ("Receipt " + self.receipt, "paragraph")), 2))
        return rows

    def test_exact_destination_refuses_missing_or_crossed_evidence(self):
        for route in ("assessment", "packet"):
            with self.subTest(route=route):
                rows = self.destination(route)
                prove = lambda evidence: local.destination(evidence, self.browser, STAMP, self.receipt, route, journey)
                self.assertIs(prove(rows)[0], rows[3])
                self.assertIsNone(prove(rows[:-1]))
                self.assertIsNone(prove([*rows[:-1], {**rows[-1], "path": (2, 0)}]))
                changed = {"text": "Other original"} if route == "assessment" else {"name": "Receipt wrong"}
                self.assertIsNone(prove([*rows[:-1], {**rows[-1], **changed}]))

    def test_staged_action_rows_bind_both_returns_and_refuse_replacement_or_wrong_focus(self):
        # The staged reader gives ordinary action rows native_owner and path.
        # Only Inbox and the approved disclosures also have native_button.
        def listing(generation, focused=None):
            return [self.browser, *(row(
                label + " for fixture", "push button",
                ACTION | ({"FOCUSED"} if label == focused else set()),
                path=(0, 2, i), native_owner=(generation, i))
                for i, label in enumerate((journey.ASSESS, journey.PREPARE)))]

        def evidence(rows, *_args, **_kwargs):
            return ((0, 2), tuple((node["path"], node["native_owner"], node["role"], node["name"])
                                  for node in rows[1:])) if len(rows) == 3 else None

        for wrong in ("", "assessment", "packet", "assessment-open", "assessment-return",
                      "packet-open", "packet-return"):
            with self.subTest(wrong=wrong), ExitStack() as stack:
                frames = [listing(0), self.destination("assessment"),
                          listing(1, journey.PREPARE if wrong == "assessment" else journey.ASSESS),
                          self.destination("packet"),
                          listing(2, journey.ASSESS if wrong == "packet" else journey.PREPARE)]
                window = Mock()
                window.client.return_value = (0, 0, 960, 700)
                progress = 0

                def focus(name, roles, reason):
                    node, = journey.controls(frames[progress], name, roles)
                    for candidate in frames[progress][1:]:
                        candidate["states"] = candidate["states"] - {"FOCUSED"}
                    node["states"] |= {"FOCUSED"}
                    return node

                def key(name, reason, *, before_dispatch):
                    nonlocal progress
                    self.assertEqual(name, "Return")
                    if reason == "today-" + wrong:
                        control, = [node for node in frames[progress] if "FOCUSED" in node["states"]]
                        control["native_owner"] = object()
                    before_dispatch()
                    progress += 1

                def wait(predicate, reason):
                    installed.require(predicate(frames[progress]), reason)
                    return frames[progress]

                window.focus.side_effect, window.key.side_effect, window.wait.side_effect = focus, key, wait
                window.snapshot.side_effect = lambda: frames[progress]
                for name, result in (
                    ("goal_shelves", (self.browser, object())), ("shelf_bindings", ("stable",)),
                    ("disclosure_state", "open"), ("manual_guidance", True), ("odoo_listing_ready", True),
                ):
                    stack.enter_context(patch.object(journey, name, return_value=result))
                stack.enter_context(patch.object(journey, "evidence_binding", side_effect=evidence))
                mark = Mock()
                invoke = lambda: local.open_saved_readers(window, SimpleNamespace(
                    stamp=STAMP, receipt_id=self.receipt), mark, journey)
                if wrong:
                    with self.assertRaises(installed.CheckFailure) as failure:
                        invoke()
                    boundary = {"assessment": (2, "assessment-return"), "packet": (4, "packet-return"),
                                "assessment-open": (0, "assessment-open"),
                                "assessment-return": (1, "assessment-return"),
                                "packet-open": (2, "packet-open"), "packet-return": (3, "packet-return")}
                    count, stage = boundary[wrong]
                    self.assertEqual(failure.exception.reason, "today-" + stage)
                    self.assertEqual(progress, count)
                else:
                    invoke()
                    self.assertEqual(progress, 4)
                    self.assertEqual(mark.call_args_list, [call(label) for label in local.STEPS[22:26]])
