"""Inert native ownership controls for the captured Agent history."""
from copy import deepcopy
import unittest
from unittest.mock import Mock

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
        self.assertEqual(refused.exception.reason, subject.OWNER_READ)
        capture.assert_called_once()
        window.active.side_effect = None
        capture = Mock(return_value=rows()[:-1])
        with self.assertRaises(subject.OwnerFailure) as refused:
            subject.verify_indexed_history(window, TIMES, capture=capture)
        self.assertEqual(refused.exception.reason, subject.OWNER_BINDING)
        capture.assert_called_once()


if __name__ == '__main__':
    unittest.main()
