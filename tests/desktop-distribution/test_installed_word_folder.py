"""Refuse GTK chooser identity or selection drift before native completion."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_word_folder as actor


PACKET = '123e4567-e89b-42d3-a456-000000000022'
FILE = 'CV variant.docx'
TITLE = f'Save {FILE} in Kareero application {PACKET}'
WINDOW = (100, 100, 600, 500)
OWNER = 72
SHOWN = {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE'}


def row(identity, parent, role, name='', *, focus=False, text='', pid=OWNER, states=SHOWN):
    return {'id': identity, 'parent': parent, 'actual_parent': parent, 'role': role, 'native_role': role,
            'name': name, 'text': text, 'description': '', 'pid': pid, 'rect': (120, 120, 70, 30),
            'states': set(states) | ({'FOCUSED'} if focus else set())}


def rows(focus='tree', address=''):
    return [
        row('app', None, 'application'), row('main', 'app', 'frame', 'Kareero'),
        row('modal', 'app', 'dialog', TITLE),
        row('tree', 'modal', 'tree table', focus=focus == 'tree'),
        row('cancel', 'modal', 'push button', 'Cancel'),
        row('save', 'modal', 'push button', 'Save here'),
        row('location', 'modal', 'text', 'Location:', text=address, focus=focus == 'location',
            states=SHOWN | {'EDITABLE'}),
    ]


class NativeSelection(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        self.folder = self.home / 'word-copy-destination'
        self.folder.mkdir(mode=0o700)

    def test_scoped_exact_chooser_read_and_controls(self):
        visible = rows('location', str(self.folder))
        proof = actor.inspect_dialog(visible, TITLE, 'Save here', OWNER, WINDOW)
        self.assertEqual(proof.focus['id'], 'location')
        self.assertEqual(proof.cancel['id'], 'cancel')
        self.assertEqual(proof.accept['id'], 'save')

    def test_refuses_foreign_duplicate_or_uncertain_controls_and_focus(self):
        for fault in ('owner', 'title', 'other focus', 'clip', 'duplicate', 'parent'):
            with self.subTest(fault=fault):
                visible = rows()
                if fault == 'owner':
                    visible[2]['pid'] = OWNER + 1
                elif fault == 'title':
                    visible[2]['name'] = TITLE + ' and Cover letter.docx'
                elif fault == 'other focus':
                    visible[1]['states'].add('FOCUSED')
                elif fault == 'clip':
                    visible[-2]['rect'] = (690, 590, 40, 20)
                elif fault == 'duplicate':
                    visible.append(row('copy', 'modal', 'push button', 'Save here'))
                elif fault == 'parent':
                    visible[2]['actual_parent'] = 'main'
                with self.assertRaises(actor.FolderFailure):
                    actor.inspect_dialog(visible, TITLE, 'Save here', OWNER, WINDOW)

    def test_refuses_links_outside_home_and_selection_replacement(self):
        witness = actor.folder_witness(self.folder, self.home)
        moved = self.home / 'old'
        self.folder.rename(moved)
        self.folder.mkdir(mode=0o700)
        self.assertNotEqual(actor.folder_witness(self.folder, self.home), witness)
        self.folder.rmdir()
        self.folder.symlink_to(moved)
        with self.assertRaises(actor.FolderFailure):
            actor.folder_witness(self.folder, self.home)
        with self.assertRaises(actor.FolderFailure):
            actor.folder_witness(Path('/tmp'), self.home)
        moved.chmod(0o777)
        with self.assertRaises(actor.FolderFailure):
            actor.folder_witness(moved, self.home)

    def exercise(self, action, *, wrong_address=False, replace=False):
        self.actions = []
        destination = self.folder
        accepted = 'Check here' if action == 'check' else 'Save here'

        class Driver:
            focus, address = 'tree', ''

            def __init__(self, _window, title, accept):
                assert accept == accepted
                self.title = title

            def proof(self):
                tree = rows(self.focus, self.address)
                tree[2]['name'] = self.title
                tree[5]['name'] = accepted
                return actor.inspect_dialog(tree, self.title, accepted, OWNER, WINDOW)

            def wait_open(self):
                return self.proof()

            def key(self, key, verify):
                verify(self.proof())
                self.actions.append(key)
                if key == 'ctrl+l':
                    self.focus = 'location'

            def type_path(self, text, verify):
                verify(self.proof())
                self.actions.append('type')
                self.address = text + ('-wrong' if wrong_address else '')
                if replace:
                    destination.rename(destination.with_name('old'))
                    destination.mkdir(mode=0o700)

            def click(self, button, verify):
                proof = self.proof()
                verify(proof)
                assert button(proof)['name'] == ('Cancel' if action == 'cancel' else accepted)
                self.actions.append('click')

            def wait_closed(self):
                self.actions.append('restored')

        Driver.actions = self.actions
        with patch.object(actor, 'Chooser', Driver), patch.object(actor.Path, 'home', return_value=self.home):
            actor.choose_folder(object(), action, PACKET, FILE, self.folder)

    def test_cancels_once_without_changing_location(self):
        self.exercise('cancel')
        self.assertEqual(self.actions, ['click', 'restored'])

    def test_prefers_one_explicit_completion_after_full_path_proof(self):
        for action in ('save', 'check'):
            with self.subTest(action=action):
                self.exercise(action)
                self.assertEqual(self.actions, ['ctrl+l', 'ctrl+a', 'type', 'click', 'restored'])

    def test_never_accepts_another_address_or_replaced_folder(self):
        for wrong_address, replace in ((True, False), (False, True)):
            with self.subTest(wrong_address=wrong_address):
                with self.assertRaises(actor.FolderFailure):
                    self.exercise('save', wrong_address=wrong_address, replace=replace)
                self.assertEqual(self.actions, ['ctrl+l', 'ctrl+a', 'type'])

    def test_refuses_another_packet_or_file_before_creating_an_observer(self):
        with patch.object(actor, 'Chooser') as driver:
            for packet, file in (('not-an-id', FILE), (PACKET, 'Other CV.docx')):
                with self.assertRaises(actor.FolderFailure):
                    actor.choose_folder(object(), 'save', packet, file, self.folder)
            driver.assert_not_called()

    def test_requires_the_x11_modal_state_and_exact_original_transient(self):
        properties = (
            'WM_TRANSIENT_FOR(WINDOW): window id # 0x11\n'
            '_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_DIALOG\n'
            '_NET_WM_STATE(ATOM) = _NET_WM_STATE_MODAL, _NET_WM_STATE_SKIP_TASKBAR\n'
        )
        with patch.object(actor, 'call', return_value=properties):
            actor.transient('0x22', '0x11')
            with self.assertRaises(actor.FolderFailure):
                actor.transient('0x22', '0x33')
        with patch.object(actor, 'call', return_value=properties.replace('_NET_WM_STATE_MODAL, ', '')):
            with self.assertRaises(actor.FolderFailure):
                actor.transient('0x22', '0x11')

    def test_requires_x11_active_and_keyboard_focus_to_agree(self):
        for active, keyboard in (('34', '17'), ('17', '34')):
            with self.subTest(active=active), patch.object(actor, 'call', side_effect=[active, keyboard]):
                with self.assertRaises(actor.FolderFailure):
                    actor.focus_xid('0x22')
        with patch.object(actor, 'call', side_effect=['34', '34']):
            actor.focus_xid('0x22')
