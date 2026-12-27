"""Inert checks of the journey's input guards and closed sequence."""
import unittest
import json
import subprocess

from visit import (FRAMES, PHASES, OUTCOMES, MOTIVATIONS, WARNING, WARNING_SELECTOR,
                   absent, activate, enter_settings, exact, expression, visit)


class Refused(Exception):
    pass


class RecordingWindow:
    def __init__(self, *, stop=None, focus_state=2):
        self.stop = stop
        self.focus_state = focus_state
        self.calls = []
        self.keys = []
        self.frames = []
        self.phases = []
        self.clicks = []

    def require(self, value, label):
        if not value:
            raise Refused(label)

    def read(self, expression):
        self.calls.append(expression)
        if '? 2 : 0' in expression:
            return self.focus_state
        if 'getBoundingClientRect().top < 0' in expression:
            return 2
        return True

    def wait(self, expression, label):
        self.calls.append(expression)
        if label == self.stop:
            raise Refused(label)

    def key(self, key):
        self.keys.append(key)

    def phase(self, phase):
        self.phases.append(phase)

    def click(self, expression):
        self.clicks.append(expression)

    def frame(self, name, expression):
        self.frames.append(name)
        self.calls.append(expression)


class NavigationTests(unittest.TestCase):
    def test_actual_javascript_predicates_reject_missing_and_duplicate_matches(self):
        # Node parses only this test's fixed stub and the imported checked-in expressions.
        # It never evaluates user, page, or network text.
        predicates = [exact(WARNING_SELECTOR, WARNING), absent(WARNING_SELECTOR, WARNING),
                      exact('p', MOTIVATIONS[1]), absent('p', MOTIVATIONS[1])]
        stub = '''
let n = 0;
const app = { contains: () => true, querySelectorAll: selector => Array.from({length: n}, () => ({
  isConnected: true, closest: () => null, getClientRects: () => [1],
  textContent: selector === 'p' ? TEXT : WARNING
})) };
const document = { querySelector: () => app, hasFocus: () => true, activeElement: {}, body: {} };
const window = { choiceVisit: { inspect: () => ({failed:false}) } };
const getComputedStyle = () => ({visibility:'visible',display:'block'});
'''.replace('TEXT', json.dumps(MOTIVATIONS[1])).replace('WARNING', json.dumps(WARNING))
        calculations = ','.join(expression(predicate) for predicate in predicates)
        source = stub + '\nconst rows=[]; for (n of [0,1,2]) rows.push([' + calculations + ']);\n' \
                 + 'process.stdout.write(JSON.stringify(rows));\n'
        result = subprocess.run(['node'], input=source, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(result.stdout), [[False, True, False, True],
                                                    [True, False, True, False],
                                                    [False, False, False, False]])

    def test_recorded_journey_uses_zero_count_for_absence_and_single_warning_for_refusal(self):
        for changed in (False, True):
            ui = RecordingWindow()
            visit(ui, changed, False, False)
            calls = '\n'.join(ui.calls)
            self.assertIn(f'matches("p", {json.dumps(MOTIVATIONS[1])},', calls)
            self.assertIn(f'matches("p", {json.dumps(MOTIVATIONS[2])},', calls)
            self.assertIn(absent(WARNING_SELECTOR, WARNING), calls)
            if changed:
                self.assertIn(exact(WARNING_SELECTOR, WARNING), calls)

    def test_comparison_outcomes_and_exact_single_release_order(self):
        for changed, original, expected in (
            (True, False, OUTCOMES[0]), (False, False, OUTCOMES[1]),
            (True, True, OUTCOMES[2]), (False, True, OUTCOMES[3]),
        ):
            with self.subTest(changed=changed, original=original):
                ui = RecordingWindow()
                self.assertEqual(visit(ui, changed, False, original), expected)
                self.assertEqual(tuple(ui.frames), FRAMES)
                self.assertEqual(tuple(ui.phases), PHASES)
                releases = [call for call in ui.calls if call.startswith('window.choiceVisit.release')]
                self.assertEqual(releases, ['window.choiceVisit.releaseCurrent()', 'window.choiceVisit.releaseEarlier()'])
                self.assertFalse(ui.clicks)

    def test_pointer_requires_own_unobscured_settings_before_click(self):
        ui = RecordingWindow()
        enter_settings(ui, pointer=True, waiting=True)
        self.assertEqual(len(ui.clicks), 1)
        self.assertIn('!focused(', ui.clicks[0])
        self.assertIn('unobscured(', ui.clicks[0])
        self.assertIn('.agent-session', ui.clicks[0])
        self.assertEqual(ui.keys, ['Return'])

    def test_unsettled_current_reply_refuses_before_releasing_earlier(self):
        ui = RecordingWindow(stop='current-reply-result')
        with self.assertRaisesRegex(Refused, '^current-reply-result$'):
            visit(ui, True, False, False)
        self.assertIn('window.choiceVisit.releaseCurrent()', ui.calls)
        self.assertNotIn('window.choiceVisit.releaseEarlier()', ui.calls)
        self.assertNotIn('current-result', ui.frames)
        self.assertNotIn('settings-second', ui.phases)

    def test_focus_loss_and_exhaustion_never_send_return(self):
        for state, keys in ((0, []), (1, ['Tab', 'Tab'])):
            with self.subTest(state=state):
                ui = RecordingWindow(focus_state=state)
                with self.assertRaisesRegex(Refused, '^guarded-action$'):
                    activate(ui, 'someControl', 'guarded-action', limit=2)
                self.assertEqual(ui.keys, keys)

    def test_invalid_case_refuses_before_visiting_today(self):
        ui = RecordingWindow()
        with self.assertRaisesRegex(Refused, '^invalid-visit-case$'):
            visit(ui, 1, False, False)
        self.assertFalse(ui.calls or ui.keys or ui.phases)
