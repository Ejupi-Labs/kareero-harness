"""Controls for the native first-use dialog and ordinary Today window."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, call, patch

import installed_workspace_window as desktop


OWNER = 42
VIEW = (0, 0, 960, 700)
PATHS = desktop.AccountPaths('/synthetic/data/com.ejupilabs.kareero', '/synthetic/config/com.ejupilabs.kareero',
                             ('/synthetic/config/com.ejupilabs.kareero',))
VISIBLE = {'VISIBLE', 'SHOWING'}
BUTTON = VISIBLE | {'FOCUSABLE', 'SENSITIVE', 'ENABLED'}


def item(identity, parent, role, name='', text='', description='', states=VISIBLE, pid=OWNER, rect=(10, 10, 200, 30)):
    return {'id': identity, 'parent': parent, 'role': role, 'name': name, 'text': text, 'description': description,
            'states': set(states), 'pid': pid, 'rect': rect}


def dialog(focus=desktop.CONTINUE, paths=PATHS):
    result = [item('application', None, 'application'), item('dialog', 'application', 'dialog', desktop.QUESTION),
              item('heading', 'dialog', 'label', desktop.QUESTION, desktop.QUESTION)]
    for index, wording in enumerate(desktop.DESCRIPTIONS):
        result.append(item(f'description-{index}', 'dialog', 'label', wording, wording, states={'VISIBLE'}))
    for index, (caption, value) in enumerate((('Workspace', paths.workspace), ('Configuration', paths.configuration),
                                                ('Additional private folders to create', '\n'.join(paths.missing)))):
        if not value:
            continue
        result.extend((item(f'caption-{index}', 'dialog', 'label', caption, caption),
                       item(f'path-{index}', 'dialog', 'label', value, value, caption)))
    for choice in (desktop.CONTINUE, desktop.CREATE):
        result.append(item(choice, 'dialog', 'push button', choice, states=BUTTON | ({'FOCUSED'} if choice == focus else set())))
    return result


def today():
    return [item('application', None, 'application'), item('frame', 'application', 'frame', 'Kareero'),
            item('heading', 'frame', 'heading', 'Today'), item('nav', 'frame', 'push button', 'Today', states=BUTTON),
            item('create', 'frame', 'push button', 'Create a goal', states=BUTTON),
            item('empty', 'frame', 'paragraph', 'No saved goals yet.')]


class WorkspaceWindowTests(unittest.TestCase):
    def test_exact_native_question_labels_paths_and_initial_focus(self):
        observed = desktop.check_dialog(dialog(), VIEW, PATHS, OWNER)
        self.assertEqual(observed.focus, desktop.CONTINUE)
        self.assertEqual(desktop.check_dialog(dialog(desktop.CREATE), VIEW, PATHS, OWNER).identities, observed.identities)
        without_missing = desktop.AccountPaths(PATHS.workspace, PATHS.configuration, ())
        desktop.check_dialog(dialog(paths=without_missing), VIEW, without_missing, OWNER)

    def test_dialog_refuses_changed_text_duplicate_or_missing_choices_paths_focus_and_ownership(self):
        for label, change in (
                ('question', lambda rows: rows[1].update(name='A different question')),
                ('description', lambda rows: rows[3].update(text='A different description')),
                ('missing-path', lambda rows: rows.pop(next(i for i, row in enumerate(rows) if row['id'] == 'path-0'))),
                ('wrong-path', lambda rows: next(row for row in rows if row['id'] == 'path-0').update(text='/wrong')),
                ('path-role', lambda rows: next(row for row in rows if row['id'] == 'path-0').update(role='entry')),
                ('duplicate', lambda rows: rows.append(item('duplicate', 'dialog', 'push button', desktop.CREATE, states=BUTTON))),
                ('clipped', lambda rows: rows[-1].update(rect=(10, 690, 250, 30))),
                ('hidden', lambda rows: rows[-1]['states'].discard('SHOWING')),
                ('competing-focus', lambda rows: rows[-1]['states'].add('FOCUSED')),
                ('missing-focus', lambda rows: rows[-2]['states'].discard('FOCUSED')),
                ('wrong-owner', lambda rows: rows[-1].update(pid=OWNER + 1)),
                ('wrong-tree', lambda rows: rows[-1].update(parent='application')),
                ('duplicate-node', lambda rows: rows.append(dict(rows[-1]))),
                ('second-dialog', lambda rows: rows.append(item('other', 'application', 'dialog', 'Different question'))),
        ):
            with self.subTest(label=label):
                rows = dialog()
                change(rows)
                with self.assertRaises(desktop.WindowFailure) as failure:
                    desktop.check_dialog(rows, VIEW, PATHS, OWNER)
                self.assertIn(failure.exception.reason, desktop.REASONS)

    def test_native_account_paths_include_only_missing_ordered_private_components(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            (home / 'config').mkdir()
            (home / 'local').mkdir()
            result = desktop.expected_paths(home, home / 'config', home / 'local/share')
            self.assertEqual(result, desktop.AccountPaths(str(home / 'local/share/com.ejupilabs.kareero'),
                str(home / 'config/com.ejupilabs.kareero'),
                (str(home / 'config/com.ejupilabs.kareero'), str(home / 'local/share'))))
            (home / 'private').mkdir()
            (home / 'config/com.ejupilabs.kareero').symlink_to(home / 'private')
            with self.assertRaises(desktop.WindowFailure):
                desktop.expected_paths(home, home / 'config', home / 'local/share')

    def test_create_and_continue_use_only_expected_tab_and_one_space_after_callback(self):
        for create, focus in ((False, desktop.CONTINUE), (True, desktop.CREATE)):
            app = Mock()
            events = []
            snapshots = [dialog()]
            if create:
                snapshots.append(dialog(desktop.CREATE))
            snapshots.extend((dialog(focus), dialog(focus)))
            app.dialog.side_effect = [desktop.check_dialog(rows, VIEW, PATHS, OWNER) for rows in snapshots]
            app.key.side_effect = lambda key: events.append(key)
            result = desktop.choose(app, PATHS, create, lambda: events.append('callback'))
            self.assertEqual(result, 'create-workspace' if create else 'continue-to-today')
            self.assertEqual(events, (['Tab'] if create else []) + ['callback', 'space'])

    def test_wrong_initial_focus_or_changed_dialog_or_focus_at_callback_never_activates(self):
        initial = desktop.check_dialog(dialog(), VIEW, PATHS, OWNER)
        created = desktop.check_dialog(dialog(desktop.CREATE), VIEW, PATHS, OWNER)
        changed = dialog(desktop.CREATE)
        changed[-1]['id'] = 'replacement-create'
        replacement = desktop.check_dialog(changed, VIEW, PATHS, OWNER)
        for observations, create, expected_keys in (
                ([created], False, []), ([initial, replacement], True, [call('Tab')]),
                ([initial, initial, created], False, []), ([initial, created, created, initial], True, [call('Tab')])):
            with self.subTest(create=create, observations=observations):
                app = Mock()
                app.dialog.side_effect = observations
                with self.assertRaises(desktop.WindowFailure) as failure:
                    desktop.choose(app, PATHS, create, Mock())
                self.assertIn(failure.exception.reason, desktop.REASONS)
                self.assertEqual(app.key.call_args_list, expected_keys)

    def test_today_requires_the_original_frame_and_complete_empty_goal_content(self):
        desktop.check_today(today(), VIEW, OWNER)
        for change in (lambda rows: rows[-1].update(name='Checking saved goals…'),
                       lambda rows: rows[-2].update(rect=(10, 690, 200, 30)),
                       lambda rows: rows[1].update(pid=OWNER + 1),
                       lambda rows: rows.append(item('held', 'application', 'dialog', desktop.QUESTION)),
                       lambda rows: rows[-1].update(parent='application')):
            rows = today()
            change(rows)
            with self.assertRaises(desktop.WindowFailure):
                desktop.check_today(rows, VIEW, OWNER)


if __name__ == '__main__':
    unittest.main()
