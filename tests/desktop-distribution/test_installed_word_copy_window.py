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


def row(key, parent, role, value='', *, states=None, labels=(), descriptions=()):
    return {'id': key, 'parent': parent, 'actual_parent': parent, 'role': role, 'native_role': role,
            'name': value, 'text': '', 'description': '', 'rect': (5, 5, 90, 20),
            'states': set(actor.cv.AVAILABLE if states is None else states),
            'label_ids': labels, 'description_ids': descriptions, 'pid': 43, 'position': 0}


def card(saved=False):
    return [
        row('card', None, 'section'), row('title', 'card', 'heading', 'Saved packet' if saved else 'Review your packet'),
        row('id', 'card', 'paragraph', f'Packet version {PACKET}'),
        row('job', 'card', 'paragraph', f'Opportunity: {actor.cv.ROLE}'),
        row('source', 'card', 'paragraph', SOURCE),
        row('members', 'card', 'list'),
        row('member', 'members', 'list item', f'{FILE.filename} · CV · Version {FILE.version} · {FILE.digest}'),
        row('action', 'member' if saved else 'card', 'push button',
            f'Read saved CV · {FILE.filename} · Version {FILE.version}' if saved else 'Save this packet'),
    ]


def library():
    return [
        row('library', None, 'section'), row('heading', 'library', 'heading', 'Saved documents'),
        row('file', 'library', 'section'), row('caption', 'file', 'paragraph', f'{FILE.filename} · DOCX Version {VERSION}'),
        row('choice', 'file', 'check box', f'{FILE.filename} · DOCX Version {VERSION}', labels=('caption',)),
        row('label', 'file', 'label', 'Use as'),
        row('role', 'file', 'combo box', f'Use as {FILE.filename} · DOCX Version {VERSION}', labels=('label', 'caption')),
    ]


class PacketWindow(unittest.TestCase):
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

    def test_library_selection_requires_exact_label_relationships_and_no_other_choice(self):
        tree = library()
        choice, role = actor.library_choice(tree, FILE)
        self.assertEqual((choice['id'], role['id']), ('choice', 'role'))
        tree.insert(4, row('caption-text', 'caption', 'text', f'{FILE.filename} · DOCX Version {VERSION}'))
        self.assertEqual(actor.library_choice(tree, FILE)[0]['id'], 'choice')
        tree = library()
        tree.pop()
        self.assertIsNone(actor.library_choice(tree, FILE)[1])
        for fault in ('missing label', 'empty labels', 'ambiguous labels', 'wrong version',
                      'additional selection', 'wrong role branch'):
            with self.subTest(fault=fault):
                tree = library()
                if fault == 'missing label':
                    tree[-1]['label_ids'] = ('label',)
                if fault == 'empty labels':
                    tree[-1]['label_ids'] = ()
                if fault == 'ambiguous labels':
                    tree[-1]['label_ids'] = ('label', 'caption', 'label')
                if fault == 'wrong version':
                    tree[3]['name'] = tree[3]['name'].replace(VERSION, PACKET)
                if fault == 'additional selection':
                    tree.append(row('wrong', 'library', 'check box', 'Another CV', states=actor.cv.AVAILABLE | {'CHECKED'}))
                if fault == 'wrong role branch':
                    tree[-1]['parent'] = None
                with self.assertRaises(actor.CopyFailure):
                    actor.library_choice(tree, FILE)

    def test_cancel_is_verified_before_the_only_explicit_copy(self):
        packet = SimpleNamespace(document=FILE, packet_id=PACKET)
        folder = Path('/synthetic/home/word-copy')
        timeline = []
        journey = Mock()
        with (patch.object(actor, 'open_copy_panel', side_effect=lambda *args: timeline.append('open')),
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
        packet = SimpleNamespace(packet_id=PACKET, review_digest='b' * 64, document=FILE)
        tree = [
            row('reader', None, 'section'), row('heading', 'reader', 'heading', 'Original saved CV'),
            row('member', 'reader', 'paragraph', f'{FILE.filename} · Version {FILE.version}'),
            row('packet', 'reader', 'paragraph', f'Packet version {PACKET} · Word SHA-256 {FILE.digest}'),
            row('review', 'reader', 'paragraph', f'Confirmed Word file · {FILE.size} bytes · Original review {FILE.operation} · '
                f'Review SHA-256 {"c" * 64} · Packet review SHA-256 {packet.review_digest}'),
            row('confirmed', 'reader', 'paragraph', actor.CONFIRMED),
            row('button', 'reader', 'push button', actor.COPY),
        ]
        self.assertEqual(actor.original_reader(tree, packet)['id'], 'button')
        packet.review_digest = 'd' * 64
        with self.assertRaises(actor.CopyFailure):
            actor.original_reader(tree, packet)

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
