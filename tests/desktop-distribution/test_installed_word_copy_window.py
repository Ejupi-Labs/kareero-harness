"""Exercise the exact installed Word copy path without desktop input."""

from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_word_copy_window as actor


PACKET = '123e4567-e89b-42d3-a456-000000000022'
VERSION = '123e4567-e89b-42d3-a456-000000000023'
SOURCE = 'Verified source: greenhouse · synthetic · Posting reference: 42'
FILE = SimpleNamespace(filename='CV variant.docx', version=VERSION, digest='a' * 64, size=375,
                       operation='123e4567-e89b-42d3-a456-000000000024')
IDENTITY = ('greenhouse', 'synthetic', '42')
ORIGINAL_REVIEW = 'c' * 64


def row(key, parent, role, value='', *, states=None, labels=(), descriptions=()):
    return {'id': key, 'parent': parent, 'actual_parent': parent, 'role': role, 'native_role': role,
            'name': value, 'text': '', 'description': '', 'rect': (5, 5, 90, 20),
            'states': set(actor.cv.AVAILABLE if states is None else states),
            'label_ids': labels, 'label_for_ids': (), 'description_ids': descriptions,
            'description_for_ids': (), 'pid': 43, 'position': 0}


def card(saved=False):
    tree = [
        row('card', None, 'section' if saved else 'landmark', '' if saved else 'Review your packet',
            labels=() if saved else ('title',)),
        row('title', 'card', 'heading', 'Saved packet' if saved else 'Review your packet'),
        row('id', 'card', 'paragraph', f'Packet version {PACKET}'),
        row('job', 'card', 'paragraph', f'Opportunity: {actor.cv.ROLE}'),
        row('source', 'card', 'paragraph', SOURCE),
        row('members', 'card', 'list'),
        row('member', 'members', 'list item', f'{FILE.filename} · CV · Version {FILE.version} · {FILE.digest}'),
        row('action', 'member' if saved else 'card', 'push button',
            f'Read saved CV · {FILE.filename} · Version {FILE.version}' if saved else 'Save this packet'),
    ]
    for position, item in enumerate(tree[1:]):
        if item['parent'] == 'card':
            item['position'] = position
    return tree


CAPTION_SEPARATORS = (' ', '\t', '\n', '\r', '\r\n', '\u00a0', '\u202f', '\u2028', '\u2029')


def caption_counts(tree):
    for parent in tree:
        children = [child for child in tree if child['parent'] == parent['id']]
        parent['child_count'] = len(children)
        for position, child in enumerate(children):
            child['position'] = position


def redundant_caption_card(before='', after=''):
    tree = card()
    member = tree[-2]
    exact = member['name']
    member['text'] = before + exact + after
    caption = row('caption', 'member', 'paragraph')
    caption['text'] = exact
    tree.insert(-1, caption)
    caption_counts(tree)
    return tree


def library(*, selected=True):
    caption = f'{FILE.filename} · DOCX Version {VERSION}'
    tree = [
        row('library', None, 'section'), row('heading', 'library', 'heading', 'Saved documents'),
        row('file', 'library', 'section'), row('caption', 'file', 'paragraph', caption),
        row('choice', 'file', 'check box', caption, labels=('caption',)),
    ]
    tree[3]['label_for_ids'] = ('choice',)
    if selected:
        tree[4]['states'].add('CHECKED')
        tree[3]['description_for_ids'] = ('role',)
        tree.extend([
            row('role', 'file', 'grouping', f'Use as {caption}', labels=('label',), descriptions=('caption',)),
            row('label', 'role', 'label', f'Use as {caption}'),
            row('prompt', 'role', 'paragraph', 'Choose a role'),
        ])
        tree[6]['label_for_ids'] = ('role',)
        tree[7]['position'] = 1
        for position, (key, name) in enumerate((
            ('cv', 'CV'), ('cover', 'Cover letter'), ('supplement', 'Other document'),
        ), start=2):
            branch = row(key + '-option', 'role', 'section')
            branch['position'] = position
            label = row(key + '-label', branch['id'], 'label', name)
            label['label_for_ids'] = (key,)
            label['position'] = 1
            radio = row(key, branch['id'], 'radio button', name, labels=(key + '-label',))
            tree.extend((branch, radio, label))
    return tree


def redraw(tree, prefix='redrawn-'):
    for item in tree:
        item['id'] = prefix + item['id']
        for key in ('parent', 'actual_parent'):
            if item[key] is not None:
                item[key] = prefix + item[key]
        for key in ('label_ids', 'label_for_ids', 'description_ids', 'description_for_ids'):
            item[key] = tuple(prefix + value for value in item[key])


def wrapped_library(*, selected=True):
    tree = library(selected=selected)
    caption = tree[3]
    caption.update(role='label', native_role='label', name='')
    tree[3:3] = [row('label-row', 'file', 'section')]
    for item in (caption, tree[5]):
        item['parent'] = item['actual_parent'] = 'label-row'
    tree[5:5] = [
        row('filename', 'caption', 'text', f'{FILE.filename} · DOCX'),
        row('version', 'caption', 'text', f'Version {VERSION}'),
    ]
    return tree


def reader(packet, *, expanded=False, focused='confirmed'):
    tree = [
        row('reader', None, 'section'), row('heading', 'reader', 'heading', 'Original saved CV'),
        row('member', 'reader', 'paragraph', f'{FILE.filename} · Version {FILE.version}'),
        row('details', 'reader', 'section'),
        row('summary', 'details', 'toggle button', 'File and review details'),
        row('confirmed', 'reader', 'paragraph', actor.CONFIRMED),
        row('button', 'reader', 'push button', actor.COPY),
    ]
    if expanded:
        tree[5:5] = [row('packet', 'details', 'paragraph', f'Packet version {PACKET} · Word SHA-256 {FILE.digest}'),
                     row('review', 'details', 'paragraph',
                         f'Confirmed Word file · {FILE.size} bytes · Original review {FILE.operation} · '
                         f'Review SHA-256 {ORIGINAL_REVIEW} · Packet review SHA-256 {packet.review_digest}')]
    next(item for item in tree if item['id'] == focused)['states'].add('FOCUSED')
    return tree


def saved_cv_packet():
    return SimpleNamespace(packet_id=PACKET, review_digest='b' * 64,
                           original_review_digest=ORIGINAL_REVIEW, document=FILE)


class PacketWindow(unittest.TestCase):
    def test_saved_file_return_uses_reverse_for_both_back_actions_only(self):
        journey = Mock()
        file = SimpleNamespace(document=FILE, lineage={"opportunity": {"observation": {
            "authority": IDENTITY[0], "tenant": IDENTITY[1], "postingId": IDENTITY[2],
        }}})
        reviewed = SimpleNamespace(packet_id=PACKET)
        with (patch.object(actor, 'activate_pre_packet') as activate,
              patch.object(actor, 'pick_document') as pick,
              patch.object(actor, 'wait', return_value=(None, None, reviewed))):
            self.assertEqual(actor.save_packet(journey, file), PACKET)
        self.assertEqual([(call.args[1], call.kwargs.get('reverse', False)) for call in activate.call_args_list],
                         [('draft-back', True), ('preparation-back', True), ('save-packet', False)])
        pick.assert_called_once_with(journey, FILE)

    def test_conflicting_focus_is_terminal_even_if_the_pinned_action_is_disabled(self):
        view = (0, 0, 100, 100)
        control = row('back', 'panel', 'push button', 'Back to packet')
        panel = row('panel', None, 'section')
        ready = [panel, control]
        disabled = dict(control, states=control['states'] - {'ENABLED'})
        conflict = [panel, disabled, row('first', 'panel', 'push button', states={'FOCUSED'}),
                    row('second', 'panel', 'push button', states={'FOCUSED'})]
        arrived = [panel, dict(control, states=control['states'] | {'FOCUSED'})]
        journey = Mock()
        journey.snapshot.side_effect = [(tree, view) for tree in (ready, conflict, arrived, arrived)]
        with self.assertRaises(actor.WindowFailure) as refused:
            actor.activate_pre_packet(journey, 'preparation-back', lambda tree: tree[1], reverse=True)
        self.assertEqual(refused.exception.reason, 'campaign-focus')
        self.assertEqual(journey.snapshot.call_count, 2)
        journey.key.assert_not_called()

    def test_pre_packet_activation_checks_reverse_focus_and_fresh_target(self):
        view = (0, 0, 100, 100)
        control = row('back', 'panel', 'push button', 'Back to packet')
        focused = dict(control, states=control['states'] | {'FOCUSED'})
        panel = row('panel', None, 'section')
        start = [panel, control]
        arrived = [panel, focused]
        for final in (arrived, [panel], [panel, dict(focused, rect=(5, 85, 90, 20))]):
            with self.subTest(final=final):
                journey = Mock()
                journey.snapshot.side_effect = [(start, view), (start, view), (arrived, view), (final, view)]
                select = lambda tree: next((item for item in tree if item['id'] == 'back'), None)
                with patch.object(actor.time, 'monotonic', return_value=0), patch.object(actor.time, 'sleep'):
                    if final == arrived:
                        actor.activate_pre_packet(journey, 'preparation-back', select, reverse=True)
                    else:
                        with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-preparation-back-lost$'):
                            actor.activate_pre_packet(journey, 'preparation-back', select, reverse=True)
                self.assertEqual([item.args[0] for item in journey.key.call_args_list],
                                 ['shift+Tab', *(['Return'] if final == arrived else [])])

    def test_pre_packet_unreached_and_unavailable_expire_without_return(self):
        view = (0, 0, 100, 100)
        control = row('save', None, 'push button', 'Save this packet')
        for tree, reason in (([], 'unreached'), ([dict(control, states={'VISIBLE'})], 'unavailable')):
            with self.subTest(reason=reason):
                journey = Mock()
                journey.snapshot.return_value = (tree, view)
                clock = [0]
                with patch.object(actor.time, 'monotonic', side_effect=lambda: clock[0]), \
                     patch.object(actor.time, 'sleep', side_effect=lambda _: clock.__setitem__(0, 16)):
                    with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-save-packet-' + reason + '$'):
                        actor.activate_pre_packet(journey, 'save-packet', lambda rows: rows[0] if rows else None)
                journey.key.assert_not_called()

    def test_requires_exact_cv_as_only_member_of_the_reviewed_packet(self):
        for saved in (False, True):
            with self.subTest(saved=saved):
                reviewed = actor.packet_card(card(saved), FILE, IDENTITY, saved, PACKET)
                self.assertEqual((reviewed.packet_id, reviewed.action['id']), (PACKET, 'action'))
        for fault in ('packet', 'role', 'digest', 'extra', 'wrong-branch'):
            with self.subTest(fault=fault):
                tree = card()
                if fault == 'packet':
                    tree[2]['name'] = 'Packet version ' + VERSION
                if fault == 'role':
                    tree[-2]['name'] = tree[-2]['name'].replace(' · CV · ', ' · Other document · ')
                if fault == 'digest':
                    tree[-2]['name'] = tree[-2]['name'].replace(FILE.digest, 'b' * 64)
                if fault == 'extra':
                    tree.append(row('unrelated', 'members', 'list item', 'Extra file'))
                if fault == 'wrong-branch':
                    tree[-1]['parent'] = None
                with self.assertRaises(actor.CopyFailure):
                    actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_reads_the_complete_saved_caption_before_its_own_cv_action(self):
        def saved_with_caption():
            tree = card(True)
            tree[0].update(role='landmark', native_role='landmark', name='Saved packet', label_ids=('title',))
            member, action = tree[-2:]
            paragraph = row('caption', 'member', 'paragraph', member['name'])
            member.update(name='', text=paragraph['name'] + ' ' + action['name'], child_count=2)
            tree.insert(-1, paragraph)
            return tree

        tree = saved_with_caption()
        saved = actor.packet_card(tree, FILE, IDENTITY, True, PACKET)
        self.assertEqual((saved.packet_id, saved.action['id']), (PACKET, 'action'))
        for fault in ('digest', 'version', 'extra-member', 'crossed-action', 'second-action', 'other-list'):
            with self.subTest(fault=fault):
                tree = saved_with_caption()
                caption, action = tree[-2:]
                if fault == 'digest':
                    caption['name'] = caption['name'].replace(FILE.digest, 'b' * 64)
                elif fault == 'version':
                    caption['name'] = caption['name'].replace(FILE.version, PACKET)
                elif fault == 'extra-member':
                    tree.append(row('unrelated', 'members', 'list item', 'Extra file'))
                elif fault == 'crossed-action':
                    action.update(parent='card', actual_parent='card')
                elif fault == 'second-action':
                    tree.append(row('other-action', 'member', 'push button', action['name']))
                else:
                    tree.extend([row('unrelated', 'card', 'list'), row('other', 'unrelated', 'list item')])
                    caption.update(parent='other', actual_parent='other')
                expected = 'campaign-control' if fault == 'second-action' else 'word-copy-packet'
                with self.assertRaisesRegex(actor.cv.WindowFailure, '^' + expected + '$'):
                    actor.packet_card(tree, FILE, IDENTITY, True, PACKET)

    def test_native_review_card_can_project_the_member_in_its_own_text_child(self):
        for item_field in (None, 'name', 'text'):
            with self.subTest(item_field=item_field):
                tree = card()
                member = tree[-2]
                exact = member['name']
                member['name'] = ''
                if item_field:
                    member[item_field] = exact
                caption = row('caption', 'member', 'paragraph')
                caption['text'] = exact
                tree[-1:-1] = [caption, row('caption-text', 'caption', 'text', exact)]
                result = actor.packet_card(tree, FILE, IDENTITY, False, PACKET)
                self.assertEqual((result.packet_id, result.action['id']), (PACKET, 'action'))

    def test_review_accepts_single_boundary_separators_on_the_owned_duplicate_caption(self):
        for separator in CAPTION_SEPARATORS:
            for before, after in ((separator, ''), ('', separator), (separator, '\u202f')):
                with self.subTest(before=before, after=after):
                    tree = redundant_caption_card(before, after)
                    member = actor.packet_card(tree, FILE, IDENTITY, False, PACKET)
                    self.assertEqual((member.packet_id, member.action['id']), (PACKET, 'action'))

    def test_review_refuses_duplicate_caption_without_the_exact_item_and_leaf_proof(self):
        for fault in (
            'absent item name', 'different item name', 'absent caption', 'empty paragraph',
            'changed paragraph name', 'decorated paragraph text', 'wrong native role', 'nonleaf paragraph',
            'wrong item count', 'wrong paragraph count', 'hidden item', 'hidden paragraph', 'editable item',
            'editable paragraph', 'foreign item', 'foreign paragraph', 'detached item', 'detached paragraph',
            'hidden member sibling', 'hidden paragraph sibling',
        ):
            with self.subTest(fault=fault):
                tree = redundant_caption_card('\r\n')
                nodes = actor.cv.index_nodes(tree)
                item, caption = nodes['member'], nodes['caption']
                if fault == 'absent item name':
                    item['name'] = ''
                elif fault == 'different item name':
                    item['name'] += ' changed'
                elif fault == 'absent caption':
                    tree.remove(caption)
                    caption_counts(tree)
                elif fault == 'empty paragraph':
                    caption['text'] = ''
                elif fault == 'changed paragraph name':
                    caption['name'] = caption['text'] + ' changed'
                elif fault == 'decorated paragraph text':
                    caption['name'] = caption['text']
                    caption['text'] += '\u202f'
                elif fault == 'wrong native role':
                    caption['native_role'] = 'section'
                elif fault == 'nonleaf paragraph':
                    tree.insert(-1, row('nested-leaf', 'caption', 'text', caption['text']))
                    caption_counts(tree)
                elif fault == 'wrong item count':
                    item['child_count'] = 2
                elif fault == 'wrong paragraph count':
                    caption['child_count'] = 1
                elif fault == 'hidden item':
                    item['states'].remove('VISIBLE')
                elif fault == 'hidden paragraph':
                    caption['states'].remove('VISIBLE')
                elif fault == 'editable item':
                    item['states'].add('EDITABLE')
                elif fault == 'editable paragraph':
                    caption['states'].add('EDITABLE')
                elif fault == 'foreign item':
                    item['pid'] += 1
                elif fault == 'foreign paragraph':
                    caption['pid'] += 1
                elif fault == 'detached item':
                    item['actual_parent'] = 'card'
                elif fault == 'detached paragraph':
                    caption['actual_parent'] = 'members'
                elif fault == 'hidden member sibling':
                    tree.insert(-1, row('hidden-member', 'members', 'list item', item['name'], states=()))
                    caption_counts(tree)
                elif fault == 'hidden paragraph sibling':
                    tree.insert(-1, row('hidden-caption', 'member', 'paragraph', caption['text'], states=()))
                    caption_counts(tree)
                with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                    actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_review_refuses_extra_or_interior_changes_to_duplicate_item_text(self):
        for fault in ('double leading', 'double trailing', 'mixed separators', 'bullet', 'object',
                      'vertical tab', 'zero-width space', 'interior space', 'interior line break',
                      'different digest', 'duplicate caption'):
            with self.subTest(fault=fault):
                tree = redundant_caption_card()
                item = actor.cv.index_nodes(tree)['member']
                exact = item['name']
                item['text'] = {
                    'double leading': '  ' + exact,
                    'double trailing': exact + '\n\n',
                    'mixed separators': '\r\n\u00a0' + exact,
                    'bullet': '• ' + exact,
                    'object': '\ufffc' + exact,
                    'vertical tab': '\v' + exact,
                    'zero-width space': exact + '\u200b',
                    'interior space': exact.replace(' · CV', '  · CV', 1),
                    'interior line break': exact.replace(' · CV', '\n · CV', 1),
                    'different digest': exact.replace(FILE.digest, 'b' * 64),
                    'duplicate caption': exact + '\n' + exact,
                }[fault]
                with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                    actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_native_review_refuses_conflicting_caption_names_and_text_values(self):
        for source in ('member', 'caption'):
            for exact_field, competing_field in (('name', 'text'), ('text', 'name')):
                with self.subTest(source=source, exact_field=exact_field):
                    tree = card()
                    member = tree[-2]
                    exact = member['name']
                    caption = row('caption', 'member', 'paragraph', exact)
                    tree.insert(-1, caption)
                    projected = member if source == 'member' else caption
                    projected[exact_field] = exact
                    projected[competing_field] = '• ' + exact
                    with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                        actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_native_review_refuses_an_injected_marker_or_competing_caption(self):
        for fault in ('list marker', 'extra text', 'different caption beside the item', 'changed member'):
            with self.subTest(fault=fault):
                tree = card()
                member = tree[-2]
                exact = member['name']
                caption = row('caption', 'member', 'paragraph', exact)
                tree.insert(-1, caption)
                if fault == 'list marker':
                    tree.insert(-1, row('marker', 'member', 'list marker', '•'))
                elif fault == 'extra text':
                    tree.insert(-1, row('marker', 'caption', 'text', '•'))
                elif fault == 'different caption beside the item':
                    tree.insert(-1, row('competing', 'members', 'paragraph', exact.replace(FILE.digest, 'b' * 64)))
                else:
                    member['name'] = caption['name'] = exact.replace(FILE.version, PACKET)
                with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                    actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_native_review_refuses_conflicting_scope_and_member_projections(self):
        for fault in ('unnamed card', 'borrowed heading', 'duplicated card', 'duplicate list',
                      'conflicting member text', 'detached text', 'foreign member text',
                      'foreign source', 'wrong role'):
            with self.subTest(fault=fault):
                tree = card()
                region, heading, _, _, source, members, member, _ = tree
                exact = member['name']
                if fault == 'unnamed card':
                    region.update(name='', label_ids=())
                elif fault == 'borrowed heading':
                    region['label_ids'] = ('foreign-title',)
                    tree.append(row('foreign-title', None, 'heading', heading['name'], states={'FOCUSABLE'}))
                elif fault == 'duplicated card':
                    another = card()
                    redraw(another, 'other-')
                    tree.extend(another)
                elif fault == 'duplicate list':
                    tree.append(row('another-list', 'card', 'list'))
                elif fault == 'conflicting member text':
                    member['text'] = exact.replace(' · CV · ', ' · Cover letter · ')
                elif fault == 'detached text':
                    member['name'] = ''
                    leaf = row('text', 'member', 'text', exact)
                    leaf['actual_parent'] = 'card'
                    tree.insert(-1, leaf)
                elif fault == 'foreign member text':
                    member['name'] = ''
                    tree.insert(-1, row('detached', members['id'], 'text', exact))
                elif fault == 'foreign source':
                    source['name'] = SOURCE.replace('reference: 42', 'reference: 43')
                else:
                    member['name'] = exact.replace(' · CV · ', ' · Other document · ')
                with self.assertRaises(actor.CopyFailure):
                    actor.packet_card(tree, FILE, IDENTITY, False, PACKET)

    def test_conflicting_review_after_arrival_cannot_authorize_save(self):
        file = SimpleNamespace(document=FILE, lineage={'opportunity': {'observation': {
            'authority': IDENTITY[0], 'tenant': IDENTITY[1], 'postingId': IDENTITY[2],
        }}})
        view = (0, 0, 100, 100)
        activate = actor.activate_pre_packet

        def select_save(journey, stage, selector, **kwargs):
            if stage == 'save-packet':
                return activate(journey, stage, selector, **kwargs)

        for message in (actor.REVIEW_UNCONFIRMED, actor.REVIEW_PREPARING):
            for moment in ('first-control', 'traversal', 'before-return'):
                with self.subTest(message=message, moment=moment):
                    journey = Mock()
                    trees = [card() for _ in range(4)]
                    for tree in trees[2:]:
                        actor.cv.index_nodes(tree)['action']['states'].add('FOCUSED')
                    conflict = {'first-control': 1, 'traversal': 2, 'before-return': 3}[moment]
                    trees[conflict].append(row('status', None, 'status', message))
                    journey.snapshot.side_effect = [(tree, view) for tree in trees] + [(card(True), view)]
                    with (patch.object(actor, 'activate_pre_packet', side_effect=select_save),
                          patch.object(actor, 'pick_document')):
                        with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                            actor.save_packet(journey, file)
                    journey.key.assert_not_called()
                    self.assertEqual(journey.snapshot.call_count, conflict + 1)

    def test_caption_must_still_belong_to_the_original_review_before_save_input(self):
        file = SimpleNamespace(document=FILE, lineage={'opportunity': {'observation': {
            'authority': IDENTITY[0], 'tenant': IDENTITY[1], 'postingId': IDENTITY[2],
        }}})
        view = (0, 0, 100, 100)
        activate = actor.activate_pre_packet

        def select_save(journey, stage, selector, **kwargs):
            if stage == 'save-packet':
                return activate(journey, stage, selector, **kwargs)

        for fault in ('decorated item', 'detached caption', 'changed list parent', 'changed duplicate text'):
            with self.subTest(fault=fault):
                if fault == 'changed duplicate text':
                    trees = [redundant_caption_card('\r\n', '\u2028') for _ in range(5)]
                else:
                    trees = [card() for _ in range(5)]
                    for tree in trees:
                        tree.insert(-1, row('caption', 'member', 'paragraph', tree[-2]['name']))
                for tree in trees[:3]:
                    tree[1]['states'].add('FOCUSED')
                for tree in trees[3:]:
                    tree[-1]['states'].add('FOCUSED')
                final = actor.cv.index_nodes(trees[-1])
                if fault == 'decorated item':
                    final['member']['text'] = '• ' + final['member']['name']
                elif fault == 'detached caption':
                    final['caption']['actual_parent'] = 'card'
                elif fault == 'changed duplicate text':
                    final['member']['text'] += '\u2028'
                else:
                    final['members']['actual_parent'] = 'title'
                journey = Mock()
                journey.snapshot.side_effect = [(tree, view) for tree in trees] + [(card(True), view)]
                with (patch.object(actor, 'activate_pre_packet', side_effect=select_save),
                      patch.object(actor, 'pick_document'), patch.object(actor.time, 'sleep')):
                    with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review$'):
                        actor.save_packet(journey, file)
                journey.key.assert_called_once_with('Tab')
                self.assertEqual(journey.snapshot.call_count, len(trees))

    def test_explicit_unconfirmed_review_stops_before_starting_save(self):
        file = SimpleNamespace(document=FILE, lineage={'opportunity': {'observation': {
            'authority': IDENTITY[0], 'tenant': IDENTITY[1], 'postingId': IDENTITY[2],
        }}})
        journey = Mock()
        tree = [
            row('packet', None, 'section'),
            row('status', 'packet', 'status', 'The review is not confirmed. Refresh saved reviews before continuing.'),
            row('refresh', 'packet', 'push button', 'Refresh saved reviews'),
        ]
        journey.snapshot.return_value = (tree, (0, 0, 100, 100))
        clock = [0]
        with (patch.object(actor, 'activate_pre_packet') as activate,
              patch.object(actor, 'pick_document'),
              patch.object(actor.time, 'monotonic', side_effect=lambda: clock[0]),
              patch.object(actor.time, 'sleep', side_effect=lambda _: clock.__setitem__(0, 16))):
            with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-review-unconfirmed$'):
                actor.save_packet(journey, file)
        self.assertEqual([call.args[1] for call in activate.call_args_list],
                         ['draft-back', 'preparation-back'])
        journey.key.assert_not_called()

    def test_library_selection_requires_exact_label_relationships_and_no_other_choice(self):
        tree = library()
        choice, role = actor.library_choice(tree, FILE)
        self.assertEqual((choice['id'], role['id']), ('choice', 'role'))
        tree.insert(4, row('caption-text', 'caption', 'text', f'{FILE.filename} · DOCX Version {VERSION}'))
        self.assertEqual(actor.library_choice(tree, FILE)[0]['id'], 'choice')
        tree = library(selected=False)
        self.assertIsNone(actor.library_choice(tree, FILE)[1])
        for fault in ('missing label', 'empty labels', 'ambiguous labels', 'wrong version',
                      'additional selection', 'wrong role branch'):
            with self.subTest(fault=fault):
                tree = library()
                if fault == 'missing label':
                    actor.cv.index_nodes(tree)['role']['label_ids'] = ('caption',)
                if fault == 'empty labels':
                    actor.cv.index_nodes(tree)['role']['label_ids'] = ()
                if fault == 'ambiguous labels':
                    actor.cv.index_nodes(tree)['role']['label_ids'] = ('label', 'caption', 'label')
                if fault == 'wrong version':
                    tree[3]['name'] = tree[3]['name'].replace(VERSION, PACKET)
                if fault == 'additional selection':
                    tree.append(row('wrong', 'library', 'check box', 'Another CV', states=actor.cv.AVAILABLE | {'CHECKED'}))
                if fault == 'wrong role branch':
                    actor.cv.index_nodes(tree)['role']['parent'] = None
                with self.assertRaises(actor.CopyFailure):
                    actor.library_choice(tree, FILE)

    def test_word_choice_requires_a_complete_inverse_inventory_even_with_full_forward_labels(self):
        tree = library()
        self.assertIsNotNone(actor.library_choice(tree, FILE)[1])
        for owner in ('caption', 'label', 'library'):
            with self.subTest(owner=owner):
                tree = library()
                actor.cv.index_nodes(tree)[owner].pop('label_for_ids')
                with self.assertRaises(actor.CopyFailure):
                    actor.library_choice(tree, FILE)
        tree = library()
        outside = row('external-caption', None, 'label', 'A different file')
        outside['label_for_ids'] = ('role',)
        with self.assertRaises(actor.CopyFailure):
            actor.library_choice([*tree, outside], FILE)
        outside.pop('label_for_ids')
        with self.assertRaises(actor.CopyFailure):
            actor.library_choice([*tree, outside], FILE)

    def test_first_library_read_is_opted_in_and_refusal_restores_ordinary_reads(self):
        journey = Mock()
        journey.word_choice_inverse_labels = False

        def read_first():
            self.assertIs(journey.word_choice_inverse_labels, True)
            raise actor.CopyFailure('library-heading')

        journey.snapshot.side_effect = read_first
        with self.assertRaises(actor.CopyFailure):
            actor.pick_document(journey, FILE)
        self.assertIs(journey.word_choice_inverse_labels, False)
        journey.snapshot.assert_called_once()
        journey.key.assert_not_called()

    def test_one_exact_legend_and_reciprocal_description_belong_to_the_original_file(self):
        for fault in ('none', 'legend-only', 'wrong legend owner', 'missing legend inverse', 'multi-label',
                      'missing description', 'sibling description', 'duplicate description', 'foreign description owner',
                      'missing inverse inventory', 'empty description inverse', 'wrong description inverse',
                      'competing outside caption', 'verified empty outside inverse'):
            with self.subTest(fault=fault):
                tree = library()
                index = actor.cv.index_nodes(tree)
                other = row('external-caption', None, 'label', 'Another version')
                tree.append(other)
                if fault == 'legend-only':
                    index['label']['name'] = 'Use as'
                elif fault == 'wrong legend owner':
                    index['label']['pid'] = 77
                elif fault == 'missing legend inverse':
                    index['label']['label_for_ids'] = ()
                elif fault == 'multi-label':
                    index['role']['label_ids'] = ('label', 'caption')
                elif fault == 'missing description':
                    index['role']['description_ids'] = ()
                elif fault == 'sibling description':
                    index['role']['description_ids'] = ('external-caption',)
                elif fault == 'duplicate description':
                    index['role']['description_ids'] = ('caption', 'caption')
                elif fault == 'foreign description owner':
                    index['caption']['pid'] = 77
                elif fault == 'missing inverse inventory':
                    other.pop('description_for_ids')
                elif fault == 'empty description inverse':
                    index['caption']['description_for_ids'] = ()
                elif fault == 'wrong description inverse':
                    index['caption']['description_for_ids'] = ('choice',)
                elif fault == 'competing outside caption':
                    other['description_for_ids'] = ('role',)
                if fault in ('none', 'verified empty outside inverse'):
                    self.assertIs(actor.library_choice(tree, FILE)[1], index['role'])
                else:
                    with self.assertRaises(actor.CopyFailure):
                        actor.library_choice(tree, FILE)

    def test_opt_in_snapshot_validates_description_relations_before_discarding_foreign_rows(self):
        for fault in (None, 'foreign description for', 'foreign described by', 'foreign label for',
                      'missing description for inventory', 'missing described by inventory',
                      'missing label for inventory'):
            with self.subTest(fault=fault):
                tree = wrapped_library()
                tree[0].update(parent='document', actual_parent='document')
                prefix = [
                    dict(row('application', None, 'application', 'Kareero'), pid=42),
                    dict(row('frame', 'application', 'frame', 'Kareero'), pid=42),
                    row('document', 'frame', 'document web'),
                ]
                outside = row('outside', 'application', 'label', 'Other file caption')
                if fault == 'foreign description for':
                    outside['description_for_ids'] = ('role',)
                elif fault == 'foreign described by':
                    outside.update(role='grouping', native_role='grouping', description_ids=('caption',))
                elif fault == 'foreign label for':
                    outside['label_for_ids'] = ('role',)
                elif fault == 'missing description for inventory':
                    outside.pop('description_for_ids')
                elif fault == 'missing described by inventory':
                    outside.pop('description_ids')
                elif fault == 'missing label for inventory':
                    outside.pop('label_for_ids')
                projected = [*prefix, *tree]
                rows = [*projected, outside]
                view = (0, 0, 100, 100)
                app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(return_value=(rows, view)))
                journey = actor.cv.Journey(app, Mock())
                journey.after_draft = True
                journey.word_choice_inverse_labels = True
                if fault is None:
                    self.assertEqual(journey.snapshot(), (projected, view))
                    self.assertEqual(actor.library_choice(projected, FILE)[1]['id'], 'role')
                else:
                    with self.assertRaisesRegex(actor.cv.WindowFailure, '^campaign-draft-tree-projection$'):
                        journey.snapshot()
                app.snapshot.assert_called_once_with(today=True, interactive=True,
                                                     interactive_diagnostics=True, inverse_labels=True)

                app.snapshot.reset_mock()
                ordinary = actor.cv.Journey(app, Mock())
                self.assertEqual(ordinary.snapshot(), (projected, view))
                app.snapshot.assert_called_once_with(today=True, interactive=True)

    def test_legend_projection_can_split_visible_prefix_and_exact_local_suffix_without_renaming_group(self):
        for fault in ('none', 'reversed', 'crossed parent', 'wrong suffix', 'wrong native group name'):
            with self.subTest(fault=fault):
                tree = library()
                index = actor.cv.index_nodes(tree)
                caption = index['caption']['name']
                index['label']['name'] = 'Use as'
                parts = [row('legend-prefix', 'label', 'text', 'Use as'),
                         row('legend-suffix', 'label', 'text', caption)]
                if fault == 'reversed':
                    parts.reverse()
                elif fault == 'crossed parent':
                    parts[1]['actual_parent'] = 'file'
                elif fault == 'wrong suffix':
                    parts[1]['name'] = caption.replace(VERSION, PACKET)
                elif fault == 'wrong native group name':
                    index['role']['name'] = 'Use as'
                tree.extend(parts)
                if fault == 'none':
                    self.assertIs(actor.library_choice(tree, FILE)[1], index['role'])
                else:
                    with self.assertRaises(actor.CopyFailure):
                        actor.library_choice(tree, FILE)

    def test_wrapped_version_is_proved_inside_its_current_label_relationship(self):
        tree = wrapped_library()
        other_version = '22345678-1234-4234-8234-123456789abc'
        tree += [
            row('other-file', 'library', 'section'),
            row('other-label', 'other-file', 'label', f'{FILE.filename} · DOCX Version {other_version}'),
            row('other-choice', 'other-file', 'check box', f'{FILE.filename} · DOCX Version {other_version}',
                labels=('other-label',)),
        ]
        choice, role = actor.library_choice(tree, FILE)
        self.assertEqual((choice['id'], role['id']), ('choice', 'role'))
        for fault in ('reversed', 'missing', 'short version', 'extra text', 'hidden', 'editable',
                      'foreign parent', 'other label', 'old role caption', 'duplicate exact checkbox'):
            with self.subTest(fault=fault):
                tree = wrapped_library()
                index = actor.cv.index_nodes(tree)
                if fault == 'reversed':
                    tree[5:7] = reversed(tree[5:7])
                elif fault == 'missing':
                    tree.remove(index['version'])
                elif fault == 'short version':
                    index['version']['name'] = 'Version ' + VERSION[:-4]
                elif fault == 'extra text':
                    tree.insert(7, row('extra', 'caption', 'text', 'Other wording'))
                elif fault == 'hidden':
                    index['version']['states'].clear()
                elif fault == 'editable':
                    index['version']['states'].add('EDITABLE')
                elif fault == 'foreign parent':
                    index['version']['actual_parent'] = 'file'
                elif fault == 'other label':
                    index['choice']['label_ids'] = ('filename',)
                elif fault == 'old role caption':
                    index['role']['label_ids'] = ('label', 'retired-caption')
                else:
                    tree.append(dict(index['choice'], id='duplicate'))
                with self.assertRaises(actor.CopyFailure):
                    actor.library_choice(tree, FILE)

    def test_reports_the_exact_library_file_and_checkbox_boundaries(self):
        for fault, phase in (
            ('foreign heading', 'heading'), ('wrong version', 'file'), ('foreign checkbox', 'checkbox'),
            ('crossed label', 'checkbox'), ('additional checked file', 'selection'), ('foreign role', 'role-group-scope'),
        ):
            with self.subTest(fault=fault):
                tree = library()
                tree[3]['native_role'] = tree[3]['role'] = 'label'
                if fault == 'foreign heading':
                    tree[1]['parent'] = tree[1]['actual_parent'] = None
                if fault == 'wrong version':
                    tree[3]['name'] = tree[3]['name'].replace(VERSION, PACKET)
                if fault == 'foreign checkbox':
                    tree[4]['parent'] = tree[4]['actual_parent'] = None
                if fault == 'crossed label':
                    tree.append(row('unrelated', 'library', 'label', 'Other file'))
                    tree[4]['label_ids'] = ('unrelated',)
                if fault == 'additional checked file':
                    tree.append(row('other', 'library', 'check box', 'Other file',
                                    states=actor.cv.AVAILABLE | {'CHECKED'}))
                if fault == 'foreign role':
                    role = actor.cv.index_nodes(tree)['role']
                    role['parent'] = role['actual_parent'] = None
                with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-' + phase + '$'):
                    actor.library_choice(tree, FILE)

    def test_library_remount_only_waits_for_an_unambiguous_scoped_loading_observation(self):
        for fault, phase in (('missing-file', 'file'), ('multiple-headings', 'heading'),
                             ('foreign-loading', 'file'), ('duplicate-loading', 'file')):
            with self.subTest(fault=fault):
                tree = library()[:2]
                if fault == 'multiple-headings':
                    tree.append(row('unrelated-heading', None, 'heading', 'Saved documents'))
                if fault == 'foreign-loading':
                    tree.append(row('foreign-status', None, 'paragraph', 'Loading saved documents and reviews…'))
                if fault == 'duplicate-loading':
                    tree.extend(row(f'load-{key}', 'library', 'paragraph', 'Loading saved documents and reviews…')
                                for key in range(2))
                journey = Mock()
                journey.snapshot.return_value = (tree, (0, 0, 100, 100))
                with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-' + phase + '$'):
                    actor.pick_document(journey, FILE)
                journey.focus.assert_not_called()
                journey.key.assert_not_called()
                self.assertEqual(journey.snapshot.call_count, 1)

    def test_conflicting_inverse_stops_before_space_or_the_next_role_key(self):
        for selected in (False, True):
            for conflict in ('wrong target', 'extra target', 'foreign label', 'duplicate target'):
                with self.subTest(selected=selected, conflict=conflict):
                    snapshots = [wrapped_library(selected=step == 2) for step in range(3 if selected else 2)]
                    for step, tree in enumerate(snapshots):
                        index = actor.cv.index_nodes(tree)
                        index['caption']['label_for_ids'] = ('choice',)
                        if step:
                            index['choice']['states'].add('FOCUSED')
                        if step == 2:
                            index['choice']['states'].add('CHECKED')
                            index['label']['label_for_ids'] = ('role',)
                    if conflict == 'foreign label':
                        other = row('other', 'library', 'label', 'Other CV')
                        other['label_for_ids'] = ('choice',)
                        snapshots[-1].append(other)
                    elif conflict == 'wrong target':
                        index['caption']['label_for_ids'] = ('other',)
                    else:
                        index['caption']['label_for_ids'] += ('other' if conflict == 'extra target' else 'choice',)
                    journey = Mock()
                    journey.snapshot.side_effect = [(tree, (0, 0, 100, 100)) for tree in snapshots]
                    with (patch.object(actor, 'activate_pre_packet') as review,
                          self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-checkbox$')):
                        actor.pick_document(journey, FILE)
                    if selected:
                        journey.key.assert_called_once_with('space')
                    else:
                        journey.key.assert_not_called()
                    review.assert_not_called()

    def test_checkbox_space_reproves_the_same_wrapped_caption_before_cv_space(self):
        for fault in ('none', 'replacement before space', 'displaced caption', 'focus left', 'replacement before cv'):
            with self.subTest(fault=fault):
                snapshots = [wrapped_library(selected=step >= 2) for step in range(5)]
                for step, tree in enumerate(snapshots):
                    index = actor.cv.index_nodes(tree)
                    if step:
                        index['choice' if step < 3 else 'cv']['states'].add('FOCUSED')
                    if step == 4:
                        index['cv']['states'].add('CHECKED')
                    if fault == 'displaced caption' and step == 2:
                        index['label-row']['position'] = 1
                    if fault == 'focus left' and step == 2:
                        index['choice']['states'].remove('FOCUSED')
                        index['cv']['states'].add('FOCUSED')
                    if step == 1 and fault == 'replacement before space':
                        redraw(tree)
                    if step >= 2:
                        redraw(tree, 'replacement-' if step == 3 and fault == 'replacement before cv' else 'redrawn-')
                journey = Mock()
                journey.snapshot.side_effect = [(tree, (0, 0, 100, 100)) for tree in snapshots]
                with patch.object(actor, 'activate_pre_packet') as review:
                    if fault == 'none':
                        actor.pick_document(journey, FILE)
                        review.assert_called_once()
                        spaces = 2
                    else:
                        phase = 'role-pinned' if fault == 'replacement before cv' else 'selection'
                        with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-' + phase + '$'):
                            actor.pick_document(journey, FILE)
                        review.assert_not_called()
                        spaces = 0 if fault == 'replacement before space' else 1
                self.assertEqual([call.args for call in journey.key.call_args_list], [('space',)] * spaces)

    def test_role_in_a_sibling_file_row_cannot_borrow_the_wrapped_caption(self):
        tree = wrapped_library()
        index = actor.cv.index_nodes(tree)
        tree.insert(2, row('rows', 'library', 'section'))
        index['file']['parent'] = index['file']['actual_parent'] = 'rows'
        sibling = row('sibling', 'rows', 'section')
        sibling['position'] = 1
        tree.insert(-2, sibling)
        index['role']['parent'] = index['role']['actual_parent'] = 'sibling'
        with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-role-group-parent$'):
            actor.library_choice(tree, FILE)

    def test_role_group_reports_the_first_failed_predicate(self):
        for fault in ('unchecked-present', 'checked-missing', 'checked-duplicate', 'scope', 'state', 'caption'):
            with self.subTest(fault=fault):
                tree = library(selected=fault != 'checked-missing')
                index = actor.cv.index_nodes(tree)
                choice = index['choice']
                if fault == 'unchecked-present':
                    choice['states'].remove('CHECKED')
                elif fault == 'checked-missing':
                    choice['states'].add('CHECKED')
                elif fault == 'checked-duplicate':
                    tree.append(dict(index['role'], id='another-role'))
                elif fault == 'scope':
                    tree.append(row('unrelated', None, 'section'))
                    index['role']['parent'] = index['role']['actual_parent'] = 'unrelated'
                elif fault == 'state':
                    index['role']['states'].remove('VISIBLE')
                else:
                    index['role']['name'] += ' wrong version'
                with self.assertRaisesRegex(actor.CopyFailure, f'^word-copy-library-role-group-{fault}$'):
                    actor.library_choice(tree, FILE)
        self.assertIn('word-copy-library-role-group', actor.LIBRARY_REASONS)

    def test_cv_space_requires_the_bound_radio_and_guards_review(self):
        def stage(focus, *, selected=False, cv_checked=False):
            tree = library(selected=selected)
            index = actor.cv.index_nodes(tree)
            index['caption'].update(role='label', native_role='label')
            if focus:
                index[focus]['states'].add('FOCUSED')
            if cv_checked:
                index['cv']['states'].add('CHECKED')
            return tree

        phases = {
            'wrong group name': 'role-group-caption', 'wrong legend inverse': 'role-labels',
            'lost caption description': 'role-labels',
            'extra checkbox label': 'checkbox',
            'preselected': 'role-initial', 'crossed radio label': 'role-option-label',
            'missing radio label': 'role-option-label', 'missing inverse': 'role-option-label',
            'foreign radio': 'role-options', 'duplicate radio': 'role-options',
            'focus before space': 'role-focus', 'clipped before space': 'role-focus',
            'changed-role': 'cv', 'focus after space': 'cv', 'conflicting-cv': 'cv',
            'review lost evidence': 'role-option-label',
        }
        for fault in ('none', 'remount-loading', 'redrawn', *phases):
            with self.subTest(fault=fault):
                before = stage('cover' if fault == 'focus before space' else 'cv', selected=True)
                pre = actor.cv.index_nodes(before)
                if fault == 'wrong group name':
                    pre['role']['name'] += ' wrong version'
                if fault == 'wrong legend inverse':
                    pre['label']['label_for_ids'] = ()
                if fault == 'lost caption description':
                    pre['caption']['description_for_ids'] = ()
                if fault == 'extra checkbox label':
                    pre['label']['label_for_ids'] = ('choice',)
                if fault == 'clipped before space':
                    pre['cv']['rect'] = (110, 110, 20, 20)
                if fault == 'preselected':
                    pre['cover']['states'].add('CHECKED')
                if fault == 'crossed radio label':
                    pre['cv']['label_ids'] = ('cover-label',)
                if fault == 'missing radio label':
                    pre['cv']['label_ids'] = ()
                if fault == 'missing inverse':
                    pre['cv-label']['label_for_ids'] = ()
                if fault == 'foreign radio':
                    pre['cover']['actual_parent'] = 'file'
                if fault == 'duplicate radio':
                    before.append(dict(pre['cover'], id='duplicate'))
                after = stage('choice' if fault == 'focus after space' else 'cv', selected=True, cv_checked=True)
                post = actor.cv.index_nodes(after)
                if fault == 'changed-role':
                    post['role']['position'] = 1
                if fault == 'conflicting-cv':
                    post['cover']['states'].add('CHECKED')
                if fault == 'redrawn':
                    redraw(after)
                first_checked = stage('choice', selected=True)
                initial_refusals = {'wrong group name', 'wrong legend inverse', 'extra checkbox label', 'preselected'}
                if fault in initial_refusals:
                    pre['cv']['states'].discard('FOCUSED')
                    pre['choice']['states'].add('FOCUSED')
                    first_checked = before
                snapshots = [stage(None), stage('choice'), first_checked, before, after]
                if fault == 'remount-loading':
                    loading = [row('loading-library', None, 'section'),
                               row('loading-heading', 'loading-library', 'heading', 'Saved documents'),
                               row('loading-confirmation', 'loading-library', 'paragraph',
                                   'Loading saved documents and reviews…')]
                    snapshots[:0] = [loading, loading]
                journey = Mock()
                journey.word_choice_inverse_labels = False
                observed = iter(snapshots)

                def read():
                    self.assertIs(journey.word_choice_inverse_labels, True)
                    return next(observed), (0, 0, 100, 100)

                def review_while_opted_in(_, __, selector):
                    self.assertIs(journey.word_choice_inverse_labels, True)
                    review_tree = stage('cv', selected=True, cv_checked=True)
                    if fault == 'review lost evidence':
                        review_tree.append(row('unrelated', 'library', 'label', 'Conflicting option label'))
                        review_tree[-1]['label_for_ids'] = ('cv',)
                    selector(review_tree)

                journey.snapshot.side_effect = read
                early = set(phases) - {'changed-role', 'focus after space', 'conflicting-cv', 'review lost evidence'}
                with patch.object(actor, 'activate_pre_packet', side_effect=review_while_opted_in) as review:
                    if fault in ('none', 'remount-loading', 'redrawn'):
                        actor.pick_document(journey, FILE)
                        review.assert_called_once()
                    else:
                        phase = phases[fault]
                        with self.assertRaisesRegex(actor.CopyFailure, '^word-copy-library-' + phase + '$'):
                            actor.pick_document(journey, FILE)
                        if fault != 'review lost evidence':
                            review.assert_not_called()
                    spaces = 1 if fault in early else 2
                    self.assertEqual([call.args for call in journey.key.call_args_list], [('space',)] * spaces)
                if fault in initial_refusals:
                    self.assertEqual(journey.focus.call_count, 1)
                    self.assertEqual(journey.snapshot.call_count, 3)
                self.assertIs(journey.word_choice_inverse_labels, False)

    def test_cancel_is_verified_before_the_only_explicit_copy(self):
        packet = SimpleNamespace(document=FILE, packet_id=PACKET)
        folder = Path('/synthetic/home/word-copy')
        timeline = []
        journey = Mock()
        with (patch.object(actor, 'open_copy_panel', side_effect=lambda *args, **kwargs: timeline.append('open')),
              patch.object(actor, 'use_chooser', side_effect=lambda journey, packet, folder, action: timeline.append(action))):
            actor.copy_from_packet(journey, packet, folder, lambda: timeline.append('unchanged'))
        self.assertEqual(timeline, ['open', 'cancel', 'unchanged', 'save'])

    def test_failed_cancel_verification_prevents_reopening_the_chooser(self):
        packet = SimpleNamespace(document=FILE, packet_id=PACKET)
        stop = RuntimeError('private diagnostics are handled by the receipt driver')
        with (patch.object(actor, 'open_copy_panel'), patch.object(actor, 'use_chooser') as chooser,
              self.assertRaises(RuntimeError)):
            actor.copy_from_packet(Mock(), packet, Path('/synthetic/home/word-copy'), Mock(side_effect=stop))
        self.assertEqual([call.args[-1] for call in chooser.call_args_list], ['cancel'])

    def test_confirmed_reader_binds_packet_review_digest_before_copy(self):
        packet = saved_cv_packet()
        expanded = reader(packet, expanded=True, focused='summary')
        self.assertIsNone(actor.original_reader(reader(packet), packet))
        self.assertEqual(actor.original_reader(expanded, packet)['id'], 'button')
        for field in ('review_digest', 'original_review_digest'):
            with self.subTest(field=field), self.assertRaises(actor.CopyFailure):
                actor.original_reader(expanded, SimpleNamespace(**{**vars(packet), field: 'd' * 64}))

        hidden = reader(packet, expanded=True, focused='summary')
        next(item for item in hidden if item['id'] == 'review')['states'].discard('VISIBLE')
        self.assertIsNone(actor.original_reader(hidden, packet))
        misplaced = reader(packet, expanded=True, focused='summary')
        wrong_branch = next(item for item in misplaced if item['id'] == 'review')
        wrong_branch['parent'] = wrong_branch['actual_parent'] = 'reader'
        with self.assertRaises(actor.CopyFailure):
            actor.original_reader(misplaced, packet)

    def test_reader_expands_the_scoped_details_once_before_copy(self):
        packet = saved_cv_packet()
        for focused in ('summary', 'confirmed'):
            with self.subTest(focus_after_expansion=focused):
                journey = Mock()
                expanded = False
                actions = []

                def activate(label, *args, selector, **kwargs):
                    nonlocal expanded
                    if label == actor.cv.action_label('Read saved CV', VERSION):
                        self.assertEqual(selector(card(saved=True))[0]['id'], 'action')
                    elif label == 'File and review details':
                        self.assertFalse(expanded)
                        self.assertTrue(kwargs['reverse'])
                        self.assertEqual(selector(reader(packet))[0]['id'], 'summary')
                        expanded = True
                    else:
                        self.assertTrue(expanded)
                        self.assertEqual(label, actor.COPY)
                        self.assertEqual(selector(reader(packet, expanded=True, focused=focused))[0]['id'], 'button')
                    actions.append(label)

                journey.activate.side_effect = activate
                def snapshot():
                    if not actions:
                        tree = card(saved=True)
                    elif expanded:
                        tree = reader(packet, expanded=True, focused=focused)
                    else:
                        tree = reader(packet)
                    return tree, (0, 0, 800, 600)

                journey.snapshot.side_effect = snapshot
                actor.open_copy_panel(journey, packet, IDENTITY)
                self.assertEqual(actions, [actor.cv.action_label('Read saved CV', VERSION),
                                           'File and review details', actor.COPY])

    def test_reader_refuses_unowned_or_preexpanded_details_before_keyboard_activation(self):
        packet = saved_cv_packet()
        for defect in ('focus', 'duplicate', 'outside', 'preexpanded', 'plain text', 'substituted'):
            with self.subTest(defect=defect):
                initial = reader(packet, expanded=defect == 'preexpanded',
                                 focused='button' if defect == 'focus' else 'confirmed')
                summary = next(item for item in initial if item['id'] == 'summary')
                if defect == 'duplicate':
                    initial.append(row('other-summary', 'reader', 'toggle button', 'File and review details'))
                elif defect == 'outside':
                    summary['parent'] = summary['actual_parent'] = None
                elif defect == 'plain text':
                    summary['role'] = summary['native_role'] = 'paragraph'
                journey = Mock()
                journey.snapshot.side_effect = [(card(saved=True), ()), (initial, ())]
                actions = []

                def activate(label, *args, selector, **kwargs):
                    if defect == 'substituted' and label == 'File and review details':
                        changed = reader(packet)
                        next(item for item in changed if item['id'] == 'summary')['id'] = 'replaced-summary'
                        selector(changed)
                    actions.append(label)

                journey.activate.side_effect = activate
                with self.assertRaises(actor.CopyFailure):
                    actor.open_copy_panel(journey, packet, IDENTITY)
                self.assertEqual(actions, [actor.cv.action_label('Read saved CV', VERSION)])

    def test_expanded_wrong_original_review_receives_no_copy_input(self):
        packet = saved_cv_packet()
        journey = Mock()
        expanded = reader(packet, expanded=True, focused='summary')
        details = next(item for item in expanded if item['id'] == 'review')
        details['name'] = details['name'].replace(ORIGINAL_REVIEW, 'd' * 64)
        journey.snapshot.side_effect = [(card(saved=True), ()), (reader(packet), ()), (expanded, ())]
        with self.assertRaises(actor.CopyFailure):
            actor.open_copy_panel(journey, packet, IDENTITY)
        self.assertEqual([call.args[0] for call in journey.activate.call_args_list],
                         [actor.cv.action_label('Read saved CV', VERSION), 'File and review details'])

    def test_restart_rejects_another_assessment_without_input(self):
        packet = SimpleNamespace(goal_id='goal', campaign_id='campaign', assessment_id='original',
                                 vacancy_id='vacancy', verification_id='verification')
        source = {'context': {'campaignId': 'campaign', 'assessmentId': 'different',
                              'selection': {'goalId': 'goal', 'vacancyId': 'vacancy'}},
                  'publication': {'verificationId': 'verification'}}
        journey = Mock()
        with self.assertRaises(actor.CopyFailure):
            actor.check_after_restart(journey, source, packet, Path('/synthetic/home/word-copy'))
        self.assertEqual(journey.mock_calls, [])

    def test_restart_uses_the_same_confirmed_reader_before_checking_the_copy(self):
        packet = saved_cv_packet()
        packet.goal_id, packet.campaign_id, packet.assessment_id = 'goal', 'campaign', 'assessment'
        packet.vacancy_id, packet.verification_id = 'vacancy', 'verification'
        scope = {'context': {'campaignId': 'campaign', 'assessmentId': 'assessment',
                             'selection': {'goalId': 'goal', 'vacancyId': 'vacancy'}},
                 'publication': {'verificationId': 'verification', 'title': actor.cv.ROLE,
                                 'identity': dict(zip(('authority', 'tenant', 'postingId'), IDENTITY))}}
        timeline = []
        journey = Mock()
        folder = Path('/synthetic/home/word-copy')
        with (patch.object(actor.cv, 'open_goal'), patch.object(actor, 'activate'),
              patch.object(actor, 'open_copy_panel', side_effect=lambda *args: timeline.append('reader')) as open_reader,
              patch.object(actor, 'use_chooser', side_effect=lambda *args: timeline.append('check')) as choose):
            actor.check_after_restart(journey, scope, packet, folder)
        open_reader.assert_called_once_with(journey, packet, IDENTITY)
        choose.assert_called_once_with(journey, packet, folder, 'check')
        self.assertEqual(timeline, ['reader', 'check'])


class FirstWordCopyTreeControls(unittest.TestCase):
    def setUp(self):
        self.packet = saved_cv_packet()
        self.folder = Path('/synthetic/home/word-copy')
        self.viewport = (0, 0, 800, 600)
        self.app = Mock(process=SimpleNamespace(pid=43), campaign_ancestry=None, campaign_document_ancestry=None)
        self.journey = actor.cv.Journey(self.app, Mock())
        self.journey.key = Mock()
        self.cancel = Mock()
        self.frame = [row('application', None, 'application'), row('window', 'application', 'frame', 'Kareero')]

    def test_first_reader_tree_refuses_before_input_and_never_resamples(self):
        for fault, detail in (('acquisition', 'acquisition'), ('recheck', 'recheck'), ('hidden', 'extra-window-hidden'),
                              ('showing', 'extra-window-showing'), ('ancestry', 'ancestry'), ('projection', 'projection')):
            with self.subTest(fault=fault):
                self.app.snapshot.reset_mock(side_effect=True)
                self.journey.ancestry = None
                if fault in ('acquisition', 'recheck'):
                    self.app.snapshot.side_effect = actor.WindowFailure(
                        'today-tree' if fault == 'acquisition' else 'campaign-draft-tree-recheck-content')
                else:
                    tree = list(self.frame)
                    if fault in ('hidden', 'showing'):
                        tree.append(row('extra', 'application', 'dialog',
                                        states={'VISIBLE', 'SHOWING'} if fault == 'showing' else set()))
                    elif fault == 'ancestry':
                        self.journey.ancestry = ('wrong retained frame',)
                    else:
                        tree[1] = dict(tree[1], parent=None)
                    self.app.snapshot.return_value = (tree, self.viewport)
                with self.assertRaisesRegex(actor.WindowFailure, '^word-copy-tree-reader-' + detail + '$'):
                    actor.copy_from_packet(self.journey, self.packet, self.folder, self.cancel)
                self.assertEqual(self.app.snapshot.call_count, 1)
                self.journey.key.assert_not_called()
                self.cancel.assert_not_called()

    def test_cancel_result_tree_failure_preserves_the_single_native_cancellation(self):
        control = row('save', 'window', 'push button', actor.SAVE)
        control['states'].add('FOCUSED')
        self.app.snapshot.side_effect = [([*self.frame, control], self.viewport)] * 4 + [
            actor.WindowFailure('campaign-draft-tree-recheck-state'),
        ]
        with (patch.object(actor, 'open_copy_panel'),
              patch.object(actor, 'copy_panel', side_effect=lambda tree, packet: tree),
              patch.object(actor.gtk, 'pin_main'), patch.object(actor.gtk, 'choose_folder') as chooser,
              self.assertRaisesRegex(actor.WindowFailure, '^word-copy-tree-cancel-result-recheck$')):
            actor.copy_from_packet(self.journey, self.packet, self.folder, self.cancel)
        chooser.assert_called_once_with(self.app, 'cancel', self.packet.packet_id, self.packet.document.filename, self.folder)
        self.journey.key.assert_called_once_with('Return')
        self.assertEqual(self.app.snapshot.call_count, 5)
        self.cancel.assert_not_called()

    def test_save_and_cold_check_keep_the_historical_tree_refusal(self):
        for action in ('save', 'check'):
            with self.subTest(action=action):
                self.app.snapshot.reset_mock()
                self.app.snapshot.side_effect = actor.WindowFailure('today-tree')
                with self.assertRaisesRegex(actor.WindowFailure, '^campaign-tree$'):
                    actor.use_chooser(self.journey, self.packet, self.folder, action)
                self.app.snapshot.assert_called_once_with(today=True, interactive=True)
                self.journey.key.assert_not_called()


    def test_native_chooser_refusal_keeps_its_original_reason_and_stops_before_result(self):
        control = row('save', 'window', 'push button', actor.SAVE)
        control['states'].add('FOCUSED')
        self.app.snapshot.return_value = ([*self.frame, control], self.viewport)
        from installed_word_folder import FolderFailure
        with (patch.object(actor, 'open_copy_panel'),
              patch.object(actor, 'copy_panel', side_effect=lambda tree, packet: tree),
              patch.object(actor.gtk, 'pin_main'),
              patch.object(actor.gtk, 'choose_folder', side_effect=FolderFailure('word-folder-owner')) as chooser,
              self.assertRaisesRegex(actor.WindowFailure, '^word-folder-owner$')):
            actor.copy_from_packet(self.journey, self.packet, self.folder, self.cancel)
        chooser.assert_called_once()
        self.journey.key.assert_called_once_with('Return')
        self.assertEqual(self.app.snapshot.call_count, 4)
        self.cancel.assert_not_called()


class FirstReaderConfirmation(unittest.TestCase):
    def visit(self, fault=None, *, structural=None, gains=(), timeout=None,
              terminal=None, expected_terminal=None, terminal_reads=0):
        from contextlib import nullcontext

        if terminal is None and (fault in ('absent', 'stale') or timeout == 'no-gain'):
            terminal, terminal_reads = 'snapshot-error', 1
            if fault not in ('timeout-and-teardown', 'native-event-pending-at-timeout'):
                expected_terminal = 'terminal-snapshot'

        packet = saved_cv_packet()
        viewport = (0, 0, 800, 600)
        app = Mock(process=SimpleNamespace(pid=43), window='0x2',
                   campaign_ancestry=None, campaign_document_ancestry=None)
        journey = actor.cv.Journey(app, Mock())
        log, queued, registered = [], [], []
        clock = [0.0]
        phase = ['packet']
        native = {}
        focus_event = 'object:state-changed:focused'
        registration_changes = ('register-focus', 'register-name', 'register-role',
                                'register-identity', 'register-disabled', 'register-not-showing')
        ownership_cutoffs = {
            'return-ownership-timeout': 'packet',
            'tab-ownership-timeout': 'confirmation',
            'details-ownership-timeout': 'navigation',
        }

        def project(content, document='document', *, frame='window', document_role='document web'):
            tree = [row('application', None, 'application'),
                    row(frame, 'application', 'frame', 'Kareero'),
                    row(document, frame, document_role)]
            tree[1]['states'].add('ACTIVE')
            for item in content:
                tree.append(dict(item, parent=item['parent'] or document,
                                 actual_parent=item['actual_parent'] or document))
            caption_counts(tree)
            for item in tree:
                node = native.setdefault(item['id'], Mock())
                node.getRoleName.return_value = item['native_role']
                node.get_process_id.return_value = item['pid']
                node.name, node.childCount = item['name'], item['child_count']
                node.getState.return_value.contains.side_effect = item['states'].__contains__
                node.queryText.return_value.characterCount = len(item['name'])
                node.queryText.return_value.getText.return_value = item['name']
            for item in tree:
                node = native[item['id']]
                node.getApplication.return_value = native['application']
                node.get_parent.return_value = native.get(item['parent'])
                node.get_index_in_parent.return_value = item['position']
                children = tuple(native[child['id']] for child in tree if child['parent'] == item['id'])
                node.getChildAtIndex.side_effect = children.__getitem__
            return [dict(item, id=native[item['id']], parent=native.get(item['parent']),
                         actual_parent=native.get(item['actual_parent'])) for item in tree]

        packet_tree = card(saved=True)
        packet_tree[-1]['states'].add('FOCUSED')
        if terminal == 'stale-reader':
            stale = reader(packet)
            stale[0]['parent'] = stale[0]['actual_parent'] = 'member'
            next(item for item in stale if item['id'] == 'member')['id'] = 'reader-member'
            for item in stale:
                item['states'].discard('FOCUSED')
            packet_tree.extend(stale)
        first = project(packet_tree)
        if terminal == 'crossed-ancestry':
            journey.ancestry = actor.cv.campaign_ancestry(first)
        journey.starting_document_path = actor.cv.campaign_document_path(first)
        original_path = journey.starting_document_path
        different_path = (*original_path[:-1], (*original_path[-1][:-1], 999))
        if fault == 'projected-initial-document':
            journey.starting_document_path = different_path
        path_of = actor.cv.campaign_document_path
        confirmation = actor.ReaderConfirmation

        def document_path(tree):
            # The complete projection must first verify the original path.
            if (fault == 'document-final-changed' and phase[0] == 'confirmation'
                    and journey.word_confirmation_stage is None):
                return different_path
            return path_of(tree)

        def at_confirmation_entry(*args):
            # Inject the defensive path failure only at the subsequent check.
            if fault == 'document-initial-absent':
                with patch.object(actor.cv, 'campaign_document_path', return_value=None):
                    return confirmation(*args)
            if fault == 'document-initial-changed':
                with patch.object(actor.cv, 'campaign_document_path', return_value=different_path):
                    return confirmation(*args)
            return confirmation(*args)

        visibility = fault.split("-", 3)[1:] if fault and fault.startswith("visibility-") else None

        def change_visibility():
            _, surface, state = visibility
            node = native['window' if surface == 'frame' else 'document']
            node.getState.return_value.contains.reset_mock()
            if state == 'absent':
                node.getState.return_value = None
                return
            states = {
                'defunct': {'DEFUNCT'},
                'not-visible': set(),
                'not-showing': {'VISIBLE'},
            }
            node.getState.return_value.contains.side_effect = states[state].__contains__

        def arrival_api():
            if visibility and visibility[0] == 'setup':
                change_visibility()
            if structural in ('setup', 'all'):
                native['document'].getState.return_value.contains.side_effect = {'VISIBLE'}.__contains__
            return api, pump, constants, type(None)

        def change_live_document(detail):
            node = native['document']
            if detail == 'role':
                node.getRoleName.return_value = 'section'
            elif detail == 'visibility':
                node.getState.return_value.contains.side_effect = {'VISIBLE'}.__contains__
            elif detail == 'parent':
                node.get_index_in_parent.return_value = 1
            elif detail == 'application':
                node.getApplication.return_value = Mock()
            elif detail == 'owner':
                node.get_process_id.return_value = 57

        constants = SimpleNamespace(**{'STATE_' + flag: flag for flag in (
            'FOCUSED', 'FOCUSABLE', 'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'DEFUNCT', 'ACTIVE', 'EDITABLE',
        )})

        def factory(receive, _):
            def emit(source):
                before = len(source.mock_calls) if source is not None else 0
                receive(SimpleNamespace(type=focus_event, detail1=1, source=source), None)
                if source is not None:
                    self.assertEqual(len(source.mock_calls), before, 'Callback must remain passive')

            def register(kind, _, application):
                self.assertEqual((kind, application), (focus_event, native['application']))
                log.append('register')
                if fault == 'setup':
                    return False
                registered.append(kind)
                if fault == 'stale':
                    # An earlier focus event is queued, but the live packet still owns the button.
                    project(reader(packet))
                    previous_status = native['confirmed']
                    project(packet_tree)
                    queued.append(lambda: emit(previous_status))
                if fault in registration_changes:
                    def replace_during_drain():
                        log.append('changed-during-registration')
                        changed = card(saved=True)
                        action = changed[-1]
                        action['states'].add('FOCUSED')
                        if fault == 'register-focus':
                            action['states'].discard('FOCUSED')
                            changed[1]['states'].add('FOCUSED')
                        elif fault == 'register-name':
                            action['name'] += ' changed'
                        elif fault == 'register-role':
                            action['role'] = action['native_role'] = 'heading'
                        elif fault == 'register-identity':
                            action['id'] = 'another-native-button'
                        elif fault == 'register-disabled':
                            action['states'].discard('ENABLED')
                        elif fault == 'register-not-showing':
                            action['states'].discard('SHOWING')
                        project(changed)

                    queued.append(replace_during_drain)
                if visibility and visibility[0] == 'dispatch':
                    queued.append(change_visibility)
                if structural == 'dispatch':
                    queued.append(lambda: setattr(native['document'].getState.return_value.contains,
                                                  'side_effect', {'VISIBLE'}.__contains__))
                elif structural == 'setup':
                    queued.append(lambda: setattr(native['document'].getState.return_value.contains,
                                                  'side_effect', {'VISIBLE', 'SHOWING'}.__contains__))
                if fault and fault.startswith('document-before-'):
                    queued.append(lambda: change_live_document(fault.removeprefix('document-before-')))
                return True

            def deregister(kind):
                log.append('deregister')
                self.assertEqual(registered.pop(), kind)
                if fault == 'late-event-on-removal':
                    queued.append(lambda: self.fail('No dispatch after removal'))
                if fault == 'lost-terminal-session':
                    app.active.side_effect = OSError('private session fault')
                if fault == 'changed-terminal-owner':
                    app.window = '0x3'
                return (fault not in ('timeout-and-teardown', 'nonquiet-and-teardown', 'teardown')
                        and visibility != ['event', 'frame', 'defunct'])

            deliver.side_effect = emit
            native['emit-event'] = receive
            return SimpleNamespace(register_with_app=register, deregister=deregister)

        deliver = Mock()
        api = SimpleNamespace(EventListener=SimpleNamespace(new=factory), Accessible=Mock)
        pump = SimpleNamespace(pending=lambda: bool(queued), iteration=lambda _: queued.pop(0)())

        def sleep(seconds):
            clock[0] += max(seconds, .001)
            if fault in ('native-event-pending-at-timeout', 'nonquiet-and-teardown') and clock[0] >= 15:
                def late_event():
                    self.fail('The terminal timeout must not dispatch another event')
                queued.append(late_event)

        def terminal_snapshot():
            self.assertEqual(registered, [], 'The original listener must have retired')
            self.assertEqual(queued, [], 'An unexamined event is not a pure no-gain timeout')
            log.append('read-terminal')
            self.assertEqual(log.count('read-terminal'), 1)
            if terminal == 'snapshot-error':
                raise actor.WindowFailure('campaign-draft-tree-recheck-structure')
            if terminal == 'window-replaced':
                raise actor.WindowFailure('window-identity')
            content = card(saved=True)
            content[-1]['states'].add('FOCUSED')
            if terminal == 'crossed-packet':
                content[2]['name'] = 'Packet version ' + 'c' * 64
            if terminal == 'replaced-opener':
                content[-1]['id'] = 'another-opener'
            if terminal == 'hidden-opener':
                content[-1]['states'].discard('VISIBLE')
            if terminal == 'clipped-opener':
                content[-1]['rect'] = (790, 0, 20, 20)
            if terminal in ('opener-only', 'crossed-packet', 'replaced-opener', 'hidden-opener', 'clipped-opener'):
                return project(content), viewport

            # Readers in the packet retain the original document identity and
            # their own heading and status, separately from the packet opener.
            body = reader(packet)
            body[0]['parent'] = body[0]['actual_parent'] = 'member'
            heading = next(item for item in body if item['id'] == 'heading')
            member = next(item for item in body if item['id'] == 'member')
            member['id'] = 'reader-member'
            status = next(item for item in body if item['id'] == 'confirmed')
            for item in body:
                item['states'].discard('FOCUSED')
            content[-1]['states'].discard('FOCUSED')
            if terminal == 'reader-confirmed-focused':
                status['states'].add('FOCUSED')
            else:
                heading['states'].add('FOCUSED')
            if terminal in ('reader-pending', 'reader-retry', 'reader-unavailable',
                            'malformed-status', 'contradictory-status'):
                body = [item for item in body if item['id'] != 'button']
                status['name'] = {
                    'reader-pending': 'Checking the original saved CV…',
                    'reader-retry': 'To retry, choose Read saved CV.',
                    'reader-unavailable': ('The workspace could not be checked. '
                                           'Choose Read saved CV again or Back to packet.'),
                    'malformed-status': 'Checking another saved CV…',
                    'contradictory-status': 'Checking the original saved CV…',
                }[terminal]
                if terminal == 'reader-unavailable':
                    body.append(row('retry', 'reader', 'push button', 'Read saved CV again'))
                if terminal == 'contradictory-status':
                    body.append(row('another-status', 'reader', 'paragraph', actor.CONFIRMED))
            if terminal == 'missing-heading':
                body.remove(heading)
                content[-1]['states'].add('FOCUSED')
                status['name'] = 'Checking the original saved CV…'
                body.remove(next(item for item in body if item['id'] == 'button'))
            if terminal == 'extra-sibling':
                content[-1]['states'].add('FOCUSED')
                body = [row('unclassified', 'member', 'section')]
            if terminal == 'crossed-file':
                member['name'] = f'Another.docx · Version {FILE.version}'
            if terminal == 'competing-reader':
                body.extend([row('peer', 'card', 'section'),
                             row('peer-heading', 'peer', 'heading', 'Original saved CV')])
            if terminal == 'wrong-reader-slot':
                body[0]['parent'] = body[0]['actual_parent'] = 'card'
            if terminal == 'foreign-owner':
                for item in body:
                    item['pid'] = 999
            if terminal == 'unavailable-status':
                status['states'].discard('SHOWING')
            if terminal == 'missing-focus':
                heading['states'].discard('FOCUSED')
            if terminal == 'competing-focus':
                status['states'].add('FOCUSED')
            # Let Journey verify the complete native rows. An application
            # snapshot exception would only exercise the acquisition guard.
            return project(content + body,
                           'replacement-document' if terminal == 'changed-document' else 'document',
                           frame='replacement-frame' if terminal == 'crossed-ancestry' else 'window',
                           document_role='document frame' if terminal == 'crossed-document' else 'document web'), viewport

        def snapshot(**_):
            step = phase[0]
            if step == 'confirmation' and terminal is not None:
                return terminal_snapshot()
            log.append('read-' + step)
            if step == 'packet':
                return first, viewport
            if step == 'confirmation':
                self.assertIn('focus-delivery', log, 'No full read may precede the native event')
                if fault == 'read-timeout':
                    clock[0] = 15.0
                if fault in ('relations', 'recheck'):
                    detail = 'relations' if fault == 'relations' else 'recheck-structure'
                    raise actor.WindowFailure('campaign-draft-tree-' + detail)
                return project(reader(packet, focused='button' if fault == 'wrong-status' else 'confirmed'),
                               'replacement-document' if fault == 'projected-final-document' else 'document'), viewport
            if step == 'navigation' and fault == 'navigation':
                raise actor.WindowFailure('campaign-draft-tree-relations')
            return project(reader(packet, expanded=step == 'expanded',
                                  focused='button' if step == 'expanded' else 'summary')), viewport

        def key(value):
            if (value, phase[0]) == ('Return', 'packet'):
                log.append('reader-return')
                phase[0] = 'confirmation'
                if fault in ('absent', 'stale', 'timeout-and-teardown', 'native-event-pending-at-timeout',
                             'late-event-on-removal', 'nonquiet-and-teardown',
                             'lost-terminal-session', 'changed-terminal-owner'):
                    return
                project(reader(packet))
                if timeout == 'dispatch':
                    clock[0] = 15.0
                    return
                if gains:
                    for kind in gains:
                        def gain(kind=kind):
                            log.append('focus-delivery')
                            if kind in ('focus-loss', 'wrong-kind', 'malformed'):
                                event = Mock(type=focus_event, rawType=None, detail1=1)
                                if kind == 'focus-loss':
                                    event.detail1 = 0
                                elif kind == 'wrong-kind':
                                    event.type = 'object:property-change'
                                else:
                                    event = SimpleNamespace(type=focus_event, detail1=1)
                                native['emit-event'](event, None)
                                return
                            if kind == 'missing-source':
                                deliver(None)
                                return
                            if kind == 'prior-confirmation':
                                deliver(native['action'])
                                return
                            state = {'FOCUSED', 'VISIBLE', 'SHOWING'}
                            node = Mock(name='native confirmation source')
                            node.name = actor.CONFIRMED
                            node.get_process_id.return_value = 43
                            node.getApplication.return_value = native['application']
                            node.get_parent.return_value = native['document']
                            if kind == 'state-unavailable':
                                node.getState.return_value = None
                            else:
                                if kind == 'defunct':
                                    state.add('DEFUNCT')
                                elif kind in ('unfocused', 'invisible', 'not-showing'):
                                    state.remove({'unfocused': 'FOCUSED', 'invisible': 'VISIBLE',
                                                  'not-showing': 'SHOWING'}[kind])
                                node.getState.return_value.contains.side_effect = state.__contains__
                            if kind == 'text-unavailable':
                                node.name = ''
                                node.queryText.side_effect = NotImplementedError('private detail')
                            elif kind == 'wording':
                                node.name = 'Different private wording'
                            elif kind == 'ancestry':
                                def read_parent():
                                    clock[0] = 15.0
                                    return native['document']
                                node.get_parent.side_effect = read_parent
                            elif kind == 'queued':
                                clock[0] = 15.0
                            deliver(node)
                            if kind == 'queued':
                                node.getState.assert_not_called()
                        queued.append(gain)
                    return
                source = native['button' if fault == 'unrelated' else 'confirmed']
                if fault == 'owner':
                    source.get_process_id.return_value = 57
                    source.getApplication.return_value = Mock()
                if fault == 'document':
                    other_document = Mock()
                    other_document.get_process_id.return_value = source.get_process_id()
                    other_document.getApplication.return_value = source.getApplication()
                    other_document.getRoleName.return_value = 'document web'
                    other_document.get_parent.return_value = None
                    source.get_parent.return_value = other_document
                if fault == 'document-ancestry-detached':
                    source.get_parent.return_value = None
                if fault == 'document-ancestry-cycle':
                    source.get_parent.return_value = source
                if fault == 'document-ancestry-depth':
                    parent = native['document']
                    for _ in range(56):
                        node = Mock()
                        node.get_process_id.return_value = source.get_process_id()
                        node.getApplication.return_value = source.getApplication()
                        node.getRoleName.return_value = 'section'
                        node.get_parent.return_value = parent
                        parent = node
                    source.get_parent.return_value = parent
                if visibility and visibility[0] == 'event':
                    change_visibility()
                if structural in ('event', 'all'):
                    native['document'].getState.return_value.contains.side_effect = {'VISIBLE'}.__contains__
                if fault and fault.startswith('document-after-'):
                    change_live_document(fault.removeprefix('document-after-'))
                if fault in ('hidden', 'defunct', 'status-not-showing'):
                    states = {'FOCUSED', 'VISIBLE'}
                    if fault == 'hidden':
                        states.discard('VISIBLE')
                    elif fault == 'defunct':
                        states.update(('SHOWING', 'DEFUNCT'))
                    source.getState.return_value.contains.side_effect = states.__contains__

                def deliver_after_return():
                    log.append('focus-delivery')
                    deliver(source)

                queued.append(deliver_after_return)
            elif (value, phase[0]) == ('shift+Tab', 'confirmation'):
                log.append('details-tab')
                phase[0] = 'navigation'
            elif (value, phase[0]) == ('Return', 'navigation'):
                log.append('details-return')
                phase[0] = 'expanded'
            else:
                self.assertEqual((value, phase[0]), ('Return', 'expanded'))
                log.append('copy-return')

        def keyboard_command(*args, reason):
            if args == ('xdotool', 'getwindowfocus'):
                log.append('ownership-' + phase[0])
                if ownership_cutoffs.get(fault) == phase[0]:
                    clock[0] = 15.0
                return '2\n'
            self.assertEqual(args[:3], ('xdotool', 'key', '--clearmodifiers'))
            self.assertEqual(reason, 'campaign-input')
            key(args[3])
            return ''

        app.snapshot.side_effect = snapshot
        detail = {
            'setup': 'setup', 'absent': 'event-timeout-no-gain', 'stale': 'event-timeout-no-gain',
            'timeout-and-teardown': 'event-timeout-terminal-removal', 'unrelated': 'event-timeout-unfocused',
            'owner': 'owner', 'document': 'document-ancestry-nested', 'hidden': 'event-timeout-invisible',
            'defunct': 'event-timeout-defunct', 'status-not-showing': 'event-timeout-not-showing',
            'wrong-status': 'evidence', 'read-timeout': 'read-timeout', 'teardown': 'teardown',
            'relations': 'read-relations', 'recheck': 'read-recheck', 'navigation': 'navigation-relations',
        }.get(fault)
        if timeout:
            detail = 'evidence' if timeout == 'malformed' else 'event-timeout-' + timeout
        if expected_terminal is not None:
            detail = 'event-timeout-' + expected_terminal
        if fault and fault.startswith('document-'):
            detail = fault
        if visibility:
            detail = 'visibility-' + '-'.join(visibility)
        if fault in registration_changes:
            detail = 'evidence'
        if fault in ownership_cutoffs:
            detail = 'read-timeout'
        refusal = self.assertRaisesRegex(actor.WindowFailure, '^word-copy-confirm-' + detail + '$') if detail else nullcontext()
        if fault in ('projected-initial-document', 'projected-final-document'):
            reason = ('word-copy-tree-reader-document' if fault == 'projected-initial-document'
                      else 'word-copy-confirm-read-document')
            refusal = self.assertRaisesRegex(actor.WindowFailure, '^' + reason + '$')
        with (patch.object(actor, 'ReaderConfirmation', side_effect=at_confirmation_entry),
              patch.object(actor.cv, 'native_arrival_api', side_effect=arrival_api),
              patch.object(actor.cv, 'belongs', side_effect=lambda pid, owner: pid == owner),
              patch.object(actor.cv, 'campaign_document_path', side_effect=document_path),
              patch.object(actor.cv, 'command', side_effect=keyboard_command),
              patch.object(actor.time, 'monotonic', side_effect=lambda: clock[0]),
              patch.object(actor.time, 'sleep', side_effect=sleep),
              refusal):
            actor.open_copy_panel(journey, packet, IDENTITY, first_cancel=True)
        self.assertEqual(registered, [])
        if terminal is not None:
            self.assertEqual(log.count('read-terminal'), terminal_reads)
            if terminal_reads:
                self.assertLess(log.index('deregister'), log.index('read-terminal'))
        if timeout:
            self.assertEqual(log.count('reader-return'), 1)
            self.assertEqual(log.count('register'), 1)
            self.assertEqual(log.count('deregister'), 1)
            self.assertEqual(log.count('read-packet'), 3)
            for forbidden in ('read-confirmation', 'details-tab', 'details-return', 'copy-return'):
                self.assertNotIn(forbidden, log)
            return
        if visibility:
            boundary, surface, state = visibility
            self.assertEqual(log.count('register'), int(boundary != 'setup'))
            self.assertEqual(log.count('deregister'), int(boundary != 'setup'))
            self.assertEqual(log.count('reader-return'), int(boundary == 'event'))
            self.assertNotIn('read-confirmation', log)
            self.assertNotIn('details-tab', log)
            self.assertNotIn('details-return', log)
            self.assertNotIn('copy-return', log)
            if state != 'absent':
                node = native['window' if surface == 'frame' else 'document']
                checked = [call.args[0] for call in node.getState.return_value.contains.call_args_list]
                ordered = ['DEFUNCT', 'VISIBLE', 'SHOWING']
                self.assertEqual(checked, ordered[:ordered.index({
                    'defunct': 'DEFUNCT', 'not-visible': 'VISIBLE', 'not-showing': 'SHOWING',
                }[state]) + 1])
            return
        if fault in ('projected-initial-document', 'projected-final-document'):
            expected = int(fault == 'projected-final-document')
            for step in ('reader-return', 'register', 'deregister', 'read-confirmation'):
                self.assertEqual(log.count(step), expected)
            self.assertNotIn('details-tab', log)
            self.assertNotIn('copy-return', log)
            return
        if fault in registration_changes:
            self.assertIn('changed-during-registration', log)
            self.assertIn('deregister', log)
            self.assertNotIn('reader-return', log)
            self.assertNotIn('read-confirmation', log)
            return
        if fault in ownership_cutoffs:
            boundary = ownership_cutoffs[fault]
            self.assertIn('ownership-' + boundary, log)
            dispatched = [step for step in log if step in ('reader-return', 'details-tab', 'details-return', 'copy-return')]
            required_prefix = {
                'packet': [], 'confirmation': ['reader-return'], 'navigation': ['reader-return', 'details-tab'],
            }
            self.assertEqual(dispatched, required_prefix[boundary])
            return
        if fault == 'document' or (fault and fault.startswith('document-')):
            initial = fault.startswith('document-initial-')
            before_key = initial or fault.startswith('document-before-')
            after_read = fault == 'document-final-changed'
            self.assertEqual(log.count('register'), 0 if initial else 1)
            self.assertEqual(log.count('deregister'), 0 if initial else 1)
            self.assertEqual(log.count('reader-return'), 0 if before_key else 1)
            self.assertEqual(log.count('read-confirmation'), int(after_read))
            self.assertNotIn('details-tab', log)
            self.assertNotIn('details-return', log)
            self.assertNotIn('copy-return', log)
            return
        self.assertEqual(log.count('reader-return'), 0 if fault == 'setup' else 1)
        if fault:
            self.assertNotIn('details-return', log)
            self.assertNotIn('copy-return', log)
            if fault not in ('wrong-status', 'read-timeout', 'relations', 'recheck', 'navigation'):
                self.assertNotIn('read-confirmation', log)
            if fault in ('wrong-status', 'read-timeout', 'relations', 'recheck'):
                self.assertEqual(log.count('read-confirmation'), 1)
            return
        positions = [log.index(item) for item in (
            'register', 'reader-return', 'focus-delivery', 'deregister', 'read-confirmation',
            'details-tab', 'details-return', 'copy-return',
        )]
        self.assertEqual(positions, sorted(positions))
        # The full confirmation inventory and the first navigation read both precede Shift+Tab.
        self.assertEqual(log.count('read-confirmation'), 2)
        for step in ('register', 'deregister', 'reader-return', 'focus-delivery',
                     'details-tab', 'details-return', 'copy-return'):
            self.assertEqual(log.count(step), 1, step)

    def test_event_timeout_reports_the_furthest_existing_confirmation_observation(self):
        for timeout, gains in (
            ('dispatch', ()), ('no-gain', ('wrong-kind', 'focus-loss')),
            ('queued', ('queued',)), ('missing-source', ('missing-source',)),
            ('prior-confirmation', ('prior-confirmation',)),
            ('state-unavailable', ('state-unavailable',)), ('defunct', ('defunct',)),
            ('unfocused', ('unfocused',)), ('invisible', ('invisible',)),
            ('not-showing', ('not-showing',)), ('text-unavailable', ('text-unavailable',)),
            ('wording', ('wording',)), ('ancestry', ('ancestry',)),
            ('wording', ('missing-source', 'wording', 'prior-confirmation')),
            ('wording', ('wording', 'missing-source')),
            ('defunct', ('defunct', 'unfocused')),
            ('unfocused', ('unfocused', 'defunct')),
            ('malformed', ('wording', 'malformed')),
        ):
            with self.subTest(timeout=timeout, gains=gains):
                self.visit(gains=gains, timeout=timeout)

    def test_pure_no_gain_samples_one_terminal_surface_after_retirement(self):
        for terminal in ('opener-only', 'reader-pending', 'reader-retry', 'reader-unavailable',
                         'reader-confirmed-unfocused', 'reader-confirmed-focused'):
            with self.subTest(terminal=terminal):
                self.visit(timeout='no-gain', gains=('wrong-kind', 'focus-loss'), terminal=terminal,
                           expected_terminal=terminal, terminal_reads=1)

    def test_terminal_snapshot_must_qualify_the_original_packet_document_and_unique_status(self):
        for terminal, refusal in (
            ('changed-document', 'owner'), ('foreign-owner', 'reader-owner'),
            ('crossed-packet', 'member'), ('crossed-file', 'file-label'),
            ('competing-reader', 'heading'), ('stale-reader', 'heading'), ('wrong-reader-slot', 'reader-owner'),
            ('malformed-status', 'feedback-identity'), ('contradictory-status', 'feedback-identity'),
            ('unavailable-status', 'feedback-visibility'), ('missing-heading', 'heading'),
            ('extra-sibling', 'member'), ('snapshot-error', 'snapshot'),
            ('window-replaced', 'owner'), ('crossed-ancestry', 'owner'), ('crossed-document', 'owner'),
            ('replaced-opener', 'opener-identity'), ('hidden-opener', 'opener-visibility'),
            ('clipped-opener', 'opener-visibility'), ('missing-focus', 'focus'), ('competing-focus', 'focus'),
        ):
            with self.subTest(terminal=terminal):
                self.visit(timeout='no-gain', gains=('wrong-kind', 'focus-loss'), terminal=terminal,
                           expected_terminal='terminal-' + refusal, terminal_reads=1)

    def test_queue_and_failed_teardown_never_authorize_a_terminal_snapshot(self):
        self.visit(timeout='queued', gains=('queued',), terminal='reader-confirmed-focused')
        for fault, refusal in (
            ('native-event-pending-at-timeout', 'loop-before'), ('nonquiet-and-teardown', 'loop-before'),
            ('timeout-and-teardown', 'removal'),
            ('late-event-on-removal', 'loop-after'), ('lost-terminal-session', 'session'),
            ('changed-terminal-owner', 'owner'),
        ):
            with self.subTest(fault=fault):
                self.visit(fault=fault, timeout='no-gain', terminal='reader-confirmed-focused',
                           expected_terminal='terminal-' + refusal)

    def test_listener_precedes_the_one_reader_return_and_complete_confirmation(self):
        self.visit()

    def test_first_confirmation_refuses_without_replay_resampling_or_weakening(self):
        for fault in ('setup', 'absent', 'stale', 'timeout-and-teardown', 'unrelated', 'owner', 'document',
                      'hidden', 'defunct', 'status-not-showing', 'wrong-status', 'read-timeout', 'teardown',
                      'relations', 'recheck', 'navigation'):
            with self.subTest(fault=fault):
                self.visit(fault)


    def test_listener_setup_cannot_leave_a_changed_reader_button_authorized(self):
        for fault in ('register-focus', 'register-name', 'register-role', 'register-identity', 'register-disabled',
                      'register-not-showing'):
            with self.subTest(fault=fault):
                self.visit(fault)

    def test_original_deadline_applies_after_keyboard_ownership_before_each_guarded_key(self):
        for fault in ('return-ownership-timeout', 'tab-ownership-timeout', 'details-ownership-timeout'):
            with self.subTest(fault=fault):
                self.visit(fault)


    def test_document_guards_do_not_replay_the_reader_or_advance_to_details(self):
        for fault in (
            'document-initial-absent', 'document-initial-changed',
            *(f'document-{edge}-{guard}' for edge in ('before', 'after')
              for guard in ('role', 'parent', 'application', 'owner')),
            'document-ancestry-detached', 'document-ancestry-cycle', 'document',
            'document-ancestry-depth', 'document-final-changed',
        ):
            with self.subTest(fault=fault):
                self.visit(fault)


    def test_complete_projection_refuses_a_changed_document_first(self):
        for fault in ('projected-initial-document', 'projected-final-document'):
            with self.subTest(fault=fault):
                self.visit(fault)


    def test_same_visible_structural_document_confirms_without_showing_at_each_boundary(self):
        for boundary in ('setup', 'dispatch', 'event', 'all'):
            with self.subTest(boundary=boundary):
                self.visit(structural=boundary)

    def test_first_unavailable_native_surface_refuses_at_the_actual_listener_boundary(self):
        for boundary in ('setup', 'dispatch', 'event'):
            for surface in ('frame', 'document'):
                for state in ('absent', 'defunct', 'not-visible', 'not-showing'):
                    if surface == 'document' and state == 'not-showing':
                        continue
                    fault = f'visibility-{boundary}-{surface}-{state}'
                    with self.subTest(fault=fault):
                        self.visit(fault)
