"""Refuse incomplete, mixed or over-disclosing installed application receipts."""

from contextlib import contextmanager, redirect_stdout
from copy import deepcopy
from io import StringIO
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch, Mock

import receipt_check as check


VIEW = {'width': 960, 'height': 700}
LOGICAL = 'e' * 64
PINS = {key: format(i + 1, 'x') * width for i, (key, width) in enumerate(check.PINS.items())}
PINS.update(sourceRevision=check.SOURCE, tree=check.TREE)
EXPECTED = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'seed-retired',
    'retained-records', 'cold-window', 'receipt-today', 'receipt-shortlist',
    'receipt-assessment', 'receipt-history', 'receipt-packet', 'receipt-unconfirmed',
    'receipt-rechecked', 'receipt-back', 'cold-closed', 'unchanged-records',
    'original-package-verified', 'scope-retired',
)


def prefix(count):
    result = check.new_receipt(PINS)
    for phase in EXPECTED[:count]:
        check.record(result, phase, viewport=VIEW if phase == 'cold-window' else None,
                     digest=LOGICAL if phase in ('retained-records', 'unchanged-records') else None)
    if count == len(EXPECTED):
        result.update(outcome='PASS', reason='complete')
    return result


class CarrierReceipt(unittest.TestCase):
    def setUp(self):
        self.complete = prefix(len(EXPECTED))

    def test_only_the_complete_sequence_with_a_retired_scope_passes(self):
        self.assertEqual(check.STEPS, EXPECTED)
        self.assertIs(check.checked_result(self.complete, PINS, 0), self.complete)
        for count in range(len(EXPECTED)):
            with self.subTest(count=count):
                result = prefix(count)
                self.assertIs(check.checked_result(result, PINS, 0), result)
                result.update(outcome='PASS', reason='complete')
                self.assertIsNone(check.checked_result(result, PINS, 0))
        for status in (False, 1, 2, -1, 0.0, '0', None):
            self.assertIsNone(check.checked_result(self.complete, PINS, status))

    def test_reject_extra_public_or_private_fields_and_ambiguous_types(self):
        for change in (
                {'schema': 'other'}, {'platform': 'linux'}, {'posting': 'untrusted'},
                {'reason': 'unexpected-failure'}, {'outcome': 'INCOMPLETE'},
                {'viewports': []}, {'viewports': [VIEW, VIEW]}, {'viewports': [dict(VIEW, height=700.0)]},
                {'viewports': [dict(VIEW, width=True)]}, {'viewports': [dict(VIEW, width=959)]},
                {'viewports': [dict(VIEW, title='untrusted')]}, {'viewports': [None]},
                {'observations': EXPECTED}, {'observations': list(EXPECTED) + ['scope-retired']},
                {'observations': list(EXPECTED[:12] + EXPECTED[13:])},
                {'retainedSha256': 'x' * 64}, {'finalSha256': 'f' * 64}, {'finalSha256': None},
                {'package': dict(PINS, driverSha256='f' * 64)}):
            with self.subTest(field=next(iter(change))):
                self.assertIsNone(check.checked_result(self.complete | change, PINS, 0))
        for change in ({'reason': 'untrusted'}, {'reason': []}, {'finalSha256': LOGICAL},
                       {'retainedSha256': LOGICAL}, {'viewports': [VIEW]}):
            self.assertIsNone(check.checked_result(prefix(4) | change, PINS, 0))

    def test_pins_bind_both_distinct_builds_and_all_measured_inputs(self):
        self.assertTrue(check.exact_pins(PINS))
        for key in PINS:
            for replacement in (None, '', PINS[key][1:], PINS[key] + '0', 'z' * len(PINS[key])):
                self.assertFalse(check.exact_pins(dict(PINS, **{key: replacement})))
            missing = PINS.copy()
            del missing[key]
            self.assertFalse(check.exact_pins(missing))
        for change in ({'tree': '0' * 40}, {'sourceRevision': '0' * 40}, {'workflowTree': check.TREE},
                       {'workflowRevision': check.SOURCE}, {'title': 'untrusted'}):
            self.assertFalse(check.exact_pins(PINS | change))

    def test_invalid_steps_leave_the_last_safe_prefix_intact(self):
        for count, phase, details in (
                (0, 'empty-workspace', {}), (4, 'retained-records', {}),
                (4, 'retained-records', {'digest': True}), (5, 'cold-window', {}),
                (5, 'cold-window', {'viewport': VIEW, 'digest': LOGICAL}),
                (6, 'receipt-today', {'viewport': VIEW}), (6, 'cold-window', {'viewport': VIEW}),
                (len(EXPECTED), 'scope-retired', {})):
            result = prefix(count)
            before = deepcopy(result)
            with self.assertRaises(check.CheckFailure):
                check.record(result, phase, **details)
            self.assertEqual(result, before)

    def test_summary_cannot_publish_private_failures_or_survive_failed_cleanup(self):
        args = ['driver'] + [v for k, value in PINS.items() for v in ('--' + k, value)]
        refused = {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}
        for result, status, expected, code in (
                (self.complete, 0, self.complete, 0), (self.complete, 1, refused, 1),
                (prefix(8), 0, prefix(8), 1), (dict(prefix(8), reason='private'), 0, refused, 1),
                (dict(self.complete, private='private'), 0, refused, 1)):
            output = StringIO()
            with patch.object(sys, 'argv', args + ['summarize', 'result', str(status)]), \
                    patch.object(check.package, 'bounded_bytes', return_value=json.dumps(result).encode()), \
                    redirect_stdout(output):
                self.assertEqual(check.main(), code)
            self.assertEqual(json.loads(output.getvalue()), expected)


class ColdRead(unittest.TestCase):
    def setUp(self):
        self.root = Path('synthetic')
        self.record = {'publicationId': 'one'}
        self.trace = []
        self.before = (self.record, LOGICAL)
        self.after = deepcopy(self.before)
        self.desktop = Mock(past_processes=[object()])
        self.window = Mock(viewport=VIEW)
        self.window.close.side_effect = self.close
        self.report = prefix(4)
        self.desktop.launch.side_effect = self.launch
        self.close_failure = False

    @contextmanager
    def launch(self):
        self.trace.append('launch')
        try:
            yield self.window
            self.window.close.assert_called_once_with(qualified=True)
        finally:
            self.trace.append('closed')

    def close(self, *, qualified):
        self.assertIs(qualified, True)
        self.trace.append('close')
        if self.close_failure:
            raise check.CheckFailure('window-identity')

    def visit(self, window, expected, mark):
        self.assertIs(window, self.window)
        self.assertIs(expected, self.record)
        self.trace.append('visit')
        for phase in EXPECTED[6:14]:
            mark(phase)

    def run_read(self, action=None):
        def read(root):
            self.assertEqual(root, self.root)
            value = self.after if self.trace else self.before
            self.trace.append('read')
            return value

        def mark(phase, **details):
            check.record(self.report, phase, **details)

        with patch.object(check, 'read_snapshot', side_effect=read), \
                patch.object(check, 'visit', side_effect=action or self.visit):
            check.cold_read(self.desktop, self.root, mark)

    def test_store_is_read_only_before_launch_and_after_retirement(self):
        self.run_read()
        self.assertEqual(self.trace, ['read', 'launch', 'visit', 'close', 'closed', 'read'])
        self.assertEqual(self.report, prefix(16))

    def test_any_logical_or_selection_change_refuses_the_final_observation(self):
        for self.after in (({'publicationId': 'two'}, LOGICAL), (self.record, 'f' * 64)):
            self.trace.clear()
            self.window.close.reset_mock()
            self.report = prefix(4)
            with self.assertRaisesRegex(check.CheckFailure, 'receipt-record-change'):
                self.run_read()
            self.assertEqual(self.report, prefix(15))

    def test_second_launch_or_interrupted_visit_cannot_certify_a_closed_read(self):
        self.desktop.past_processes.append(object())
        with self.assertRaisesRegex(check.CheckFailure, 'receipt-window-order'):
            self.run_read()
        self.assertEqual(self.report, prefix(5))
        self.desktop.past_processes.pop()
        self.trace.clear()
        self.report = prefix(4)
        with self.assertRaisesRegex(check.CheckFailure, 'receipt-window-order'):
            self.run_read(lambda *_: None)
        self.assertEqual(self.trace, ['read', 'launch', 'close', 'closed'])
        self.assertEqual(self.report, prefix(6))

    def test_close_failure_prevents_a_second_read(self):
        self.close_failure = True
        with self.assertRaises(check.CheckFailure):
            self.run_read()
        self.assertEqual(self.trace, ['read', 'launch', 'visit', 'close', 'closed'])
        self.assertEqual(self.report, prefix(14))
