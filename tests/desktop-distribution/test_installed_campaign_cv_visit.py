"""Bound the separate installed Campaign evidence receipt and native fixture reply."""

import ast
import inspect
import json
from pathlib import Path
import subprocess
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock, patch

if sys.platform == 'linux':
    import installed_campaign_cv_visit as visit


@unittest.skipUnless(sys.platform == 'linux', 'The installed journey uses a disposable Linux service.')
class VisitControls(unittest.TestCase):
    def test_only_the_reviewed_manual_branch_can_choose_each_installed_route(self):
        source = Path(__file__).with_name('run_installed_cv_workspace.sh').read_text()
        gate, separator, _ = source.partition('[[ $RUNNER_ENVIRONMENT')
        self.assertTrue(separator)
        original = 'feature/verify-original-saved-cv'
        saved = 'feature/read-the-original-cv-in-a-saved-campaign-packet'

        def admitted(branch, *mode, **override):
            env = dict(GITHUB_REPOSITORY='Ejupi-Labs/kareero-harness',
                       GITHUB_REF='refs/heads/' + branch, CHECK_ENVIRONMENT='github-hosted',
                       GITHUB_EVENT_NAME='workflow_dispatch', GITHUB_RUN_ATTEMPT='1')
            env.update(override)
            command = gate + '\n' + 'printf "%s" "$visit"'
            run = subprocess.run(['/bin/bash', '-c', command, 'gate', 'archive', 'revision', *mode],
                                 env=env, capture_output=True, timeout=3, text=True)
            return run.stdout if run.returncode == 0 else None

        self.assertEqual(admitted(original, 'campaign-original'), 'campaign-original')
        self.assertEqual(admitted(saved, 'word-copy'), 'word-copy')
        for branch, mode in ((original, 'word-copy'), (saved, 'campaign-original'),
                             ('main', 'word-copy'), (saved + '-other', 'word-copy')):
            self.assertIsNone(admitted(branch, mode))
        self.assertIsNone(admitted(saved))
        self.assertIsNone(admitted(saved, 'word-copy', 'campaign-original'))
        for key, value in (('GITHUB_EVENT_NAME', 'pull_request'), ('GITHUB_RUN_ATTEMPT', '2'),
                           ('GITHUB_REPOSITORY', 'fork/repo'), ('CHECK_ENVIRONMENT', 'other')):
            self.assertIsNone(admitted(saved, 'word-copy', **{key: value}))

    def test_word_copy_pin_and_receipt_cannot_be_read_as_the_original_visit(self):
        legacy = ('1' * 40, '2' * 40, *[str(index) * 64 for index in range(1, 10)])
        ordinary = visit.Pins.parse(legacy)
        copy = visit.Pins.parse((*legacy, 'word-copy'))
        self.assertEqual(ordinary.values(), legacy)
        self.assertEqual(copy.values(), (*legacy, 'word-copy'))
        for values in ((*legacy, 'another-mode'), (*legacy, 'word-copy', 'extra')):
            with self.assertRaises(RuntimeError):
                visit.Pins.parse(values)
        observed = visit.Progress('word-copy')
        for phase in visit.WORD_PHASES:
            observed.mark(phase)
        report = visit.result(copy, observed, passed=True, outer=True)
        self.assertEqual(report['schema'], 'installed-linux-word-copy-v1')
        self.assertEqual(report['variant'], 'word-copy')
        self.assertEqual(report['observations'][:2], ['passive-installation', 'extraction-removed'])
        self.assertEqual(report['observations'][-2:], ['installation-preserved', 'service-processes-retired'])
        visit.validate_result(report, copy, 0, outer=True)
        for changed, pins in ((report, ordinary), (dict(report, variant='other'), copy),
                              (dict(report, observations=[phase for phase in report['observations']
                                                          if phase != 'word-copy-cancelled']), copy)):
            with self.assertRaises(RuntimeError):
                visit.validate_result(changed, pins, 0, outer=True)

    def test_only_the_word_copy_mode_binds_and_stages_the_new_observers(self):
        legacy = ('1' * 40, '2' * 40, *[str(index) * 64 for index in range(1, 10)])
        for mode, extras in ((None, ()), ('word-copy', ('installed_word_folder.py', 'installed_word_copy_records.py',
                'installed_word_copy_window.py', 'installed_word_copy_visit.py'))):
            pins = visit.Pins.parse((*legacy, mode) if mode else legacy)
            with self.subTest(mode=mode):
                self.assertEqual(visit.staged_sources(pins), (*visit.EXTRA_NAMES, *extras))
        for source in ('test_installed_word_folder.py', 'test_installed_word_copy_records.py',
                       'test_installed_word_copy_window.py', 'test_installed_word_copy_visit.py'):
            self.assertIn('tests/desktop-distribution/' + source, visit.WORD_CONTROL_SOURCES)

    def test_unconfirmed_packet_review_reason_belongs_only_to_the_bound_word_copy(self):
        for variant in (None, 'word-copy'):
            pins = SimpleNamespace(variant=variant, fields=lambda: {'syntheticPin': 'a' * 64})
            progress = visit.Progress(variant)
            bound = progress.expected.index('campaign-file-bound') + 1
            for length in (bound - 1, bound, bound + 1):
                with self.subTest(variant=variant, length=length):
                    progress.phases = list(progress.expected[:length])
                    progress.reason = 'word-copy-review-unconfirmed'
                    result = visit.result(pins, progress, passed=False)
                    self.assertEqual(result['reason'], progress.reason if variant and length == bound else 'receipt')

    def test_pre_packet_activation_refusals_do_not_escape_file_binding(self):
        from installed_word_copy_window import LIBRARY_REASONS, PRE_PACKET_REASONS

        self.assertEqual(len(PRE_PACKET_REASONS), 12)
        self.assertEqual(LIBRARY_REASONS, {'word-copy-library-' + phase for phase in
                                         ('heading', 'file', 'caption', 'checkbox', 'selection', 'cv',
                                          'role-group', 'role-group-unchecked-present', 'role-group-checked-missing',
                                          'role-group-checked-duplicate', 'role-group-scope', 'role-group-parent',
                                          'role-group-state', 'role-group-caption',
                                          'role-labels', 'role-options', 'role-option-label',
                                          'role-initial', 'role-pinned', 'role-focus')})
        for word_copy in (False, True):
            mode = 'word-copy' if word_copy else None
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for reason in PRE_PACKET_REASONS | LIBRARY_REASONS:
                progress = visit.Progress(mode)
                bound = progress.expected.index('campaign-file-bound') + 1
                for length in (bound - 1, bound, bound + 1):
                    with self.subTest(word_copy=word_copy, reason=reason, length=length):
                        progress.phases = list(progress.expected[:length])
                        progress.reason = reason
                        report = visit.result(pins, progress, passed=False)
                        self.assertEqual(report['reason'], reason if word_copy and length == bound else 'receipt')
            progress = visit.Progress(mode)
            bound = progress.expected.index('campaign-file-bound') + 1
            progress.phases = list(progress.expected[:bound])
            for unknown in ('word-copy-library-role-unknown', 'word-copy-library-role-focus native-value'):
                progress.reason = unknown
                self.assertEqual(visit.result(pins, progress, passed=False)['reason'], 'receipt')

    def test_initial_failures_stay_with_their_own_visit(self):
        for mode, foreign in ((None, visit.WORD_INITIAL_TREE_REASONS), ('word-copy', visit.INITIAL_TREE_REASONS)):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for reason in foreign:
                with self.subTest(mode=mode, reason=reason):
                    progress = visit.Progress(mode)
                    progress.mark('birth-verified')
                    progress.reason = reason
                    report = visit.result(pins, progress, passed=False)
                    self.assertEqual(report['reason'], 'receipt')
                    with self.assertRaises(RuntimeError):
                        visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_word_tree_refusals_are_closed_and_require_the_exact_birth_prefix(self):
        for mode in (None, 'word-copy'):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for reason in ('word-copy-startup-tree', 'word-copy-input-tree', 'word-copy-unknown-tree'):
                progress = visit.Progress(mode)
                for length in (0, 1, 2):
                    with self.subTest(mode=mode, reason=reason, length=length):
                        progress.phases = list(progress.expected[:length])
                        progress.reason = reason
                        report = visit.result(pins, progress, passed=False)
                        accepted = mode == 'word-copy' and length == 1 and reason != 'word-copy-unknown-tree'
                        self.assertEqual(report['reason'], reason if accepted else 'receipt')
                        if accepted:
                            visit.validate_result(report, pins, 1)
                        else:
                            with self.assertRaises(RuntimeError):
                                visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_input_tree_detail_is_only_admitted_for_word_copy_at_birth(self):
        reasons = ('word-copy-input-create-binding', 'word-copy-input-fact-two-review-projection',
                   'word-copy-input-create-document', 'word-copy-input-today-ancestry',
                   'word-copy-input-fact-two-readback-recheck-structure',
                   'word-copy-input-fact-one-readback-binding', 'word-copy-input-fact-one-readback-deadline')
        for mode in (None, 'word-copy'):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for reason in (*reasons, 'word-copy-input-create-private-content',
                           'word-copy-input-today-document', 'word-copy-input-fact-two-review-binding',
                           'word-copy-input-startup-binding', 'word-copy-input-create-binding extra',
                           'word-copy-input-fact-two-save-deadline', 'word-copy-input-fact-three-readback-binding',
                           'word-copy-input-fact-one-readback-document', 'word-copy-input-fact-two-readback-document'):
                for length in (0, 1, 2):
                    with self.subTest(mode=mode, reason=reason, length=length):
                        progress = visit.Progress(mode)
                        progress.phases = list(progress.expected[:length])
                        progress.reason = reason
                        report = visit.result(pins, progress, passed=False)
                        accepted = mode == 'word-copy' and length == 1 and reason in reasons
                        self.assertEqual(report['reason'], reason if accepted else 'receipt')
                        if accepted:
                            visit.validate_result(report, pins, 1)
                        else:
                            with self.assertRaises(RuntimeError):
                                visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_input_tree_failure_preserves_retirement_and_identity_precedence(self):
        for step, guard in (('create', 'binding'), ('fact-two-review', 'projection')):
            reason = f'word-copy-input-{step}-{guard}'
            for terminal in (None, 'application-retirement', 'window-identity'):
                with self.subTest(reason=reason, terminal=terminal):
                    desktop, app = MagicMock(), Mock()
                    desktop.__enter__.return_value = desktop
                    desktop.launch.return_value.__enter__.return_value = app
                    original = visit.actor.InputTreeFailure(step, guard)
                    transition = []
                    def action(_):
                        if 'fact-two' in reason:
                            transition.append('first fact confirmed')
                        raise original
                    if terminal:
                        desktop.launch.return_value.__exit__.side_effect = visit.windows.WindowFailure(terminal)
                    with patch.object(visit.windows, 'Desktop', return_value=desktop), \
                         self.assertRaises(visit.windows.WindowFailure) as caught:
                        visit.app_session('launcher', 'digest', Mock(), action, empty_today=True, word_inputs=True)
                    self.assertEqual(caught.exception.reason, terminal or reason)
                    if not terminal:
                        self.assertIs(caught.exception, original)
                    self.assertEqual(bool(transition), 'fact-two' in reason)
                    app.close.assert_not_called()

    def test_word_copy_failures_are_content_free_and_scoped_to_the_current_actor(self):
        pins = SimpleNamespace(variant='word-copy', fields=lambda: {'syntheticPin': 'a' * 64})
        count = visit.WORD_PHASES.index('word-copy-packet-bound') + 1
        for size in (count - 1, count):
            observed = visit.Progress('word-copy')
            observed.phases = list(visit.WORD_PHASES[:size])
            observed.reason = 'word-folder-owner'
            report = visit.result(pins, observed, passed=False)
            self.assertEqual(report['reason'], 'receipt' if size < count else 'word-folder-owner')
            with self.assertRaises(RuntimeError):
                visit.validate_result(dict(report, reason='word-folder-owner private-value'), pins, 1)
            if size < count:
                with self.assertRaises(RuntimeError):
                    visit.validate_result(dict(report, reason='word-folder-owner'), pins, 1)

    def test_only_the_initial_application_session_requires_empty_today(self):
        calls = sorted((node for node in ast.walk(ast.parse(inspect.getsource(visit.desktop_visit)))
                        if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                        and node.func.id == 'app_session'), key=lambda node: node.lineno)
        self.assertEqual(len(calls), 3)
        self.assertEqual([[ast.literal_eval(keyword.value) for keyword in call.keywords
                           if keyword.arg == 'empty_today'] for call in calls], [[True], [], []])

        for empty_today in (True, False):
            desktop, app, action = MagicMock(), Mock(), Mock()
            desktop.__enter__.return_value = desktop
            desktop.launch.return_value.__enter__.return_value = app
            with patch.object(visit.windows, 'Desktop', return_value=desktop):
                self.assertEqual(visit.app_session('launcher', 'digest', Mock(), action,
                                                   empty_today=empty_today), action.return_value)
            app.ready_ordinary.assert_called_once_with(empty_today=empty_today)
            action.assert_called_once_with(app)
            app.close.assert_called_once_with()

    def test_window_guard_refusals_require_the_exact_initial_word_prefix(self):
        for mode in (None, 'word-copy'):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for phase in ('acquisition', 'today', 'inputs', 'close'):
                for guard in ('principal', 'inventory', 'changed', 'foreground', 'geometry', 'native-value'):
                    reason = f'word-copy-window-{phase}-{guard}'
                    progress = visit.Progress(mode)
                    for length in (0, 1, 2):
                        with self.subTest(mode=mode, reason=reason, length=length):
                            progress.phases = list(progress.expected[:length])
                            progress.reason = reason
                            report = visit.result(pins, progress, passed=False)
                            reachable = phase != 'acquisition' or guard in ('principal', 'inventory')
                            accepted = (mode == 'word-copy' and length == 1 and phase != 'close'
                                        and guard != 'native-value' and reachable)
                            self.assertEqual(report['reason'], reason if accepted else 'receipt')
                            if accepted:
                                visit.validate_result(report, pins, 1)
                            else:
                                with self.assertRaises(RuntimeError):
                                    visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_word_window_guard_is_attributed_to_the_failing_session_phase(self):
        for word_inputs in (False, True):
            for phase, guard in (('acquisition', 'principal'), ('acquisition', 'inventory'),
                                 ('acquisition', 'foreground'), ('today', 'foreground'),
                                 ('inputs', 'changed'), ('inputs', None), ('close', 'geometry')):
                with self.subTest(word_inputs=word_inputs, phase=phase, guard=guard):
                    desktop, app, action = MagicMock(), Mock(), Mock()
                    desktop.__enter__.return_value = desktop
                    launch = desktop.launch.return_value.__enter__
                    launch.return_value = app
                    operation = {'acquisition': launch, 'today': app.ready_ordinary,
                                 'inputs': action, 'close': app.close}[phase]
                    operation.side_effect = visit.windows.WindowFailure('window-identity', identity_guard=guard)
                    reachable = phase != 'acquisition' or guard in ('principal', 'inventory')
                    expected = (f'word-copy-window-{phase}-{guard}'
                                if word_inputs and guard and phase != 'close' and reachable
                                else 'window-identity')
                    with patch.object(visit.windows, 'Desktop', return_value=desktop), \
                            self.assertRaisesRegex(visit.windows.WindowFailure, f'^{expected}$'):
                        visit.app_session('launcher', 'digest', Mock(), action, empty_today=True, word_inputs=word_inputs)
                    operation.assert_called_once()
                    if phase in ('acquisition', 'today'):
                        action.assert_not_called()
                    if phase != 'close':
                        app.close.assert_not_called()

    def test_session_routes_only_initial_today_and_input_tree_failures_to_their_receipts(self):
        for mode, prefix, schema in (
            (None, 'campaign', visit.SCHEMA), ('word-copy', 'word-copy', visit.WORD_SCHEMA),
        ):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            for initial in (False, True):
                for phase in ('acquisition', 'today', 'inputs', 'close'):
                    with self.subTest(mode=mode, initial=initial, phase=phase):
                        desktop, app, action = MagicMock(), Mock(), Mock()
                        desktop.__enter__.return_value = desktop
                        launch = desktop.launch.return_value.__enter__
                        launch.return_value = app
                        failing = {'acquisition': launch, 'today': app.ready_ordinary,
                                   'inputs': action, 'close': app.close}[phase]
                        failure = visit.windows.WindowFailure('campaign-tree')
                        failing.side_effect = failure
                        with patch.object(visit.windows, 'Desktop', return_value=desktop), \
                                self.assertRaises(visit.windows.WindowFailure) as stopped:
                            visit.app_session('launcher', 'digest', Mock(), action,
                                              empty_today=initial, word_inputs=mode == 'word-copy')
                        failing.assert_called_once()
                        if phase in ('acquisition', 'today'):
                            action.assert_not_called()
                        if phase != 'close':
                            app.close.assert_not_called()
                        if not initial or phase not in ('today', 'inputs'):
                            self.assertIs(stopped.exception, failure)
                            continue
                        label = 'startup' if phase == 'today' else 'input'
                        expected = f'{prefix}-{label}-tree'
                        self.assertEqual(stopped.exception.reason, expected)
                        self.assertIsNone(stopped.exception.identity_guard)
                        progress = visit.Progress(mode)
                        progress.phases = ['birth-verified']
                        progress.reason = stopped.exception.reason
                        report = visit.result(pins, progress, passed=False)
                        self.assertEqual((report['schema'], report['reason'], report['observations']),
                                         (schema, expected, ['birth-verified']))
                        self.assertEqual(report['outcome'], 'INCOMPLETE')
                        visit.validate_result(report, pins, 1)
                        for wrong in ([], list(progress.expected[:2])):
                            with self.assertRaises(RuntimeError):
                                visit.validate_result(dict(report, observations=wrong), pins, 1)
                        crossed = SimpleNamespace(variant=None if mode else 'word-copy', fields=pins.fields)
                        opposite = visit.Progress(crossed.variant)
                        opposite.phases = ['birth-verified']
                        opposite.reason = expected
                        wrong = visit.result(crossed, opposite, passed=False)
                        self.assertEqual(wrong['reason'], 'receipt')
                        with self.assertRaises(RuntimeError):
                            visit.validate_result(dict(wrong, reason=expected), crossed, 1)

    def test_initial_tree_classification_does_not_replace_terminal_identity_or_retirement_failure(self):
        for word_inputs in (False, True):
            for phase in ('today', 'inputs'):
                for reason in ('window-identity', 'application-retirement', 'window-manager-retirement'):
                    with self.subTest(word_inputs=word_inputs, phase=phase, reason=reason):
                        desktop, app, action = MagicMock(), Mock(), Mock()
                        desktop.__enter__.return_value = desktop
                        desktop.launch.return_value.__enter__.return_value = app
                        failed = app.ready_ordinary if phase == 'today' else action
                        failed.side_effect = visit.windows.WindowFailure('campaign-tree')
                        terminal = visit.windows.WindowFailure(reason)
                        desktop.__exit__.side_effect = terminal
                        with patch.object(visit.windows, 'Desktop', return_value=desktop), \
                                self.assertRaises(visit.windows.WindowFailure) as stopped:
                            visit.app_session('launcher', 'digest', Mock(), action,
                                              empty_today=True, word_inputs=word_inputs)
                        self.assertIs(stopped.exception, terminal)
                        failed.assert_called_once()
                        desktop.__exit__.assert_called_once()
                        app.close.assert_not_called()

    def test_native_reply_requires_the_exact_successful_filtered_entry(self):
        value = {'schema': 'installed-campaign-source-input-v1', 'goalId': 'synthetic'}
        lines = ['running 1 test', f'test {visit.SELECTOR} ... ', json.dumps(value), 'ok',
                 'test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 870 filtered out; finished in 0.21s']
        self.assertEqual(visit.native_reply(('\n' + '\n'.join(lines) + '\n').encode(), 0), value)
        for changed, code in ((lines, 1), (lines[:1] + lines[2:], 0), (lines[:-1], 0),
                              (lines + [json.dumps(value)], 0), (lines[:2] + [json.dumps(value), json.dumps(value)] + lines[3:], 0),
                              (lines[:-1] + [lines[-1].replace('1 passed', '0 passed')], 0)):
            with self.assertRaises((ValueError, RuntimeError)):
                visit.native_reply(('\n'.join(changed) + '\n').encode(), code)

    def test_window_diagnostics_are_fixed_receipt_reasons(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        for reason in ('campaign-readiness', 'campaign-tree', 'campaign-keyboard',
                       'campaign-shortlist-ready', 'campaign-shortlist-identity', 'campaign-shortlist-activation',
                       'campaign-shortlist-goal-workspace', 'campaign-shortlist-goal-heading-branch',
                       'campaign-picker-ready', 'campaign-picker-identity', 'campaign-picker-activation',
                       *(f'campaign-{view}-{detail}' for view in ('shortlist', 'picker')
                         for detail in ('choice', 'description', 'relation', 'caption-projection', 'enclosing-view',
                                        'document-count', 'document-native-role', 'document-visibility', 'document-lineage',
                                        'embedding-shape', 'embedding-visibility', 'embedding-process', 'embedding-frame-parent',
                                        'embedding-document-parent', 'embedding-pane-position', 'embedding-return-parent',
                                        'embedding-host-content', 'embedding-forward-content', 'embedding-pane-content',
                                        'embedding-children', 'embedding-focus', 'embedding-interaction',
                                        'embedding-layout-count', 'embedding-layout-role', 'embedding-layout-process',
                                        'embedding-layout-parent', 'embedding-layout-visibility', 'embedding-layout-content',
                                        'embedding-layout-children', 'embedding-layout-focus'))):
            progress = visit.Progress()
            progress.mark('birth-verified')
            progress.reason = reason
            receipt = visit.result(pins, progress, passed=False)
            self.assertEqual(receipt['reason'], reason)
            self.assertEqual(visit.validate_result(receipt, pins, 1).reason, reason)
            with self.assertRaises(RuntimeError):
                visit.validate_result(dict(receipt, reason=reason + ' private value'), pins, 1)

    def test_initial_tree_reasons_are_closed_and_require_the_workspace_birth_prefix(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        for reason in ('campaign-startup-tree', 'campaign-input-tree', 'campaign-unknown-tree'):
            for length in (0, 1, 2):
                progress = visit.Progress()
                progress.phases = list(visit.PHASES[:length])
                progress.reason = reason
                report = visit.result(pins, progress, passed=False)
                if length == 1 and reason != 'campaign-unknown-tree':
                    self.assertEqual(report['reason'], reason)
                    visit.validate_result(report, pins, 1)
                else:
                    self.assertEqual(report['reason'], 'receipt')
                    with self.assertRaises(RuntimeError):
                        visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_draft_entry_refusals_are_confined_to_the_selected_publication(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        review = visit.PHASES.index('campaign-publication-selected') + 1
        for reason in visit.actor.DRAFT_ENTRY_REASONS:
            with self.subTest(reason=reason):
                progress = visit.Progress()
                progress.phases = list(visit.PHASES[:review])
                progress.reason = reason
                receipt = visit.result(pins, progress, passed=False)
                self.assertEqual(receipt['reason'], reason)
                self.assertEqual(visit.validate_result(receipt, pins, 1).reason, reason)
                for end in (review - 1, review + 1):
                    wrong_stage = dict(receipt, observations=list(visit.PHASES[:end]))
                    with self.assertRaises(RuntimeError):
                        visit.validate_result(wrong_stage, pins, 1)
        progress.phases = list(visit.PHASES[:review + 1])
        progress.reason = 'campaign-draft'
        receipt = visit.result(pins, progress, passed=False)
        self.assertEqual(visit.validate_result(receipt, pins, 1).reason, 'campaign-draft')

    def test_installed_receipt_requires_the_real_comparison_and_its_close_in_order(self):
        at = visit.PHASES.index('cold-original-text-compared') + 1
        self.assertEqual(visit.PHASES[at:at+3], ('cold-draft-comparison-confirmed',
            'cold-draft-comparison-closed', 'cold-inspection-uninspected'))
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        passed = visit.Progress()
        for phase in visit.PHASES:
            passed.mark(phase)
        receipt = visit.result(pins, passed, passed=True)
        for observations in (list(visit.PHASES[:at] + visit.PHASES[at+1:]),
                             list(visit.PHASES[:at] + tuple(reversed(visit.PHASES[at:at+2])) + visit.PHASES[at+2:]),
                             list(visit.PHASES[:at+1] + visit.PHASES[at:])):
            with self.assertRaises(RuntimeError):
                visit.validate_result(dict(receipt, observations=observations), pins, 0)

    def test_observations_cannot_skip_repeat_or_extend_a_phase(self):
        observed = visit.Progress()
        for phase in visit.PHASES:
            observed.mark(phase)
        self.assertEqual(tuple(observed.phases), visit.PHASES)
        for names in ((visit.PHASES[1],), (visit.PHASES[0], visit.PHASES[0]), (*visit.PHASES, 'invented')):
            observed = visit.Progress()
            with self.assertRaises(RuntimeError):
                for phase in names:
                    observed.mark(phase)



class PostDraftReceiptDiagnostics(unittest.TestCase):
    def test_live_inspection_diagnostics_require_the_exact_bound_file_checkpoint(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        at = visit.PHASES.index('campaign-file-bound') + 1
        for stage in ('control', 'focus', 'read', 'position', 'arrival-owner', 'arrival-refused',
                      'arrival-progress-timeout', 'arrival-readiness', 'arrival-first-section',
                      'arrival-second-section'):
            reason = 'campaign-draft-original-inspect-' + stage
            for count in (at - 1, at, at + 1):
                with self.subTest(stage=stage, count=count):
                    progress = visit.Progress()
                    progress.phases = list(visit.PHASES[:count])
                    progress.reason = reason
                    receipt = visit.result(pins, progress, passed=False)
                    self.assertEqual(receipt['reason'], reason if count == at else 'receipt')
                    if count == at:
                        self.assertEqual(visit.validate_result(receipt, pins, 1).reason, reason)
                    else:
                        with self.assertRaises(RuntimeError):
                            visit.validate_result(dict(receipt, reason=reason), pins, 1)

    def test_post_draft_tree_and_editor_diagnostics_are_confined_to_original_save(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        at = visit.PHASES.index('campaign-draft-created') + 1
        for reason in ('campaign-draft-tree-recheck-content', 'campaign-draft-tree-document',
                       'campaign-draft-original-facts', 'campaign-draft-original-save-control',
                       'campaign-draft-original-review-arrival-timeout',
                       'campaign-draft-original-review-arrival-binding',
                       'campaign-draft-original-review-arrival-document',
                       'campaign-draft-original-review-arrival-registration',
                       'campaign-draft-original-review-arrival-section',
                       'campaign-draft-original-review-arrival-presentation',
                       'campaign-draft-original-review-arrival-no-signal-timeout',
                       'campaign-draft-original-review-arrival-progress-timeout',
                       'campaign-draft-original-review-arrival-presentation-timeout',
                       'campaign-draft-original-review-arrival-read-timeout',
                       'campaign-draft-original-review-arrival-position-timeout',
                       'campaign-draft-original-review-arrival-refused',
                       'campaign-draft-original-save-arrival-editor',
                       'campaign-draft-original-save-arrival-file-section',
                       'campaign-draft-original-save-arrival-heading',
                       'campaign-draft-original-save-arrival-editor-heading',
                       'campaign-draft-original-save-arrival-file-heading',
                       'campaign-draft-original-save-arrival-flat-count',
                       'campaign-draft-original-save-arrival-invalid-child',
                       'campaign-draft-original-save-arrival-children',
                       'campaign-draft-original-save-arrival-recheck',
                       'campaign-draft-original-save-arrival-teardown'):
            with self.subTest(reason=reason):
                for count in (at - 1, at, at + 1):
                    progress = visit.Progress()
                    progress.phases = list(visit.PHASES[:count])
                    progress.reason = reason
                    receipt = visit.result(pins, progress, passed=False)
                    self.assertEqual(receipt['reason'], reason if count == at else 'receipt')
                    if count == at:
                        self.assertEqual(visit.validate_result(receipt, pins, 1).reason, reason)
                    else:
                        with self.assertRaises(RuntimeError):
                            visit.validate_result(dict(receipt, reason=reason), pins, 1)

    def test_child_read_reasons_validate_only_at_the_original_save(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        expected = visit.PHASES.index('campaign-draft-created') + 1
        for detail in (
            'count-invalid', 'count-read', 'count-changed', 'child-missing', 'child-read',
            'edge-stale', 'edge-read', 'role-invalid', 'role-read', 'state-invalid', 'state-read',
            'presentation-read',
        ):
            for action, count in (
                ('save', expected), ('save', expected - 1), ('save', expected + 1),
                ('review', expected), ('inspect', visit.PHASES.index('campaign-file-bound') + 1),
            ):
                with self.subTest(detail=detail, action=action, count=count):
                    progress = visit.Progress()
                    progress.phases = list(visit.PHASES[:count])
                    reason = f'campaign-draft-original-{action}-arrival-children-{detail}'
                    progress.reason = reason
                    receipt = visit.result(pins, progress, passed=False)
                    if action == 'save' and count == expected:
                        self.assertEqual(receipt['reason'], reason)
                        self.assertEqual(visit.validate_result(receipt, pins, 1).reason, reason)
                    else:
                        self.assertEqual(receipt['reason'], 'receipt')
                        with self.assertRaises(RuntimeError):
                            visit.validate_result(dict(receipt, reason=reason), pins, 1)

    def test_precise_save_structure_reasons_do_not_validate_for_other_actions(self):
        pins = SimpleNamespace(fields=lambda: {'syntheticPin': 'a' * 64})
        for action, phase in (('review', 'campaign-draft-created'), ('inspect', 'campaign-file-bound')):
            for detail in ('editor-heading', 'file-heading', 'flat-count', 'invalid-child'):
                with self.subTest(action=action, detail=detail):
                    progress = visit.Progress()
                    progress.phases = list(visit.PHASES[:visit.PHASES.index(phase) + 1])
                    reason = f'campaign-draft-original-{action}-arrival-{detail}'
                    progress.reason = reason
                    receipt = visit.result(pins, progress, passed=False)
                    self.assertEqual(receipt['reason'], 'receipt')
                    with self.assertRaises(RuntimeError):
                        visit.validate_result(dict(receipt, reason=reason), pins, 1)



@unittest.skipUnless(sys.platform == 'linux', 'The installed journey uses a disposable Linux service.')
class FirstWordCopyTreeReceiptControls(unittest.TestCase):
    def test_tree_diagnostics_require_the_exact_first_copy_receipt(self):
        for mode in (None, 'word-copy'):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            progress = visit.Progress(mode)
            bound = visit.WORD_PHASES.index('word-copy-packet-bound') + 1
            for stage in ('reader', 'details', 'panel', 'cancel-opener', 'cancel-result', 'save', 'check'):
                for guard in ('acquisition', 'recheck', 'projection', 'ancestry', 'document', 'extra-window-hidden',
                              'extra-window-showing', 'unknown'):
                    reason = f'word-copy-tree-{stage}-{guard}'
                    for length in (bound - 1, bound, bound + 1):
                        progress.phases = list(progress.expected[:length])
                        progress.reason = reason
                        with self.subTest(mode=mode, reason=reason, length=length):
                            report = visit.result(pins, progress, passed=False)
                            accepted = mode == 'word-copy' and length == bound and stage not in ('save', 'check') and guard != 'unknown'
                            self.assertEqual(report['reason'], reason if accepted else 'receipt')
                            if accepted:
                                visit.validate_result(report, pins, 1)
                            else:
                                with self.assertRaises(RuntimeError):
                                    visit.validate_result(dict(report, reason=reason), pins, 1)
            progress.phases = list(progress.expected[:bound])
            progress.reason = 'campaign-tree'
            visit.validate_result(visit.result(pins, progress, passed=False), pins, 1)

    def test_confirmation_reasons_require_exact_first_word_copy_prefix(self):
        reasons = ['setup', 'event-timeout', 'owner', 'document', 'evidence', 'read-timeout', 'teardown']
        reasons.extend('event-timeout-' + stage for stage in (
            'dispatch', 'no-gain', 'queued', 'missing-source', 'prior-confirmation',
            'state-unavailable', 'defunct', 'unfocused', 'invisible', 'not-showing',
            'text-unavailable', 'wording', 'ancestry',
        ))
        reasons.extend('event-timeout-' + terminal for terminal in (
            'opener-only', 'reader-pending', 'reader-retry', 'reader-unavailable',
            'reader-confirmed-unfocused', 'reader-confirmed-focused',
            'terminal-loop-before', 'terminal-removal', 'terminal-loop-after',
            'terminal-session', 'terminal-snapshot', 'terminal-owner',
            'terminal-opener-identity', 'terminal-opener-visibility', 'terminal-member',
            'terminal-heading', 'terminal-reader-owner', 'terminal-file-label',
            'terminal-feedback-identity', 'terminal-feedback-visibility', 'terminal-focus',
        ))
        guards = ('acquisition', 'roots', 'traversal', 'forward-parent', 'embedding', 'attributes',
                  'relations', 'selection', 'child-count', 'recheck', 'projection', 'ancestry', 'document',
                  'extra-window-hidden', 'extra-window-showing')
        reasons.extend(stage + '-' + guard for stage in ('read', 'navigation') for guard in guards)
        reasons.extend((
            'document-initial-absent', 'document-initial-changed',
            *(f'document-{edge}-{guard}' for edge in ('before', 'after')
              for guard in ('role', 'visibility', 'parent', 'application', 'owner')),
            'document-ancestry-detached', 'document-ancestry-cycle', 'document-ancestry-nested',
            'document-ancestry-depth', 'document-final-changed',
        ))
        reasons.extend(f'visibility-{boundary}-{surface}-{state}'
                       for boundary in ('setup', 'dispatch', 'event')
                       for surface in ('frame', 'document')
                       for state in ('absent', 'defunct', 'not-visible', 'not-showing'))
        for mode in (None, 'word-copy'):
            pins = SimpleNamespace(variant=mode, fields=lambda: {'syntheticPin': 'a' * 64})
            progress = visit.Progress(mode)
            bound = visit.WORD_PHASES.index('word-copy-packet-bound') + 1
            for length in (bound - 1, bound, bound + 1):
                progress.phases = list(progress.expected[:length])
                for suffix in [*reasons, 'unknown', 'save-relations', 'document-save-owner', 'document-after-unknown',
                                          'event-timeout-native-value', 'event-timeout-ancestry-extra',
                                          'event-timeout-terminal-private', 'terminal-owner']:
                    reason = 'word-copy-confirm-' + suffix
                    progress.reason = reason
                    with self.subTest(mode=mode, length=length, reason=reason):
                        report = visit.result(pins, progress, passed=False)
                        accepted = mode == 'word-copy' and length == bound and suffix in reasons
                        self.assertEqual(report['reason'], reason if accepted else 'receipt')
                        if accepted:
                            visit.validate_result(report, pins, 1)
                        else:
                            with self.assertRaises(RuntimeError):
                                visit.validate_result(dict(report, reason=reason), pins, 1)

    def test_terminal_confirmation_refuses_reordered_or_duplicate_observations(self):
        pins = SimpleNamespace(variant='word-copy', fields=lambda: {'syntheticPin': 'a' * 64})
        progress = visit.Progress('word-copy')
        bound = visit.WORD_PHASES.index('word-copy-packet-bound') + 1
        progress.phases = list(progress.expected[:bound])
        progress.reason = 'word-copy-confirm-event-timeout-terminal-focus'
        report = visit.result(pins, progress, passed=False)
        visit.validate_result(report, pins, 1)
        for observations in (
            [*progress.phases[:-3], progress.phases[-2], progress.phases[-3], progress.phases[-1]],
            [*progress.phases[:-2], progress.phases[-3], progress.phases[-1]],
        ):
            with self.assertRaises(RuntimeError):
                visit.validate_result(dict(report, observations=observations), pins, 1)

    def test_first_copy_tree_failure_survives_later_window_retirement_failure(self):
        from installed_campaign_cv_window import FirstCopyTreeFailure

        desktop, app = MagicMock(), Mock()
        desktop.__enter__.return_value = desktop
        launched = desktop.launch.return_value
        launched.__enter__.return_value = app
        launched.__exit__.side_effect = visit.windows.WindowFailure('application-retirement')
        desktop.__exit__.side_effect = visit.windows.WindowFailure('window-manager-retirement')
        first = FirstCopyTreeFailure('details', 'recheck')
        with patch.object(visit.windows, 'Desktop', return_value=desktop), self.assertRaises(FirstCopyTreeFailure) as caught:
            visit.app_session('launcher', 'digest', Mock(), Mock(side_effect=first))
        self.assertIs(caught.exception, first)
        app.close.assert_not_called()
        launched.__exit__.assert_called_once()
        desktop.__exit__.assert_called_once()


if __name__ == '__main__':
    unittest.main()
