"""Inert checks of the journey's input guards and closed sequence."""
import unittest

from visit import FRAMES, PHASES, OUTCOMES, activate, enter_settings, visit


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
