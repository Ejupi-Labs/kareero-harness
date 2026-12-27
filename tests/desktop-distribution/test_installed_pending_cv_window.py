"""Inert checks for the installed pending Word journey."""

import contextlib
import sys
import unittest
from unittest.mock import Mock, patch

from test_installed_panta_cv_window import cv, driver, history, load


# Use the same inert desktop surface as the confirmed Panta controls. Only
# the installed comparison imports the real desktop and accessibility stack.
with patch.dict(sys.modules, {'installed_sourced_cv_window': cv,
                              'installed_panta_cv_history': history,
                              'installed_panta_cv_window': driver}):
    subject = load('installed_pending_cv_window')


class PendingWindowTests(unittest.TestCase):
    def test_pending_requires_specific_feedback_and_no_saved_or_review_controls(self):
        button = {'states': {'VISIBLE', 'ENABLED'}}
        rows = [{'values': []}]
        def controls(_rows, name, _roles, **_kwargs):
            return [button] if name == 'Check this file save' else []
        with patch.object(subject.history, 'after_heading', return_value=(None, rows)), \
             patch.object(subject.cv, 'named_controls', side_effect=controls), \
             patch.object(subject.cv, 'text_values', return_value=[]), \
             patch.object(subject.cv, 'exact_value', return_value={}) as exact:
            self.assertIs(subject.pending_details(rows, 'pending-cv-check', cold=True, checked=True), button)
        self.assertIn('Revision 3. No saved file was confirmed. You can check it again.',
                      [call.args[1] for call in exact.call_args_list])
        with patch.object(subject.history, 'after_heading', return_value=(None, rows)), \
             patch.object(subject.cv, 'named_controls', side_effect=controls), \
             patch.object(subject.cv, 'text_values', return_value=['Saved file version synthetic']):
            with self.assertRaises(subject.cv.CheckFailure):
                subject.pending_details(rows, 'pending-cv-check')

    def test_prepare_one_save_inside_reservation_and_retire_before_mark(self):
        events = []
        window = Mock()
        window.snapshot.return_value = []
        window.client.return_value = (0, 0, 600, 480)
        window.key.side_effect = lambda key, reason: events.append(('key', key))
        button = {'states': {'FOCUSED'}}

        @contextlib.contextmanager
        def reserve():
            events.append('reserved')
            yield
            events.append('retired')

        def mark(name):
            events.append(name)

        with patch.object(subject.panta, 'enter_agent'), patch.object(subject.panta, 'save_order'), \
             patch.object(subject.panta, 'save_wording'), patch.object(subject.cv, 'grant'), \
             patch.object(subject.cv, 'read_draft'), patch.object(subject.cv, 'reveal_focused'), \
             patch.object(subject.cv, 'activate'), patch.object(subject.cv, 'wait_details', return_value=[]), \
             patch.object(subject.cv, 'arrived_named'), patch.object(subject.history, 'reviewed_file', return_value=button), \
             patch.object(subject.cv, 'exact_value', return_value=button), patch.object(subject.cv, 'in_view', return_value=True), \
             patch.object(subject, 'pending_details', return_value=button):
            subject.prepare(window, {}, mark, reserve)
        self.assertEqual([row for row in events if isinstance(row, tuple)], [('key', 'Return')])
        self.assertLess(events.index('reserved'), events.index(('key', 'Return')))
        self.assertLess(events.index(('key', 'Return')), events.index('agent-file-unconfirmed'))
        self.assertLess(events.index('retired'), events.index('agent-reservation-retired'))

    def test_changed_focus_refuses_before_save_and_retires(self):
        events = []
        window = Mock()
        window.snapshot.return_value = []
        button = {'states': {'FOCUSED'}}

        @contextlib.contextmanager
        def reserve():
            try:
                yield
            finally:
                events.append('retired')

        with patch.object(subject.panta, 'enter_agent'), patch.object(subject.panta, 'save_order'), \
             patch.object(subject.panta, 'save_wording'), patch.object(subject.cv, 'grant'), \
             patch.object(subject.cv, 'read_draft'), patch.object(subject.cv, 'reveal_focused'), \
             patch.object(subject.cv, 'activate'), patch.object(subject.cv, 'wait_details', return_value=[]), \
             patch.object(subject.cv, 'arrived_named'), patch.object(subject.history, 'reviewed_file', side_effect=[button, {'states': set()}]), \
             patch.object(subject.cv, 'exact_value', return_value=button), patch.object(subject.cv, 'in_view', return_value=True):
            with self.assertRaises(subject.cv.CheckFailure):
                subject.prepare(window, {}, lambda _: None, reserve)
        window.key.assert_not_called()
        self.assertEqual(events, ['retired'])

    def test_reopen_checks_once_and_preserves_return(self):
        window = Mock()
        window.snapshot.return_value = []
        button = {'states': {'FOCUSED'}}
        marks = []
        with patch.object(subject.panta, 'open_goal'), patch.object(subject.panta, 'enter_current_direct'), \
             patch.object(subject.cv, 'grant'), patch.object(subject.cv, 'activate') as activate, \
             patch.object(subject.cv, 'read_draft'), patch.object(subject.cv, 'verify_draft'), \
             patch.object(subject.cv, 'wait_details', return_value=[]), patch.object(subject.cv, 'focus_named') as focus, \
             patch.object(subject.cv, 'arrived_named'), \
             patch.object(subject.cv, 'in_view', return_value=True), \
             patch.object(subject.cv, 'named_controls', side_effect=lambda _tree, name, _roles, **_kw: [button] if name == 'Back to document preparation' else []), \
             patch.object(subject, 'pending_details', return_value=button) as details:
            subject.reopen(window, {}, marks.append)
        window.key.assert_called_once_with('Return', 'pending-cv-check')
        activate.assert_not_called()
        focus.assert_any_call(window, 'Back to document preparation', subject.cv.BUTTONS, 'pending-cv-check', reverse=True)
        self.assertTrue(any(call.kwargs.get('checked') for call in details.call_args_list))
        self.assertEqual(marks, ['pending-goal-opened', 'pending-draft-verified', 'pending-file-checked'])

    def test_packet_sibling_is_not_the_editor_back_action(self):
        window = Mock()
        window.snapshot.return_value = []
        button = {'states': {'FOCUSED'}}
        with patch.object(subject.panta, 'open_goal'), patch.object(subject.panta, 'enter_current_direct'), \
             patch.object(subject.cv, 'grant'), patch.object(subject.cv, 'read_draft'), \
             patch.object(subject.cv, 'verify_draft'), patch.object(subject.cv, 'wait_details', return_value=[]), \
             patch.object(subject.cv, 'focus_named') as focus, patch.object(subject.cv, 'in_view', return_value=True), \
             patch.object(subject.cv, 'named_controls', side_effect=lambda _tree, name, _roles, **_kw: [button] if name == 'Back to packet' else []), \
             patch.object(subject, 'pending_details', return_value=button):
            with self.assertRaises(subject.cv.CheckFailure):
                subject.reopen(window, {}, lambda _: None)
        self.assertFalse(any(call.args[1] == 'Back to packet' for call in focus.call_args_list))


if __name__ == '__main__':
    unittest.main()
