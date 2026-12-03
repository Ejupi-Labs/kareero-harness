"""Verify that Quit receives the identity of the window observed after launch."""

import unittest
from subprocess import CompletedProcess
from unittest.mock import patch

import macos_installed as installed


class InstalledWindowTests(unittest.TestCase):
    def setUp(self):
        self.current = (101, 12345)
        self.quit_requests = []
        self.terminated = []

        def command(*args, **kwargs):
            if args[:2] == ("probe", "quit"):
                self.quit_requests.append(args[3:])
                if args[3:] != tuple(map(str, self.current)):
                    raise RuntimeError("Observed window process was replaced")
                self.terminated.append(self.current)
            return CompletedProcess(args, 1 if args[0] == "ps" else 0)

        self.enterContext(patch.object(installed, "cmd", side_effect=command))
        self.wait = self.enterContext(patch.object(installed, "wait_for", return_value=b"101 12345"))

    def test_quits_the_original_window_process(self):
        result = installed.open_and_close("probe", "Kareero.app")
        self.assertTrue(result["normalQuitAndOriginalProcessAbsent"])
        self.assertEqual(self.terminated, [(101, 12345)])

    def test_does_not_quit_a_different_process_or_reused_pid(self):
        for replacement in [(202, 98765), (101, 98765)]:
            with self.subTest(replacement=replacement):
                self.current = replacement
                self.quit_requests.clear()
                with self.assertRaisesRegex(RuntimeError, "was replaced"):
                    installed.open_and_close("probe", "Kareero.app")
                self.assertEqual(self.quit_requests, [("101", "12345")])
                self.assertEqual(self.terminated, [])

    def test_incomplete_or_invalid_observation_never_reaches_quit(self):
        for observation in [b"101", b"101 0", b"101 x", b"101 12345 6789"]:
            with self.subTest(observation=observation):
                self.wait.return_value = observation
                with self.assertRaisesRegex(RuntimeError, "Invalid window process identity"):
                    installed.open_and_close("probe", "Kareero.app")
                self.assertEqual(self.quit_requests, [])
