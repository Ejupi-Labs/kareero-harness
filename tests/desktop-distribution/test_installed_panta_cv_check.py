"""The installed Panta earlier Word route has an independent bounded result."""

from contextlib import nullcontext
import copy
from pathlib import Path
import tempfile
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_panta_cv_check as check
import installed_panta_cv_records as records
from installed_panta_cv_producer import ProducerFailure
from installed_desktop_package import CheckFailure
import installed_sourced_cv_check as campaign


class PantaCheckControls(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * size for name, size in check.PIN_LENGTHS.items()}

    def progress(self, count):
        report = check.new_receipt(self.pins)
        steps = report['observations'] = list(check.STEPS[:count])
        for name in check.WINDOWS:
            if name in steps:
                report['viewports'].append(dict(check.DESKTOP))
        for name, key in check.DIGESTS.items():
            if name in steps:
                report[key] = ('b' if key == 'seedSha256' else 'c') * 64
        if count == len(check.STEPS):
            report.update(outcome='PASS', reason='complete')
        else:
            report['reason'] = 'sourced-cv-producer-retirement'
        return report

    def test_history_returns_through_the_goal_in_direct_mode(self):
        self.assertEqual(check.WINDOWS, ('agent-prepare-window', 'direct-history-window'))
        report = self.progress(len(check.STEPS))
        stages = report['observations']
        for name in ('direct-history-window', 'direct-history-window-closed'):
            wrong = copy.deepcopy(report)
            wrong['observations'][stages.index(name)] = name.replace('direct-', 'agent-')
            self.assertIsNone(check.checked_result(wrong, self.pins, 0))

    def test_every_prefix_must_stop_at_its_bound_and_all_stages_must_pass(self):
        for count in range(len(check.STEPS) + 1):
            report = self.progress(count)
            with self.subTest(count=count):
                self.assertEqual(check.checked_result(report, self.pins, 0), report)
                self.assertIsNone(check.checked_result(report, self.pins, 97))
                self.assertIsNone(check.checked_result(report, self.pins, False))
                self.assertIsNone(campaign.checked_result(report, self.pins, 0))
                if count < len(check.STEPS):
                    report.update(outcome='PASS', reason='complete')
                    self.assertIsNone(check.checked_result(report, self.pins, 0))

    def test_comparison_refusals_are_fixed_and_do_not_qualify_the_saved_text(self):
        report = self.progress(check.STEPS.index('agent-saved-text-compared'))
        for category in ('activation', 'status', 'list', 'paragraph', 'attribution', 'sources', 'visible'):
            failure = report | {'reason': 'panta-cv-compare-' + category}
            self.assertEqual(check.checked_result(failure, self.pins, 0), failure)
            self.assertIsNone(check.checked_result(failure | {'outcome': 'PASS'}, self.pins, 0))
        self.assertIsNone(check.checked_result(report | {'reason': 'panta-cv-compare-private-text'}, self.pins, 0))

    def test_separate_native_digests_and_exact_closed_history_are_required(self):
        report = self.progress(len(check.STEPS))
        for change in ({'seedSha256': 'c' * 64}, {'confirmedSha256': 'x' * 64}, {'historySha256': 'd' * 64},
                       {'viewports': [check.DESKTOP, {'width': 960.0, 'height': 700}]},
                       {'viewports': [check.DESKTOP, {'width': 600, 'height': 480}]},
                       {'observations': list(reversed(check.STEPS))}, {'observations': list(check.STEPS[:-1])},
                       {'fileVersionId': 'private'}, {'pendingObserved': False}, {'schema': campaign.SCHEMA}):
            with self.subTest(change=change):
                self.assertIsNone(check.checked_result(report | change, self.pins, 0))
        for name in self.pins:
            changed = copy.deepcopy(report)
            changed['package'][name] = 'd' * len(self.pins[name])
            self.assertIsNone(check.checked_result(changed, self.pins, 0))
        for key in ('seedSha256', 'confirmedSha256', 'historySha256', 'reason'):
            incomplete = self.progress(1)
            incomplete[key] = 'unbounded error'
            self.assertIsNone(check.checked_result(incomplete, self.pins, 0))
        self.assertEqual(check.checked_result(report, self.pins, 0), report)

    def test_driver_digest_includes_separate_producer_reader_actor_and_history_modules(self):
        self.assertEqual(check.FIXTURES, campaign.FIXTURES)
        self.assertEqual(set(check.SOURCES) - set(campaign.SOURCES), {
            'installed_panta_cv_check.py', 'installed_panta_cv_producer.py', 'installed_panta_cv_records.py',
            'installed_panta_cv_publications.py', 'installed_panta_cv_window.py', 'installed_panta_cv_history.py',
            'installed_panta_cv_phases.py'})
        self.assertEqual(len(check.SOURCES), len(set(check.SOURCES)))

    def test_seed_failure_or_unretired_producer_stops_before_a_desktop_lifetime(self):
        stage = Path(check.__file__).resolve().parent
        args = SimpleNamespace(archive=stage / 'archive.tar.gz', package_receipt=stage / 'package.json')
        for producer_error, seed_error, expected_steps in (
                (ProducerFailure('sourced-cv-producer-retirement'), None, ['ordinary-account', 'installed-package', 'empty-workspace']),
                (None, records.RecordsFailure('panta-cv-pending-source'),
                 ['ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired'])):
            with self.subTest(producer_error=producer_error, seed_error=seed_error), tempfile.TemporaryDirectory() as name:
                base = Path(name).resolve()
                env = {'XDG_DATA_HOME': str(base / 'data'), 'XDG_CONFIG_HOME': str(base / 'config')}
                (base / 'data').mkdir()
                receipt = check.new_receipt(self.pins)
                with patch.dict(check.os.environ, env, clear=True), \
                        patch.object(check, 'account_preflight', return_value=stage / 'home'), \
                        patch.object(check, 'input_digest', return_value=self.pins['driverSha256']), \
                        patch.object(check, 'observe_resources', return_value=nullcontext(Mock())), \
                        patch.object(check, 'install_package', return_value=(Path('/launcher'), Path('/receiver'))), \
                        patch.object(check, 'installed_identity', return_value=('identity',)), \
                        patch.object(check, 'private_object'), \
                        patch.object(check, 'produce', side_effect=producer_error, return_value={'private': True}) as producer, \
                        patch.object(check, 'read_seed', side_effect=seed_error) as certify, \
                        patch.object(check, 'desktop_preferences') as preferences:
                    with self.assertRaises(type(producer_error or seed_error)):
                        check.prove_route(args, self.pins, receipt)
                    producer.assert_called_once()
                    if producer_error:
                        certify.assert_not_called()
                    else:
                        certify.assert_called_once_with(base / 'data' / check.APPLICATION, {'private': True})
                    preferences.assert_not_called()
                self.assertEqual(receipt['observations'], expected_steps)
                self.assertIsNone(receipt['seedSha256'])
                self.assertIsNone(receipt['confirmedSha256'])
                self.assertIsNone(receipt['historySha256'])


    def test_exact_native_seed_and_observed_file_are_checked_between_distinct_normal_lifetimes(self):
        stage = Path(check.__file__).resolve().parent
        args = SimpleNamespace(archive=stage / 'archive.tar.gz', package_receipt=stage / 'package.json')
        version, length = '00000000-0000-4000-8000-000000000091', 4321
        native_seed = SimpleNamespace(receipt={'private': True}, digest='b' * 64)
        confirmed = SimpleNamespace(digest='c' * 64)
        for failure in (False, True):
            with self.subTest(failed_history_retirement=failure), tempfile.TemporaryDirectory() as name:
                base = Path(name).resolve()
                env = {'XDG_DATA_HOME': str(base / 'data'), 'XDG_CONFIG_HOME': str(base / 'config')}
                (base / 'data').mkdir()
                receipt = check.new_receipt(self.pins)
                events = []
                first, second = SimpleNamespace(viewport=check.DESKTOP), SimpleNamespace(viewport=check.DESKTOP)
                first.close = Mock(side_effect=lambda: events.append('retired-first'))
                def finish_history():
                    if failure:
                        raise CheckFailure('window-close')
                    events.append('retired-second')
                second.close = Mock(side_effect=finish_history)
                class Desktop:
                    def __init__(self, launcher, digest, sample):
                        self.past_processes = set()
                    def __enter__(self):
                        events.append('desktop-start')
                        return self
                    def __exit__(self, *exc):
                        events.append('desktop-retired')
                    def launch(self):
                        number = len(self.past_processes) + 1
                        self.past_processes.add(number)
                        return nullcontext(first if number == 1 else second)
                def prepare(window, seed_receipt, mark):
                    self.assertIs(window, first)
                    self.assertIs(seed_receipt, native_seed.receipt)
                    for step in check.PREPARE_STEPS:
                        mark(step)
                    return version, length
                def reopen(window, seed_receipt, cold, mark):
                    self.assertIs(window, second)
                    self.assertIs(seed_receipt, native_seed.receipt)
                    self.assertIs(cold, confirmed)
                    for step in check.REOPEN_STEPS:
                        mark(step)
                def certify(*args):
                    events.append('seed-certified')
                    return native_seed
                def confirm(*args):
                    events.append('file-confirmed')
                    return confirmed
                def history(*args):
                    events.append('history-compared')
                    return confirmed.digest
                modules = {'installed_desktop_window': SimpleNamespace(Desktop=Desktop),
                           'installed_panta_cv_window': SimpleNamespace(prepare=prepare, reopen=reopen)}
                with patch.dict(sys.modules, modules), patch.dict(check.os.environ, env, clear=True), \
                        patch.object(check, 'account_preflight', return_value=stage / 'home'), \
                        patch.object(check, 'input_digest', return_value=self.pins['driverSha256']), \
                        patch.object(check, 'observe_resources', return_value=nullcontext(Mock())), \
                        patch.object(check, 'install_package', return_value=(Path('/launcher'), Path('/receiver'))), \
                        patch.object(check, 'installed_identity', return_value=('identity',)), \
                        patch.object(check, 'private_object'), patch.object(check, 'desktop_preferences'), \
                        patch.object(check, 'produce', return_value={'private': True}), \
                        patch.object(check, 'read_seed', side_effect=certify), patch.object(check, 'current_grant'), \
                        patch.object(check, 'read_confirmed', side_effect=confirm) as closed, \
                        patch.object(check, 'read_history', side_effect=history) as preserved:
                    if failure:
                        with self.assertRaises(CheckFailure):
                            check.prove_route(args, self.pins, receipt)
                        preserved.assert_not_called()
                        self.assertEqual(receipt['observations'][-1], check.REOPEN_STEPS[-1])
                    else:
                        check.prove_route(args, self.pins, receipt)
                        preserved.assert_called_once_with(base / 'data' / check.APPLICATION, confirmed)
                        self.assertEqual(check.checked_result(receipt, self.pins, 0), receipt)
                    closed.assert_called_once_with(base / 'data' / check.APPLICATION, native_seed, version, length)
                expected = ['seed-certified', 'desktop-start', 'retired-first', 'file-confirmed']
                expected += ['desktop-retired'] if failure else ['retired-second', 'desktop-retired', 'history-compared']
                self.assertEqual(events, expected)


if __name__ == '__main__':
    unittest.main()
