"""Model the installed visit and cold return without an account, display or processes."""
from dataclasses import replace
import json
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

if sys.platform == 'linux':
    import installed_original_files_visit as visit


STEPS = ('birth-verified', 'goal-and-facts-confirmed', 'inputs-cold-verified', 'controlled-source-verified',
         'original-publication', 'original-cv-reviewed', 'original-cv-saved', 'original-cv-found',
         'original-cv-chosen', 'original-letter-reviewed', 'original-letter-saved', 'original-letter-found',
         'originals-retired', 'originals-verified', 'reopened-publication', 'reopened-cv-read',
         'reopened-cv-found', 'reopened-cv-chosen', 'reopened-letter-read', 'reopened-letter-found',
         'reopened-retired', 'records-unchanged', 'resource-limits')


@unittest.skipUnless(sys.platform == 'linux', 'The installed verifier runs on Linux.')
class OriginalVisit(unittest.TestCase):
    def setUp(self):
        self.pins = visit.Pins.parse(('c2b54c9896f0c54acd1b73a31bb1d56d8251614b',
                                     'da41d20e7e05a46dc55e1141277802600283e4c5',
                                     *(str(i) * 64 for i in range(1, 10)), 'a' * 40, 'b' * 40))
        self.progress = visit.Progress()
        for step in STEPS:
            self.progress.mark(step)
        self.inner = visit.result(self.pins, self.progress, passed=True)
        self.outer = visit.result(self.pins, self.progress, passed=True, outer=True)

    def test_receipt_requires_complete_ordered_observations_and_the_right_layer(self):
        self.assertEqual(self.inner['observations'], list(STEPS))
        self.assertEqual(self.outer['observations'], [
            'passive-installation', 'extraction-removed', *STEPS, 'installation-preserved', 'service-processes-retired'])
        self.assertEqual(self.inner['package'], 'cv-inspection-workspace')
        visit.validate_result(self.inner, self.pins, 0)
        visit.validate_result(self.outer, self.pins, 0, outer=True)
        for key in self.pins.fields():
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                visit.validate_result({**self.inner, key: 'different'}, self.pins, 0)
        for value, code in ((self.outer, 0), (self.inner, False), (self.inner, 1),
                            (dict(self.inner, observations=list(STEPS[:-1])), 0),
                            (dict(self.inner, observations=list(reversed(STEPS))), 0),
                            (dict(self.inner, package='default'), 0), (dict(self.inner, extra='unknown'), 0)):
            with self.assertRaises(RuntimeError):
                visit.validate_result(value, self.pins, code)

    def test_refusal_reports_only_a_real_prefix_and_a_closed_reason(self):
        progress = visit.Progress()
        for step in STEPS[:13]:
            progress.mark(step)
        progress.reason = 'originals-projection'
        report = visit.result(self.pins, progress, passed=False)
        self.assertEqual(visit.validate_result(report, self.pins, 1).phases, list(STEPS[:13]))
        with self.assertRaises(RuntimeError):
            visit.result(self.pins, progress, passed=True)
        progress.reason = 'unreportable detail'
        self.assertEqual(visit.result(self.pins, progress, passed=False)['reason'], 'receipt')
        for change in ({'reason': progress.reason}, {'outcome': 'PASS'}, {'observations': [STEPS[1]]},
                       {'observations': [STEPS[0], STEPS[0]]}, {'extra': 'unreportable detail'}):
            with self.assertRaises(RuntimeError):
                visit.validate_result({**report, **change}, self.pins, 1)

    def test_account_retirement_only_on_confirmed_outer_success(self):
        with patch.object(visit.first, 'bounded_regular') as read:
            read.return_value = json.dumps(self.outer).encode()
            self.assertEqual(visit.summarize('receipt', 0, self.pins)['observations'],
                             [*self.outer['observations'], 'account-retired'])
            for raw in (json.dumps(self.inner).encode(), b'{}', b'{"a":1,"a":2}', b'not-json'):
                read.return_value = raw
                refusal = visit.summarize('receipt', 0, self.pins)
                self.assertEqual((refusal['outcome'], refusal['reason']), ('INCOMPLETE', 'receipt'))
            read.reset_mock()
            self.assertEqual(visit.summarize('receipt', 97, self.pins)['reason'], 'cleanup')
            read.assert_not_called()

    def test_status_checks_the_selected_programs_and_refuses_previous_or_foreign_targets(self):
        home = Path('/stage/home')
        revision = self.pins.first.revision
        root = str(home / '.local')
        status = {
            'revision': revision, 'previous': None,
            'desktop': root + '/bin/kareero', 'cli': root + '/bin/kareero-cli',
            'menu': root + '/share/applications/com.ejupilabs.kareero.desktop',
            'receiver': root + '/share/kareero-programs/releases/' + revision + '/kareero-listing-host',
        }
        command = self.enterContext(patch.object(visit.passive, 'command', return_value=json.dumps(status).encode()))
        visit.require_selection(home, revision)
        command.assert_called_once_with([home / '.local/bin/kareero-distribution', 'status'])
        for key in (*status, 'additional'):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                command.return_value = json.dumps({**status, key: 'other'}).encode()
                visit.require_selection(home, revision)

    def test_session_failure_still_checks_retirement_and_installation(self):
        home = Path('/stage/home')
        self.enterContext(patch.object(visit.passive, 'account_home', return_value=home))
        self.enterContext(patch.object(visit.passive, 'only_verifier'))
        passive = self.enterContext(patch.object(visit.passive, 'run', return_value=visit.first.passive_result(self.pins.first)))
        gate = self.enterContext(patch.object(visit, 'verify_stage', return_value={'members': {}}))
        image = self.enterContext(patch.object(visit.first, 'snapshot_installation', return_value='original'))
        run = self.enterContext(patch.object(visit, 'run_session', return_value=(self.inner, 0)))
        wait = self.enterContext(patch.object(visit.first, 'wait_alone'))

        workspace = self.enterContext(patch.object(visit.cv, 'Workspace')).return_value
        workspace.snapshot.return_value = {'retained': 'original'}
        current = self.enterContext(patch.object(visit, 'require_selection'))
        commands = self.enterContext(patch.object(visit.passive, 'command', return_value=(
            self.pins.first.revision + ' ' + visit.passive.archive_reader.VARIANT + '\n').encode()))

        def observe():
            return visit.visit('archive', 'receipt', self.pins, visit.Progress())

        self.assertEqual(observe(), self.outer)
        run.side_effect = RuntimeError('interrupted')
        with self.assertRaises(RuntimeError):
            observe()
        self.assertEqual(wait.call_count, 2)
        self.assertEqual((image.call_count, gate.call_count), (8, 8))
        self.assertEqual(current.call_count, 5)
        self.assertEqual(commands.call_args_list, [
            call([home / '.local/bin/kareero', '--check-linux-package']),
            call([home / '.local/bin/kareero-cli', '--check-linux-package']),
        ])
        run.side_effect = None
        workspace.snapshot.side_effect = ['unchanged', 'unchanged', 'changed']
        with self.assertRaises(RuntimeError):
            observe()
        workspace.snapshot.side_effect = None
        commands.side_effect = RuntimeError('wrong active program')
        with self.assertRaises(RuntimeError):
            observe()
        commands.side_effect = None
        image.side_effect = ['original', 'replacement']
        with self.assertRaises(RuntimeError):
            observe()
        image.side_effect = None
        wait.side_effect = RuntimeError('still running')
        with self.assertRaises(RuntimeError):
            observe()
        passive.return_value = {}
        run.reset_mock()
        with self.assertRaises(RuntimeError):
            observe()
        run.assert_not_called()

    def test_distinct_operations_and_versions_even_with_identical_word_bytes(self):
        cv, letter = self.pair()
        for pair in ((letter, cv), (cv,), (cv, replace(letter, operation=cv.operation)),
                     (cv, replace(letter, version=cv.version)), (cv, replace(letter, kind='cv'))):
            with self.assertRaises(RuntimeError):
                visit.same_files(self.observed(pair), pair)
        observed = self.observed((cv, letter))
        for field in ('operation', 'version', 'filename', 'digest'):
            with self.subTest(field=field), self.assertRaises(RuntimeError):
                visit.same_files((observed[0], replace(observed[1], **{field: 'wrong'})), (cv, letter))

    @staticmethod
    def pair():
        return tuple(visit.records.Original(kind, 'operation-' + kind, 'version-review-' + kind,
                                            'version-' + kind, filename, 100, '4' * 64, None)
                     for kind, filename in (('cv', 'CV variant.docx'), ('letter', 'Cover letter.docx')))

    @staticmethod
    def observed(pair):
        return tuple(visit.view.Observed(file.operation, file.version, file.filename, file.digest) for file in pair)

    def test_each_window_retires_before_the_exact_cold_read_and_no_retry_on_mismatch(self):
        pair = self.pair()
        sample = Mock()
        workspace = Mock(root=Path('/workspace'))
        seed = {'validUntil': 123}
        current = self.enterContext(patch.object(visit.view, 'current'))
        facts = self.enterContext(patch.object(visit.cv, 'read_inputs', return_value='facts'))
        self.enterContext(patch.object(visit.actor, 'Journey', side_effect=lambda app, mark: SimpleNamespace(mark=mark)))
        read = self.enterContext(patch.object(visit.records, 'read_originals'))
        turns = []

        def session(launcher, digest, monitor, action):
            self.assertEqual((launcher, digest, monitor), ('launcher', self.pins.first.desktop, sample))
            answer = action(object())
            turns.append('closed')
            return answer

        def step(journey, scope, inputs, *args):
            cold = bool(turns)
            self.assertEqual((scope, inputs, args), ('scope', 'facts', (pair, 123) if cold else (123,)))
            for phase in (STEPS[14:20] if cold else STEPS[4:12]):
                journey.mark(phase)
            return self.observed(pair)

        self.enterContext(patch.object(visit.campaign, 'app_session', side_effect=session))
        prepare = self.enterContext(patch.object(visit.view, 'prepare', side_effect=step))
        reopen = self.enterContext(patch.object(visit.view, 'reopen', side_effect=step))

        def run(issue):
            turns.clear()
            prepare.reset_mock()
            reopen.reset_mock()
            def return_from_window(*args):
                cv_seen, letter_seen = step(*args)
                if issue == 'wrong-return':
                    return cv_seen, replace(letter_seen, digest='6' * 64)
                return cv_seen, letter_seen

            reopen.side_effect = return_from_window
            read.reset_mock()
            progress = visit.Progress()
            for phase in STEPS[:4]:
                progress.mark(phase)
            workspace.snapshot.side_effect = [{}, {'extra': 1} if issue == 'early-write' else {},
                                              {'extra': 1} if issue == 'late-write' else {}]

            def files(*args):
                self.assertEqual(turns[-1], 'closed')
                turns.append('read')
                if issue == 'crossed' or (issue == 'changed' and len(turns) == 4):
                    return pair[0], replace(pair[1], version='another')
                return pair

            read.side_effect = files
            visit.verify_originals('launcher', self.pins.first.desktop, sample, progress, workspace,
                                   'facts', seed, 'scope', 'source', 'before')
            self.assertEqual(progress.phases, list(STEPS[:-1]))

        run(None)
        self.assertEqual(turns, ['closed', 'read'] * 2)
        self.assertEqual(read.call_args_list, [call(workspace, 'facts', seed, 'scope', 'source', 'before')] * 2)
        self.assertEqual(current.call_args_list, [call(123)] * 5)
        for issue in ('crossed', 'early-write', 'changed', 'late-write', 'wrong-return'):
            with self.subTest(issue=issue), self.assertRaises(RuntimeError):
                run(issue)
            self.assertEqual(prepare.call_count, 1)
            self.assertEqual(reopen.call_count, int(issue in ('changed', 'late-write', 'wrong-return')))
        facts.return_value = 'changed'
        with self.assertRaises(RuntimeError):
            run('facts')
        read.assert_not_called()
        current.side_effect = visit.view.OriginalFailure('original-expired')
        with self.assertRaises(visit.view.OriginalFailure):
            run('expired')
        prepare.assert_not_called()
