"""Only a single interrupted save and a separately verified cold Check may finish."""

from contextlib import contextmanager, nullcontext, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

import installed_panta_cv_check as common
import installed_pending_cv_check as check
from installed_pending_cv_reservation import RELEASE
import installed_sourced_cv_check as campaign


class PendingComparisonControls(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * size for name, size in common.PIN_LENGTHS.items()}
        self.case = check.PENDING
        self.stage = Path(check.__file__).resolve().parent

    def progress(self, count):
        report = common.new_receipt(self.pins, self.case)
        steps = report['observations'] = list(check.STEPS[:count])
        report['viewports'] = [dict(common.DESKTOP) for step in check.WINDOWS if step in steps]
        for step, key in check.DIGESTS.items():
            if step in steps:
                report[key] = ('b' if key == 'seedSha256' else 'c') * 64
        if count == len(check.STEPS):
            report.update(outcome='PASS', reason='complete')
        return report

    def test_only_the_original_order_and_separately_retired_carrier_can_pass(self):
        for count in range(len(check.STEPS) + 1):
            report = self.progress(count)
            with self.subTest(count=count):
                self.assertEqual(common.checked_result(report, self.pins, 0, self.case), report)
                self.assertIsNone(common.checked_result(report, self.pins, 0))
                self.assertIsNone(campaign.checked_result(report, self.pins, 0))
                self.assertIsNone(common.checked_result(report, self.pins, 97, self.case))
                self.assertIsNone(common.checked_result(report, self.pins, False, self.case))
                if count < len(check.STEPS):
                    report.update(outcome='PASS', reason='complete')
                    self.assertIsNone(common.checked_result(report, self.pins, 0, self.case))

    def test_no_drift_repetition_file_identity_in_output_or_crossed_success(self):
        report = self.progress(len(check.STEPS))
        index = check.STEPS.index('agent-file-unconfirmed')
        for change in (
                {'schema': common.SCHEMA}, {'confirmedSha256': 'c' * 64},
                {'checkedSha256': 'b' * 64}, {'pendingSha256': report['seedSha256']},
                {'viewports': [dict(common.DESKTOP)]}, {'viewports': [common.DESKTOP, {}]},
                {'observations': list(check.STEPS[:index] + check.STEPS[index + 1:])},
                {'observations': list(check.STEPS[:index] + check.STEPS[index - 1:])},
                {'observations': list(common.STEPS)}, {'draft': 'private'}, {'reason': RELEASE}):
            self.assertIsNone(common.checked_result(report | change, self.pins, 0, self.case))
        incomplete = self.progress(index + 1)
        self.assertIsNotNone(common.checked_result(incomplete | {'reason': RELEASE}, self.pins, 0, self.case))
        self.assertIsNone(common.checked_result(incomplete | {'reason': 'private'}, self.pins, 0, self.case))

    def test_staged_inputs_include_the_reader_window_and_writer_before_any_launch(self):
        self.assertEqual(check.SOURCES[:len(common.SOURCES)], common.SOURCES)
        self.assertEqual(set(check.SOURCES[len(common.SOURCES):]), {
            'installed_pending_cv_check.py', 'installed_pending_cv_phases.py', 'installed_pending_cv_records.py',
            'installed_pending_cv_reservation.py', 'installed_pending_cv_window.py',
        })
        self.assertEqual(len(set(check.SOURCES)), len(check.SOURCES))
        self.assertEqual(len(check.SOURCES), 26)
        self.assertLessEqual({'installed_form_reader.py', 'installed_packet_question.py', 'installed_webkit_bridge.py'},
                             set(check.SOURCES))
        self.assertNotEqual(check.input_digest(self.stage, check.SOURCES), common.input_digest(self.stage, common.SOURCES))
        self.assertEqual(check.FIXTURES, common.FIXTURES)

    def test_recovery_and_summary_cannot_promote_a_saved_file_or_lost_carrier(self):
        report = self.progress(len(check.STEPS))
        pins = [item for name, value in self.pins.items() for item in ('--' + name, value)]
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / 'receipt.json'
            path.write_text(json.dumps(report), encoding='ascii')
            for tail, case, status in (
                    (['recover'], self.case, 0), (['recover'], common.CONFIRMED, 2),
                    (['summarize', str(path), '0'], self.case, 0),
                    (['summarize', str(path), '0'], common.CONFIRMED, 1),
                    (['summarize', str(path), '1'], self.case, 1)):
                stream = StringIO()
                with self.subTest(tail=tail, case=case.schema), redirect_stdout(stream), \
                        patch.object(sys, 'argv', [case.program, *pins, *tail]), \
                        patch.object(common, 'registered_home'), patch.object(common, 'read_private_result', return_value=report):
                    self.assertEqual(common.main(case), status)
                    if status == 0:
                        self.assertEqual(json.loads(stream.getvalue()), report)
                    else:
                        self.assertNotIn('PASS', stream.getvalue())

    def test_only_the_original_seed_reservation_and_second_process_can_finish(self):
        for stop in ('complete', 'retirement', 'unchanged', 'expired', 'same-process', 'drift'):
            with self.subTest(stop=stop):
                self.compare(stop)

    def compare(self, stop):
        events = []
        seed = SimpleNamespace(receipt={'private': True}, digest='b' * 64)
        pending = SimpleNamespace(digest=seed.digest if stop == 'unchanged' else 'c' * 64)
        root = Path('/synthetic')
        windows = [SimpleNamespace(viewport=common.DESKTOP, close=lambda: events.append('retired')),
                   SimpleNamespace(viewport=common.DESKTOP, close=lambda: events.append('closed'))]

        class Desktop:
            def __init__(self, launcher, digest, sample):
                self.past_processes = set()

            def __enter__(self):
                return self

            def __exit__(self, *exc):
                events.append('desktop-retired')

            def launch(self):
                index = len(self.past_processes)
                self.past_processes.add(0 if stop == 'same-process' else index)
                return nullcontext(windows[index])

        @contextmanager
        def reservation(directory, original):
            self.assertEqual(directory, root)
            self.assertIs(original, seed)
            events.append('reserved')
            yield
            if stop == 'retirement':
                raise common.CheckFailure(RELEASE)
            events.append('released')

        def prepare(window, receipt, mark, reserve):
            self.assertIs(window, windows[0])
            self.assertIs(receipt, seed.receipt)
            for name in check.PREPARE_STEPS[:-2]:
                mark(name)
            with reserve():
                mark('agent-file-unconfirmed')
            mark('agent-reservation-retired')

        def reopen(window, receipt, mark):
            self.assertIs(window, windows[1])
            self.assertIs(receipt, seed.receipt)
            for name in check.REOPEN_STEPS:
                mark(name)

        def grant(original, minimum=1):
            self.assertIs(original, seed)
            if minimum == 172 and stop == 'expired':
                raise common.CheckFailure('sourced-cv-grant')

        def mark(name, **details):
            events.append(name)

        def first_read(directory, original):
            self.assertEqual(events[-1], 'agent-pending-window-closed')
            self.assertEqual(directory, root)
            self.assertIs(original, seed)
            return pending

        def final_read(directory, original):
            self.assertEqual(events[-1], 'desktop-retired')
            self.assertEqual(directory, root)
            self.assertIs(original, pending)
            return 'd' * 64 if stop == 'drift' else pending.digest

        modules = {'installed_desktop_window': SimpleNamespace(Desktop=Desktop),
                   'installed_pending_cv_window': SimpleNamespace(prepare=prepare, reopen=reopen)}
        with patch.dict(sys.modules, modules), patch.object(common, 'desktop_preferences'), \
                patch.object(common, 'current_grant', side_effect=grant) as grants, \
                patch.object(check, 'reserve_documents', side_effect=reservation) as reserve, \
                patch.object(check, 'read_pending', side_effect=first_read), \
                patch.object(check, 'read_after_check', side_effect=final_read) as after:
            if stop == 'complete':
                check.pending_visit(root, seed, None, self.pins, Mock(), mark)
                self.assertEqual(grants.call_args_list, [call(seed, 386), call(seed), call(seed, 172), call(seed)])
                self.assertEqual(events, [
                    'agent-pending-window', *check.PREPARE_STEPS[:-2], 'reserved', 'agent-file-unconfirmed',
                    'released', 'agent-reservation-retired', 'retired', 'agent-pending-window-closed',
                    'pending-records-verified', 'direct-check-window', *check.REOPEN_STEPS, 'closed',
                    'direct-check-window-closed', 'desktop-retired', 'pending-records-unchanged',
                ])
            else:
                with self.assertRaises(common.CheckFailure) as error:
                    check.pending_visit(root, seed, None, self.pins, Mock(), mark)
                self.assertEqual(error.exception.reason, {
                    'retirement': RELEASE, 'unchanged': 'sourced-cv-drift', 'expired': 'sourced-cv-grant',
                    'same-process': 'window-identity', 'drift': 'sourced-cv-drift',
                }[stop])
                self.assertNotIn('pending-records-unchanged', events)
                if stop != 'drift':
                    after.assert_not_called()
                    self.assertNotIn('direct-check-window', events)
            reserve.assert_called_once_with(root, seed)


if __name__ == '__main__':
    unittest.main()
