"""Inert tests of the saved-document heading checks."""

import unittest
from unittest.mock import Mock

import choice_headings as subject
from installed_inbox_check import CheckFailure


def row(name, role, y, *, focus=False, description=''):
    return {'name': name, 'text': name, 'role': role, 'states': {'VISIBLE', 'SHOWING'} | ({'FOCUSED'} if focus else set()),
            'description': description, 'rect': (10, y, 150, 20)}


class HeadingTests(unittest.TestCase):
    def test_exact_focused_heading_visible_distinct_preceding_label(self):
        label = 'Version 2 · Latest saved'
        rows = [row(label, 'text', 20), row('CV', 'heading', 45, focus=True, description=label)]
        viewport = (0, 0, 600, 480)
        self.assertTrue(subject.heading_visible(rows, viewport, 'CV', label))
        doubled = label + ' ' + label
        self.assertTrue(subject.heading_visible([rows[0], row('CV', 'heading', 45, focus=True, description=doubled)],
                                               viewport, 'CV', label))
        for changed in ([row(label, 'text', 20), row('CV', 'heading', 45, description=label)],
                        [row(label, 'text', 20), row('CV', 'heading', 45, focus=True, description='Version 1 · Earlier copy')],
                        [row('CV', 'heading', 45, focus=True, description=label)],
                        [row('CV', 'heading', 45, focus=True, description=doubled)],
                        [row(label, 'text', 20), row('CV', 'heading', 45, focus=True, description=label + ' Version 1 · Earlier copy')],
                        [row(label, 'text', 20), row('CV', 'heading', 45, focus=True, description=doubled + ' extra')],
                        [row(label, 'text', 20), row(label, 'text', 21), row('CV', 'heading', 45, focus=True, description=label)],
                        [row(label, 'text', 500), row('CV', 'heading', 45, focus=True, description=label)]):
            self.assertFalse(subject.heading_visible(changed, viewport, 'CV', label))

    def test_keyboard_actions_and_latest_earlier_context(self):
        for version, latest in ((2, True), (1, False)):
            label = f"Version {version} · {'Latest saved' if latest else 'Earlier copy'}"
            window = Mock()
            window.client.return_value = (0, 0, 600, 480)
            window.snapshot.side_effect = [[{'name': action, 'role': 'button',
                'states': {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSED'}, 'rect': (10, 10, 100, 20)}]
                for action in ('Read CV', 'Read cover letter')]
            def wait(predicate, reason, seconds):
                title = 'CV' if reason == 'choice-cv-heading' else 'Cover letter'
                rows = [row(label, 'text', 20), row(title, 'heading', 45, focus=True, description=label)]
                self.assertTrue(predicate(rows))
                return rows
            window.wait.side_effect = wait
            subject.read_headings(window, version, latest)
            self.assertEqual([call.args[0] for call in window.focus.call_args_list], ['Read CV', 'Read cover letter'])
            self.assertEqual([call.args[0] for call in window.key.call_args_list], ['Return', 'Return'])

    def test_refuses_invalid_version_and_inactive_control(self):
        window = Mock()
        with self.assertRaises(CheckFailure):
            subject.read_headings(window, True, True)
        window.focus.assert_not_called()
        window.snapshot.return_value = []
        with self.assertRaises(CheckFailure):
            subject.read_headings(window, 2, True)
        window.key.assert_not_called()


if __name__ == '__main__':
    unittest.main()
