"""Inert native ownership controls for the captured Agent history."""
from copy import deepcopy
import io
import json
import os
import subprocess
from types import SimpleNamespace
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


class IndexedHistoryOwners(unittest.TestCase):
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
                self.assertEqual(refused.exception.reason, subject.OWNER_BINDING)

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
            self.assertEqual(refused.exception.reason, subject.OWNER_BINDING)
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
        self.assertEqual(refused.exception.reason, subject.OWNER_BINDING)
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
        return 'original-owner' if self.pid == 100 else 'same-webkit-application'

    def getState(self):
        return SimpleNamespace(contains=lambda flag: flag in self.flags)

    def get_interfaces(self):
        return []

    def queryComponent(self):
        return SimpleNamespace(getExtents=lambda _: SimpleNamespace(x=10, y=20, width=100, height=20))


def native_fixture(*, embedded=False):
    from installed_webkit_bridge import WebKitBridge

    indexed = {}
    desktop = Native('/desktop', 'desktop', flags=set())
    rendered = rows()
    for slot, row in enumerate(rendered):
        path = row['path']
        indexed[path] = Native('/object_' + str(slot), row['role'], row['name'],
                               pid=101 if embedded and slot else 100, flags=row['states'])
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

    def test_owned_reciprocal_webkit_projection_passes_and_crossed_returns_stop(self):
        dependencies, _, _ = native_fixture(embedded=True)
        with patch.object(subject, 'native_dependencies', return_value=dependencies):
            self.assertIsNotNone(subject.prove_owners(subject.capture_native(100, '10'), TIMES))
        for fault in ('foreign', 'same-identity', 'wrong-application', 'another-child'):
            with self.subTest(fault=fault):
                dependencies, nodes, _ = native_fixture(embedded=True)
                returned = nodes['returned']
                if fault == 'foreign':
                    returned.pid = 102
                elif fault == 'same-identity':
                    returned.path = '/forward'
                elif fault == 'wrong-application':
                    returned.get_application = lambda: 'other'
                else:
                    returned.children.append(Native('/different', 'scroll pane', pid=101))
                with patch.object(subject, 'native_dependencies', return_value=dependencies):
                    self.assert_refusal(subject.OWNER_BRIDGE, lambda: subject.capture_native(100, '10'))
                if fault == 'foreign':
                    self.assertEqual(returned.flushes, 0)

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
                with patch.object(subject, 'native_dependencies', return_value=dependencies):
                    self.assert_refusal(reason, lambda: subject.capture_native(100, '10'))


if __name__ == '__main__':
    unittest.main()
