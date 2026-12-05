import unittest

from run_installed_worker import ObservationError
from worker_manual_console import observe_intervals


class ConsoleSampling(unittest.TestCase):
    def run_scope(self, states, witnesses):
        moments = []
        calls = []
        clock = [0]
        scope = iter(states)
        observed = iter(witnesses)

        def delay(seconds):
            clock[0] += seconds

        def witness():
            moments.append(clock[0])
            return next(observed)

        def signal():
            calls.append(clock[0])
            return True

        try:
            elapsed = observe_intervals(lambda: next(scope), witness, signal, clock=lambda:clock[0], delay=delay)
            return elapsed, moments, calls
        except ObservationError:
            self.assertEqual(calls, [])
            raise

    def test_two_live_intervals_and_one_signal(self):
        empty = {"task":None,"processes":[]}
        self.assertEqual(self.run_scope([True,True,True], [empty,empty]), (4000,[2,4],[4]))

    def test_a_shared_console_or_desktop_vetoes_signal(self):
        empty = {"task":None,"processes":[]}
        with self.assertRaisesRegex(ObservationError, "console_shared"):
            self.run_scope([True,True,False], [empty,empty])
        with self.assertRaisesRegex(ObservationError, "unexpected_task_or_desktop"):
            self.run_scope([True,True,True], [empty,{"task":None,"processes":[{}]}])
