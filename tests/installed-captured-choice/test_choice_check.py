"""Offline receipt, identity and lifecycle controls for the installed Settings visit."""

from contextlib import contextmanager, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import choice_check as check
from choice_owners import BRIDGE_FAILURES, OWNER_BRIDGE
from choice_inputs import DRIVER, HELPERS, SOURCES, inventory


class ComparisonChecks(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * size for name, size in check.PINS.items()}
        self.pins.update(sourceRevision=check.SOURCE, tree=check.TREE)

    def visit(self, n):
        report = check.new_receipt(self.pins)
        for step in check.STEPS[:n]:
            viewport = {'width': 960, 'height': 700} if step in check.WINDOWS else None
            value = None
            if step in check.DIGESTS:
                value = ('b' if step == 'original-records' else 'c') * 64
            check.record(report, step, viewport=viewport, digest=value)
        if n == len(check.STEPS):
            report.update(outcome='PASS', reason='complete')
        return report

    def test_all_partial_routes_are_distinct_from_a_completed_comparison(self):
        self.assertEqual(len(set(check.STEPS)), len(check.STEPS))
        for index in range(len(check.STEPS) + 1):
            report = self.visit(index)
            with self.subTest(stage=index):
                self.assertEqual(check.checked_result(report, self.pins, 0), report)
                for status in (False, 1, 96, 97):
                    self.assertIsNone(check.checked_result(report, self.pins, status))
                if index != len(check.STEPS):
                    self.assertIsNone(check.checked_result(report | {'outcome': 'PASS', 'reason': 'complete'},
                                                           self.pins, 0))
        report = self.visit(8)
        self.assertIsNone(check.checked_result(report | {'reason': 'unexpected text'}, self.pins, 0))

    def test_restored_visit_reports_only_a_closed_first_bridge_reason(self):
        prefix = check.STEPS.index('same-agent-choice-restored') + 1
        report = self.visit(prefix)
        for reason in (*BRIDGE_FAILURES, OWNER_BRIDGE):
            with self.subTest(reason=reason):
                refused = report | {'reason': reason, 'outcome': 'INCOMPLETE'}
                self.assertEqual(check.checked_result(refused, self.pins, 0), refused)
                self.assertIsNone(check.checked_result(refused | {'reason': reason + ': private'}, self.pins, 0))
                self.assertIsNone(check.checked_result(refused | {'outcome': 'PASS'}, self.pins, 0))

    def test_a_crossed_identity_missing_return_or_duplicate_selection_cannot_pass(self):
        original = self.visit(len(check.STEPS))
        for key in ('workflowRevision', 'workflowTree', 'sourceRevision', 'tree', 'driverSha256', 'archiveSha256',
                    'desktopSha256', 'receiverSha256'):
            changed = self.pins | {key: 'f' * check.PINS[key]}
            self.assertIsNone(check.checked_result(original, changed, 0))
        for key, value in (('sourceRevision', 'd' * 40), ('tree', 'd' * 40),
                           ('workflowRevision', check.SOURCE), ('workflowTree', check.TREE)):
            pins = self.pins | {key: value}
            self.assertIsNone(check.checked_result(original | {'package': pins}, pins, 0))
        index = check.STEPS.index('agent-revision-selected')
        for change in (
                {'schema': 'another-comparison'}, {'extra': 'private'}, {'selectedSha256': 'b' * 64},
                {'finalSha256': 'd' * 64}, {'viewports': [{'width': True, 'height': 700}] * 3},
                {'viewports': original['viewports'][:2]}, {'reason': 'choice-settings-return'},
                {'observations': list(check.STEPS[:index] + check.STEPS[index + 1:])},
                {'observations': list(check.STEPS[:index] + check.STEPS[index - 1:])}):
            self.assertIsNone(check.checked_result(original | change, self.pins, 0))

    def test_real_inventory_rejects_modified_stock_missing_or_aliased_driver(self):
        self.assertEqual(len(set(SOURCES)), len(SOURCES))
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            for name in SOURCES:
                root = Path(check.package.__file__).parent if name in HELPERS else Path(check.__file__).parent
                path = root / name
                (folder / name).write_bytes(path.read_bytes())
            expected = inventory(folder, staged=False)
            self.assertTrue(check.package.exact_hex(expected, 64))
            for name in ('installed_inbox_receipts.py', 'installed_desktop_window.py', 'linux_package_smoke.py'):
                copy = folder / name
                raw = copy.read_bytes()
                copy.write_bytes(raw + b'\n')
                with self.assertRaises(ValueError):
                    inventory(folder, staged=False)
                copy.write_bytes(raw)
            target = folder / DRIVER[-1]
            target.write_bytes(target.read_bytes() + b'\n')
            self.assertNotEqual(inventory(folder, staged=False), expected)
            target.unlink()
            with self.assertRaises(OSError):
                inventory(folder, staged=False)
            target.symlink_to(folder / DRIVER[0])
            with self.assertRaises(ValueError):
                inventory(folder, staged=False)

    def test_summary_requires_account_retirement_and_will_not_reveal_extra_fields(self):
        pins = [item for name, value in self.pins.items() for item in ('--' + name, value)]
        with tempfile.TemporaryDirectory() as work:
            file = Path(work) / 'receipt.json'
            for status, extra in ((0, {}), (97, {}), (0, {'private': 'do not emit'})):
                file.write_text(json.dumps(self.visit(len(check.STEPS)) | extra))
                stream = StringIO()
                with patch.object(sys, 'argv', ['choice_check.py', *pins, 'summarize', str(file), str(status)]), \
                        redirect_stdout(stream):
                    code = check.main()
                self.assertEqual(code, int(bool(status or extra)))
                self.assertNotIn('do not emit', stream.getvalue())
                self.assertEqual(json.loads(stream.getvalue())['outcome'], 'PASS' if not code else 'INCOMPLETE')

    def test_only_three_distinct_closed_lifetimes_can_prove_the_choice(self):
        for stop in ('complete', 'retirement', 'first-drift', 'selection', 'settings', 'process', 'final-drift'):
            with self.subTest(stop=stop):
                self.run_journey(stop)

    def run_journey(self, stop):
        state = self.visit(check.STEPS.index('original-window'))
        first, second = object(), object()
        receiver = Mock()
        checks = receiver.finished.return_value = (1, 2, 3, 4)
        caller = self
        original = SimpleNamespace(digest='b' * 64)
        selected = SimpleNamespace(digest='c' * 64 if stop != 'first-drift' else original.digest)
        last = SimpleNamespace(digest='d' * 64 if stop == 'final-drift' else selected.digest)

        class Visits:
            def __init__(self):
                self.past_processes = set()
                self.live = False

            @contextmanager
            def launch(self):
                caller.assertFalse(self.live)
                self.live = True
                number = len(self.past_processes) + 1
                if stop != 'process' or number != 2:
                    self.past_processes.add(number)
                window = Mock(viewport={'width': 960, 'height': 700})
                if number == 2 and stop == 'retirement':
                    window.close.side_effect = check.CheckFailure('window-close')
                try:
                    yield window
                    window.close.assert_called_once_with(qualified=True)
                finally:
                    self.live = False

        def mark(name, **details):
            check.record(state, name, **details)

        def close_read(expected, result):
            def read(*args):
                self.assertFalse(desktop.live)
                self.assertEqual(args, (root, first, second, checks, *expected))
                return result
            return read

        def controls(steps, when=None):
            def perform(*args):
                self.assertTrue(desktop.live)
                self.assertEqual(args[1:3], (first, second))
                for name in steps:
                    if name == 'agent-revision-selected' and stop == 'selection':
                        raise check.CheckFailure('choice-packet-use')
                    if name == 'same-agent-choice-restored' and stop == 'settings':
                        raise check.CheckFailure('choice-settings-return')
                    args[-1](name)
                return when
            return perform

        desktop, root = Visits(), Path('/synthetic')
        listing = Mock()
        listing.deliver_and_link.side_effect = [first, second]
        listing.save_direct_assessment.return_value = listing.reopen_saved_assessment.return_value = 'assessment'
        packet = SimpleNamespace(
            save_original=controls(check.ORIGINAL_STEPS, 'first'),
            revise_and_choose=controls(check.REVISION_STEPS, 'second'),
            read_selected=controls(check.SELECTED_STEPS), read_both=controls(check.COLD_STEPS))
        settings = SimpleNamespace(settings_return=controls(('settings-opened', 'same-agent-choice-restored')))
        modules = {'installed_capture_window': Mock(), 'choice_listing': listing,
                   'choice_packet': packet, 'choice_settings': settings}

        with patch.dict(sys.modules, modules), \
                patch.object(check, 'read_original', side_effect=close_read(('assessment', 'first'), original)), \
                patch.object(check, 'read_selection', side_effect=close_read((original, 'second'), selected)), \
                patch.object(check, 'read_final', side_effect=close_read((selected,), last)):
            if stop == 'complete':
                check.visits(desktop, receiver, root, mark)
                self.assertEqual(state['observations'], list(check.STEPS[:-2]))
                self.assertEqual(len(desktop.past_processes), 3)
                self.assertEqual(state['selectedSha256'], state['finalSha256'])
                self.assertEqual(receiver.finished.call_count, 2)
            else:
                with self.assertRaises(check.CheckFailure) as failure:
                    check.visits(desktop, receiver, root, mark)
                self.assertEqual(failure.exception.reason, {
                    'retirement': 'window-close', 'first-drift': 'choice-record-change',
                    'selection': 'choice-packet-use', 'settings': 'choice-settings-return',
                    'process': 'choice-window-order', 'final-drift': 'choice-record-change',
                }[stop])
                self.assertNotIn('unchanged-records', state['observations'])
        self.assertIsNotNone(check.checked_result(state, self.pins, 0))


if __name__ == '__main__':
    unittest.main()
