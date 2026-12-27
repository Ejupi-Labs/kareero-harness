from contextlib import contextmanager
from pathlib import Path
import stat
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from controlled_receiver import Counts
from installed_session import SessionFailure, _hidden_history, run_session
from installed_window import WindowFailure
from closed_storage import PROVIDER_DIR


_SAVED = "01234567-89ab-4cde-8fed-012345678901"
_SOURCE = "01234567-89ab-4cde-8fed-012345678902"


class SessionOrchestrationTests(unittest.TestCase):
    def setUp(self):
        self.events = []
        self.visits = []
        self.failure = None
        self.visible = (_SAVED, _SOURCE)
        self.launcher = Path("/fixture/install/bin/kareero")
        self.image = Path("/fixture/install/lib/kareero")
        self.root = Path("/fixture/profile")
        self.bindings = ("pinned",)
        self.digest = "a" * 64
        patchers = {
            "_network_stamp": lambda: ("loopback",),
            "_initial_profile": lambda path: self.events.append(("fresh", path)),
            "_launcher_identity": lambda *args: self.bindings,
            "_hidden_history": self.block_history,
            "_retire_failed": self.retire_failed,
            "ControlledReceiver": self.receiver,
            "FirstPoll": self.counter,
            "InstalledWindow": self.desktop,
            "KeyboardWindow": lambda desktop, before_confirm: SimpleNamespace(before_confirm=before_confirm),
            "read_cut": self.cut,
            "run_visit": self.visit,
            "subprocess.Popen": self.launch,
        }
        for name, binding in patchers.items():
            active = patch(f"installed_session.{name}", binding)
            active.start()
            self.addCleanup(active.stop)

    def receiver(self):
        self.events.append(("listen",))
        self.expected = None
        self.total = 0

        def begin(expected):
            self.assertIsNone(self.expected)
            self.expected = expected
            self.events.append(("begin", expected))

        def finish():
            self.assertIsNotNone(self.expected)
            expected, self.expected = self.expected, None
            self.events.append(("finish", expected))
            self.total += expected
            if self.failure == "duplicate" and expected:
                return Counts(2, 2, 2, 2, 0)
            return Counts(expected, expected, expected, expected, 0)

        def close():
            self.events.append(("receiver-close",))
            if self.failure == "late":
                return Counts(2, 2, 2, 2, 0)
            return Counts(self.total, self.total, self.total, self.total, 0)

        return SimpleNamespace(begin=begin, finish=finish, close=close, abort=lambda: self.events.append(("receiver-abort",)))

    def counter(self):
        self.events.append(("counter",))
        armed = False

        def arm():
            nonlocal armed
            self.assertFalse(armed)
            armed = True
            self.events.append(("arm",))

        def finish():
            self.events.append(("poll-finish",))
            return int(armed)

        return SimpleNamespace(writer=object(), attach=lambda process: self.events.append(("attach", process)),
                               before_confirm=arm, finish=finish, abort=lambda: self.events.append(("poll-abort",)))

    @contextmanager
    def block_history(self, root):
        self.events.append(("history-blocked", root))
        try:
            yield
        finally:
            self.events.append(("history-restored", root))

    def launch(self, argv, **kwargs):
        process = object()
        self.events.append(("launch", argv, kwargs, process))
        return process

    def desktop(self, process, image, digest):
        self.events.append(("window", process))
        self.assertEqual((image, digest), (self.image, self.digest))

        def close():
            self.events.append(("window-close",))
            if self.failure == "desktop":
                raise WindowFailure("retirement")

        return SimpleNamespace(ready=lambda: self.events.append(("ready",)), close=close)

    def retire_failed(self, process):
        self.events.append(("retire-failed", process))
        return True

    def visit(self, window, phase, origin, previous):
        self.events.append(("visit", phase, origin, previous))
        self.visits.append(phase)
        if phase == "preview" and self.failure == "early":
            window.before_confirm()
        if phase == "kept" and self.failure != "missing":
            window.before_confirm()
            if self.failure == "repeated":
                window.before_confirm()
        return self.visible if phase == "kept" else None

    def cut(self, root, phase, origin, previous):
        self.assertEqual(root, self.root)
        self.events.append(("cut", phase, origin, previous))
        if self.failure == "cut":
            raise ValueError("arbitrary withheld text")
        return SimpleNamespace(phase=phase, origin=origin, saved_operation=_SAVED, source_operation=_SOURCE)

    def run_session(self, origin="opportunities"):
        return run_session(self.launcher, self.image, self.digest, self.root, origin)

    def test_exact_cold_order_and_confirm_boundary(self):
        self.assertEqual(self.run_session("agent"),
                         dict(windows=4, charges=1, polls=1, arrivals=1, effects=2, references=1))
        self.assertEqual(self.visits, ["preview", "kept", "forgotten", "acknowledged"])
        tags = [event[0] for event in self.events]
        self.assertEqual([event[1] for event in self.events if event[0] == "begin"], [0, 0, 1, 0, 0])
        self.assertEqual([event[1] for event in self.events if event[0] == "finish"], [0, 0, 1, 0, 0])
        for index, event in enumerate(self.events):
            if event[0] == "launch":
                self.assertEqual(event[1], [self.launcher])
                self.assertTrue(event[2]["start_new_session"])
                self.assertIn("stderr", event[2])
                self.assertEqual(self.events[index + 1], ("attach", event[3]))
        self.assertEqual(tags.count("arm"), 1)
        self.assertLess(tags.index("history-blocked"), self.events.index(("visit", "acknowledged", "agent",
                                                                         self.events[tags.index("visit", tags.index("history-blocked"))][3])))
        self.assertLess(tags.index("history-restored"), len(tags) - 2)
        cuts = [event for event in self.events if event[0] == "cut"]
        self.assertIsNone(cuts[0][-1])
        self.assertEqual([event[-1].phase for event in cuts[1:]], self.visits[:-1])
        self.assertEqual(tags[-1], "receiver-close")

    def test_refuses_missing_early_repeated_duplicate_and_late_activity(self):
        for failure, phase in (("missing", "kept"), ("early", "preview"), ("repeated", "kept"),
                               ("duplicate", "kept"), ("late", "finalize")):
            with self.subTest(failure=failure):
                self.events.clear()
                self.failure = failure
                with self.assertRaises(SessionFailure) as caught:
                    self.run_session()
                self.assertEqual(caught.exception.phase, phase)
                self.assertIn(caught.exception.reason, ("confirmation", "receiver"))
                self.assertNotEqual(caught.exception.reason, "arbitrary withheld text")

    def test_refuses_wrong_or_missing_visible_receipts_at_the_kept_cut(self):
        for visible in ((_SOURCE, _SAVED), (_SAVED, "01234567-89ab-4cde-8fed-012345678903"),
                        (_SAVED,), None):
            with self.subTest(visible=visible):
                self.events.clear()
                self.visits.clear()
                self.visible = visible
                with self.assertRaises(SessionFailure) as caught:
                    self.run_session()
                self.assertEqual((caught.exception.phase, caught.exception.reason), ("kept", "references"))
                self.assertEqual(self.visits, ["preview", "kept"])
                self.assertNotIn(_SAVED, str(caught.exception))

    def test_refuses_unretired_window_without_cold_cut_and_cleans_observers(self):
        self.failure = "desktop"
        with self.assertRaises(SessionFailure) as caught:
            self.run_session()
        self.assertEqual((caught.exception.phase, caught.exception.reason), ("preview", "retirement"))
        tags = [event[0] for event in self.events]
        self.assertNotIn("cut", tags)
        self.assertLess(tags.index("retire-failed"), tags.index("poll-abort"))
        self.assertLess(tags.index("poll-abort"), tags.index("receiver-abort"))

    def test_command_reason_survives_successful_cleanup_and_does_not_hide_cleanup_failure(self):
        from journey_protocol import CommandFailure, checked_task

        def refused_visit(*_):
            def unavailable():
                raise CommandFailure("active-after-tab", "timeout")

            checked_task("goal-old-start", unavailable)

        with patch("installed_session.run_visit", refused_visit):
            for retired, expected in ((True, "goal-old-start-cmd-active-after-tab-timeout"),
                                      (False, "retirement")):
                with self.subTest(retired=retired), patch("installed_session._retire_failed", return_value=retired):
                    with self.assertRaises(SessionFailure) as caught:
                        self.run_session()
                    self.assertEqual((caught.exception.phase, caught.exception.reason), ("preview", expected))
        self.assertNotIn("cut", [event[0] for event in self.events])

    def test_cold_observer_failure_has_only_closed_phase_and_reason(self):
        self.failure = "cut"
        with self.assertRaises(SessionFailure) as caught:
            self.run_session()
        self.assertEqual((caught.exception.phase, caught.exception.reason), ("preview", "cold-cut"))
        self.assertNotIn("arbitrary", str(caught.exception))
        self.assertEqual(self.visits, ["preview"])


class ProtectedHistoryTests(unittest.TestCase):
    def test_holds_same_directory_and_restores_exact_mode_on_failure(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            history = root / PROVIDER_DIR
            history.mkdir(mode=0o700)
            original = history.stat()
            with self.assertRaisesRegex(RuntimeError, "^body$"):
                with _hidden_history(root):
                    self.assertEqual(stat.S_IMODE(history.stat().st_mode), 0)
                    self.assertEqual(history.stat().st_ino, original.st_ino)
                    raise RuntimeError("body")
            restored = history.stat()
            self.assertEqual((restored.st_dev, restored.st_ino), (original.st_dev, original.st_ino))
            self.assertEqual(stat.S_IMODE(restored.st_mode), 0o700)


if __name__ == "__main__":
    unittest.main()
