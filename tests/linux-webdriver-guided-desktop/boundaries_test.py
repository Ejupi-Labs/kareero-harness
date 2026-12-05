"""Exercise the real refusal socket and the reviewed viewport controls."""

from concurrent.futures import ThreadPoolExecutor
import socket
from threading import Event
import time
from types import MethodType
import unittest
from unittest.mock import Mock, patch

import evidence as ev
from live import prepare_review
from preflight import ELEMENT, RefusalHandler, Window, refuse_model_requests


class RefusalTests(unittest.TestCase):
    def test_post_finishing_after_listen_close_still_counts(self):
        with ThreadPoolExecutor(max_workers=1) as pool:
            with refuse_model_requests(0) as server:
                client = self.enterContext(socket.create_connection(server.server_address, timeout=2))
                client.sendall(b"POST /v1/chat/completions HTTP/1.1\r\nHost: localhost\r\n")
                with server.drained:
                    self.assertTrue(server.drained.wait_for(lambda: bool(server.pending), 1))
                self.assertEqual(server.posts, 0)

                def finish_post():
                    deadline = time.monotonic() + 1
                    while server.fileno() >= 0 and time.monotonic() < deadline:
                        time.sleep(0.005)
                    self.assertEqual(server.fileno(), -1)
                    client.sendall(b"Content-Length: 0\r\n\r\n")
                    with client.makefile("rb") as stream:
                        return stream.readline()

                pending_post = pool.submit(finish_post)
            self.assertTrue(pending_post.result(timeout=2).startswith(b"HTTP/1.0 503"))
        self.assertEqual(server.posts, 1)
        self.assertFalse(server.pending)

    def test_zero_refusal_waits_for_closed_listener(self):
        with refuse_model_requests(0) as server:
            self.assertGreaterEqual(server.fileno(), 0)
        self.assertEqual(server.fileno(), -1)
        self.assertFalse(server.pending)
        self.assertEqual(server.posts, 0)

    def test_unsettled_handler_withholds_drain(self):
        entered, release = Event(), Event()

        def stall(_handler):
            entered.set()
            release.wait(5)

        try:
            with patch.object(RefusalHandler, "handle", stall):
                with self.assertRaisesRegex(RuntimeError, "handlers did not settle"):
                    with refuse_model_requests(0, drain_timeout=0.01) as server:
                        self.enterContext(socket.create_connection(server.server_address, timeout=2))
                        self.assertTrue(entered.wait(1))
                self.assertEqual(server.fileno(), -1)
        finally:
            release.set()
        with server.drained:
            self.assertTrue(server.drained.wait_for(lambda: not server.pending, 1))


class ReviewViewportTests(unittest.TestCase):
    local = "This request goes to the local model on this device."
    shared = ("The model receives your instruction and the bounded local search result. "
              "Use the saved assessment to compare a vacancy with your confirmed evidence.")

    def observe_review(self, unavailable=None):
        window = Mock(spec=Window)
        window.show = MethodType(Window.show, window)
        window.element.side_effect = lambda selector, value=None: value or selector
        shown, scrolled = [], []

        def viewport(_script, args):
            reference, label = args
            self.assertEqual(reference, {ELEMENT: label})
            if label == unavailable:
                return "WITHHELD"
            if label in {self.local, self.shared} and label not in scrolled:
                scrolled.append(label)
                return "BELOW"
            shown.append(label)
            return "VISIBLE"

        window.dom.side_effect = viewport
        return window, shown, scrolled

    def test_review_scrolls_both_disclosures_and_proves_fields(self):
        window, shown, scrolled = self.observe_review()
        with patch("preflight.time.sleep"):
            prepare_review(window)
        self.assertEqual(scrolled, [self.local, self.shared])
        self.assertEqual([item.args[1] for item in window.call.call_args_list], ["/actions", "/actions"])
        self.assertEqual(shown, [self.local, ev.ALIAS, f"127.0.0.1:{ev.PORT}", ev.INSTRUCTION,
                                 "Search saved vacancies for this goal", ev.TERMS, self.shared])
        self.assertEqual(window.element.call_args.args, (".agent-review button", "Ask the agent"))

    def test_review_withholds_before_ask_if_shared_text_cannot_be_seen(self):
        window, _, _ = self.observe_review(unavailable=self.shared)
        with patch("preflight.time.sleep"), self.assertRaises(AssertionError):
            prepare_review(window)
        self.assertNotIn((".agent-review button", "Ask the agent"),
                         [item.args for item in window.element.call_args_list])


if __name__ == "__main__":
    unittest.main()
