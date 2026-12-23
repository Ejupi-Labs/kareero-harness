"""Controls for admitting and reporting two independent installed first choices."""

from contextlib import contextmanager
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import installed_workspace_visit as visit


PINS = visit.Pins('1' * 40, '2' * 40, *[str(n) * 64 for n in range(3, 10)])
HOME = Path('/isolated/home')
ARCHIVE = Path('/isolated/archive.tar.gz')
RECEIPT = Path('/isolated/package.json')


class Receipts(unittest.TestCase):
    def test_exact_independent_receipts_and_cleanup(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'receipt.json'
            for case in visit.CASES:
                with self.subTest(case=case):
                    result = visit.expected_result(PINS, case)
                    path.write_text(json.dumps(result))
                    ready = visit.summarize(path, 0, PINS, case)
                    self.assertEqual(ready['outcome'], 'PASS')
                    self.assertEqual(ready['observations'][-1], 'account-retired')
                    other = next(choice for choice in visit.CASES if choice != case)
                    self.assertNotEqual(visit.summarize(path, 0, PINS, other)['outcome'], 'PASS')
                    for code in (1, 97):
                        self.assertNotEqual(visit.summarize(path, code, PINS, case)['outcome'], 'PASS')
                    for key, value in result.items():
                        path.write_text(json.dumps({**result, key: 'different'}))
                        self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS', key)
                    path.write_text(json.dumps({**result, 'extra': '/private/path'}))
                    signal = visit.summarize(path, 0, PINS, case)
                    self.assertNotEqual(signal['outcome'], 'PASS')
                    self.assertNotIn('/private/path', json.dumps(signal))
                    path.write_text(json.dumps(result) + ' {}')
                    self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')
                    path.write_bytes(b' ' * (visit.MAX_OUTPUT + 1))
                    self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')

    def test_fixed_failures_are_bound_to_case_and_pins_and_cleanup_takes_precedence(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'receipt.json'
            case = visit.CASES[0]
            for reason in ('passive', 'resource-oom', 'dialog-focus', 'records', 'selection', 'retirement'):
                result = visit.failure_result(PINS, case, reason)
                path.write_text(json.dumps(result))
                self.assertEqual(visit.summarize(path, 1, PINS, case)['reason'], reason)
                self.assertEqual(visit.summarize(path, 97, PINS, case)['reason'], 'cleanup')
                self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')
            bad = {**result, 'reason': '/private/path'}
            path.write_text(json.dumps(bad))
            self.assertNotIn('/private/path', json.dumps(visit.summarize(path, 1, PINS, case)))

    def test_source_digest_binds_each_name_and_all_bytes(self):
        self.assertNotEqual(visit.source_digest({'a': b'a', 'b': b'b'}),
                            visit.source_digest({'a': b'b', 'b': b'a'}))
        self.assertNotEqual(visit.source_digest({'a': b'ab'}), visit.source_digest({'aa': b'b'}))
        self.assertEqual(visit.source_digest({'a': b'a', 'b': b'b'}),
                         visit.source_digest({'b': b'b', 'a': b'a'}))


class Orchestration(unittest.TestCase):
    def test_passive_success_precedes_the_one_graphical_child_and_retirement(self):
        case = visit.CASES[0]
        progress = {}
        report = {'members': {}}
        exact = visit.passive_result(PINS)
        order = []
        with patch.object(visit.passive, 'account_home', return_value=HOME), \
             patch.object(visit.passive, 'run', side_effect=lambda *args: order.append('passive') or exact), \
             patch.object(visit.passive, 'only_verifier', side_effect=lambda: order.append('alone')), \
             patch.object(visit, 'verify_stage', return_value=report), \
             patch.object(visit, 'snapshot_installation', side_effect=lambda *args: order.append('snapshot') or {}), \
             patch.object(visit, 'run_session', side_effect=lambda *args: order.append('graphics') or
                          visit.desktop_result(PINS, case)) as child:
            result = visit.run_visit(ARCHIVE, RECEIPT, PINS, case, progress)
            self.assertEqual(result, visit.expected_result(PINS, case))
            child.assert_called_once()
        self.assertLess(order.index('passive'), order.index('graphics'))
        self.assertEqual(order.count('snapshot'), 2)
        self.assertEqual(order[-1], 'alone')

    def test_passive_incomplete_or_wrong_receipt_cannot_open_a_desktop(self):
        for invalid in ({}, {**visit.passive_result(PINS), 'outcome': 'INCOMPLETE'}):
            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit.passive, 'run', return_value=invalid), \
                 patch.object(visit.passive, 'only_verifier'), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit, 'run_session') as child, self.assertRaises(RuntimeError):
                visit.run_visit(ARCHIVE, RECEIPT, PINS, visit.CASES[0], {})
            child.assert_not_called()

    def test_graphical_receipt_and_original_installation_are_both_required(self):
        case = visit.CASES[0]
        for child_result, after in ((visit.desktop_result(PINS, visit.CASES[1]), {}),
                                    (visit.desktop_result(PINS, case), {'changed': True})):
            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit.passive, 'run', return_value=visit.passive_result(PINS)), \
                 patch.object(visit.passive, 'only_verifier'), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit, 'snapshot_installation', side_effect=({}, after)), \
                 patch.object(visit, 'run_session', return_value=child_result), self.assertRaises(RuntimeError):
                visit.run_visit(ARCHIVE, RECEIPT, PINS, case, {})

    def test_desktop_observation_wraps_the_single_visit_and_cold_record_check(self):
        for case in visit.CASES:
            create = case == 'create-workspace'
            marked = []
            sample = Mock()
            observer = Mock()
            observer.before_activation.side_effect = lambda: marked.append('choice')
            observer.after_exit.side_effect = lambda flag: marked.append(('records', flag))

            @contextmanager
            def observation(home):
                self.assertEqual(home, HOME)
                marked.append('watch')
                yield observer
                marked.append('watch-closed')

            @contextmanager
            def resources():
                yield sample

            def window(launcher, digest, selected, before, mark):
                self.assertEqual(launcher, HOME / '.local/bin/kareero')
                self.assertEqual(digest, PINS.desktop)
                self.assertIs(selected, create)
                self.assertIs(mark, sample)
                before()
                marked.append('desktop-closed')
                return visit.window_observations(case)

            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit.records, 'FirstWorkspace', side_effect=observation), \
                 patch.object(visit.resources, 'observe_resources', side_effect=resources), \
                 patch.object(visit.windows, 'visit', side_effect=window) as launch:
                result = visit.run_desktop(ARCHIVE, RECEIPT, PINS, case, {})
            self.assertEqual(result, visit.desktop_result(PINS, case))
            launch.assert_called_once()
            self.assertEqual(marked, ['watch', 'choice', 'desktop-closed', ('records', create), 'watch-closed'])


if __name__ == '__main__':
    unittest.main()
