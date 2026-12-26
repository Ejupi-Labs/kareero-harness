"""Offline-only controls for the fixed-port qualification receiver."""

import json
import socket
import unittest
from unittest.mock import patch

from controlled_receiver import ADDRESS, ControlledReceiver, ReceiverFailure


APPROVED = (
    b"GET /api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship HTTP/1.1\r\n"
    b"Host: 127.0.0.1:37641\r\n"
    b"Accept: application/json\r\n"
    b"User-Agent: Kareero/0.1.0 (+https://github.com/Ejupi-Labs/kareero-harness)\r\n\r\n"
)


def exchange(request, trailing=b""):
    with socket.create_connection(ADDRESS, timeout=3) as client:
        client.sendall(request)
        reply = bytearray()
        try:
            while chunk := client.recv(4096):
                reply.extend(chunk)
                if trailing:
                    client.sendall(trailing)
                    trailing = b""
        except (BrokenPipeError, ConnectionResetError):
            pass
        return bytes(reply)


class ControlledReceiverTests(unittest.TestCase):
    def receiver(self):
        receiver = ControlledReceiver()
        self.addCleanup(receiver.abort)
        return receiver

    def test_exact_page_and_multiple_zero_intervals_share_one_listener(self):
        receiver = self.receiver()
        receiver.begin(0)
        self.assertEqual(receiver.finish().accepted, 0)
        receiver.begin(1)
        reply = exchange(APPROVED)
        head, body = reply.split(b"\r\n\r\n", 1)
        self.assertTrue(head.startswith(b"HTTP/1.1 200 OK\r\n"))
        self.assertIn(b"Content-Length: " + str(len(body)).encode(), head)
        decoded = json.loads(body)
        self.assertEqual(decoded["query"], "synthetic engineer")
        self.assertEqual(decoded["page_count"], 2)
        self.assertEqual(decoded["next_offset"], 18)
        self.assertEqual([row["id"] for row in decoded["jobs"]], ["native-original", "native-unresolved"])
        measured = receiver.finish()
        self.assertEqual((measured.accepted, measured.arrivals, measured.approved, measured.completed), (1, 1, 1, 1))
        # The same observer stays live while a controller stops and reopens its app.
        for _ in range(2):
            receiver.begin(0)
            self.assertEqual(receiver.finish().accepted, 0)
        self.assertEqual(receiver.close(), measured)

    def test_wrong_method_version_host_or_fields_and_credential_headers_are_counted(self):
        cases = (
            APPROVED.replace(b"GET ", b"POST ", 1),
            APPROVED.replace(b"HTTP/1.1", b"HTTP/1.0"),
            APPROVED.replace(b"/api/v1/jobs?", b"/api/v1/jobs/alternate?"),
            APPROVED.replace(b"127.0.0.1:37641", b"127.0.0.1"),
            APPROVED.replace(b"&limit=5", b"&limit=5&limit=5"),
            APPROVED.replace(b"synthetic+engineer", b"synthetic%20engineer"),
            APPROVED.replace(b"Accept: application/json", b"Authorization: fixture-invalid"),
            APPROVED.replace(b"Accept: application/json", b"Host: 127.0.0.1:37641"),
            APPROVED + APPROVED,
        )
        for index, bad in enumerate(cases):
            with self.subTest(case=index):
                receiver = ControlledReceiver()
                try:
                    receiver.begin(1)
                    reply = exchange(bad)
                    if bad != APPROVED + APPROVED:
                        self.assertEqual(reply, b"")
                    with self.assertRaises(ReceiverFailure):
                        receiver.finish()
                    self.assertEqual((receiver.counts().accepted, receiver.counts().arrivals), (1, 1))
                    self.assertEqual(receiver.counts().completed, 0)
                finally:
                    receiver.abort()

    def test_duplicate_and_out_of_interval_connections_refuse_final_evidence(self):
        receiver = self.receiver()
        receiver.begin(1)
        self.assertTrue(exchange(APPROVED))
        self.assertEqual(exchange(APPROVED), b"")
        with self.assertRaises(ReceiverFailure):
            receiver.finish()
        self.assertEqual(receiver.counts().accepted, 2)
        receiver.abort()

        late = self.receiver()
        late.begin(0)
        late.finish()
        self.assertEqual(exchange(APPROVED), b"")
        with self.assertRaises(ReceiverFailure):
            late.close()
        self.assertEqual((late.counts().accepted, late.counts().arrivals), (1, 1))

    def test_extra_bytes_after_reply_refuse_the_completed_interval(self):
        receiver = self.receiver()
        receiver.begin(1)
        self.assertTrue(exchange(APPROVED, trailing=b"unexpected byte"))
        with self.assertRaises(ReceiverFailure):
            receiver.finish()
        self.assertEqual(receiver.counts().approved, 1)
        self.assertEqual(receiver.counts().completed, 0)

    def test_partial_or_unclosed_requests_cannot_pass(self):
        receiver = self.receiver()
        receiver.begin(1)
        with socket.create_connection(ADDRESS, timeout=3) as client:
            client.sendall(APPROVED[:-4])
            with self.assertRaises(ReceiverFailure):
                receiver.finish()
            self.assertEqual(receiver.counts().accepted, 1)
            self.assertEqual(receiver.counts().completed, 0)

    def test_shutdown_refuses_an_open_interval(self):
        receiver = self.receiver()
        receiver.begin(0)
        with self.assertRaises(ReceiverFailure):
            receiver.close()
        self.assertEqual(receiver.counts().completed, 0)

    def test_empty_accepted_connection_is_not_a_zero_interval(self):
        receiver = self.receiver()
        receiver.begin(0)
        with socket.create_connection(ADDRESS, timeout=3):
            pass
        with self.assertRaises(ReceiverFailure):
            receiver.finish()
        self.assertEqual((receiver.counts().accepted, receiver.counts().arrivals), (1, 0))

    def test_worker_failure_is_sticky_and_does_not_disclose_the_error(self):
        receiver = self.receiver()
        receiver.begin(1)
        with patch.object(ControlledReceiver, "_read", side_effect=RuntimeError("unapproved detail")):
            with socket.create_connection(ADDRESS, timeout=3) as client:
                client.sendall(APPROVED)
                with self.assertRaisesRegex(ReceiverFailure, "^receiver interval refused$"):
                    receiver.finish()
        self.assertEqual(receiver.counts().accepted, 1)
        with self.assertRaisesRegex(ReceiverFailure, "^receiver observation refused$"):
            receiver.close()


if __name__ == "__main__":
    unittest.main()
