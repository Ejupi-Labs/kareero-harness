"""Offline controls for the real Settings return and selected application label."""

import unittest
from unittest.mock import Mock, call

import choice_settings as visit
from choice_packet import CHANGED_CHOICE
from installed_inbox_check import CheckFailure
from installed_inbox_receipts import GOAL, OTHER_GOAL
from test_choice_packet import FIRST, SECOND, VIEWPORT, agent_rows, row


def agent(version=2, goal=GOAL, focused=True):
    return [row('Settings', 'push button', focused=focused), row('Agent session', 'heading'),
            row(goal), *agent_rows(version)]


def settings():
    return [row('Settings', 'heading', focused=True)] + [
        row(name, 'push button') for name in ('Connections', 'Portal passwords', 'Career documents',
                                              'Kareero Companion', 'Back')]


def window_for(after, final=None):
    window = Mock()
    window.client.return_value = VIEWPORT
    back = settings()
    back[0]['states'].discard('FOCUSED')
    back[-1]['states'].add('FOCUSED')
    window.snapshot.side_effect = [agent(), back, final if final is not None else after]
    pending = iter((settings(), after))

    def observe(predicate, reason):
        rows = next(pending)
        if not predicate(rows):
            raise CheckFailure(reason)
        return rows

    window.wait.side_effect = observe
    return window


class SettingsReturnControls(unittest.TestCase):
    def test_selected_packet_survives_without_activating_the_packet_or_a_second_choice(self):
        window = window_for(agent())
        marks = []
        visit.settings_return(window, FIRST, SECOND, marks.append)
        self.assertEqual(marks, ['settings-opened', 'same-agent-choice-restored'])
        self.assertEqual(window.key.call_args_list, [call('Return', 'choice-settings-open'),
                                                      call('Return', 'choice-settings-return')])
        self.assertEqual([args.args[0] for args in window.focus.call_args_list], ['Settings', 'Back'])
        window.return_focus.assert_called_once_with('Settings')

    def test_a_missing_version_changed_choice_or_moved_focus_cannot_be_credited(self):
        for rows in (agent(1), agent(None), agent(goal=OTHER_GOAL), agent(focused=False),
                     agent() + [row(CHANGED_CHOICE)], agent() + [row('Settings', 'push button', focused=True)]):
            for after, final in ((rows, agent()), (agent(), rows)):
                marks = []
                window = window_for(after, final)
                with self.assertRaises(CheckFailure):
                    visit.settings_return(window, FIRST, SECOND, marks.append)
                self.assertEqual(marks, ['settings-opened'])
                self.assertEqual(window.key.call_count, 2)

    def test_a_foreign_reference_cannot_start_the_settings_visit(self):
        window = window_for(agent())
        with self.assertRaises(CheckFailure):
            visit.settings_return(window, SECOND, FIRST, self.fail)
        window.key.assert_not_called()


if __name__ == '__main__':
    unittest.main()
