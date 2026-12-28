"""Inert native ownership controls for the captured Agent history."""
from contextlib import nullcontext
from copy import deepcopy
import io
import json
import os
import subprocess
from pathlib import Path
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import choice_owners as subject

FIRST = '2026-04-20T08:40:00.123Z'
SECOND = '2026-04-20T08:44:00.123Z'
TIMES = (SECOND, FIRST)
VISIBLE = {'VISIBLE', 'SHOWING'}
ENABLED = VISIBLE | {'ENABLED', 'SENSITIVE'}
MARKER = 'Selected in Agent · Version 2'


def node(path, role, name='', *, text='', states=VISIBLE, rect=(10, 10, 100, 20), **extra):
    return {'path': path, 'identity': 'node-' + '-'.join(map(str, path)), 'role': role,
            'name': name, 'text': text, 'states': set(states), 'rect': rect, **extra}


def rows():
    return [
        node((0,), 'frame'), node((0, 0), 'list'),
        node((0, 0, 0), 'list item'),
        node((0, 0, 0, 0), 'push button', 'Open saved version 2', states=ENABLED,
             description='Latest · ' + SECOND + ' ' + MARKER),
        node((0, 0, 0, 1), 'section'),
        node((0, 0, 0, 1, 0), 'paragraph', 'Latest · ' + SECOND),
        node((0, 0, 0, 1, 1), 'paragraph', MARKER),
        node((0, 0, 1), 'list item'),
        node((0, 0, 1, 0), 'push button', 'Open saved version 1', states=ENABLED,
             description='Saved · ' + FIRST),
        node((0, 0, 1, 1), 'section'),
        node((0, 0, 1, 1, 0), 'paragraph', 'Saved · ' + FIRST),
    ]


def numbered_rows():
    return [
        node((0,), 'frame'), node((0,0), 'list'),
        node((0,0,0), 'list item', 'Latest · '+SECOND+' '+MARKER,
             text='\ufffc\ufffc\nLatest · '+SECOND+'\n\n'+MARKER+'\n\n'),
        node((0,0,0,0), 'text', text='1. '),
        node((0,0,0,1), 'button', 'Open saved version 2', states=ENABLED),
        node((0,0,0,2), 'paragraph', text='Latest · '+SECOND),
        node((0,0,0,2,0), 'static', text=SECOND, tags=('tag:time',)),
        node((0,0,0,3), 'paragraph', text=MARKER),
        node((0,0,1), 'list item', 'Saved · '+FIRST, text='\ufffc\ufffc\nSaved · '+FIRST+'\n\n'),
        node((0,0,1,0), 'text', text='2. '),
        node((0,0,1,1), 'button', 'Open saved version 1', states=ENABLED),
        node((0,0,1,2), 'paragraph', text='Saved · '+FIRST),
        node((0,0,1,2,0), 'static', text=FIRST, tags=('tag:time',)),
    ]


class IndexedHistoryOwners(unittest.TestCase):
    def test_exact_numbered_aggregate_requires_both_complete_rows(self):
        sample=numbered_rows()
        first=subject.prove_owners(sample, TIMES)
        self.assertEqual(first,subject.prove_owners(deepcopy(sample),TIMES))
        subject.verify_samples(Mock(side_effect=[sample,deepcopy(sample)]), TIMES, lambda: True)
        for fault, reason in (
            ('ordinal', subject.OWNER_LIST), ('one-object', subject.OWNER_AGGREGATE),
            ('three-objects', subject.OWNER_AGGREGATE), ('wrong-time', subject.OWNER_AGGREGATE),
            ('wrong-name', subject.OWNER_AGGREGATE), ('extra-marker', subject.OWNER_LIST),
            ('displaced-marker', subject.OWNER_LIST), ('hidden-marker', subject.OWNER_MARKER),
            ('disabled-button', subject.OWNER_BUTTON), ('missing-geometry', subject.OWNER_GEOMETRY),
            ('one-row-legacy', subject.OWNER_AGGREGATE)):
            with self.subTest(fault=fault):
                rows=numbered_rows()
                if fault=='ordinal': rows[3]['text']='2. '
                elif fault=='one-object': rows[8]['text']=rows[8]['text'].replace('\ufffc\ufffc','\ufffc')
                elif fault=='three-objects': rows[2]['text']=rows[2]['text'].replace('\ufffc\ufffc','\ufffc\ufffc\ufffc')
                elif fault=='wrong-time': rows[6]['text']=FIRST
                elif fault=='wrong-name': rows[2]['name']='other'
                elif fault=='extra-marker': rows.append(node((0,0,1,3),'paragraph',text=MARKER))
                elif fault=='displaced-marker':
                    rows.pop(7); rows.append(node((0,0,1,3),'paragraph',text=MARKER))
                elif fault=='hidden-marker': rows[7]['states'].discard('VISIBLE')
                elif fault=='disabled-button': rows[4]['states'].discard('ENABLED')
                elif fault=='missing-geometry': rows[4]['rect']=None
                elif fault=='one-row-legacy': rows[8]['text']='Saved · '+FIRST
                with self.assertRaises(subject.OwnerFailure) as refused:
                    subject.prove_owners(rows,TIMES,geometry_reason=subject.OWNER_GEOMETRY)
                self.assertEqual(refused.exception.reason,reason)
        changed=numbered_rows(); changed[7]['identity']='different-owner'
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_samples(Mock(side_effect=[sample,changed]),TIMES,lambda:True)
        self.assertEqual(refused.exception.reason,subject.OWNER_CHANGED)

    def test_another_numbered_list_cannot_reclassify_the_history(self):
        original = rows()
        unrelated = [node((0, 1), 'list'),
                     node((0, 1, 0), 'list item', 'Another item', text='\ufffc\ufffc Another item')]
        self.assertEqual(subject.prove_owners(original, TIMES),
                         subject.prove_owners(original + unrelated, TIMES))

    def test_exact_two_rows_have_a_stable_private_binding(self):
        original = rows()
        first = subject.prove_owners(original, TIMES)
        self.assertIsNotNone(first)
        self.assertEqual(first, subject.prove_owners(deepcopy(original), TIMES))

    def test_missing_crossed_invisible_or_reordered_evidence_is_refused(self):
        for fault in ('missing-item', 'wrong-parent', 'crossed-button', 'reorder-items', 'missing-date',
                      'wrong-date', 'missing-marker', 'hidden-marker', 'wrong-version', 'truncated-marker',
                      'description-only', 'duplicate-marker', 'other-item-marker', 'duplicate-path',
                      'duplicate-identity', 'unindexed', 'wrong-role', 'hidden-button', 'disabled-button'):
            with self.subTest(fault=fault):
                sample = rows()
                if fault == 'missing-item': sample.pop(2)
                elif fault == 'wrong-parent': sample[4]['path'] = (0, 0, 1, 2)
                elif fault == 'crossed-button': sample[3]['path'] = (0, 0, 1, 2)
                elif fault == 'reorder-items': sample = sample[:2] + sample[7:] + sample[2:7]
                elif fault == 'missing-date': sample.pop(5)
                elif fault == 'wrong-date': sample[5]['name'] = 'Latest · ' + FIRST
                elif fault == 'missing-marker': sample.pop(6)
                elif fault == 'hidden-marker': sample[6]['states'].discard('VISIBLE')
                elif fault == 'wrong-version': sample[6]['name'] = 'Selected in Agent · Version 1'
                elif fault == 'truncated-marker': sample[6]['name'] = 'Selected in Agent'
                elif fault == 'description-only': sample[6].update(name='', text='')
                elif fault == 'duplicate-marker': sample.insert(7, node((0, 0, 0, 1, 2), 'paragraph', MARKER))
                elif fault == 'other-item-marker': sample.append(node((0, 0, 1, 1, 1), 'paragraph', MARKER))
                elif fault == 'duplicate-path': sample.append(node((0, 0, 0, 1, 1), 'paragraph', MARKER))
                elif fault == 'duplicate-identity': sample[6]['identity'] = sample[5]['identity']
                elif fault == 'unindexed': sample[6]['path'] = None
                elif fault == 'wrong-role': sample[6]['role'] = 'push button'
                elif fault == 'hidden-button': sample[3]['states'].discard('VISIBLE')
                elif fault == 'disabled-button': sample[3]['states'].discard('ENABLED')
                with self.assertRaises(subject.OwnerFailure) as refused:
                    subject.prove_owners(sample, TIMES)
                expected = {
                    'wrong-date': subject.OWNER_DATE,
                    'missing-marker': subject.OWNER_SELECTION,
                    'hidden-marker': subject.OWNER_SELECTION,
                    'wrong-version': subject.OWNER_SELECTION,
                    'truncated-marker': subject.OWNER_SELECTION,
                    'description-only': subject.OWNER_SELECTION,
                    'duplicate-marker': subject.OWNER_SELECTION,
                    'other-item-marker': subject.OWNER_FOREIGN_MARKER,
                    'wrong-role': subject.OWNER_SELECTION,
                    'hidden-button': subject.OWNER_ACTION_STATE,
                    'disabled-button': subject.OWNER_ACTION_STATE,
                }
                self.assertEqual(refused.exception.reason, expected.get(fault, subject.OWNER_INDEX))

    def test_first_indexed_list_boundary_stops_before_a_second_observation(self):
        for fault, reason in (
            ('count', subject.OWNER_ACTION_COUNT), ('state', subject.OWNER_ACTION_STATE),
            ('missing ancestor', subject.OWNER_MEMBERSHIP), ('third item', subject.OWNER_MEMBERSHIP),
            ('swapped actions', subject.OWNER_ITEM_ORDER), ('common hidden', subject.OWNER_VISIBILITY),
            ('item busy', subject.OWNER_VISIBILITY), ('numbered item busy', subject.OWNER_NUMBERED_VISIBILITY),
            ('numbered common hidden', subject.OWNER_LIST), ('caption', subject.OWNER_CAPTION),
            ('marker order', subject.OWNER_SELECTION_ORDER), ('marker role', subject.OWNER_SELECTION),
            ('outside', subject.OWNER_FOREIGN_MARKER), ('numbered outside', subject.OWNER_FOREIGN_MARKER),
        ):
            with self.subTest(fault=fault):
                sample = numbered_rows() if fault.startswith('numbered') else rows()
                if fault == 'count':
                    sample[3]['name'] = 'another action'
                    sample[8]['states'].clear()
                elif fault == 'state':
                    sample[3]['states'].add('BUSY')
                    sample[8]['name'] = 'another action'
                elif fault == 'missing ancestor': sample[2]['role'] = 'section'
                elif fault == 'third item': sample.append(node((0, 0, 2), 'list item'))
                elif fault == 'swapped actions':
                    sample[3]['name'], sample[8]['name'] = sample[8]['name'], sample[3]['name']
                elif fault.endswith('common hidden'): sample[1]['states'].clear()
                elif fault.endswith('item busy'): sample[2]['states'].add('BUSY')
                elif fault == 'caption': sample[2]['name'] = 'Selected in Agent · Version 1'
                elif fault == 'marker order':
                    sample[5]['name'], sample[6]['name'] = sample[6]['name'], sample[5]['name']
                elif fault == 'marker role': sample[6]['role'] = 'static'
                elif fault.endswith('outside'): sample.append(node((0, 1), 'paragraph', MARKER))
                capture = Mock(side_effect=[sample, rows()])
                with self.assertRaises(subject.OwnerFailure) as refused:
                    subject.verify_samples(capture, TIMES, lambda: True)
                self.assertEqual(refused.exception.reason, reason)
                capture.assert_called_once()

    def test_both_fallback_dates_distinguish_terminal_objects_without_admitting_them(self):
        for index, when, other in ((5, SECOND, FIRST), (10, FIRST, SECOND)):
            date = rows()[index]['name']
            for role, value, reason in (
                ('section-text', date + '\ufffc', subject.OWNER_DATE_PLACEHOLDER),
                ('section-text', date + ' \ufffc', subject.OWNER_DATE_PLACEHOLDER),
                ('paragraph', date + '\ufffc', subject.OWNER_DATE),
                ('section-text', date + '\ufffc\ufffc', subject.OWNER_DATE),
                ('section-text', date.replace(when, other) + '\ufffc', subject.OWNER_DATE),
                ('time', other, subject.OWNER_TIME), ('time', when, subject.OWNER_TIME_ORDER),
            ):
                with self.subTest(row=index, role=role, reason=reason):
                    sample = rows()
                    sample[index].update(role=role, name='', text=value)
                    with self.assertRaises(subject.OwnerFailure) as refused:
                        subject.prove_owners(sample, TIMES)
                    self.assertEqual(refused.exception.reason, reason)

    def test_existing_aggregates_remain_independent_of_the_visible_selection(self):
        for gap in ('', ' '):
            sample = rows()
            caption = sample[5]['name'] + gap + MARKER
            sample[2].update(name=caption, text='\ufffc ' + caption)
            sample[4]['name'] = caption
            subject.verify_samples(Mock(side_effect=[sample, deepcopy(sample)]), TIMES, lambda: True)
            sample.pop(6)
            with self.assertRaises(subject.OwnerFailure) as refused:
                subject.prove_owners(sample, TIMES)
            self.assertEqual(refused.exception.reason, subject.OWNER_SELECTION)

    def test_only_confirmed_same_label_projection_can_repeat(self):
        original = rows()
        projection = node((0, 0, 0, 1, 2), 'text', MARKER, rect=original[6]['rect'])
        subject.prove_owners(original[:7] + [projection] + original[7:], TIMES)
        for changed in (dict(projection, rect=None), dict(projection, rect=(10, 11, 100, 20)),
                        dict(projection, rect=(10, 10, 0, 20)), dict(projection, role='paragraph'),
                        dict(projection, name=MARKER + ' extra')):
            with self.subTest(changed=changed), self.assertRaises(subject.OwnerFailure):
                subject.prove_owners(original[:7] + [changed] + original[7:], TIMES)

    def test_indices_and_work_are_bounded(self):
        for path in ((), (-1,), (0, True), (0, 0, 999999), (0,) * 200):
            with self.subTest(path=path), self.assertRaises(subject.OwnerFailure):
                sample = rows(); sample[6]['path'] = path
                subject.prove_owners(sample, TIMES)
        sample = rows() + [node((0, index + 10), 'text') for index in range(5000)]
        with self.assertRaises(subject.OwnerFailure):
            subject.prove_owners(sample, TIMES)
        for invalid in (None, {}, [None], [*rows(), None]):
            with self.subTest(invalid_type=type(invalid)), self.assertRaises(subject.OwnerFailure) as refused:
                subject.prove_owners(invalid, TIMES)
            self.assertEqual(refused.exception.reason, subject.OWNER_INDEX)
        for invalid in ((SECOND, SECOND), (SECOND,), (SECOND, 'not a timestamp')):
            with self.subTest(times=invalid), self.assertRaises(subject.OwnerFailure) as refused:
                subject.prove_owners(rows(), invalid)
            self.assertEqual(refused.exception.reason, subject.OWNER_BINDING)

    def test_two_samples_must_match_without_extra_reads(self):
        window = Mock(); window.active.return_value = True
        capture = Mock(side_effect=[rows(), rows()])
        subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(capture.call_count, 2)
        changed = rows(); changed[6]['identity'] = 'replacement'
        capture = Mock(side_effect=[rows(), changed])
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(refused.exception.reason, subject.OWNER_CHANGED)
        self.assertEqual(capture.call_count, 2)
        capture = Mock(side_effect=[rows(), RuntimeError('private')])
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(refused.exception.reason, subject.OWNER_READ)
        self.assertNotIn('private', str(refused.exception))
        self.assertEqual(capture.call_count, 2)
        window.active.side_effect = [True, False]
        capture = Mock(return_value=rows())
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(refused.exception.reason, subject.OWNER_WINDOW)
        capture.assert_called_once()
        window.active.side_effect = None
        capture = Mock(return_value=rows()[:-1])
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(refused.exception.reason, subject.OWNER_TIME)
        capture.assert_called_once()

class Native:
    """Inert proxy with the frozen helper's actual method and identity shape."""

    def __init__(self, path, role, name='', *, pid=100, flags=VISIBLE):
        self.path, self.role, self.name, self.pid, self.flags = path, role, name, pid, flags
        self.app = SimpleNamespace(bus_name=':1.10' if pid == 100 else ':1.11')
        self.parent, self.children, self.index = None, [], 0
        self.flushes = 0

    def append(self, node):
        node.parent, node.index = self, len(self.children)
        self.children.append(node)

    def clear_cache(self):
        self.flushes += 1

    @property
    def childCount(self):
        return len(self.children)

    def getChildAtIndex(self, index):
        return self.children[index]

    def getRoleName(self):
        return self.role

    def get_process_id(self):
        return self.pid

    def get_parent(self):
        return self.parent

    def get_index_in_parent(self):
        return self.index

    def get_application(self):
        suffix = 'different_application' if getattr(self, 'other_application', False) else 'application'
        app = Native('/' + suffix, 'application', pid=self.pid)
        app.app = self.app
        return app

    def getState(self):
        return SimpleNamespace(contains=lambda flag: flag in self.flags)

    def get_interfaces(self):
        return []

    def queryComponent(self):
        return SimpleNamespace(getExtents=lambda _: SimpleNamespace(x=10, y=20, width=100, height=20))


def native_fixture(*, embedded=False, rendered=None):
    from installed_webkit_bridge import WebKitBridge

    indexed = {}
    desktop = Native('/desktop', 'desktop', flags=set())
    rendered = rows() if rendered is None else rendered
    for slot, row in enumerate(rendered):
        path = row['path']
        indexed[path] = Native('/object_' + str(slot), row['role'], row['name'],
                               pid=101 if embedded and slot else 100, flags=row['states'])
        if row.get('text'):
            text = row['text']
            indexed[path].get_interfaces = lambda: ['Text']
            indexed[path].queryText = lambda value=text: SimpleNamespace(characterCount=len(value), getText=lambda start, end: value[start:end])
        if 'tags' in row:
            indexed[path].getAttributes = lambda tags=row['tags']: list(tags)
        if slot and not (embedded and slot == 1):
            indexed[path[:-1]].append(indexed[path])
    frame = indexed[(0,)]
    frame.name = 'Kareero'
    desktop.append(frame)
    if embedded:
        host = Native('/host', 'filler', flags=set())
        forward = Native('/forward', 'filler', pid=101, flags=set())
        returned = Native('/returned', 'filler', pid=101, flags=set())
        pane = Native('/pane', 'scroll pane', pid=101, flags=set())
        frame.append(host)
        host.append(forward)
        forward.append(pane)
        returned.append(pane)
        returned.parent = host
        pane.append(indexed[(0, 0)])
        indexed['returned'] = returned
    at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), DESKTOP_COORDS=0)
    for name in ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'DEFUNCT', 'EDITABLE',
                 'BUSY', 'ACTIVE', 'FOCUSED', 'FOCUSABLE'):
        setattr(at, 'STATE_' + name, name)
    return (at, lambda pid, owner: owner == 100 and pid in (100, 101),
            lambda pid: '10' if pid == 100 else '11', WebKitBridge), indexed, desktop


class PrivateReads:
    """Typed inference tests must never resolve a name outside the fake buses."""

    def __init__(self):
        self.aliases = {subject.ACCESSIBILITY: ':1.30',
                        'example.Toolkit.WebProcess-42': ':1.11'}
        self.credits = {':1.10': (100, 1000, '10'), ':1.11': (101, 1000, '11'),
                        ':1.30': (102, 1000, '12')}
        self.address = 'unix:abstract=/tmp/a11y-private'

    def unique(self, bus, value):
        return self.aliases[value]

    def peer(self, bus, unique, uid, *, expected_pid=None):
        value = self.credits[unique]
        if (expected_pid is not None and value[0] != expected_pid) or value[1] != uid:
            raise subject.OwnerFailure(subject.OWNER_IDENTITY)
        return value

    def call(self, bus, dest, path, interface, method, signature):
        if (bus, dest, path, interface, method, signature) != (
                getattr(self, 'session', 'session'), ':1.30', subject.ACCESSIBILITY_PATH, subject.ACCESSIBILITY, 'GetAddress', '(s)'):
            raise AssertionError('unexpected transport argument')
        return self.address

    def owners(self):
        return subject.NativeOwners(self, 'session', 'accessibility',
                                    (':1.30', (102, 1000, '12')), self.address)


class NativeFailureAttribution(unittest.TestCase):
    def assert_refusal(self, reason, action):
        with self.assertRaises(subject.OwnerFailure) as result:
            action()
        self.assertEqual(result.exception.reason, reason)
        self.assertNotIn('private', str(result.exception))

    def test_worker_request_imports_and_only_fixed_output(self):
        raw = json.dumps([100, '10', list(TIMES)]).encode()
        for value in (b'', b'[' * 257, b'{"a":1}', b'[true,"10",[]]', b'[100,10,[]]'):
            self.assert_refusal(subject.OWNER_ENVELOPE, lambda: subject.worker_request(value))
        self.assertEqual(subject.worker_request(raw), (100, '10', list(TIMES)))
        stock = __import__

        def import_gate(name, *args, **kwargs):
            if name == 'installed_webkit_bridge':
                raise ImportError('private')
            return stock(name, *args, **kwargs)

        with patch('builtins.__import__', side_effect=import_gate):
            self.assert_refusal(subject.OWNER_IMPORT, subject.native_dependencies)
        for replies, expected in (([rows(), rows()], subject.OK),
                                  ([subject.OwnerFailure(subject.OWNER_TEXT)], (subject.OWNER_TEXT + '\n').encode())):
            with self.subTest(expected=expected), patch.object(subject.sys, 'stdin', SimpleNamespace(buffer=io.BytesIO(raw))), \
                    patch.object(subject.sys, 'stdout', SimpleNamespace(buffer=io.BytesIO())) as output, \
                    patch.object(subject.Path, 'stat', return_value=SimpleNamespace(st_uid=os.geteuid())), \
                    patch.object(subject, 'private_owners', return_value=nullcontext(object())), \
                    patch.object(subject, 'capture_native', side_effect=replies) as capture:
                subject.worker()
                self.assertEqual(output.buffer.getvalue(), expected)
                self.assertEqual(capture.call_count, len(replies))

    def test_window_and_worker_refuse_the_first_failed_boundary(self):
        def window():
            return SimpleNamespace(active=Mock(return_value=None), process=SimpleNamespace(pid=100),
                                   generation='10', window='0x20')
        for side, reason in (
            (OSError('private'), subject.OWNER_START),
            (subprocess.TimeoutExpired('private', 5), subject.OWNER_DEADLINE),
            (SimpleNamespace(returncode=1, stdout=subject.OK), subject.OWNER_START),
            (SimpleNamespace(returncode=0, stdout=b'owners-verified\nprivate'), subject.OWNER_ENVELOPE),
            (SimpleNamespace(returncode=0, stdout=(subject.OWNER_IMPORT + '\n').encode()), subject.OWNER_IMPORT),
        ):
            with self.subTest(reason=reason):
                owned = window()
                with patch.object(subject.subprocess, 'run', side_effect=[side]) as launch:
                    self.assert_refusal(reason, lambda: subject.verify_indexed_history(owned, TIMES))
                    launch.assert_called_once()
                    owned.active.assert_called_once()
        owned = window()
        owned.active.side_effect = [None, False]
        with patch.object(subject.subprocess, 'run', return_value=SimpleNamespace(returncode=0, stdout=subject.OK)):
            self.assert_refusal(subject.OWNER_FINAL, lambda: subject.verify_indexed_history(owned, TIMES))
        owned.active.side_effect = [False]
        with patch.object(subject.subprocess, 'run') as launch:
            self.assert_refusal(subject.OWNER_WINDOW, lambda: subject.verify_indexed_history(owned, TIMES))
            launch.assert_not_called()

    def test_history_owner_and_frame_rejections_stay_in_original_order(self):
        for fault, reason in (
            ('no list', subject.OWNER_HISTORY_LIST), ('no frame', subject.OWNER_FRAME_COUNT),
            ('two frames', subject.OWNER_FRAME_COUNT), ('outside', subject.OWNER_FRAME_CONTAINMENT),
            ('name', subject.OWNER_FRAME_NAME),
        ):
            dependencies, nodes, _ = native_fixture()
            frame = nodes[(0,)]
            frame.name = 'private'
            if fault == 'no list':
                nodes[(0, 0)].role = 'section'
                frame.flags.clear()
            elif fault == 'no frame':
                frame.flags.clear()
            elif fault in ('two frames', 'outside'):
                if fault == 'outside':
                    frame.role = 'application'
                frame.append(Native('/other', 'frame', 'private', flags=set(VISIBLE)))
            with self.subTest(fault=fault), patch.object(subject, 'native_dependencies', return_value=dependencies), \
                    patch.object(os, 'geteuid', return_value=1000):
                self.assert_refusal(reason, lambda: subject.capture_native(100, '10', PrivateReads().owners()))

    def test_binding_refusals_cross_only_as_fixed_incomplete_labels(self):
        import choice_check as check
        pins = {name: 'a' * size for name, size in check.PINS.items()}
        pins.update(sourceRevision=check.SOURCE, tree=check.TREE)
        report = check.new_receipt(pins)
        for phase in check.STEPS[:check.STEPS.index('same-agent-choice-restored') + 1]:
            viewport = {'width': 960, 'height': 700} if phase in check.WINDOWS else None
            digest = ('b' if phase == 'original-records' else 'c') * 64 if phase in check.DIGESTS else None
            check.record(report, phase, viewport=viewport, digest=digest)
        for reason in subject.BINDING_FAILURES | {subject.OWNER_BINDING}:
            response = SimpleNamespace(returncode=0, stdout=(reason + '\n').encode('ascii'))
            window = SimpleNamespace(active=Mock(return_value=None), process=SimpleNamespace(pid=100),
                                     generation='10', window='0x20')
            with self.subTest(reason=reason), patch.object(subject.subprocess, 'run', return_value=response) as launch:
                self.assertLess(len(reason), 64)
                self.assert_refusal(reason, lambda: subject.verify_indexed_history(window, TIMES))
                launch.assert_called_once()
                window.active.assert_called_once()
                refused = report | {'outcome': 'INCOMPLETE', 'reason': reason}
                self.assertEqual(check.checked_result(refused, pins, 0), refused)
                self.assertIsNone(check.checked_result(refused | {'reason': reason + '-private'}, pins, 0))
                self.assertIsNone(check.checked_result(refused | {'outcome': 'PASS'}, pins, 0))

    def test_capture_native_collects_both_numbered_button_rectangles(self):
        dependencies, nodes, _ = native_fixture(rendered=numbered_rows())
        with patch.object(subject, 'native_dependencies', return_value=dependencies), \
                patch.object(os, 'geteuid', return_value=1000):
            captured = subject.capture_native(100, '10', PrivateReads().owners())
            actions = [row for row in captured if row['name'] in subject.ACTIONS]
            self.assertEqual(len(actions), 2)
            self.assertEqual([row['rect'] for row in actions], [(10,20,100,20)] * 2)
            self.assertIsNotNone(subject.prove_owners(captured, TIMES, geometry_reason=subject.OWNER_GEOMETRY))
            nodes[(0,0,1,1)].queryComponent = lambda: SimpleNamespace(
                getExtents=lambda _: SimpleNamespace(x=10,y=20,width=0,height=20))
            invalid = subject.capture_native(100, '10', PrivateReads().owners())
            self.assert_refusal(subject.OWNER_GEOMETRY,
                lambda: subject.prove_owners(invalid, TIMES, geometry_reason=subject.OWNER_GEOMETRY))

    def test_owned_reciprocal_projection_uses_both_frozen_checks_in_order(self):
        dependencies, _, _ = native_fixture(embedded=True)
        calls = []

        class MeasuredBridge(dependencies[-1]):
            def observe(self, *args):
                calls.append('initial')
                return super().observe(*args)

            def verify(self, *args):
                calls.append('final')
                return super().verify(*args)

        with patch.object(subject, 'native_dependencies', return_value=(*dependencies[:-1], MeasuredBridge)), \
                patch.object(os, 'geteuid', return_value=1000):
            self.assertIsNotNone(subject.prove_owners(subject.capture_native(100, '10', PrivateReads().owners()), TIMES))
        self.assertEqual(calls, ['initial', 'final'])

    def test_frozen_bridge_uses_exact_alias_direction_with_two_stable_observations(self):
        for direction in ('forward', 'returned', 'different paths', 'switched samples'):
            with self.subTest(direction=direction):
                calls = []
                reads = PrivateReads()
                def capture():
                    dependencies, nodes, _ = native_fixture(embedded=True)
                    returned = nodes['returned']
                    forward = returned.parent.children[0]
                    if direction != 'different paths':
                        returned.path = forward.path
                    if direction == 'forward' or direction == 'switched samples' and calls:
                        forward.app.bus_name = 'example.Toolkit.WebProcess-42'
                    else:
                        returned.app.bus_name = 'example.Toolkit.WebProcess-42'

                    class MeasuredBridge(dependencies[-1]):
                        def observe(self, pane, forward, returned, slot):
                            super().observe(pane, forward, returned, slot)
                            self_test.assertIsNot(forward.node, returned.node)
                            self_test.assertNotEqual(forward, returned)
                            self_test.assertEqual(forward.key == returned.key, direction != 'different paths')
                            calls.append('initial')

                        def verify(self, visited):
                            super().verify(visited)
                            self_test.assertEqual(len(visited), 3)
                            calls.append('final')

                    self_test = self
                    with patch.object(subject, 'native_dependencies', return_value=(*dependencies[:-1], MeasuredBridge)), \
                            patch.object(os, 'geteuid', return_value=1000):
                        rows = subject.capture_native(100, '10', reads.owners())
                    canonical_parent = (':1.11', forward.path)
                    self.assertEqual(sum(row['identity'] == canonical_parent for row in rows), 1)
                    return rows

                observe = lambda: subject.verify_samples(capture, TIMES, lambda: True)
                if direction == 'switched samples':
                    self.assert_refusal(subject.OWNER_CHANGED, observe)
                else:
                    observe()
                self.assertEqual(calls, ['initial', 'final', 'initial', 'final'])

    def test_bridge_refuses_the_first_specific_condition(self):
        for fault, reason in (
                ('shape', subject.BRIDGE_SHAPE), ('foreign', subject.BRIDGE_PROCESS),
                ('wrong-host', subject.BRIDGE_HOST), ('same-identity', subject.BRIDGE_REPEAT),
                ('two-named-aliases', subject.BRIDGE_PARENT_ALIAS),
                ('same-path-crossed-sender', subject.BRIDGE_SENDER),
                ('same-path-crossed-process', subject.BRIDGE_PROCESS),
                ('wrong-alias-reciprocal', subject.BRIDGE_INITIAL),
                ('different-alias-state', subject.BRIDGE_INITIAL),
                ('changed-alias', subject.BRIDGE_IDENTITY_CHANGED),
                ('retired-alias', subject.OWNER_FINAL),
                ('foreign-sender', subject.BRIDGE_SENDER), ('wrong-application', subject.BRIDGE_INITIAL),
                ('another-child', subject.BRIDGE_INITIAL), ('nested-identity', subject.OWNER_IDENTITY),
                ('changed-final-identity', subject.BRIDGE_IDENTITY_CHANGED), ('changed-final-state', subject.BRIDGE_FINAL)):
            with self.subTest(fault=fault):
                dependencies, nodes, _ = native_fixture(embedded=True)
                returned = nodes['returned']
                pane = returned.children[0]
                forward = returned.parent.children[0]
                reads = PrivateReads()
                if fault == 'shape':
                    forward.role = 'section'
                elif fault == 'foreign':
                    returned.pid = 102
                elif fault == 'wrong-host':
                    forward.get_parent = Mock(side_effect=[returned.parent, returned])
                elif fault == 'same-identity':
                    returned.path = forward.path
                elif fault in ('two-named-aliases', 'same-path-crossed-sender', 'same-path-crossed-process',
                               'wrong-alias-reciprocal', 'different-alias-state', 'changed-alias', 'retired-alias'):
                    returned.path = forward.path
                    returned.app.bus_name = 'example.Toolkit.WebProcess-42'
                    if fault == 'two-named-aliases':
                        forward.app.bus_name = 'example.Toolkit.SecondWebProcess'
                        reads.aliases[forward.app.bus_name] = ':1.11'
                    elif fault == 'same-path-crossed-sender':
                        reads.aliases[returned.app.bus_name] = ':1.12'
                        reads.credits[':1.12'] = (101, 1000, '11')
                    elif fault == 'same-path-crossed-process':
                        returned.pid = 100
                    elif fault == 'wrong-alias-reciprocal':
                        pane.get_parent = Mock(side_effect=[returned, forward])
                    elif fault == 'different-alias-state':
                        returned.flags = {'VISIBLE'}
                elif fault == 'foreign-sender':
                    returned.app.bus_name = ':1.12'
                    reads.credits[':1.12'] = (101, 1000, '11')
                elif fault == 'wrong-application':
                    returned.other_application = True
                elif fault == 'another-child':
                    returned.children.append(Native('/different', 'scroll pane', pid=101))
                elif fault == 'nested-identity':
                    returned.app.bus_name = ':1.30'
                    # Also invalid at the frozen check, which must not run.
                    returned.other_application = True

                class MeasuredBridge(dependencies[-1]):
                    def observe(self, *args):
                        super().observe(*args)
                        if fault == 'changed-final-identity':
                            returned.path = '/changed_after_first_check'
                        elif fault == 'changed-final-state':
                            returned.flags = {'VISIBLE'}
                        elif fault == 'changed-alias':
                            returned.app.bus_name = ':1.11'

                    def verify(self, visited):
                        super().verify(visited)
                        if fault == 'retired-alias':
                            reads.aliases[returned.app.bus_name] = ':1.12'

                with patch.object(subject, 'native_dependencies', return_value=(*dependencies[:-1], MeasuredBridge)), \
                        patch.object(os, 'geteuid', return_value=1000):
                    self.assert_refusal(reason, lambda: subject.capture_native(100, '10', reads.owners()))
                if fault in ('foreign', 'two-named-aliases', 'same-path-crossed-sender',
                            'same-path-crossed-process', 'foreign-sender', 'nested-identity'):
                    self.assertEqual(returned.flushes, 0)
                    self.assertIs(pane.parent, returned)

    def test_native_first_failed_operations_are_closed_and_ordered(self):
        for fault, reason in (('roots', subject.OWNER_ROOTS), ('owner', subject.OWNER_DESCENDANT),
                              ('identity', subject.OWNER_IDENTITY), ('walk', subject.OWNER_TRAVERSAL),
                              ('child', subject.OWNER_CHILD), ('text', subject.OWNER_TEXT),
                              ('state', subject.OWNER_STATE), ('geometry', subject.OWNER_GEOMETRY),
                              ('final', subject.OWNER_FINAL)):
            with self.subTest(fault=fault):
                dependencies, nodes, desktop = native_fixture()
                mark = nodes[(0, 0, 0, 1, 1)]
                if fault == 'roots': desktop.children = []
                elif fault == 'owner': mark.pid = 102
                elif fault == 'identity': mark.path = 'private'
                elif fault == 'walk': mark.getRoleName = Mock(side_effect=RuntimeError('private'))
                elif fault == 'child': mark.index = 0
                elif fault == 'text': mark.get_interfaces = lambda: [object()]
                elif fault == 'state': mark.flags = {'DEFUNCT'}
                elif fault == 'geometry': mark.queryComponent = Mock(side_effect=RuntimeError('private'))
                else: desktop.getChildAtIndex = Mock(side_effect=[nodes[(0,)], None])
                with patch.object(subject, 'native_dependencies', return_value=dependencies), patch.object(os, 'geteuid', return_value=1000):
                    self.assert_refusal(reason, lambda: subject.capture_native(100, '10', PrivateReads().owners()))

    def test_exact_named_and_unique_references_bind_the_same_native_object(self):
        dependencies, nodes, _ = native_fixture(embedded=True)
        alias = 'example.Toolkit.WebProcess-42'
        original = nodes[(0, 0, 0, 1, 1)]
        original.app = SimpleNamespace(bus_name=alias)
        # One reciprocal reference uses a different proxy spelling for the
        # exact same object. The child's process and path are unchanged.
        parent = original.parent
        alternate = Native(parent.path, parent.role, pid=parent.pid, flags=parent.flags)
        alternate.parent, alternate.children, alternate.index = parent.parent, parent.children, parent.index
        alternate.app = SimpleNamespace(bus_name=alias)
        original.parent = alternate
        with patch.object(subject, 'native_dependencies', return_value=dependencies), patch.object(os, 'geteuid', return_value=1000):
            owners = PrivateReads().owners()
            captured = subject.capture_native(100, '10', owners)
            self.assertIsNotNone(subject.prove_owners(captured, TIMES))
            self.assertIn((alias, ':1.11'), captured[0]['bus_binding'][1])
            self.assertEqual(next(row['identity'] for row in captured if row['name'] == MARKER),
                             (':1.11', original.path))
            alternate.path = '/foreign'
            self.assert_refusal(subject.OWNER_CHILD, lambda: subject.capture_native(100, '10', owners))

    def test_alias_or_peer_drift_and_crossed_pid_cannot_transfer_ownership(self):
        alias = 'example.Toolkit.WebProcess-42'
        with patch.object(os, 'geteuid', return_value=1000):
            for fault, reason in [('alias', subject.OWNER_FINAL), ('generation', subject.OWNER_FINAL),
                                  ('service', subject.OWNER_FINAL), ('address', subject.OWNER_FINAL),
                                  ('crossed-pid', subject.OWNER_IDENTITY), ('uid', subject.OWNER_IDENTITY)]:
                with self.subTest(fault=fault):
                    reads = PrivateReads()
                    owners = reads.owners()
                    owners.begin()
                    self.assertEqual(owners.bind(alias, 101), owners.bind(':1.11', 101))
                    if fault == 'crossed-pid':
                        self.assert_refusal(reason, lambda: owners.bind(alias, 100)); continue
                    if fault == 'alias': reads.aliases[alias] = ':1.10'
                    elif fault == 'generation': reads.credits[':1.11'] = (101, 1000, '999')
                    elif fault == 'service': reads.aliases[subject.ACCESSIBILITY] = ':1.10'
                    elif fault == 'address': reads.address = 'unix:abstract=/tmp/other'
                    elif fault == 'uid': reads.credits[':1.11'] = (101, 65534, '11')
                    self.assert_refusal(reason, owners.finish)
            reads = PrivateReads()
            owners = reads.owners()
            owners.begin()
            owners.bind(alias, 101)
            first = owners.finish()
            reads.aliases[alias] = ':1.10'
            owners.begin()
            owners.bind(alias, 100)
            second = owners.finish()
            first_rows, second_rows = rows(), rows()
            first_rows[0]['bus_binding'], second_rows[0]['bus_binding'] = first, second
            self.assert_refusal(subject.OWNER_CHANGED,
                                lambda: subject.verify_samples(Mock(side_effect=[first_rows, second_rows]), TIMES, lambda: True))

    def test_bus_transport_allows_only_typed_replies_and_uses_no_auto_start(self):
        flags = SimpleNamespace(NO_AUTO_START=7)
        gio = SimpleNamespace(DBusCallFlags=flags)
        glib = SimpleNamespace(Variant=lambda t, v: (t, v), VariantType=SimpleNamespace(new=lambda v: v))
        bus = Mock()
        bus.is_closed.return_value = False
        reply = Mock()
        reply.get_type_string.return_value = '(s)'
        reply.unpack.return_value = (':1.11',)
        bus.call_sync.return_value = reply
        with patch.object(subject.time, 'monotonic', return_value=10):
            reads = subject.BusReads(gio, glib, deadline=11)
            self.assertEqual(reads.unique(bus, 'example.Toolkit'), ':1.11')
            bus.call_sync.assert_called_once_with(subject.DBUS, subject.DBUS_PATH, subject.DBUS, 'GetNameOwner',
                ('(s)', ('example.Toolkit',)), '(s)', 7, 250, None)
            for tag, payload in [('(u)', (42,)), ('(s)', ('example.Toolkit',)), ('(s)', [':1.11']), ('(s)', ())]:
                reply.get_type_string.return_value = tag
                reply.unpack.return_value = payload
                self.assert_refusal(subject.OWNER_IDENTITY, lambda: reads.unique(bus, 'example.Toolkit'))
            bus.is_closed.return_value = True
            self.assert_refusal(subject.OWNER_IDENTITY, lambda: reads.unique(bus, 'example.Toolkit'))
            bus.is_closed.return_value = False
            expired = subject.BusReads(gio, glib, deadline=10)
            self.assert_refusal(subject.OWNER_DEADLINE, lambda: expired.unique(bus, 'example.Toolkit'))

    def test_private_socket_admission_rejects_alternates_and_closes_every_peer(self):
        runtime = Path('/tmp/unit-runtime')
        for address in ('tcp:host=localhost', 'unix:path=/etc/a11y', 'unix:path=/tmp/../other',
                        'unix:path=/tmp//repeated', 'unix:path=/tmp/a;unix:path=/tmp/b',
                        'unix:path=/tmp/a,server=true', 'unix:path=/tmp/unit-runtime'):
            self.assert_refusal(subject.OWNER_IDENTITY, lambda: subject.local_address(address, runtime))
        self.assertEqual(subject.local_address('unix:abstract=/tmp/private', runtime)[:2],
                         ('abstract', Path('/tmp/private')))

        def fake_bus():
            bus = Mock()
            bus.is_closed.return_value = False
            bus.close_sync.return_value = True
            return bus

        for fault in ('none', 'separate-environment', 'same-bus', 'failure-inside'):
            with self.subTest(fault=fault):
                session, accessibility = fake_bus(), fake_bus()
                reads = PrivateReads()
                reads.session = session
                if fault == 'same-bus':
                    reads.address = 'unix:abstract=/tmp/affirmed-session'
                gi, repository = ModuleType('gi'), ModuleType('gi.repository')
                connection = Mock(side_effect=[session, accessibility])
                repository.Gio = SimpleNamespace(DBusConnection=SimpleNamespace(new_for_address_sync=connection),
                    DBusConnectionFlags=SimpleNamespace(AUTHENTICATION_CLIENT=1, MESSAGE_BUS_CONNECTION=2))
                repository.GLib = object()
                env = {'DBUS_SESSION_BUS_ADDRESS': 'unix:abstract=/tmp/affirmed-session',
                       'XDG_RUNTIME_DIR': str(runtime)}
                if fault == 'separate-environment':
                    env['AT_SPI_BUS_ADDRESS'] = 'unix:abstract=/tmp/unproved'
                with patch.dict(subject.sys.modules, {'gi': gi, 'gi.repository': repository}), \
                        patch.dict(os.environ, env, clear=True), patch.object(os, 'geteuid', return_value=1000), \
                        patch.object(os, 'getuid', return_value=1000), \
                        patch.object(Path, 'resolve', return_value=runtime), \
                        patch.object(Path, 'lstat', return_value=SimpleNamespace(st_uid=1000, st_mode=0o40700)), \
                        patch.object(subject, 'BusReads', return_value=reads):
                    def run():
                        with subject.private_owners(100):
                            self.assertEqual(os.environ['AT_SPI_BUS_ADDRESS'], reads.address)
                            if fault == 'failure-inside':
                                raise subject.OwnerFailure(subject.OWNER_CHILD)

                    if fault == 'none': run()
                    else: self.assert_refusal(subject.OWNER_CHILD if fault == 'failure-inside' else subject.OWNER_IDENTITY, run)
                    self.assertEqual(os.environ.get('AT_SPI_BUS_ADDRESS'), env.get('AT_SPI_BUS_ADDRESS'))
                session.close_sync.assert_called_once_with(None)
                if fault in ('none', 'failure-inside'):
                    accessibility.close_sync.assert_called_once_with(None)
                else:
                    accessibility.close_sync.assert_not_called()


if __name__ == '__main__':
    unittest.main()
