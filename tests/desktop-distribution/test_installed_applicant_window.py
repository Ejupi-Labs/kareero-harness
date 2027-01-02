"""Synthetic controls for the installed writing form before the first Save."""

import importlib.util
import os
import select
import signal
import subprocess
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import time
from threading import Thread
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


def direction_field(*, value=DIRECTION, identity="direction-field", focused=False):
    return control("", "entry", labels=(("Direction",),), value=value, identity=identity, focused=focused)


def italian(**changes):
    return control("Italian", "check box", **({"labels": (("Italian",),)} | changes))


def form():
    return [[control("Add a writing preference")],
            [direction_field(value="", focused=True)],
            [direction_field(focused=True)],
            [direction_field(), italian()],
            [direction_field(), italian(checked=True)],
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
            window = self.window([*prefix, [direction_field(), *languages]])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian-binding$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return")])

    def test_exact_native_name_can_bind_a_checkbox_without_a_label_relation(self):
        frames = form()
        frames[3:5] = [[direction_field(), italian(labels=())],
                       [direction_field(), italian(labels=(), checked=True)]]
        window = self.window(frames)
        self.exercise(window)
        self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])

    def test_no_second_tab_for_the_same_owner_or_for_missing_focus(self):
        frames = form()
        choice = italian(focused=False)
        waiting = [direction_field(focused=True), choice]
        no_focus = [direction_field(), choice]
        for observed in ([waiting], [waiting, no_focus, waiting], [no_focus]):
            with self.subTest(observed=len(observed)):
                window = self.window([*frames[:3], *observed])
                with self.assertRaisesRegex(CheckFailure, "^writing-italian-focus$"):
                    self.exercise(window)
                self.assertEqual(window.key.call_args_list,
                                 [call("Return"), *([call("Tab")] if observed[0] is waiting else [])])

    def test_tab_waits_for_each_distinct_owner_even_when_intermediate_names_agree(self):
        frames = form()
        choice = italian(focused=False)
        waiting = [direction_field(focused=True), choice]
        no_focus = [direction_field(), choice]
        early = [direction_field(), choice, control("Examples", identity="first-examples")]
        later = [direction_field(), choice, control("Examples", identity="second-examples")]
        samples = [*frames[:3], waiting, waiting, no_focus, early, early, later, later, *frames[3:]]
        window = self.window(samples)
        actual = []
        seen = iter(enumerate(samples))

        def capture():
            index, rows = next(seen)
            actual.append(("read", index))
            return rows, CLIENT

        window._writing_snapshot.side_effect = capture
        window.key.side_effect = lambda key: actual.append(("key", key))
        self.exercise(window)
        self.assertEqual([actual[index - 1][1] for index, event in enumerate(actual) if event == ("key", "Tab")],
                         [3, 6, 8])
        self.assertEqual(window.key.call_args_list,
                         [call("Return"), call("Tab"), call("Tab"), call("Tab"), call("space"), call("Return")])

    def test_clipped_italian_focus_observes_without_tab_and_cannot_be_substituted(self):
        frames = form()
        clipped = [direction_field(), italian(rect=(40, 680, 160, 40))]
        window = self.window([*frames[:3], clipped, *frames[3:]])
        self.exercise(window)
        self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])
        for late, reason in ((clipped, "visibility"),
                             ([direction_field(focused=True), italian(focused=False)], "focus"),
                             ([direction_field(), italian(identity="new-checkbox")], "binding")):
            window = self.window([*frames[:3], clipped, late])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian-" + reason + "$"):
                self.exercise(window)
            window.key.assert_called_once_with("Return")

    def test_original_typed_direction_cannot_be_changed_during_language_choice(self):
        frames = form()
        for changed in (direction_field(value=DIRECTION + " "),
                        direction_field(identity="replacement-direction")):
            window = self.window([*frames[:3], [changed, italian()]])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian-binding$"):
                self.exercise(window)
            window.key.assert_called_once_with("Return")
        window = self.window([*frames[:3], [direction_field(), italian(checked=True)]])
        with self.assertRaisesRegex(CheckFailure, "^review-association$"):
            self.exercise(window)
        window.key.assert_called_once_with("Return")

    def test_language_change_requires_same_focus_and_never_repeats_space(self):
        prefix = form()[:4]
        for result in ([direction_field(), italian()], [direction_field(), control("Swiss French", "check box", checked=True)],
                       [direction_field(), italian(checked=True, focused=False)],
                       [direction_field(), italian(checked=True, identity="replacement")],
                       [direction_field(value="Changed after Space"), italian(checked=True)]):
            window = self.window([*prefix, result])
            with self.assertRaisesRegex(CheckFailure, "^writing-italian-readback$"):
                self.exercise(window)
            self.assertEqual(window.key.call_args_list, [call("Return"), call("space")])

    def test_delayed_checked_readback_has_no_second_space_and_no_save(self):
        frames = form()
        window = self.window([*frames[:4], *([frames[3]] * 3), *frames[4:]])
        self.exercise(window)
        self.assertEqual(window.key.call_args_list, [call("Return"), call("space"), call("Return")])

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


class ApplicantRetirementTests(unittest.TestCase):
    def close_controls(self, fault=None):
        trace = Mock()
        process = Mock(pid=101)
        process.wait = trace.wait
        process.wait.return_value = 23 if fault == "exit" else 0
        if fault == "timeout":
            process.wait.side_effect = subprocess.TimeoutExpired("synthetic private command", 18)
        image = Mock()
        image.read_bytes = trace.image
        trace.image.return_value = b"changed" if fault == "image" else b"original"
        window = driver.Window(process, "17", image, driver.sha(b"original"))
        window.closed = fault == "already-closed"
        window.active = trace.active
        trace.owned.return_value = {(101, "17"), (102, "19")}
        trace.group.return_value = fault != "group"
        trace.descendants.return_value = fault != "descendants"
        trace.clock.side_effect = (12, 19.9, 20)
        return window, trace

    def close(self, window, trace):
        with patch.multiple(driver, input_command=trace.input, owned_descendants=trace.owned,
                            group_gone=trace.group, descendants_gone=trace.descendants), \
                patch.object(driver.time, "monotonic", trace.clock), patch.object(driver.time, "sleep", trace.sleep):
            window.close()

    def test_clean_close_preserves_original_ownership_key_exit_deadline_and_retirement_order(self):
        window, trace = self.close_controls()
        self.close(window, trace)
        self.assertTrue(window.closed)
        self.assertEqual(trace.mock_calls, [
            call.owned(101), call.active(), call.input("xdotool", "key", "--clearmodifiers", "Alt+F4"),
            call.wait(timeout=18), call.clock(), call.group(101), call.descendants({(101, "17"), (102, "19")}),
            call.group(101), call.descendants({(101, "17"), (102, "19")}), call.image(),
        ])

    def test_each_failed_close_has_a_fixed_reason_and_never_tries_another_key(self):
        for fault in ("already-closed", "timeout", "exit", "group", "descendants", "image"):
            with self.subTest(fault=fault):
                window, trace = self.close_controls(fault)
                with self.assertRaises(CheckFailure) as failure:
                    self.close(window, trace)
                self.assertEqual(failure.exception.reason, "window-close-" + fault)
                self.assertEqual(failure.exception.exit_status, 23 if fault == "exit" else None)
                self.assertIs(window.closed, fault == "already-closed")
                if fault == "already-closed":
                    self.assertEqual(trace.mock_calls, [])
                    continue
                trace.input.assert_called_once_with("xdotool", "key", "--clearmodifiers", "Alt+F4")
                trace.wait.assert_called_once_with(timeout=18)
                if fault in ("timeout", "exit"):
                    trace.group.assert_not_called()
                    trace.image.assert_not_called()
                elif fault in ("group", "descendants"):
                    self.assertEqual(trace.clock.call_count, 3)
                    trace.sleep.assert_called_once_with(0.1)
                    trace.image.assert_not_called()

    def test_a_close_with_an_error_says_which_status_or_that_it_could_not_be_read(self):
        for answer, raised, expected in ((-11, None, -11), (None, None, "unreadable"),
                                         (None, OSError("synthetic"), "unreadable")):
            with self.subTest(expected=expected, raised=type(raised).__name__):
                window, trace = self.close_controls()
                trace.wait.return_value, trace.wait.side_effect = answer, raised
                with self.assertRaises(CheckFailure) as failure:
                    self.close(window, trace)
                self.assertEqual((failure.exception.reason, failure.exception.exit_status),
                                 ("window-close-exit", expected))
                self.assertFalse(window.closed)

    def test_qualified_close_sweeps_before_testing_a_group_still_held_by_a_zombie(self):
        window, trace = self.close_controls()
        window.retirement = trace.retirement
        trace.retirement.sweep.side_effect = (False, True, True)
        trace.group.side_effect = (False, True, True)
        trace.clock.side_effect = (12, 19)
        self.close(window, trace)
        self.assertTrue(window.closed)
        self.assertEqual(trace.mock_calls, [
            call.retirement.observe(), call.active(), call.input("xdotool", "key", "--clearmodifiers", "Alt+F4"),
            call.wait(timeout=18), call.clock(), call.retirement.sweep(20), call.group(101), call.clock(),
            call.sleep(.1), call.retirement.sweep(20), call.group(101), call.group(101),
            call.retirement.sweep(20), call.image(),
        ])

    def test_qualified_close_cannot_recover_when_an_observed_actor_survives_the_deadline(self):
        for group_gone, descendants_gone, reason in (
            (False, True, "window-close-group"),
            (False, False, "window-close-group"),
            (True, False, "window-close-expiry"),
        ):
            with self.subTest(group_gone=group_gone, descendants_gone=descendants_gone):
                window, trace = self.close_controls()
                window.retirement = trace.retirement
                trace.retirement.sweep.side_effect = (descendants_gone, True)
                trace.group.side_effect = (group_gone, True)
                trace.clock.side_effect = (12, 20)
                with self.assertRaises(CheckFailure) as failure:
                    self.close(window, trace)
                self.assertEqual(failure.exception.reason, reason)
                trace.retirement.sweep.assert_called_once_with(20)
                trace.group.assert_called_once_with(101)
                trace.sleep.assert_not_called()
                trace.image.assert_not_called()
                self.assertFalse(window.closed)

    def test_retirement_distinguishes_an_original_descendant_from_a_reused_process_id(self):
        for generation, gone in (("19", False), ("20", True)):
            with self.subTest(generation=generation), patch.object(driver, "process_start", return_value=generation):
                self.assertIs(driver.descendants_gone({(102, "19")}), gone)
        with patch.object(driver, "process_start", side_effect=FileNotFoundError):
            self.assertTrue(driver.descendants_gone({(102, "19")}))

    def test_returning_from_a_visit_without_closing_fails_and_keeps_emergency_retirement(self):
        launcher = Mock()
        image = launcher.resolve.return_value
        image.read_bytes.return_value = b"original"
        desktop = driver.Desktop(launcher, driver.sha(b"original"))
        process = Mock(pid=101)
        retire = Mock(return_value=True)
        leader = driver.ProcessRecord(101, "17", os.geteuid(), os.getpid(), 101, 101, "S")
        with patch.multiple(driver, process_start=Mock(return_value="17"), process_record=Mock(return_value=leader),
                            force_group=retire, arm_child_subreaper=Mock(), retirement_exclusions=Mock(return_value={}),
                            WindowRetirement=Mock()), \
                patch.object(driver.subprocess, "Popen", return_value=process) as launch, \
                patch.object(driver.Window, "ready"), self.assertRaises(CheckFailure) as failure:
            with desktop.launch() as window:
                self.assertFalse(window.closed)
        self.assertEqual(failure.exception.reason, "window-close-unclosed")
        launch.assert_called_once()
        retire.assert_called_once_with(process)



class AdoptedWindowChildTests(unittest.TestCase):
    def scope(self):
        uid = os.geteuid()
        own_pid = os.getpid()
        return driver.WindowRetirement(driver.ProcessRecord(101, "17", uid, own_pid, 101, 101, "S"), {})

    def test_missing_children_is_empty_only_when_the_named_thread_has_vanished(self):
        with TemporaryDirectory() as temporary:
            proc = Path(temporary)
            task = proc / "200" / "task"
            sibling = task / "200"
            thread = task / "201"
            sibling.mkdir(parents=True)
            thread.mkdir()
            (sibling / "children").write_bytes(b"301 ")
            with patch.object(driver, "Path", return_value=proc):
                with self.assertRaises((ValueError, FileNotFoundError)):
                    driver.retirement_children(200)
                original_open = Path.open

                def open_after_thread_exit(path, *args, **kwargs):
                    if path == thread / "children":
                        thread.rmdir()
                    return original_open(path, *args, **kwargs)

                with patch.object(Path, "open", open_after_thread_exit):
                    self.assertEqual(driver.retirement_children(200), {301})

    def test_missing_task_directory_does_not_hide_a_live_process_or_our_own_scan(self):
        with TemporaryDirectory() as temporary:
            proc = Path(temporary)
            (proc / "200").mkdir()
            with patch.object(driver, "Path", return_value=proc), patch.object(driver.os, "getpid", return_value=201):
                for pid in (200, 201):
                    with self.subTest(pid=pid), self.assertRaises((ValueError, FileNotFoundError)):
                        driver.retirement_children(pid)
                self.assertEqual(driver.retirement_children(202), set())

    def test_only_reachable_processes_require_uid_and_parent_generation(self):
        scope = self.scope()
        leader = scope.leader
        child = driver.ProcessRecord(102, "19", leader.uid, 101, 102, 102, "S")
        other = driver.ProcessRecord(103, "21", None, 1, 103, 103, "S")
        for fault in (None, "uid", "generation"):
            verified = child._replace(uid=leader.uid + 1) if fault == "uid" else child
            root_reads = iter([leader, leader._replace(generation="50") if fault == "generation" else leader, leader])

            def read(pid):
                if pid == 101:
                    return next(root_reads)
                self.assertEqual(pid, 102)
                return verified

            with patch.object(driver, "ancestry_snapshot", return_value={101: leader, 102: child, 103: other}), \
                    patch.object(driver, "process_record", side_effect=read), \
                    patch.object(driver, "retirement_children", side_effect=AssertionError):
                if fault:
                    with self.assertRaisesRegex(CheckFailure, "^window-close-preclose$"):
                        scope.observe()
                else:
                    scope.observe()
                    self.assertEqual(scope.tracked, {102: "19"})

    def test_only_exact_exited_adopted_originals_are_reaped(self):
        own_pid = os.getpid()
        uid = os.geteuid()
        original = driver.ProcessRecord(102, "19", uid, own_pid, 101, 101, "Z")
        escaped = driver.ProcessRecord(103, "21", uid, own_pid, 103, 103, "Z")
        excluded = driver.ProcessRecord(104, "22", uid, own_pid, 104, 104, "Z")
        boundary = self.scope()
        boundary.tracked[103] = "21"
        boundary.exclusions[104] = "22"
        records = {row.pid: row for row in (original, escaped, excluded)}

        def wait(pid, flags):
            del records[pid]
            return pid, 0

        with patch.multiple(driver, retirement_children=Mock(return_value={102, 103, 104}),
                            process_record=Mock(side_effect=records.get)), \
                patch.object(driver.os, 'waitpid', side_effect=wait) as reap, \
                patch.object(driver.time, 'monotonic', return_value=1):
            self.assertTrue(boundary.sweep(8))
        self.assertEqual(reap.call_args_list, [call(102, os.WNOHANG), call(103, os.WNOHANG)])
        self.assertEqual(set(records), {104})

    def test_changed_owners_generations_and_unexplained_adoptions_are_refused(self):
        own_pid = os.getpid()
        uid = os.geteuid()
        for row, tracked, reason in (
            (driver.ProcessRecord(102, "19", uid + 1, own_pid, 101, 101, "Z"), {}, "window-close-adopted-owner"),
            (driver.ProcessRecord(102, "20", uid, own_pid, 101, 101, "Z"), {102: "19"}, "window-close-adoption"),
            (driver.ProcessRecord(102, "19", uid, own_pid + 1, 101, 101, "Z"), {}, "window-close-adopted-unknown"),
            (driver.ProcessRecord(102, "19", uid, own_pid, 102, 102, "Z"), {}, "window-close-adopted-unknown"),
        ):
            with self.subTest(row=row, tracked=tracked):
                boundary = self.scope()
                boundary.tracked.update(tracked)
                with patch.multiple(driver, retirement_children=Mock(return_value={102}),
                                    process_record=Mock(side_effect={102: row}.get)), \
                        patch.object(driver.os, 'waitpid') as reap:
                    with self.assertRaisesRegex(CheckFailure, f'^{reason}$'):
                        boundary.sweep(8)
                    reap.assert_not_called()

    def test_live_escaped_and_expired_adopted_children_are_not_reaped(self):
        own_pid = os.getpid()
        uid = os.geteuid()
        for state, now in (("S", 0), ("Z", 8)):
            boundary = self.scope()
            boundary.tracked[102] = "19"
            child = driver.ProcessRecord(102, "19", uid, own_pid, 102, 102, state)
            with patch.multiple(driver, retirement_children=Mock(return_value={102}),
                                process_record=Mock(side_effect={102: child}.get)), \
                    patch.object(driver.time, 'monotonic', return_value=now), \
                    patch.object(driver.os, 'waitpid') as reap:
                self.assertFalse(boundary.sweep(8))
                reap.assert_not_called()

    def test_wait_and_inspection_failures_are_closed(self):
        record = driver.ProcessRecord(102, "19", os.geteuid(), os.getpid(), 101, 101, "Z")
        for inspect, wait in ((PermissionError(), None), (None, PermissionError()), (None, ChildProcessError())):
            boundary = self.scope()

            def read(pid):
                if pid != 102:
                    return None
                if inspect is not None:
                    raise inspect
                return record

            with patch.multiple(driver, retirement_children=Mock(return_value={102}),
                                process_record=Mock(side_effect=read)), \
                    patch.object(driver.os, 'waitpid', return_value=(0, 0), side_effect=wait) as reap, \
                    patch.object(driver.time, 'monotonic', return_value=1):
                reason = 'window-close-adoption' if inspect else 'window-close-wait-failed'
                with self.assertRaisesRegex(CheckFailure, f'^{reason}$'):
                    boundary.sweep(8)
                if inspect:
                    reap.assert_not_called()
                else:
                    reap.assert_called_once_with(102, os.WNOHANG)

    def test_exact_zero_wait_defers_only_the_same_adopted_zombie(self):
        row = driver.ProcessRecord(102, "19", os.geteuid(), os.getpid(), 101, 101, "Z")
        for fault in (None, 'missing', 'changed', 'moved', 'live', 'unlisted', 'expiry'):
            with self.subTest(fault=fault):
                scope = self.scope()
                records = {102: row}
                adopted = {102}
                now = [1]
                calls = []

                def wait(pid, flags):
                    calls.append((pid, flags))
                    if len(calls) == 1 or fault == 'expiry':
                        return 0, 0
                    del records[pid]
                    return pid, 21 << 8

                with patch.multiple(driver, retirement_children=Mock(return_value=adopted),
                                    process_record=Mock(side_effect=records.get)), \
                        patch.object(driver.os, 'waitpid', side_effect=wait), \
                        patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]):
                    self.assertFalse(scope.sweep(8))
                    self.assertEqual(calls, [(102, os.WNOHANG)])
                    if fault == 'missing':
                        del records[102]
                    elif fault == 'changed':
                        records[102] = row._replace(generation="20")
                    elif fault == 'moved':
                        records[102] = row._replace(group=103)
                    elif fault == 'live':
                        records[102] = row._replace(state="S")
                    elif fault == 'unlisted':
                        adopted.clear()
                    elif fault == 'expiry':
                        self.assertFalse(scope.sweep(8))
                        now[0] = 8
                    if fault in ('missing', 'changed', 'moved', 'live', 'unlisted'):
                        with self.assertRaisesRegex(CheckFailure, '^window-close-wait-pending$'):
                            scope.sweep(8)
                    elif fault == 'expiry':
                        with self.assertRaisesRegex(CheckFailure, '^window-close-expiry$'):
                            scope.sweep(8)
                    else:
                        self.assertTrue(scope.sweep(8))
                    self.assertEqual(len(calls), 2 if fault in (None, 'expiry') else 1)

    def test_collection_refuses_a_changed_identity_before_calling_wait(self):
        row = driver.ProcessRecord(102, "19", os.geteuid(), os.getpid(), 101, 101, "Z")
        for replacement in (None, row._replace(session=103), row._replace(uid=row.uid + 1)):
            with self.subTest(replacement=replacement):
                with patch.multiple(driver, retirement_children=Mock(return_value={102}),
                                    process_record=Mock(side_effect=(None, row, replacement))), \
                        patch.object(driver.os, 'waitpid') as reap, \
                        patch.object(driver.time, 'monotonic', return_value=1):
                    with self.assertRaisesRegex(CheckFailure, '^window-close-wait-identity$'):
                        self.scope().sweep(8)
                    reap.assert_not_called()

    def test_nonblocking_collection_requires_exact_status_absence_and_live_clock(self):
        row = driver.ProcessRecord(102, "19", os.geteuid(), os.getpid(), 101, 101, "Z")
        for result, current, late, reason in (
            ((0, 1), row, False, 'window-close-wait-status'),
            ((103, 0), row, False, 'window-close-wait-status'),
            ((102, 0x7f), row, False, 'window-close-wait-status'),
            ((102, 0), row, False, 'window-close-wait-present'),
            ((0, 0), None, False, 'window-close-wait-pending'),
            ((102, 0), None, True, 'window-close-expiry'),
        ):
            with self.subTest(reason=reason):
                scope = self.scope()
                records = {102: row}
                now = [1]

                def wait(pid, flags):
                    records[pid] = current
                    if late:
                        now[0] = 8
                    return result

                with patch.multiple(driver, retirement_children=Mock(return_value={102}),
                                    process_record=Mock(side_effect=records.get)), \
                        patch.object(driver.os, 'waitpid', side_effect=wait) as reap, \
                        patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]):
                    with self.assertRaisesRegex(CheckFailure, f'^{reason}$'):
                        scope.sweep(8)
                    reap.assert_called_once_with(102, os.WNOHANG)

    @unittest.skipUnless(sys.platform == "linux", "the installed owner uses Linux adoption")
    def test_real_private_supervisor_reaps_the_adopted_child_without_waiting_on_its_other_helper(self):
        result_read, result_write = os.pipe()
        supervisor = os.fork()
        if supervisor == 0:
            try:
                os.close(result_read)
                driver.arm_child_subreaper()
                helper = os.fork()
                if helper == 0:
                    os._exit(37)
                keep = driver.retirement_exclusions()
                child_read, child_write = os.pipe()
                release_read, release_write = os.pipe()
                app = os.fork()
                if app == 0:
                    os.close(child_read)
                    os.close(release_write)
                    os.setsid()
                    def fork_from_worker():
                        adopted = os.fork()
                        if adopted == 0:
                            os._exit(21)
                        os.write(child_write, str(adopted).encode() + b"\n")

                    worker = Thread(target=fork_from_worker)
                    worker.start()
                    worker.join()
                    os.close(child_write)
                    os.read(release_read, 1)
                    os._exit(0)
                os.close(child_write)
                os.close(release_read)
                with os.fdopen(child_read, 'rb') as announced:
                    adopted = int(announced.readline(32))
                scope = driver.WindowRetirement(driver.process_record(app), keep)
                scope.observe()
                assert scope.tracked.get(adopted) == driver.process_record(adopted).generation
                os.close(release_write)
                assert os.waitpid(app, 0) == (app, 0)
                deadline = time.monotonic() + 2
                waitpid = os.waitpid
                collected = []

                def exact_wait(pid, flags):
                    assert (pid, flags) == (adopted, os.WNOHANG)
                    result = waitpid(pid, flags)
                    if result[0]:
                        collected.append(result)
                    return result

                with patch.object(driver.os, 'waitpid', side_effect=exact_wait):
                    while not scope.sweep(deadline):
                        assert time.monotonic() < deadline
                        time.sleep(.01)
                assert collected == [(adopted, 21 << 8)]
                assert driver.group_gone(app) and driver.process_record(adopted) is None
                assert os.waitpid(helper, 0) == (helper, 37 << 8)
                os.write(result_write, b"verified")
                os._exit(0)
            except BaseException:
                os._exit(1)
        os.close(result_write)
        try:
            self.assertTrue(select.select([result_read], [], [], 5)[0])
            self.assertEqual(os.read(result_read, 32), b"verified")
            self.assertEqual(os.waitpid(supervisor, 0), (supervisor, 0))
            supervisor = None
        finally:
            os.close(result_read)
            if supervisor is not None:
                try:
                    os.kill(supervisor, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                os.waitpid(supervisor, 0)


class ConfirmationPressTests(unittest.TestCase):
    def test_the_press_time_is_kept_when_the_confirmed_sentence_never_arrives(self):
        window = driver.Window(Mock(), "1", Path("/synthetic"), "a" * 64)
        order = []
        window.focus = Mock()
        window.key = Mock(side_effect=lambda _key: order.append(("key", window.confirm_pressed)))
        window.texts = Mock(side_effect=CheckFailure("enrollment-unavailable"))
        self.assertIsNone(window.confirm_pressed)
        with self.assertRaises(CheckFailure):
            window.confirm_applicant()
        self.assertEqual(order, [("key", window.confirm_pressed)])
        self.assertIs(type(window.confirm_pressed), float)

    def test_the_wait_keeps_when_each_sentence_was_first_seen_and_reads_the_owned_window(self):
        def page(text):
            return [{"name": text, "text": "", "role": "paragraph", "states": {"VISIBLE", "SHOWING"},
                     "rect": (15, 20, 400, 30)}]

        confirmed = "Applicant confirmed for this workspace. You can now set writing preferences in Settings."
        waiting = page("Confirming this applicant\u2026")
        window = driver.Window(Mock(pid=4242), "1", Path("/synthetic"), "a" * 64)
        window.focus = window.key = window.identity = Mock()
        window.client = Mock(return_value=CLIENT)
        with patch.object(driver, "accessibility", side_effect=[waiting, waiting, page(confirmed), page(confirmed)]) as read, \
                patch.object(driver.time, "time", side_effect=[100.0, 101.0, 102.0, 103.0]), \
                patch.object(driver.time, "sleep"):
            window.confirm_applicant()
            self.assertEqual(window.sentences_seen, {"still-confirming": 101.0, "confirmed-writing-ready": 103.0})
            self.assertEqual(window.confirmation_shown(), ("confirmed-writing-ready", True))
        self.assertEqual(read.call_args, call(4242))

    def test_a_page_with_only_one_of_the_awaited_sentences_does_not_pass(self):
        for shown in ("Applicant confirmed for this workspace. Writing preferences are unavailable.",
                      "You can now set writing preferences in Settings."):
            page = [{"name": shown, "text": "", "role": "paragraph", "states": {"VISIBLE", "SHOWING"},
                     "rect": (15, 20, 400, 30)}]
            window = driver.Window(Mock(pid=4242), "1", Path("/synthetic"), "a" * 64)
            window.focus = window.key = window.identity = Mock()
            window.client = Mock(return_value=CLIENT)
            with self.subTest(shown=shown):
                # One look inside the wait, then its time is over.
                with patch.object(driver, "accessibility", return_value=page), \
                        patch.object(driver.time, "monotonic", side_effect=[0.0, 1.0, 60.0]), \
                        patch.object(driver.time, "sleep"), self.assertRaises(CheckFailure) as failure:
                    window.confirm_applicant()
                self.assertEqual(failure.exception.reason, "enrollment-unavailable")


if __name__ == "__main__":
    unittest.main()
