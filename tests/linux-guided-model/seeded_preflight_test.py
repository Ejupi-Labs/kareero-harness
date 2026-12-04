"""Controls for saved-goal entry and the synthetic desktop transport."""

from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import evidence as ev
from observation_test import LISTING, request
import run
import seeded_preflight as preflight


class SeededPreflightTest(unittest.TestCase):
    def test_seeded_entry_opens_the_saved_goal_then_its_agent(self):
        window, phase = Mock(), Mock()
        calls = Mock()
        calls.attach_mock(window, "window")
        calls.attach_mock(phase, "phase")
        preflight.open_saved_goal(window, "heading", phase)
        self.assertEqual([(call[0], call[1]) for call in calls.mock_calls], [
            ("phase", ("SAVED_GOAL_VISIBLE",)), ("window.see", (ev.GOAL, ("heading",))),
            ("phase", ("SAVED_GOAL_OPEN",)), ("window.click", ("Open goal",)),
            ("phase", ("GOAL_DETAIL_VISIBLE",)), ("window.see", (ev.GOAL, ("heading",))),
            ("phase", ("AGENT_OPEN",)), ("window.click", ("Open agent session",)),
            ("phase", ("AGENT_VISIBLE",)), ("window.see", ("Agent session", ("heading",))),
        ])

    def test_missing_or_changed_goal_cannot_open_an_agent(self):
        for effects, clicks in (([RuntimeError], 0), ([None, RuntimeError], 1)):
            with self.subTest(clicks=clicks):
                window = Mock()
                window.see.side_effect = effects
                with self.assertRaises(RuntimeError):
                    preflight.open_saved_goal(window, "heading", Mock())
                self.assertEqual(window.click.call_count, clicks)

    def test_fixture_refuses_reused_profile_before_invoking_its_writer(self):
        with tempfile.TemporaryDirectory() as tmp:
            profile = Path(tmp)
            (profile / "goal-agent.sqlite3").touch()
            with patch.object(preflight.subprocess, "run") as invoke, self.assertRaises(AssertionError):
                preflight.seed_profile("probe", profile)
            invoke.assert_not_called()

    def test_backend_accepts_exact_first_post_and_refuses_duplicate(self):
        server = preflight.HTTPServer
        addresses = []

        def listen(_, handler):
            listener = server(("127.0.0.1", 0), handler)
            addresses.append(listener.server_address)
            return listener

        with patch.object(preflight, "HTTPServer", side_effect=listen):
            with preflight.synthetic_backend(LISTING) as observed:
                body = request()
                with closing(HTTPConnection(*addresses[0], timeout=3)) as client:
                    client.request("POST", run.POST_PATH, request(extra=True))
                    self.assertEqual(client.getresponse().status, 400)
                self.assertEqual(observed, [])
                with closing(HTTPConnection(*addresses[0], timeout=3)) as client:
                    client.request("POST", run.POST_PATH, body)
                    reply = client.getresponse()
                    self.assertEqual(reply.status, 200)
                    self.assertEqual(ev.response_reply(reply.read()), preflight.CONTROL_REPLY)
                with closing(HTTPConnection(*addresses[0], timeout=3)) as client:
                    client.request("POST", run.POST_PATH, body)
                    self.assertEqual(client.getresponse().status, 409)
                self.assertEqual(observed, [ev.sha(body)])
                self.assertFalse(ev.matches_reply(preflight.CONTROL_REPLY))
