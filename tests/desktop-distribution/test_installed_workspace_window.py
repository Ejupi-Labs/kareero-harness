"""Controls for the native first-use dialog and ordinary Today window."""

from pathlib import Path
import sys
from types import SimpleNamespace
import tempfile
from contextlib import contextmanager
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

    def test_only_a_leaf_section_can_supply_the_empty_message(self):
        for role, children, expected in (('section', 0, 'section-text'), ('section', 1, 'section'),
                                         ('paragraph', 1, 'paragraph'), ('label', 0, 'label')):
            with self.subTest(role=role, children=children):
                self.assertEqual(desktop.reading_role(role, children), expected)
        rows = today()
        rows[-1]['role'] = desktop.reading_role('section', 0)
        desktop.check_today(rows, VIEW, OWNER)
        rows[-1]['role'] = desktop.reading_role('section', 1)
        with self.assertRaises(desktop.WindowFailure):
            desktop.check_today(rows, VIEW, OWNER)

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

    def test_exact_x_window_principal_is_rechecked_before_every_key(self):
        app = desktop.Window(Mock(pid=OWNER), 'generation', Path('/synthetic/bin/kareero'),
                             Path('/synthetic/program/kareero'), 'a' * 64, (), Mock())
        app.window, app.title = '0x42', desktop.DIALOG_TITLE
        app.foreground = Mock(return_value=True)
        app.owned_windows = Mock()
        valid = [(app.window, OWNER, app.title)]
        with patch.object(desktop, 'command') as command:
            for rows in ([(app.window, OWNER + 1, app.title)], [('0x43', OWNER, app.title)],
                         [(app.window, OWNER, 'Other title')], valid + [('0x43', OWNER, app.title)]):
                app.owned_windows.return_value = rows
                with self.assertRaisesRegex(desktop.WindowFailure, '^window-identity$'):
                    app.key('space')
            app.owned_windows.return_value = valid
            app.foreground.return_value = False
            with self.assertRaisesRegex(desktop.WindowFailure, '^window-identity$'):
                app.key('space')
            command.assert_not_called()
            app.foreground.return_value = True
            app.key('space')
            command.assert_called_once_with('xdotool', 'key', '--clearmodifiers', 'space', reason='choice-input')

    def test_snapshot_distinguishes_lost_foreground_and_changed_window_without_input(self):
        app = desktop.Window(Mock(pid=OWNER), 'generation', Path('/synthetic/bin/kareero'),
                             Path('/synthetic/program/kareero'), 'a' * 64, (), Mock())
        app.window, app.title = '0x42', 'Kareero'
        original = [(app.window, OWNER, app.title)]
        replacement = [('0x43', OWNER, app.title)]
        for later, foreground, guard in ((original, True, None), (original, False, 'foreground'),
                                          (replacement, True, 'changed'),
                                          (original + replacement, True, 'changed')):
            with self.subTest(later=later, foreground=foreground):
                app.owned_windows = Mock(side_effect=[original, later])
                app.foreground = Mock(side_effect=[True, foreground])
                app.viewport = Mock(return_value=VIEW)
                with patch.object(desktop, 'accessible_rows', return_value=today()) as read, \
                        patch.object(desktop, 'command') as command:
                    if guard:
                        with self.assertRaisesRegex(desktop.WindowFailure, '^window-identity$') as refusal:
                            app.snapshot(today=True, interactive=True)
                        self.assertEqual(refusal.exception.identity_guard, guard)
                    else:
                        self.assertEqual(app.snapshot(today=True, interactive=True), (today(), VIEW))
                    read.assert_called_once_with(OWNER, today=True, interactive=True)
                    command.assert_not_called()
                self.assertEqual(app.owned_windows.call_count, 2)
                self.assertEqual(app.foreground.call_count, 1 if guard == 'changed' else 2)

    def test_ready_dialog_does_not_accept_a_replacement_x_window_after_partial_read(self):
        app = desktop.Window(Mock(pid=OWNER), 'generation', Path('/synthetic/bin/kareero'),
                             Path('/synthetic/program/kareero'), 'a' * 64, (), Mock())
        app.owned_windows = Mock(side_effect=[[('0x42', OWNER, desktop.DIALOG_TITLE)],
                                               [('0x43', OWNER, desktop.DIALOG_TITLE)]])
        app.foreground = Mock(return_value=True)
        app.dialog = Mock(side_effect=desktop.WindowFailure('accessibility-unavailable'))
        app.key = Mock()
        with patch.object(desktop.time, 'sleep'), self.assertRaisesRegex(desktop.WindowFailure, '^dialog-window$'):
            app.ready_dialog(PATHS)
        app.key.assert_not_called()

    def test_visit_returns_only_after_today_normal_close_and_desktop_retirement(self):
        for fail in (None, 'today-content', 'window-close', 'scope-retirement'):
            with self.subTest(fail=fail):
                events = []
                app = Mock()
                initial = desktop.check_dialog(dialog(), VIEW, PATHS, OWNER)
                app.ready_dialog.return_value = initial
                app.dialog.return_value = initial
                app.key.side_effect = lambda key: events.append(key)

                def complete(name):
                    events.append(name)
                    if name == fail:
                        raise desktop.WindowFailure(name)

                app.today.side_effect = lambda: complete('today-content')
                app.close.side_effect = lambda: complete('window-close')

                @contextmanager
                def launch():
                    events.append('launch')
                    yield app

                @contextmanager
                def session():
                    yield type('Session', (), {'launch': staticmethod(launch)})()
                    complete('scope-retirement')

                callback = lambda: events.append('callback')
                with patch.object(desktop, 'account_paths', return_value=PATHS), patch.object(desktop, 'Desktop', return_value=session()):
                    if fail is None:
                        self.assertEqual(desktop.visit(Path('/synthetic/kareero'), 'a' * 64, False, callback, Mock()),
                            ('dialog-verified', 'initial-focus', 'continue-to-today', 'today-ready', 'window-closed'))
                        self.assertEqual(events, ['launch', 'callback', 'space', 'today-content', 'window-close', 'scope-retirement'])
                    else:
                        with self.assertRaisesRegex(desktop.WindowFailure, '^' + fail + '$'):
                            desktop.visit(Path('/synthetic/kareero'), 'a' * 64, False, callback, Mock())
                        self.assertEqual(events.count('launch'), 1)
                        self.assertEqual(events.count('space'), 1)


class AccessibleHandle:
    def __init__(self, role, pid, parent=None, name='', flags=(), index=None):
        self.role, self.pid, self.parent, self.name = role, pid, parent, name
        self.description, self.flags, self.children = '', set(flags), []
        self.index = index
        self.application = None
        self.on_clear = lambda: None

    @property
    def childCount(self):
        return len(self.children)

    def add(self, role, pid=None, name='', flags=()):
        child = AccessibleHandle(role, self.pid if pid is None else pid, self, name, flags)
        child.application = self.application
        self.children.append(child)
        return child

    def clear_cache(self):
        self.on_clear()

    def get_process_id(self):
        return self.pid

    def get_parent(self):
        return self.parent

    def getChildAtIndex(self, index):
        return self.children[index]

    def get_index_in_parent(self):
        return self.index if self.index is not None else self.parent.children.index(self)

    def get_application(self):
        return self.application

    def getRoleName(self):
        return self.role

    def getState(self):
        return SimpleNamespace(contains=lambda state: state in self.flags)

    def queryComponent(self):
        return SimpleNamespace(getExtents=lambda coord: SimpleNamespace(x=10, y=10, width=200, height=30))

    def queryText(self):
        raise NotImplementedError

    def getRelationSet(self):
        return ()


class EmbeddedTodayTraversal(unittest.TestCase):
    def setUp(self):
        self.desktop = AccessibleHandle('desktop frame', 1)
        self.application = self.desktop.add('application', OWNER)
        self.application.application = self.application
        self.frame = self.application.add('frame', OWNER, 'Kareero')
        self.host = self.frame.add('filler')
        self.filler = self.host.add('filler', OWNER + 1)
        self.pane = self.filler.add('scroll pane')
        self.alias = AccessibleHandle('filler', OWNER + 1, self.host, index=0)
        self.alias.application = self.application
        self.alias.children = [self.pane]
        self.pane.parent = self.alias
        self.pane.add('heading', name='Today', flags=VISIBLE)
        self.pane.add('push button', name='Today', flags=BUTTON)
        self.pane.add('push button', name='Create a goal', flags=BUTTON)
        self.pane.add('section', name='No saved goals yet.', flags=VISIBLE)
        flags = set(desktop.STATES) | {'DEFUNCT', 'ACTIVE', 'CHECKED', 'SELECTED'}
        self.at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda index: self.desktop), DESKTOP_COORDS=0,
                                  RELATION_LABELLED_BY=1, RELATION_DESCRIBED_BY=2, RELATION_LABEL_FOR=3, RELATION_DESCRIPTION_FOR=4,
                                  **{'STATE_' + flag: flag for flag in flags})

    def rows(self, today=True, interactive=False, stage=False, *, inverse_labels=None):
        repository = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        with patch.dict(sys.modules, {'pyatspi': self.at, 'gi': SimpleNamespace(repository=repository),
                                     'gi.repository': repository}), \
             patch.object(desktop, 'belongs', side_effect=lambda pid, owner: pid in (owner, owner + 1)):
            inverse = {} if inverse_labels is None else {'inverse_labels': inverse_labels}
            return desktop.accessible_rows(OWNER, today=today, interactive=interactive,
                                           interactive_diagnostics=stage, **inverse)

    def test_ordinary_interactive_tree_does_not_read_inverse_labels(self):
        del self.at.RELATION_LABEL_FOR
        del self.at.RELATION_DESCRIPTION_FOR
        rows = self.rows(interactive=True)
        self.assertTrue(rows)
        self.assertTrue(all('label_ids' in row and 'label_for_ids' not in row
                            and 'description_for_ids' not in row for row in rows))

    def test_opted_in_inverse_inventory_distinguishes_empty_from_unavailable(self):
        rows = self.rows(interactive=True, inverse_labels=True)
        self.assertTrue(rows)
        self.assertTrue(all(row['label_for_ids'] == () and row['description_for_ids'] == () for row in rows))
        for relation in ('RELATION_LABEL_FOR', 'RELATION_DESCRIPTION_FOR'):
            with self.subTest(relation=relation):
                value = getattr(self.at, relation)
                delattr(self.at, relation)
                try:
                    with self.assertRaises(desktop.WindowFailure):
                        self.rows(interactive=True, inverse_labels=True)
                finally:
                    setattr(self.at, relation, value)

    def test_incomplete_draft_attributes_keep_the_first_unreadable_field_private(self):
        def lost(*args):
            raise RuntimeError('private value')

        for stage, name in ((True, 'draft'), ('review', 'review'), ('save', 'save')):
            for field, change in (
                    ('count', lambda row: setattr(row, 'children', [None] * (desktop.MAX_NODES + 1))),
                    ('role', lambda row: setattr(row, 'getRoleName', lost)),
                    ('name', lambda row: setattr(row, 'name', 'x' * (desktop.MAX_TEXT + 1))),
                    ('text', lambda row: setattr(row, 'queryText', lambda: SimpleNamespace(
                        characterCount=1, getText=lost))),
                    ('description', lambda row: setattr(row, 'description', 15)),
                    ('state', lambda row: setattr(row, 'getState', lost))):
                with self.subTest(stage=name, field=field):
                    self.setUp()
                    change(self.pane.children[-1])
                    label = f'campaign-draft-tree-attributes-{name}-{field}'
                    with self.assertRaisesRegex(desktop.WindowFailure, '^' + label + '$'):
                        self.rows(interactive=True, stage=stage)
                    with self.assertRaisesRegex(desktop.WindowFailure, '^today-tree$'):
                        self.rows(interactive=True)

    def test_no_arbitrary_stage_or_exception_can_enter_the_draft_receipt(self):
        self.pane.children[-1].queryText = lambda: SimpleNamespace(characterCount=1, getText=lambda *_: None)
        with self.assertRaisesRegex(desktop.WindowFailure, '^campaign-draft-tree-attributes$'):
            self.rows(interactive=True, stage='synthetic-private-caption')
        self.assertIn('campaign-draft-tree-attributes', desktop.POST_DRAFT_TREE_REASONS)
        self.assertNotIn('campaign-draft-tree-attributes-private-name', desktop.POST_DRAFT_TREE_REASONS)

    def test_complete_native_acquisition_receives_the_exact_arrival_phase(self):
        app = desktop.Window(Mock(pid=OWNER), 'generation', Path('/synthetic/bin/kareero'),
                             Path('/synthetic/program/kareero'), 'a' * 64, (), Mock())
        app.active, app.viewport = Mock(), Mock(return_value=VIEW)
        with patch.object(desktop, 'accessible_rows', return_value=[]) as traversal:
            app.snapshot(today=True, interactive=True, interactive_diagnostics='save')
            traversal.assert_called_once_with(OWNER, today=True, interactive=True, interactive_diagnostics='save')

    def test_interactive_capture_keeps_the_owned_layout_active_state(self):
        layout = AccessibleHandle('filler', OWNER, self.frame, flags={'ACTIVE', *VISIBLE})
        layout.children = [self.host]
        self.host.parent = layout
        self.frame.children = [layout]
        rows = self.rows(interactive=True)
        layout_row = next(row for row in rows if row['id'] is layout)
        self.assertIn('ACTIVE', layout_row['states'])

    def test_only_the_today_forward_tree_accepts_the_specific_embedded_handle(self):
        rows = self.rows()
        by_node = {row['id']: row for row in rows}
        self.assertIn(self.filler, by_node)
        self.assertNotIn(self.alias, by_node)
        self.assertIs(by_node[self.pane]['parent'], self.filler)
        desktop.check_today(rows, VIEW, OWNER)
        with self.assertRaisesRegex(desktop.WindowFailure, '^accessibility-unavailable$'):
            self.rows(today=False)
        self.pane.parent = self.filler
        self.assertEqual(self.rows(today=False), self.rows(today=True))

    def test_nonreciprocal_relationship_does_not_accept_other_handles_or_states(self):
        for change in (
                lambda: setattr(self.alias, 'role', 'panel'),
                lambda: setattr(self.alias, 'pid', OWNER),
                lambda: setattr(self.alias, 'pid', OWNER + 2),
                lambda: setattr(self.alias, 'parent', self.frame),
                lambda: setattr(self.alias, 'application', self.desktop),
                lambda: setattr(self.alias, 'index', 1),
                lambda: setattr(self.alias, 'children', []),
                lambda: setattr(self.alias, 'children', [self.pane.children[0]]),
                lambda: self.alias.children.append(self.pane),
                lambda: self.filler.children.append(self.pane.children[0]),
                lambda: self.host.children.append(self.alias),
                lambda: self.alias.flags.add('FOCUSABLE'),
                lambda: self.alias.flags.add('DEFUNCT'),
                lambda: self.filler.flags.add('EDITABLE'),
                lambda: setattr(self.pane, 'role', 'panel')):
            with self.subTest(change=change):
                self.setUp()
                change()
                with self.assertRaisesRegex(desktop.WindowFailure, '^today-tree$'):
                    self.rows()

    def test_second_boundary_and_late_relationship_or_state_changes_are_refused(self):
        def second_boundary():
            host = self.frame.add('filler')
            filler = host.add('filler', OWNER + 1)
            pane = filler.add('scroll pane')
            alias = AccessibleHandle('filler', OWNER + 1, host, index=0)
            alias.application = self.application
            alias.children = [pane]
            pane.parent = alias

        second_boundary()
        with self.assertRaisesRegex(desktop.WindowFailure, '^today-tree$'):
            self.rows()
        for mutation in (lambda: setattr(self.pane, 'parent', self.filler),
                         lambda: self.alias.flags.add('FOCUSED'),
                         lambda: self.pane.children.reverse(),
                         lambda: self.alias.children.clear()):
            with self.subTest(mutation=mutation):
                self.setUp()
                # Mutate only in the final refresh of the application root.
                self.application.on_clear = lambda: setattr(self.application, 'on_clear', mutation)
                with self.assertRaisesRegex(desktop.WindowFailure, '^today-tree$'):
                    self.rows()

    def test_missing_and_clipped_landmarks_have_separate_failure_reasons(self):
        rows = self.rows()
        target = next(row for row in rows if row['name'] == 'Create a goal')
        target['name'] = 'another control'
        with self.assertRaisesRegex(desktop.WindowFailure, '^today-control$'):
            desktop.check_today(rows, VIEW, OWNER)
        target['name'] = 'Create a goal'
        target['rect'] = (10, 695, 100, 30)
        with self.assertRaisesRegex(desktop.WindowFailure, '^today-clipped$'):
            desktop.check_today(rows, VIEW, OWNER)

    def test_last_bounded_today_failure_is_retained_and_dialog_snapshot_stays_strict(self):
        app = desktop.Window(Mock(pid=OWNER), 'generation', Path('/synthetic/bin/kareero'),
                             Path('/synthetic/program/kareero'), 'a' * 64, (), Mock())
        app.window, app.title = '0x41', desktop.DIALOG_TITLE
        app.active = Mock()
        app.viewport = Mock(return_value=VIEW)
        with patch.object(desktop, 'accessible_rows', return_value=[]) as traversal:
            app.snapshot()
            traversal.assert_called_once_with(OWNER, today=False)
        app.owned_windows = Mock(return_value=[('0x42', OWNER, 'Kareero')])
        app.foreground = Mock(return_value=True)
        for reason in ('today-tree', 'today-control', 'today-clipped'):
            with self.subTest(reason=reason), \
                 patch.object(desktop.time, 'monotonic', side_effect=[0, 0, 36]), \
                 patch.object(desktop.time, 'sleep'), \
                 patch.object(app, 'snapshot', side_effect=desktop.WindowFailure(reason)) as snapshot:
                app.window, app.title = '0x41', desktop.DIALOG_TITLE
                with self.assertRaisesRegex(desktop.WindowFailure, '^' + reason + '$'):
                    app.today()
                snapshot.assert_called_once_with(today=True)


class ExceptionalRetirement(unittest.TestCase):
    def test_reaped_leader_waits_for_its_group_without_signalling_a_reused_id(self):
        process = Mock(pid=OWNER, returncode=0)
        with patch.object(desktop, 'group_gone', side_effect=[False, False, True]), \
             patch.object(desktop.os, 'killpg') as kill, patch.object(desktop.time, 'sleep') as sleep:
            self.assertTrue(desktop.force_group(process))
            kill.assert_not_called()
            self.assertTrue(sleep.called)

    def test_exceptional_cleanup_reaps_the_leader_and_waits_for_delayed_group_exit(self):
        process = Mock(pid=OWNER, returncode=None)
        def reap(**kwargs):
            process.returncode = -desktop.signal.SIGTERM
        process.wait.side_effect = reap
        with patch.object(desktop, 'group_gone', side_effect=[False, False, True]), \
             patch.object(desktop.os, 'killpg') as kill, patch.object(desktop.time, 'sleep') as sleep:
            self.assertTrue(desktop.force_group(process))
            process.wait.assert_called()
            self.assertTrue(sleep.called)
            kill.assert_called_once_with(OWNER, desktop.signal.SIGTERM)

    def test_persistent_group_fails_after_a_bounded_wait(self):
        process = Mock(pid=OWNER, returncode=0)
        with patch.object(desktop, 'group_gone', return_value=False), \
             patch.object(desktop.os, 'killpg') as kill, patch.object(desktop.time, 'sleep') as sleep:
            self.assertFalse(desktop.force_group(process))
            kill.assert_not_called()
            self.assertGreater(sleep.call_count, 0)
            self.assertLessEqual(sleep.call_count, 100)

    def test_app_and_manager_retirement_are_distinct_and_success_preserves_primary_failure(self):
        launcher = Path('/synthetic/kareero')
        process = Mock(pid=OWNER)
        witness = (0, 0, 0, desktop.stat.S_IFREG, 0, 0, 0)
        for retired in (False, True):
            with self.subTest(retired=retired), \
                 patch.object(Path, 'resolve', return_value=launcher), \
                 patch.object(desktop, 'file_witness', return_value=witness), \
                 patch.object(desktop, 'file_digest', return_value='a' * 64), \
                 patch.object(desktop, 'proc_fields', return_value=(1, 0, 'generation')), \
                 patch.object(desktop.subprocess, 'Popen', return_value=process), \
                 patch.object(desktop, 'force_group', return_value=retired):
                session = desktop.Desktop(launcher, 'a' * 64, Mock())
                reason = 'today-content' if retired else 'application-retirement'
                with self.assertRaisesRegex(desktop.WindowFailure, '^' + reason + '$'):
                    with session.launch() as app:
                        raise desktop.WindowFailure('today-content')
                self.assertFalse(app.closed)
                session.manager = process
                reason = 'today-content' if retired else 'window-manager-retirement'
                with self.assertRaisesRegex(desktop.WindowFailure, '^' + reason + '$'):
                    try:
                        raise desktop.WindowFailure('today-content')
                    except desktop.WindowFailure as error:
                        session.__exit__(type(error), error, None)
                        raise


if __name__ == '__main__':
    unittest.main()
