"""Inert synthetic trees and closed receipt controls. No display, bus or process."""

from copy import deepcopy
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import synthetic_list as probe


AT = SimpleNamespace(STATE_VISIBLE='visible', STATE_DEFUNCT='defunct', STATE_EDITABLE='editable')


class Node:
    def __init__(self, role, *children, name='', text=None, pid=42):
        self.role, self.name, self.text, self.pid = role, name, text, pid
        self.children = list(children)
        self.states = {'visible'}
        for child in children:
            child.parent = self

    def clear_cache(self):
        pass

    @property
    def childCount(self):
        return len(self.children)

    def getChildAtIndex(self, index):
        return self.children[index]

    def getRoleName(self):
        return self.role

    def get_process_id(self):
        return self.pid

    def getState(self):
        return SimpleNamespace(contains=self.states.__contains__)

    def queryText(self):
        if self.text is None:
            raise NotImplementedError
        return SimpleNamespace(characterCount=len(self.text), getText=lambda i, j: self.text[i:j])


def fixture():
    items = [Node('list item', Node('paragraph', text=word), text=f'{n}.\u00a0\ufffc\n')
             for n, word in enumerate(('Alpha', 'Beta', 'Beta', 'Beta', 'Gamma'), 1)]
    listing = Node('list', *items, name='Text in the saved Plain file')
    frame = Node('frame', Node('document web', listing), name='Synthetic paragraph ruler')
    return Node('desktop', Node('application', frame)), frame, listing, items


class SyntheticList(unittest.TestCase):
    def setUp(self):
        def owned(pid, root):
            probe.require(pid == root == 42, 'ownership')
        self.enterContext(patch.object(probe, 'owner', side_effect=owned))
        self.desktop, self.frame, self.listing, self.items = fixture()

    def sample(self):
        return probe.snapshot(AT, self.desktop, 42)

    def result(self):
        return self.sample()[1]

    def test_exact_static_source(self):
        self.assertIn('<ol class="saved-cv-pair-text" aria-label="Text in the saved Plain file">', probe.PAGE)
        self.assertIn(''.join(f'<li><p dir="auto">{word}</p></li>' for word in
                              ('Alpha', 'Beta', 'Beta', 'Beta', 'Gamma')), probe.PAGE)
        self.assertEqual(probe.PAGE.count('<li>'), 5)
        self.assertIn("default-src 'none'", probe.PAGE)
        self.assertNotIn('<script', probe.PAGE)
        self.assertIn('white-space: pre-wrap; unicode-bidi: plaintext;', probe.PAGE)

    def test_all_positions_keep_both_forms_and_missing_text(self):
        self.items[0].text = None
        self.items[4].text = ''
        value = self.result()
        rows = value['positions']
        self.assertEqual([row[-1][3][0] for row in rows], [['A'], ['B'], ['B'], ['B'], ['G']])
        self.assertIsNone(rows[0][0][3])
        self.assertEqual(rows[4][0][3], [[], []])
        self.assertEqual(rows[2][0], [1, 'list item', [[], []], [
            ['3', 'dot', 'nbsp', 'object', 'lf'], ['3', 'dot', 'space', 'object']]])
        raw = probe.encode(value)
        self.assertEqual(probe.validate(raw, 0), value)
        for word in (*probe.WORDS, probe.LABEL, probe.TITLE, '\ufffc'):
            self.assertNotIn(word.encode(), raw)

    def test_optional_marker_separate_from_independent_terminal(self):
        self.listing.children[1] = Node('list item', Node('list marker', name='2.'),
                                        Node('paragraph', Node('static', text='Beta'), text='\ufffc'),
                                        text='\u200e2.\t\ufffc\ufffc')
        self.listing.children[1].parent = self.listing
        rows = self.result()['positions'][1]
        self.assertEqual([row[:2] for row in rows],
                         [[1, 'list item'], [2, 'list marker'], [2, 'paragraph'], [3, 'static']])
        self.assertEqual(rows[0][3][1], ['lrm', '2', 'dot', 'space', 'object', 'object'])
        self.assertEqual(rows[1][2], [['2', 'dot'], ['2', 'dot']])

    def test_unknown_content_and_size_limits(self):
        for text, reason in [('unrecognized', 'unknown'), ('6.', 'unknown'), ('A', 'unknown'),
                             ('\ufffc' * 81, 'limit')]:
            self.items[0].text = text
            with self.assertRaisesRegex(probe.Refusal, reason):
                self.sample()
        self.items[0].text = ''
        self.items[0].children[0].name = 'unexpected'
        with self.assertRaisesRegex(probe.Refusal, 'unknown'):
            self.sample()

    def test_wrong_owner_and_duplicate_frame(self):
        self.items[2].pid = 78
        with self.assertRaisesRegex(probe.Refusal, 'ownership'):
            self.sample()
        self.items[2].pid = 42
        self.desktop.children[0].children.append(self.frame)
        with self.assertRaisesRegex(probe.Refusal, 'ownership'):
            self.sample()

    def test_detached_or_competing_list(self):
        self.items[0].parent = self.frame
        with self.assertRaisesRegex(probe.Refusal, 'ownership'):
            self.sample()
        self.items[0].parent = self.listing
        self.frame.children.append(fixture()[2])
        with self.assertRaisesRegex(probe.Refusal, 'ownership'):
            self.sample()

    def test_hidden_editable_defunct_and_incorrect_counts(self):
        for states in (set(), {'visible', 'editable'}, {'visible', 'defunct'}):
            self.items[0].states = states
            with self.assertRaisesRegex(probe.Refusal, 'ownership'):
                self.sample()
        self.listing.children.pop()
        with self.assertRaisesRegex(probe.Refusal, 'ownership'):
            self.sample()

    def test_terminal_words_must_be_independent_and_ordered(self):
        self.items[0].text = 'Alpha'
        paragraph = self.items[0].children[0]
        for text in (None, '', 'Beta', '1. Alpha', '\ufffc'):
            paragraph.text = text
            with self.assertRaises(probe.Refusal):
                self.sample()
        paragraph.text = 'Alpha'
        paragraph.name = 'Beta'
        with self.assertRaises(probe.Refusal):
            self.sample()

    def test_two_samples_require_identical_handles_and_projections(self):
        with patch.object(probe.time, 'sleep'):
            self.assertEqual(probe.stable(self.sample), self.result())
            before = self.sample()
            self.items[2].text = '3. \ufffc'
            for later in (None, self.sample(), probe.snapshot(AT, fixture()[0], 42)):
                samples = iter((before, later, before))
                with self.assertRaisesRegex(probe.Refusal, 'unstable'):
                    probe.stable(lambda: next(samples))
                self.assertIs(next(samples), before)

    def test_only_the_measurement_owns_the_private_result(self):
        for result, code in ((self.result(), 0), (probe.refused('unstable'), 1)):
            with self.subTest(code=code), tempfile.TemporaryDirectory() as name:
                path = Path(name) / 'list-observation.json'
                with patch.object(probe, 'measure', return_value=result) as sample:
                    self.assertEqual(probe.record_measurement(path.parent), result)
                    with self.assertRaises(FileExistsError):
                        probe.record_measurement(path.parent)
                    sample.assert_called_once_with()
                self.assertEqual(probe.summarize(path, str(code)), result)
                self.assertEqual(probe.summarize(path, str(1-code)), probe.refused('receipt'))
                path.chmod(0o644)
                self.assertEqual(probe.summarize(path, str(code)), probe.refused('receipt'))

    def test_closed_receipt_refuses_extra_or_changed_data(self):
        value = self.result()
        for change in (lambda rows: rows.pop(), lambda rows: rows[1].append(rows[1][-1]),
                       lambda rows: rows[0][1].__setitem__(0, 3),
                       lambda rows: rows[1][0].__setitem__(0, True),
                       lambda rows: rows[3][0][3][1].append('object'),
                       lambda rows: rows[1][0][2][0].append('arbitrary')):
            damaged = deepcopy(value)
            change(damaged['positions'])
            with self.assertRaises(probe.Refusal):
                probe.validate(probe.encode(damaged), 0)
        raw = probe.encode(value)
        for data, code in ((raw, 1), (raw, False), (b'null', 1), (b'[', 0), (b'{}', 0),
                           (probe.encode(dict(probe.refused('reader'), reason=[])), 1),
                           (raw + b'\n', 0), (probe.encode(dict(value, more=True)), 0),
                           (probe.encode(probe.refused('unstable')), 0), (b' ' * (probe.LIMIT + 1), 0)):
            with self.assertRaises(probe.Refusal):
                probe.validate(data, code)
        failure = probe.refused('unknown')
        self.assertEqual(probe.validate(probe.encode(failure), 1), failure)
        self.assertEqual(probe.summarize(None, '97'), probe.refused('cleanup'))
        self.assertEqual(probe.summarize(None, '2'), probe.refused('receipt'))
