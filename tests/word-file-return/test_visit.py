"""Inert controls for the two physical Campaign file-return journeys."""
from copy import deepcopy
import unittest
from unittest.mock import Mock, call, patch

import visit


class JourneyTests(unittest.TestCase):
    def test_exact_two_owned_routes_and_one_explicit_file_action(self):
        for phase in ('direct', 'agent'):
            for pointer in (False, True):
                with self.subTest(phase=phase, pointer=pointer):
                    ui = Mock()
                    trace = []
                    key = {'goalId': 'goal', 'campaignId': 'campaign', 'assessmentId': 'assessment',
                           'draftId': 'draft', 'revision': 2, 'operationId': 'operation',
                           'reviewDigest': 'digest', 'fileVersionId': 'file'}
                    def activate(_ui, button, label, **options):
                        trace.append(('activate', label, button, options))
                    def capture(_ui, name, *conditions, **_):
                        trace.append(('frame', name, conditions))
                    with (patch.object(visit, 'identity', return_value=key),
                          patch.object(visit, 'activate', side_effect=activate),
                          patch.object(visit, 'focus'), patch.object(visit, 'wait'),
                          patch.object(visit, 'require'), patch.object(visit, 'frame', side_effect=capture)):
                        self.assertEqual(visit.visit(ui, phase, pointer), visit.OUTCOMES[phase])
                    frames = [entry[1] for entry in trace if entry[0] == 'frame']
                    self.assertEqual(tuple(frames), visit.FRAMES[phase])
                    actions = [entry for entry in trace if entry[0] == 'activate']
                    pointer_actions = [entry for entry in actions if entry[3].get('pointer')]
                    self.assertEqual(len(pointer_actions), visit.POINTERS[phase] if pointer else 0)
                    named = [entry[1] for entry in actions]
                    self.assertEqual(named.count('review'), 1 if phase == 'direct' else 0)
                    self.assertEqual(named.count('save'), 1 if phase == 'direct' else 0)
                    self.assertEqual(named.count('check'), 1 if phase == 'agent' else 0)
                    self.assertLess(named.index('goal'), named.index('packet'))
                    self.assertIn('Open saved CV draft', ''.join(entry[2] for entry in actions))
                    decision = [entry for entry in trace if entry[0] == 'frame'][-2:]
                    self.assertTrue(all('peer.' in ' '.join(entry[2]) for entry in decision))

    def test_keyboard_and_pointer_share_pinned_single_activation(self):
        for pointer in (False, True):
            ui = Mock()
            ui.read.return_value = 41
            ui.settle.return_value = {'state': 'ready', 'identity': 42}
            with patch.object(visit, 'focus', return_value=42):
                visit.activate(ui, 'theButton', 'decision', guard='exactOwner', exact_edges=True, pointer=pointer)
            if pointer:
                ui.key.assert_called_once_with('shift+Tab')
                ui.click.assert_called_once()
                self.assertIn('theButton', ui.click.call_args.args[0])
                self.assertIn('exactOwner', ui.click.call_args.args[1])
            else:
                ui.key.assert_called_once()
                self.assertEqual(ui.key.call_args.args, ('Return',))
                self.assertIn('exactOwner', ui.key.call_args.kwargs['pinned'])
                ui.click.assert_not_called()

    def test_decisions_require_owned_unique_complete_visible_description(self):
        recovery = visit.decision('target', visit.RECOVERY)
        for term in ('aria-describedby', 'ids.length !== 1', "querySelectorAll('[id]')", 'inView(nodes[0])',
                     'parentElement?.contains', 'unobscured(button)', 'outlineWidth', 'scrollWidth', 'scrollX === 0',
                     visit.RECOVERY):
            self.assertIn(term, recovery)
        save = visit.save_decision('target', 'Reviewed revision 2. File not yet saved.')
        self.assertIn('data-cv-text', save)
        self.assertIn('reviewed-revision', save)
        self.assertNotIn('data-cv-focus', save)
        for term in ('aria-labelledby', 'campaign-cv-save-document', 'campaign-cv-reviewed-revision',
                     'inView(description)', 'unobscured(button)', 'outlineWidth', 'scrollWidth'):
            self.assertIn(term, save)

    def test_guards_bind_each_counter_and_the_complete_identity(self):
        values = {'goalId': 'one', 'campaignId': 'two', 'assessmentId': 'three', 'draftId': 'four',
                  'revision': 2, 'operationId': 'five', 'reviewDigest': 'six', 'fileVersionId': 'seven'}
        guard = visit.review_state('agent', 0, 0, 1, 'check-confirmed', values)
        for key in values:
            self.assertIn('peer.identity["' + key + '"]', guard)
        for term in ('peer.draftReads === 2', 'peer.reviews === 0', 'peer.saves === 0',
                     'peer.checks === 1', 'check-confirmed', 'Object.keys(peer.identity || {}).length === 8'):
            self.assertIn(term, guard)
        self.assertNotEqual(guard, visit.review_state('agent', 0, 0, 0, 'none', deepcopy(values)))

    def test_mismatched_phase_or_identity_stops_before_input(self):
        ui = Mock()
        def require(value, label):
            if not value:
                raise ValueError(label)
        ui.require.side_effect = require
        with self.assertRaisesRegex(ValueError, 'invalid-case'):
            visit.visit(ui, 'other', False)
        ui.key.assert_not_called(); ui.click.assert_not_called()
        ui.read.return_value = {'goalId': 'other'}
        with self.assertRaisesRegex(ValueError, 'identity'):
            visit.identity(ui)
        ui.key.assert_not_called(); ui.click.assert_not_called()


if __name__ == '__main__':
    unittest.main()
