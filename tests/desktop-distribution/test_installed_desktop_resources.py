"""Synthetic controls for the hosted desktop resource supervisor."""

import threading
import unittest
from unittest.mock import Mock, patch

import installed_desktop_resources as resources


def pressure(full='0.00', some='0.00', total=0):
    return (f'some avg10={some} avg60=0.00 avg300=0.00 total={total}\n'
            f'full avg10={full} avg60=0.00 avg300=0.00 total={total}\n')


def sample():
    return {'host.pressure': pressure(total=100), 'memory.pressure': pressure(), 'memory.max': '4294967296\n',
            'memory.current': '1000000\n', 'memory.peak': '1500000\n',
            'memory.events': 'low 0\nhigh 0\nmax 0\noom 0\noom_kill 0\noom_group_kill 0\n',
            'memory.swap.max': '0\n', 'memory.swap.current': '0\n', 'memory.swap.events': 'high 0\nmax 0\nfail 0\n',
            'pids.max': '256\n', 'pids.current': '23\n', 'pids.events': 'max 0\n',
            'cgroup.events': 'populated 1\nfrozen 0\n', 'cgroup.type': 'domain\n'}


class DesktopResourceControls(unittest.TestCase):
    def failure(self, reason):
        return self.assertRaisesRegex(resources.ResourceFailure, '^' + reason + '$')

    def test_normal_pressure_and_increasing_stall_totals_stay_eligible(self):
        state = resources.evaluate(sample())
        recent = sample() | {'host.pressure': pressure(full='4.00', some='9.00', total=200),
                            'memory.pressure': pressure(full='3.99', some='8.00', total=30)}
        self.assertEqual(resources.evaluate(recent, state), (200, 200, 30, 30))
        for name, reason in (('host.pressure', 'resource-host-pressure'), ('memory.pressure', 'resource-scope-pressure')):
            with self.subTest(name=name), self.failure(reason):
                resources.evaluate(recent | {name: pressure(full='4.01', total=300)}, state)

    def test_limits_and_adverse_events_refuse_the_scope_even_if_current_usage_is_low(self):
        cases = (('memory.events', sample()['memory.events'].replace('oom 0', 'oom 1'), 'resource-oom'),
                 ('memory.events', sample()['memory.events'].replace('oom_kill 0', 'oom_kill 1'), 'resource-oom'),
                 ('memory.events', sample()['memory.events'].replace('max 0', 'max 1'), 'resource-limit'),
                 ('memory.events', sample()['memory.events'].replace('high 0', 'high 1'), 'resource-limit'),
                 ('memory.peak', '4294967296', 'resource-limit'), ('memory.current', '4294967296', 'resource-limit'),
                 ('pids.current', '256', 'resource-limit'), ('pids.events', 'max 1', 'resource-limit'),
                 ('memory.swap.current', '1', 'resource-swap'), ('memory.swap.events', 'high 0\nmax 0\nfail 1', 'resource-swap'))
        for key, value, reason in cases:
            with self.subTest(key=key, value=value), self.failure(reason):
                resources.evaluate(sample() | {key: value})

    def test_missing_or_changed_limits_and_accounting_loss_hold_the_result(self):
        baseline = resources.evaluate(sample())
        for key, value in (('memory.max', 'max'), ('memory.swap.max', '4096'), ('pids.max', '257'),
                           ('host.pressure', pressure(total=99)), ('memory.pressure', 'full avg10=0.00'),
                           ('memory.events', 'oom 0\n'), ('memory.current', 'NaN'),
                           ('cgroup.events', 'populated 0\nfrozen 0'), ('cgroup.type', 'threaded')):
            with self.subTest(key=key), self.failure('resource-accounting'):
                resources.evaluate(sample() | {key: value}, baseline)
        missing = sample()
        del missing['memory.events']
        with self.failure('resource-accounting'):
            resources.evaluate(missing)

    def test_scope_identity_is_only_the_active_unified_service(self):
        self.assertEqual(resources.membership('0::/system.slice/desktop-check.service\n'),
                         '/system.slice/desktop-check.service')
        for value in ('0::/\n', '0::/system.slice/../other.service\n', '1:memory:/somewhere\n',
                      '0::/system.slice/check.service\n1:pids:/other\n', '0::/system.slice/other.scope\n'):
            with self.failure('resource-accounting'):
                resources.membership(value)

    def test_background_failure_is_sticky_and_worker_is_joined_without_masking_body_error(self):
        arrived = threading.Event()
        worker = Mock()
        calls = 0

        def observe():
            nonlocal calls
            calls += 1
            if calls > 1:
                arrived.set()
                raise resources.ResourceFailure('resource-host-pressure')

        worker.sample.side_effect = observe
        with patch.object(resources, 'ScopeResources', return_value=worker), patch.object(resources, 'SAMPLE_INTERVAL', 0.01):
            with self.failure('resource-host-pressure'):
                with resources.observe_resources() as check:
                    self.assertTrue(arrived.wait(2))
                    check()
        self.assertFalse(any(thread.name == resources.WORKER_NAME for thread in threading.enumerate()))
        calls = 0
        arrived.clear()
        with patch.object(resources, 'ScopeResources', return_value=worker), patch.object(resources, 'SAMPLE_INTERVAL', 0.01):
            with self.assertRaisesRegex(ValueError, 'body failure'):
                with resources.observe_resources():
                    self.assertTrue(arrived.wait(2))
                    raise ValueError('body failure')
        self.assertFalse(any(thread.name == resources.WORKER_NAME for thread in threading.enumerate()))

    def test_initial_progress_and_final_samples_are_taken_on_success(self):
        worker = Mock()
        with patch.object(resources, 'ScopeResources', return_value=worker), patch.object(resources, 'SAMPLE_INTERVAL', 100):
            with resources.observe_resources() as check:
                worker.sample.assert_called_once_with()
                check()
        self.assertEqual(worker.sample.call_count, 3)
        self.assertFalse(any(thread.name == resources.WORKER_NAME for thread in threading.enumerate()))


if __name__ == '__main__':
    unittest.main()
