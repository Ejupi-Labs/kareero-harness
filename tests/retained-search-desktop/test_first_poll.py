"""Offline-only controls for the authenticated bundled-process counter."""

import os
import select
import subprocess
import sys
import unittest

from first_poll import FirstPoll, FirstPollFailure


SCRIPT = """import os
import sys

marker = b"KAREERO_RETAINED_FIRST_POLL\\n"
mode = sys.argv[1]
if sys.stdin.buffer.read(1) != b"g":
    raise SystemExit(2)
os.write(2, b"incidental synthetic diagnostic\\n")
if mode in ("one", "early"):
    os.write(2, marker)
elif mode == "twice":
    os.write(2, marker)
    os.write(2, marker)
elif mode == "split":
    os.write(2, marker[:12])
    os.write(2, marker[12:])
elif mode == "wrapped":
    os.write(2, b"diagnostic: " + marker)
elif mode in ("foreign", "foreign-incidental"):
    child = os.fork()
    if child == 0:
        os.write(2, marker if mode == "foreign" else b"incidental child\\n")
        os._exit(0)
    os.waitpid(child, 0)
elif mode == "oversized":
    os.write(2, b"x" * 32768)
if mode == "early":
    os.write(1, b"!")
    if sys.stdin.buffer.read(1) != b"q":
        raise SystemExit(3)
"""


class FirstPollTests(unittest.TestCase):
    def launch(self, mode, *, duplicate=False, session=True):
        counter = FirstPoll()
        self.addCleanup(counter.abort)
        extra = os.dup(counter.writer.fileno()) if duplicate else None
        if extra is not None:
            self.addCleanup(os.close, extra)
        child = subprocess.Popen(
            [sys.executable, "-c", SCRIPT, mode], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=counter.writer, start_new_session=session,
        )

        def reap():
            if child.poll() is None:
                child.kill()
                child.wait(timeout=3)
            child.stdin.close()
            child.stdout.close()

        self.addCleanup(reap)
        return counter, child

    def send(self, child, token=b"g"):
        child.stdin.write(token)
        child.stdin.flush()

    def test_exact_application_marker_and_incidental_child_diagnostics(self):
        for mode, expected in (("one", 1), ("foreign-incidental", 0), ("quiet", 0)):
            with self.subTest(mode=mode):
                counter, child = self.launch(mode)
                counter.attach(child)
                if expected:
                    counter.before_confirm()
                self.send(child)
                self.assertEqual(child.wait(timeout=3), 0)
                self.assertEqual(counter.finish(), expected)

    def test_early_marker_cannot_be_armed_after_it_was_written(self):
        counter, child = self.launch("early")
        counter.attach(child)
        self.send(child)
        ready, _, _ = select.select([child.stdout], [], [], 3)
        self.assertEqual(ready, [child.stdout])
        self.assertEqual(child.stdout.read(1), b"!")
        with self.assertRaises(FirstPollFailure):
            counter.before_confirm()
        self.send(child, b"q")
        self.assertEqual(child.wait(timeout=3), 0)
        with self.assertRaises(FirstPollFailure):
            counter.finish()

    def test_duplicate_split_wrapped_foreign_and_oversized_packets_are_refused(self):
        for mode in ("twice", "split", "wrapped", "foreign", "oversized"):
            with self.subTest(mode=mode):
                counter, child = self.launch(mode)
                counter.attach(child)
                counter.before_confirm()
                self.send(child)
                self.assertEqual(child.wait(timeout=3), 0)
                with self.assertRaises(FirstPollFailure):
                    counter.finish()

    def test_armed_without_a_marker_and_missing_eof_are_refused(self):
        counter, child = self.launch("quiet")
        counter.attach(child)
        counter.before_confirm()
        self.send(child)
        self.assertEqual(child.wait(timeout=3), 0)
        with self.assertRaises(FirstPollFailure):
            counter.finish()

        counter, child = self.launch("one", duplicate=True)
        counter.attach(child)
        counter.before_confirm()
        self.send(child)
        self.assertEqual(child.wait(timeout=3), 0)
        with self.assertRaises(FirstPollFailure):
            counter.finish()

    def test_force_exit_after_marker_never_returns_a_positive_count(self):
        counter, child = self.launch("early")
        counter.attach(child)
        counter.before_confirm()
        self.send(child)
        ready, _, _ = select.select([child.stdout], [], [], 3)
        self.assertEqual(ready, [child.stdout])
        self.assertEqual(child.stdout.read(1), b"!")
        child.kill()
        self.assertLess(child.wait(timeout=3), 0)
        with self.assertRaisesRegex(FirstPollFailure, "^first-poll owner not retired$"):
            counter.finish()

    def test_attachment_requires_the_direct_session_and_abort_closes_failed_launch(self):
        counter, child = self.launch("quiet", session=False)
        with self.assertRaises(FirstPollFailure):
            counter.attach(child)
        self.send(child)
        self.assertEqual(child.wait(timeout=3), 0)

        counter = FirstPoll()
        writer = counter.writer
        counter.abort()
        counter.abort()
        self.assertEqual(writer.fileno(), -1)


if __name__ == "__main__":
    unittest.main()
