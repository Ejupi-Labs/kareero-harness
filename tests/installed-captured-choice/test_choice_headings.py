"""Inert tests of the saved-document heading checks."""

import unittest
from unittest.mock import Mock

import choice_headings as subject
from installed_inbox_check import CheckFailure


def row(name, role, y, *, focus=False, description=''):
    return {'name': name, 'text': name, 'role': role, 'states': {'VISIBLE', 'SHOWING'} | ({'FOCUSED'} if focus else set()),
            'description': description, 'rect': (10, y, 150, 20)}


class HeadingTests(unittest.TestCase):
    def test_exact_native_titles_and_adjacent_passive_carriers(self):
        viewport = (0, 0, 600, 480)
        for title in ('CV', 'Cover letter'):
            for label in ('Version 2 · Latest saved', 'Version 1 · Earlier copy'):
                caption = row(label, 'paragraph', 20)
                duplicate = dict(row(label, 'section-text', 20), name='')
                heading = row(title, 'heading', 45, focus=True, description=label)
                for carrier in (heading, dict(heading, text=''), dict(heading, name='', text='  ' + title + ' ')):
                    self.assertTrue(subject.heading_visible([caption, duplicate, carrier], viewport, title, label))
                for other in (dict(heading, text='Wrong'), dict(heading, name='Wrong'),
                              dict(heading, name='', text=''), dict(heading, role='paragraph')):
                    self.assertEqual(subject.heading_failure([caption, other], viewport, title, label), 'identity')
                self.assertEqual(subject.heading_failure([caption, heading, dict(heading, name='Wrong')],
                                                         viewport, title, label), 'identity')

    def test_conflicts_cannot_disappear_through_filtering(self):
        viewport = (0, 0, 600, 480)
        for title in ('CV', 'Cover letter'):
            label = 'Version 2 · Latest saved'
            wrong = 'Version 1 · Earlier copy'
            caption = row(label, 'paragraph', 20)
            duplicate = row(label, 'static', 20)
            heading = row(title, 'heading', 45, focus=True, description=label)
            for other in (caption, dict(duplicate, text=wrong), dict(duplicate, name=wrong),
                          row(wrong, 'static', 20), dict(duplicate, role='button'),
                          dict(duplicate, states={'VISIBLE'}), dict(duplicate, states={'SHOWING'}),
                          dict(duplicate, rect=(10, 20, 149, 20)), dict(duplicate, rect=(10, 510, 150, 20)),
                          *(dict(duplicate, states=duplicate['states'] | {state})
                            for state in ('FOCUSED', 'FOCUSABLE', 'EDITABLE'))):
                for pair in ([caption, other], [other, caption]):
                    self.assertFalse(subject.heading_visible([*pair, heading], viewport, title, label))
            for preceding in ([caption, row('Other', 'text', 20), duplicate],
                              [caption, row('Other', 'heading', 20)], [row('', 'text', 20)],
                              [row(wrong, 'text', 20)], [row(label, 'text', 30)],
                              [dict(caption, rect=(200, 20, 150, 20))], [dict(caption, rect=None)]):
                self.assertFalse(subject.heading_visible([*preceding, heading], viewport, title, label))
            for other in (dict(heading, description=wrong), dict(heading, rect=None),
                          dict(heading, states={'VISIBLE', 'FOCUSED'})):
                self.assertFalse(subject.heading_visible([caption, other], viewport, title, label))

    def test_closed_reasons_from_last_sample_without_reading_again(self):
        label = 'Version 2 · Latest saved'
        caption = row(label, 'text', 20)
        for title, reason in (('CV', 'choice-cv-heading'), ('Cover letter', 'choice-letter-heading')):
            self.assertIn(reason, subject.FAILURES)
            heading = row(title, 'heading', 45, focus=True, description=label)
            for suffix, sample in (('identity', [caption]), ('caption', [heading]),
                                   ('description', [caption, dict(heading, description='private')]),
                                   ('viewport', [caption, dict(heading, rect=None)]),
                                   ('placement', [row(label, 'text', 30), heading])):
                window = Mock()
                window.client.return_value = (0, 0, 600, 480)

                def wait(predicate, reason, seconds):
                    self.assertEqual(seconds, 3)
                    self.assertFalse(predicate([]))
                    self.assertFalse(predicate(sample))
                    raise CheckFailure(reason)

                window.wait.side_effect = wait
                with self.assertRaises(CheckFailure) as stopped:
                    subject.wait_for_heading(window, title, label, reason)
                self.assertEqual(stopped.exception.reason, reason + '-' + suffix)
                self.assertIn(stopped.exception.reason, subject.FAILURES)
                window.wait.assert_called_once()
                window.snapshot.assert_not_called()
                window.key.assert_not_called()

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
            for index, reason in enumerate(('choice-cv-heading', 'choice-letter-heading')):
                self.assertEqual(window.focus.call_args_list[index].args[2], reason + '-action-focus')
                self.assertEqual(window.key.call_args_list[index].args[1], reason + '-activation')
                self.assertIn(reason + '-action-focus', subject.FAILURES)
                self.assertIn(reason + '-activation', subject.FAILURES)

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
