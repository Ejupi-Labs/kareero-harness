"""Inert controls for the two physical Campaign file-return journeys."""
from copy import deepcopy
import subprocess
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

    def test_compact_agent_pointer_captures_focused_check_before_the_approach(self):
        ui = Mock(width=600, height=480, zoom=200)
        trace = []
        with (patch.object(visit, 'identity', return_value={}),
              patch.object(visit, 'activate', side_effect=lambda *args, **kwargs: trace.append(('old', args[2]))),
              patch.object(visit, 'focus', return_value=42), patch.object(visit, 'wait'),
              patch.object(visit, 'require'),
              patch.object(visit, 'frame', side_effect=lambda *args, **kwargs: trace.append(('frame', args[1]))),
              patch.object(visit, 'approach_check', side_effect=lambda *args: trace.append(('approach', args[-1])))):
            self.assertEqual(visit.visit(ui, 'agent', True), visit.OUTCOMES['agent'])
        self.assertEqual(trace[-3:], [('frame', 'check-decision'), ('approach', 42), ('frame', 'confirmed')])
        self.assertNotIn(('old', 'check'), trace)

    def test_exact_focused_pin_precedes_reverse_and_pointer_and_failed_approach_never_clicks(self):
        for failure in (False, True):
            with self.subTest(failure=failure):
                ui = Mock()
                before = {'state': 'ready', 'pin': {'target': 42, 'owner': 17, 'label': 12, 'selection': [None, 0, None, 0],
                                                  'ledger': '{}'}}
                ui.read.return_value = before
                ui.require.side_effect = lambda value, label: None if value else self.fail(label)
                stable = {'state': 'ready', 'edge': 'fits'}
                if failure:
                    ui.approach_check.side_effect = ValueError('check-approach-owner')
                    with self.assertRaisesRegex(ValueError, 'check-approach-owner'):
                        visit.approach_check(ui, 'theButton', 'currentLedger', 42)
                    ui.click.assert_not_called()
                else:
                    ui.approach_check.return_value = stable
                    visit.approach_check(ui, 'theButton', 'currentLedger', 42)
                    self.assertEqual(ui.click.call_args.args[1:], (ui.approach_check.call_args.args[0], stable))
                ui.key.assert_not_called()
                focused_probe, expected, continuity = ui.approach_check.call_args.kwargs['reverse']
                self.assertEqual(expected, before)
                self.assertIn('focused(button)', focused_probe)
                self.assertIn('if (true) return', continuity)
                proof = ui.approach_check.call_args.args[0]
                for term in ('wording-check', 'Check saved CV wording', 'currentLedger', 'pin.ledger',
                             'pin.owner', 'pin.selection', visit.RETAINED, 'elementFromPoint'):
                    self.assertIn(term, proof)

    def test_rounded_decision_probes_painted_interiors_and_detects_obscured_sides(self):
        source = """
const assert = require('node:assert/strict');
let innerHeight = 100;
const button = {contains: value => value === button};
const corners = {borderTopLeftRadius:'12px', borderTopRightRadius:'12px',
  borderBottomLeftRadius:'12px', borderBottomRightRadius:'12px'};
const getComputedStyle = () => corners;
const obscurer = {};
let covered = () => false;
const r = [10, 10, 90, 50];
const document = {elementFromPoint(x, y) {
  if (covered(x, y)) return obscurer;
  if (x < 10 || x >= 90 || y < 10 || y >= Math.min(innerHeight, 50)) return null;
  const dx = Math.max(22 - x, x - 78, 0), dy = Math.max(22 - y, y - 38, 0);
  return dx * dx + dy * dy <= 144 ? button : null;
}};
HIT_TEST
assert.equal(document.elementFromPoint(11, 11), null);
assert.equal(clear(button, r), true);
for (const test of [
  (x, y) => x < 12 && y === 30,
  (x, y) => x > 88 && y === 30,
  (x, y) => x === 50 && y < 12,
  (x, y) => x === 50 && y > 48,
]) {
  covered = test;
  assert.equal(clear(button, r), false);
}
innerHeight = 18;
covered = () => false;
assert.equal(clear(button, r), true);
covered = (x, y) => x === 50 && y > 16;
assert.equal(clear(button, r), false);
corners.borderTopLeftRadius = 'malformed';
assert.equal(clear(button, r), false);
"""
        source = source.replace('HIT_TEST', visit.APPROACH_HIT_TEST)
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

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
