"""Exercise the controls that distinguish a physical, visible action from a stale name."""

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


def load_window():
    check = types.SimpleNamespace(CheckFailure=CheckFailure, require=require)
    repository = types.SimpleNamespace(GLib=types.SimpleNamespace(Error=RuntimeError))
    with patch.dict(sys.modules, {"installed_desktop_package": check,
                                  "pyatspi": types.ModuleType("pyatspi"),
                                  "gi": types.ModuleType("gi"), "gi.repository": repository}):
        spec = importlib.util.spec_from_file_location(
            "installed_desktop_window", Path(__file__).with_name("installed_desktop_window.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


window = load_window()
ENABLED = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE", "FOCUSABLE"}
VIEW = (0, 0, 960, 700)


def control(name, role="unknown"):
    return {"role": role, "name": name, "labelled_by": name, "text": "", "rect": (25, 30, 200, 30), "states": set(ENABLED)}


class DesktopControls(unittest.TestCase):
    def test_only_exact_visible_browser_disclosures_are_fallbacks(self):
        for name in ("From your browser, 2 linked", "Local capture receipt",
                     "Original listing", "Evidence used in this version",
                     "From your browser, No browser listings linked to this goal."):
            item = control(name)
            with self.subTest(name=name):
                self.assertIs(window.unique_control([item], name, window.DISCLOSURES), item)
                self.assertFalse(window.controls([item], name, window.BUTTONS))
                item["states"].remove("FOCUSABLE")
                self.assertFalse(window.controls([item], name, window.DISCLOSURES))
                item["states"].add("FOCUSED")
                item["states"].remove("ENABLED")
                self.assertFalse(window.controls([item], name, window.DISCLOSURES))
        wrong = "From your browser, 3 linked"
        self.assertFalse(window.controls([control(wrong)], wrong, window.DISCLOSURES))

    def test_do_not_press_a_named_button_on_ambiguous_clipped_or_changed_focus(self):
        driver = object.__new__(window.Window)
        name = "Open listing assessment"
        button = control(name, "push button")
        button["states"].add("FOCUSED")
        rows = [button]
        driver.client = Mock(return_value=VIEW)
        driver.key = Mock()
        driver.snapshot = Mock(return_value=rows)

        def wait(predicate, reason, seconds=15):
            require(predicate(rows), reason)
            return rows

        driver.wait = wait
        rows.append(control(name, "push button"))
        with self.assertRaises(CheckFailure):
            driver.click(name)
        rows.pop()
        button["rect"] = (200, 685, 230, 32)
        with self.assertRaises(CheckFailure):
            driver.click(name)
        driver.key.assert_not_called()
        button["rect"] = (200, 600, 230, 32)
        driver.click(name)
        driver.key.assert_called_once_with("Return", "control-unavailable")

    def test_require_the_named_fact_in_view_and_checked_after_one_key(self):
        driver = object.__new__(window.Window)
        name = "Include a confirmed fact"
        item = control(name, "check box")
        item["states"].add("FOCUSED")
        root = dict(control("", "application"), id=0, parent=None, depth=0, states={"VISIBLE"})
        scroll = dict(control("", "scroll pane"), id=1, parent=0, depth=1, states=ENABLED | {"FOCUSED"})
        document = dict(control("", "document web"), id=2, parent=1, depth=2, states=ENABLED | {"FOCUSED"})
        item.update(id=3, parent=2, depth=3)
        rows = [root, scroll, document, item]
        driver.client = Mock(return_value=VIEW)
        driver.snapshot = Mock(return_value=rows)
        driver.key = Mock()

        def wait(predicate, reason, seconds=15):
            require(predicate(rows), reason)
            return rows

        driver.wait = wait
        reason = "capture-packet-fact"
        with self.assertRaisesRegex(CheckFailure, "capture-fact-include-replacement"):
            driver.toggle("Include a different fact", reason)
        driver.key.reset_mock()
        item["rect"] = (20, 690, 15, 16)
        with self.assertRaisesRegex(CheckFailure, "capture-fact-clipped"):
            driver.toggle(name, reason)
        driver.key.assert_not_called()
        item["rect"] = (20, 650, 15, 16)
        with self.assertRaisesRegex(CheckFailure, "capture-fact-readback"):
            driver.toggle(name, reason)
        driver.key.assert_called_once_with("space", "capture-fact-key")
        driver.key.reset_mock()
        driver.key.side_effect = lambda *_: item["states"].add("CHECKED")
        driver.toggle(name, reason)
        driver.key.assert_called_once_with("space", "capture-fact-key")
        with self.assertRaisesRegex(CheckFailure, "capture-fact-already-selected"):
            driver.toggle(name, reason)
        self.assertEqual(driver.key.call_count, 1)

    def test_active_window_must_belong_to_the_original_process_generation(self):
        driver = object.__new__(window.Window)
        driver.process = Mock(pid=99999)
        driver.process.poll.return_value = None
        driver.image = Path("/application/kareero")
        driver.generation = "original"
        with patch.object(window.Path, "stat", return_value=types.SimpleNamespace(st_uid=window.os.geteuid())), \
                patch.object(window, "process_start", return_value="later"):
            with self.assertRaisesRegex(CheckFailure, "^window-identity$"):
                driver.identity()

    def test_guard_runs_after_final_ownership_and_can_refuse_dispatch(self):
        for fault in ("none", "ownership", "deadline", "reader exit"):
            with self.subTest(fault=fault):
                driver = object.__new__(window.Window)
                events = []

                def active():
                    events.append("owned")
                    if fault == "ownership":
                        raise CheckFailure("window-identity")

                def before_dispatch():
                    events.append("guard")
                    if fault in ("deadline", "reader exit"):
                        raise CheckFailure(fault)

                driver.active = active
                with patch.object(window, "input_command", side_effect=lambda *args, **kwargs: events.append("key")):
                    if fault == "none":
                        driver.key("Tab", "reviewed-word-tab", before_dispatch=before_dispatch)
                        self.assertEqual(events, ["owned", "guard", "key"])
                    else:
                        with self.assertRaises(CheckFailure):
                            driver.key("Tab", "reviewed-word-tab", before_dispatch=before_dispatch)
                        self.assertEqual(events, ["owned"] if fault == "ownership" else ["owned", "guard"])

    def test_qualified_close_distinguishes_failure_without_issuing_another_key(self):
        for reason in ('window-close-timeout', 'window-close-exit', 'window-close-group',
                       'window-close-descendants', 'window-close-image', 'complete'):
            with self.subTest(reason=reason):
                driver = object.__new__(window.Window)
                driver.process = Mock(pid=4242)
                driver.process.wait.return_value = 5 if reason == 'window-close-exit' else 0
                if reason == 'window-close-timeout':
                    driver.process.wait.side_effect = window.subprocess.TimeoutExpired('synthetic', 18)
                driver.image = Mock()
                driver.image.read_bytes.side_effect = [b'original', b'changed' if reason == 'window-close-image' else b'original']
                driver.digest = window.sha(b'original')
                driver.active, driver.key = Mock(), Mock()
                driver.descendants, driver.closed = set(), False
                with patch.multiple(window, owned_descendants=Mock(return_value=set()),
                                    group_gone=Mock(return_value=reason != 'window-close-group'),
                                    descendants_gone=Mock(return_value=reason != 'window-close-descendants')), \
                        patch.object(window.time, 'monotonic', side_effect=[0, 9]):
                    if reason == 'complete':
                        driver.close(qualified=True)
                        self.assertTrue(driver.closed)
                    else:
                        with self.assertRaisesRegex(CheckFailure, '^' + reason + '$'):
                            driver.close(qualified=True)
                        self.assertFalse(driver.closed)
                driver.active.assert_called_once_with()
                self.assertEqual(driver.key.call_count, 1)
                driver.process.wait.assert_called_once_with(timeout=18)

    def test_qualified_close_refuses_changed_image_before_the_single_command(self):
        driver = object.__new__(window.Window)
        driver.process = Mock(pid=4242)
        driver.image = Mock()
        driver.image.read_bytes.return_value = b'changed'
        driver.digest = window.sha(b'original')
        driver.active, driver.key = Mock(), Mock()
        driver.closed = False
        with self.assertRaisesRegex(CheckFailure, '^window-close-image$'):
            driver.close(qualified=True)
        driver.active.assert_called_once_with()
        driver.key.assert_not_called()
        driver.process.wait.assert_not_called()

    def test_closed_desktop_requires_a_new_launch(self):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as work:
            app = Path(work) / "kareero"
            app.write_bytes(b"synthetic release")
            desktop = window.Desktop(app, window.sha(app.read_bytes()))
            process = Mock(pid=4242)
            desktop.past_processes.add((4242, "generation"))
            with patch.object(window.subprocess, "Popen", return_value=process), \
                    patch.object(window, "process_start", return_value="generation"), \
                    patch.object(window, "force_group") as retire:
                with self.assertRaisesRegex(CheckFailure, "^window-identity$"):
                    with desktop.launch():
                        self.fail("A previous process identity must not be reused")
                retire.assert_called_once_with(process)
