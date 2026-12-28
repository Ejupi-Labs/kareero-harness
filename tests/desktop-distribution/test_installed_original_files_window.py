"""Synthetic accessibility trees only. Never dispatch desktop input."""

from dataclasses import replace
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_original_files_window as actor


def identifier(number):
    return f'123e4567-e89b-42d3-a456-{number:012d}'


CV = actor.Observed(identifier(1), identifier(2), actor.CV, 'a' * 64)
LETTER = actor.Observed(identifier(3), identifier(4), actor.LETTER, CV.digest)
FILES = (CV, LETTER)
INPUTS = SimpleNamespace(facts=[
    dict(contribution='Counted bins', source='Log', revision=identifier(5)),
    dict(contribution='Sorted boxes', source='Record', revision=identifier(6)),
])
VIEW = (0, 0, 800, 600)
STATES = actor.cv.AVAILABLE | {'FOCUSED', 'CHECKED', 'DEFUNCT', 'INDETERMINATE'}
AT = SimpleNamespace(**{'STATE_' + flag: flag for flag in STATES})


class Choice(str):
    """Keep the original tree key with a separate, mutable live state."""
    def __new__(cls, row):
        node = super().__new__(cls, row['id'])
        node.name = row['name']
        node.get_process_id = Mock(return_value=row['pid'])
        node.getRoleName = Mock(return_value=row['native_role'])
        node.get_parent = Mock(return_value=row['actual_parent'])
        node.clear_cache = Mock()
        node.flags = set(row['states'])
        node.getState = Mock(return_value=SimpleNamespace(contains=node.flags.__contains__))
        return node


def node(key, parent, role, name='', **fields):
    row = dict(id=key, parent=parent, actual_parent=parent, pid=42, position=0, role=role,
               native_role=role, name=name, text='', rect=(20, 20, 160, 30),
               states=set(actor.cv.AVAILABLE), label_ids=(), label_for_ids=(),
               description_ids=(), description_for_ids=())
    return {**row, **fields}


def item(tree, key):
    return next(row for row in tree if row['id'] == key)


def review(file, saved=True):
    values = [f'{actor.cv.ROLE} · greenhouse / synthetic / 42',
              'Document language: en. Selected text is not translated.',
              actor.caption(file) + ' · ' + file.digest, actor.cv.ROLE, 'Verified opportunity']
    for fact in INPUTS.facts:
        values.extend((fact['contribution'], f"Confirmed fact · {fact['source']} · Revision {fact['revision']}"))
    values.append('Review ID: ' + file.operation)
    tree = [node('area', None, 'section'),
            node('title', 'area', 'heading', 'Saved document' if saved else 'Review draft text')]
    tree.extend(node(str(i), 'area', 'paragraph', text=value) for i, value in enumerate(values))
    if not saved:
        return tree + [node('save', 'area', 'push button', actor.SAVE)]
    version = 'Saved version: ' + file.version
    if file == CV:
        version += ' · ' + file.filename
    tree.append(node('version', 'area', 'paragraph', version))
    if file == CV:
        tree.append(node('inspect', 'area', 'push button', actor.cv.action_label('Inspect exported CV', file.version)))
    return tree + [node('hint', 'area', 'paragraph', actor.HINT), node('find', 'area', 'push button', actor.FIND)]


def library(files=FILES, selected=True):
    located = files[1 if selected else 0]
    tree = [
        node('library', None, 'section'), node('heading', 'library', 'heading', 'Saved documents'),
        node('identity', 'library', 'paragraph', f'{located.filename} · Version {located.version}'),
        node('hint', 'library', 'paragraph', actor.GUIDANCE),
        node('go', 'library', 'push button', 'Go to this file', description_ids=('identity', 'hint')),
        node('stop', 'library', 'push button', 'Stop looking'),
    ]
    for file in reversed(files):
        key = file.version
        label = f'{file.filename} · DOCX Version {key}'
        group = 'file-' + key
        checked = file == CV and selected
        tree.extend([
            node(group, 'library', 'section'),
            node(key, group, 'check box', label, label_ids=(file.filename,),
                 description_ids=('hint',) if file == located else ()),
            node(file.filename, group, 'label', label, label_for_ids=(key,),
                 description_for_ids=('role',) if checked else ()),
        ])
        if file == located:
            item(tree, key)['states'].add('FOCUSED')
        if checked:
            item(tree, key)['states'].add('CHECKED')
            tree.extend([
                node('role', group, 'grouping', 'Use as ' + label,
                     label_ids=('legend',), description_ids=(file.filename,)),
                node('legend', 'role', 'label', 'Use as ' + label, label_for_ids=('role',)),
            ])
            for name in actor.word.DOCUMENT_ROLES:
                tree.extend([node(name, 'role', 'radio button', name, label_ids=(name + '-label',)),
                             node(name + '-label', 'role', 'label', name, label_for_ids=(name,))])
            item(tree, 'CV')['states'].add('CHECKED')
    tree.extend([node('prior', None, 'section'), node('history', 'prior', 'heading', 'Saved reviews and packets')])
    for row in tree:
        if row['native_role'] in ('check box', 'radio button'):
            row['id'] = Choice(row)
    return tree


class OriginalFiles(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(sys.modules, pyatspi=AT))

    def test_receipt_requires_same_review_and_ordered_sources(self):
        for file in FILES:
            draft, _ = actor.review(review(file, False), INPUTS, file.filename)
            self.assertEqual(draft, replace(file, version=''))
            result, _ = actor.review(review(file), INPUTS, file.filename, saved=True)
            self.assertEqual(result, file)
            for key, field, wrong in [('5', 'text', 'Sorted boxes'), ('6', 'text', 'Earlier source'),
                                      ('2', 'text', actor.caption(file) + ' · bad'),
                                      ('version', 'name', 'Last confirmed file: ' + file.version),
                                      ('find', 'name', 'Open'), ('hint', 'name', 'Unavailable')]:
                tree = review(file)
                item(tree, key)[field] = wrong
                with self.subTest(file=file.filename, key=key), self.assertRaises(actor.WindowFailure):
                    actor.review(tree, INPUTS, file.filename, saved=True)

    def test_open_checks_caption_and_exact_version_under_same_history_row(self):
        for file in FILES:
            label = actor.caption(file) + ' · Version ' + file.version
            tree = [node('root', None, 'section'), node('title', 'root', 'heading', 'Saved drafts and documents'),
                    node('row', 'root', 'paragraph', text=label + ' \ufffc'),
                    node('open', 'row', 'push button', 'Open ' + label)]
            self.assertEqual(actor.history_choice(tree, file), tuple(tree[-2:]))
            with self.assertRaises(actor.WindowFailure):
                actor.history_choice(tree, replace(file, version=identifier(99)))
            tree[-2]['text'] = 'Different version'
            with self.assertRaises(actor.WindowFailure):
                actor.history_choice(tree, file)

    def test_crossed_replies_cannot_authorize_find(self):
        for change in (dict(operation=CV.operation), dict(version=CV.version), dict(digest='b' * 64)):
            journey = Mock()
            journey.snapshot.return_value = review(LETTER), VIEW
            with self.assertRaises(actor.WindowFailure):
                actor.read_review(journey, INPUTS, actor.LETTER, replace(LETTER, **change), saved=True)
            journey.scan.assert_not_called()
            journey.activate.assert_not_called()

    def test_first_and_cold_find_the_cv_then_keep_its_explicit_role(self):
        for files in ((CV,), FILES):
            tree = library(files, selected=False)
            self.assertEqual(actor.location(tree, files, None)[-1][0]['id'], CV.version)
        tree = library()
        self.assertEqual(actor.location(tree, FILES, 'cv')[-1][0]['id'], LETTER.version)
        with self.assertRaises(actor.WindowFailure):
            actor.library(tree, FILES, None)

    def test_recheck_each_live_choice_even_when_the_snapshot_is_unchanged(self):
        for key in (CV.version, LETTER.version, *actor.word.DOCUMENT_ROLES):
            for flag in ('INDETERMINATE', 'DEFUNCT', 'CHECKED'):
                with self.subTest(key=key, flag=flag):
                    tree = library()
                    bound = item(tree, key)['id']
                    actor.location(tree, FILES, 'cv')
                    bound.clear_cache.assert_called_once_with()
                    bound.flags.symmetric_difference_update({flag})
                    with self.assertRaises(actor.WindowFailure):
                        actor.location(tree, FILES, 'cv')
                    self.assertEqual(bound.getState.call_count, 2)

    def test_changed_owner_or_unreadable_state_prevents_space(self):
        for failure in ('parent', 'pid', 'role', 'name', 'unreadable', 'unknown', 'mixed'):
            tree = library(selected=False)
            box = item(tree, CV.version)
            bound = box['id']
            binding = actor.cv.control_binding(tree, box)
            if failure == 'parent':
                bound.get_parent.return_value = 'another'
            elif failure == 'pid':
                bound.get_process_id.return_value = 43
            elif failure == 'role':
                bound.getRoleName.return_value = 'radio button'
            elif failure == 'name':
                bound.name = 'Different version'
            elif failure == 'unreadable':
                bound.getState.side_effect = RuntimeError('unavailable')
            elif failure == 'unknown':
                bound.getState.return_value.contains = lambda flag: None if flag == 'CHECKED' else flag in bound.flags
            else:
                bound.flags.add('INDETERMINATE')
            journey = Mock()
            journey.snapshot.return_value = tree, VIEW
            with self.subTest(failure=failure), self.assertRaises(actor.WindowFailure):
                actor.choose_cv(journey, FILES, binding, 10**12)
            journey.key.assert_not_called()

    def test_no_assigned_role_yet_still_requires_determinate_radios(self):
        tree = library()
        role = item(tree, 'CV')
        role['states'].remove('CHECKED')
        role['id'].flags.remove('CHECKED')
        actor.library(tree, FILES, 'choosing')
        role['id'].flags.add('INDETERMINATE')
        with self.assertRaises(actor.WindowFailure):
            actor.library(tree, FILES, 'choosing')

    def test_ambiguity_ownership_role_focus_and_guidance_are_terminal(self):
        for key, field, value in [
            (LETTER.version, 'label_ids', (actor.CV,)), (actor.LETTER, 'label_for_ids', (CV.version,)),
            (actor.LETTER, 'actual_parent', 'library'), (LETTER.version, 'description_ids', ('identity',)),
            ('hint', 'name', 'Still looking'), ('identity', 'name', actor.LETTER + ' · Version ' + CV.version),
            ('go', 'description_ids', ('hint',)), ('CV', 'states', actor.cv.AVAILABLE),
            ('Cover letter', 'states', actor.cv.AVAILABLE | {'CHECKED'}),
            (CV.version, 'states', actor.cv.AVAILABLE), (LETTER.version, 'states', actor.cv.AVAILABLE),
            (LETTER.version, 'states', actor.cv.AVAILABLE | {'CHECKED', 'FOCUSED'}),
            (LETTER.version, 'states', actor.cv.AVAILABLE - {'ENABLED'} | {'FOCUSED'}),
        ]:
            tree = library()
            item(tree, key)[field] = value
            with self.subTest(key=key, field=field), self.assertRaises(actor.WindowFailure):
                actor.location(tree, FILES, 'cv')
        tree = library()
        tree.insert(4, node('duplicate', 'library', 'paragraph', actor.GUIDANCE))
        with self.assertRaises(actor.WindowFailure):
            actor.location(tree, FILES, 'cv')

    def test_lost_or_clipped_label_prevents_choice_before_keyboard_navigation(self):
        for key in (actor.CV, CV.version):
            tree = library(selected=False)
            binding = actor.cv.control_binding(tree, item(tree, CV.version))
            item(tree, key)['rect'] = (760, 20, 160, 30)
            journey = Mock()
            journey.snapshot.return_value = tree, VIEW
            with self.assertRaises(actor.WindowFailure):
                actor.choose_cv(journey, FILES, binding, 10**12)
            journey.key.assert_not_called()

    def test_expiry_and_failure_never_mark_a_success(self):
        journey = Mock()
        with patch.object(actor.time, 'time', return_value=200):
            with self.assertRaisesRegex(actor.OriginalFailure, 'original-expired'):
                actor.prepare(journey, {}, INPUTS, 200)
        journey.snapshot.assert_not_called()
        with self.assertRaisesRegex(actor.OriginalFailure, 'reopened-publication'):
            actor.reopen(journey, {}, INPUTS, None, 10**12)
        journey.mark.assert_not_called()
