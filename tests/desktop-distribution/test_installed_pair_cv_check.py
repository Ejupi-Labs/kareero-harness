"""Distinguish a real two-layout return from either single-file journey."""

from contextlib import contextmanager
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_panta_cv_check as common
import installed_pair_cv_check as pair
from installed_pending_cv_check import PENDING


class PairEvidence(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * size for name, size in common.PIN_LENGTHS.items()}

    def progress(self, count):
        report = common.new_receipt(self.pins, pair.PAIR)
        steps = report['observations'] = list(pair.STEPS[:count])
        report['viewports'] = [dict(common.DESKTOP) for stage in pair.WINDOWS if stage in steps]
        for stage, name in pair.DIGESTS.items():
            if stage in steps:
                report[name] = ('b' if name == 'seedSha256' else 'c') * 64
        if count == len(pair.STEPS):
            report.update(outcome='PASS', reason='complete')
        return report

    def test_retired_account_and_both_windows_are_required(self):
        self.assertEqual(len(pair.SOURCES), len(set(pair.SOURCES)))
        self.assertEqual(len(pair.SOURCES), 23)
        stage = Path(pair.__file__).resolve().parent
        self.assertEqual(len(pair.input_digest(stage, pair.SOURCES)), 64)
        self.assertEqual(len(pair.STEPS), len(set(pair.STEPS)))
        self.assertEqual(pair.STEPS.count('agent-graphical-saved'), 1)
        self.assertEqual(pair.STEPS.count('agent-file-saved'), 1)
        for count in range(len(pair.STEPS) + 1):
            with self.subTest(count=count):
                report = self.progress(count)
                self.assertEqual(common.checked_result(report, self.pins, 0, pair.PAIR), report)
                for other in (common.CONFIRMED, PENDING):
                    self.assertIsNone(common.checked_result(report, self.pins, 0, other))
                self.assertIsNone(common.checked_result(report, self.pins, 1, pair.PAIR))
                if count < len(pair.STEPS):
                    report.update(outcome='PASS', reason='complete')
                    self.assertIsNone(common.checked_result(report, self.pins, 0, pair.PAIR))

    def test_no_reused_or_changed_cold_evidence_or_duplicate_save(self):
        for change in (
                {'confirmedSha256': 'b' * 64}, {'historySha256': 'd' * 64},
                {'viewports': [dict(common.DESKTOP)]}, {'observations': list(reversed(pair.STEPS))},
                {'observations': [*pair.STEPS, 'agent-graphical-saved']}, {'path': 'extra'}):
            report = self.progress(len(pair.STEPS)) | change
            self.assertIsNone(common.checked_result(report, self.pins, 0, pair.PAIR))

    def test_cold_checks_bracket_the_second_visit(self):
        for fault in ('none', 'same-process', 'unchanged-seed', 'changed-files'):
            with self.subTest(fault=fault):
                self.exercise(fault)

    def exercise(self, fault):
        events = []
        seed = SimpleNamespace(digest='b' * 64, receipt=object())
        snapshot = SimpleNamespace(digest=seed.digest if fault == 'unchanged-seed' else 'c' * 64)
        observed = ('plain', 900, 'graphical', 1100, 'd' * 64)

        class Visit:
            def __init__(self):
                self.past_processes = set()

            @contextmanager
            def launch(self):
                session = len(self.past_processes) + 1
                self.past_processes.add(1 if fault == 'same-process' else session)
                events.append(('start', session))
                yield SimpleNamespace(viewport=common.DESKTOP, close=lambda: events.append(('close', session)))
                events.append(('retired', session))

        @contextmanager
        def desktop(*args):
            yield Visit()
            events.append('desktop-retired')

        def confirm(root, subject, *files):
            self.assertIs(subject, seed)
            self.assertEqual(files, observed)
            self.assertEqual(events[-1], ('retired', 1))
            events.append('cold')
            return snapshot

        def unchanged(root, saved):
            self.assertIs(saved, snapshot)
            self.assertEqual(events[-1], 'desktop-retired')
            events.append('verified')
            return 'f' * 64 if fault == 'changed-files' else saved.digest

        def reopen(window, receipt, saved, mark, size_token):
            self.assertEqual(size_token, '1100')
            self.assertIs(receipt, seed.receipt)
            self.assertIs(saved, snapshot)
            self.assertEqual(events[-2:], ['cold', ('start', 2)])
            events.append('read-originals')

        fake = {'installed_desktop_window': SimpleNamespace(Desktop=desktop),
                'installed_pair_cv_window': SimpleNamespace(prepare=Mock(return_value=(observed, '1100')), reopen=reopen)}
        with patch.dict(sys.modules, fake), patch.object(common, 'desktop_preferences'), \
                patch.object(common, 'current_grant'), patch.object(pair, 'read_confirmed', confirm), \
                patch.object(pair, 'read_history', unchanged):
            args = (Path('unused'), seed, 'launcher', self.pins, Mock(), Mock())
            if fault == 'none':
                pair.compare_after_restart(*args)
                self.assertEqual(events, [('start', 1), ('close', 1), ('retired', 1), 'cold', ('start', 2),
                                          'read-originals', ('close', 2), ('retired', 2),
                                          'desktop-retired', 'verified'])
            else:
                with self.assertRaises(common.CheckFailure):
                    pair.compare_after_restart(*args)
                self.assertEqual('read-originals' in events, fault == 'changed-files')
