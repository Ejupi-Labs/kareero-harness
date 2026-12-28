"""Inert accessibility evidence for the saved pair, with no installed application."""

from copy import deepcopy
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import test_installed_panta_cv_window as base
from test_installed_sourced_cv_window import CheckFailure, cv, node

with patch.dict(sys.modules, {
        'installed_desktop_window': SimpleNamespace(DISCLOSURES=(*cv.BUTTONS, 'toggle button')),
        'installed_sourced_cv_window': cv, 'installed_panta_cv_history': base.history,
        'installed_panta_cv_window': base.driver}):
    pair = base.load('installed_pair_cv_window')

SEED = base.SEED
SAVED = SimpleNamespace(**vars(base.CONFIRMED), graphical_operation=base.ROOT_REVIEW,
                        current_operation=base.PARENT, graphical_review_digest='c' * 64,
                        graphical_version=base.DRAFT, graphical_bytes=2345, graphical_digest='d' * 64)
OPENER = (1, 9)


def rows(layout=None):
    labels = ['Graphical CV · ' + base.TITLE, 'Saved locally', 'Equal · Automatic flow · Photo off',
              'CV variant.docx · 2,345 bytes', 'File version ' + SAVED.graphical_version,
              'Review ID ' + SAVED.graphical_operation, 'Saved source ' + SAVED.saved_operation,
              'DOCX · 2,345 bytes · SHA-256', SAVED.graphical_digest]
    tree = [node((1, i), label, 'paragraph' if i else 'heading') for i, label in enumerate(labels)]
    tree.append(node(OPENER, 'Compare saved CV files', 'push button', focused=not layout))
    if not layout:
        return tree
    tree.extend([node((1, 10), 'Compare saved CV files', 'heading'),
                 node((1, 11), 'Close comparison', 'push button'),
                 node((1, 12), 'The saved wording matches in both files.')])

    def listing(index, name, entries):
        tree.append(node((1, index), name, 'list'))
        for i, entry in enumerate(entries):
            item = (1, index, i)
            tree.append(node(item, '', 'list item'))
            if name:
                tree.append(node((*item, 0), str(i+1) + '.', 'static'))
            tree.append(node((*item, 1), entry, 'text'))

    listing(13, '', ['Plain · CV variant.docx · File version ' + SAVED.file_version,
                     'Graphical · CV variant.docx · File version ' + SAVED.graphical_version])
    tree.extend([node((1, 14), f'Shared source revision {base.REVIEW} · 5 paragraphs'),
                 node((1, 15), 'Plain · single column' if layout == 'Plain' else 'Graphical · two columns', 'heading'),
                 node((1, 16), 'No photo in this file.')])
    listing(17, 'Text in the saved ' + layout + ' file',
            [base.TITLE, base.ORIGINAL, base.ORIGINAL, base.ORIGINAL, base.REVISED])
    return tree


def estimate():
    labels = ['Plain', 'Graphical', 'Let sections flow in their saved order.', 'Photo off',
              'Equal · Automatic flow · Photo off', f'Existing Plain file: CV variant.docx · Version {base.VERSION}',
              'Layout ready for revision 3. The actual pages have not been inspected.',
              'Graphical · Estimated layout', 'Estimated columns. Word can wrap text and move it between pages differently.',
              base.TITLE, 'Left column', base.ORIGINAL, base.ORIGINAL, 'Right column', base.ORIGINAL, base.REVISED,
              'Reading order', 'Generated file details · DOCX', '2,345 bytes · Editable Word document.',
              'SHA-256', SAVED.graphical_digest]
    tree = [node((i,), label, {0: 'radio button', 1: 'radio button', 7: 'heading',
                               16: 'push button', 17: 'push button'}.get(i, 'paragraph'))
            for i, label in enumerate(labels)]
    tree[1]['states'].add('CHECKED')
    return tree


class PairWindow(unittest.TestCase):
    def test_exact_choice_columns_and_expanded_details(self):
        tree = estimate()
        self.assertEqual(pair.preview(tree, SEED, base.VERSION)['line-6'], [tree[15]])
        self.assertEqual(pair.generated(tree)[0], (2345, SAVED.graphical_digest))
        for index in (2, 3, 4, 5, 6, 10, 11, 13, 15, 16, 17):
            with self.subTest(index=index), self.assertRaises(CheckFailure):
                pair.preview(tree[:index] + tree[index+1:], SEED, base.VERSION)
        for index, wrong in ((17, 'DOCX'), (18, '23,45 bytes · Editable Word document.'),
                             (18, '0 bytes · Editable Word document.'), (19, 'SHA-1'), (20, 'a' * 63)):
            broken = deepcopy(tree)
            broken[index]['name'] = broken[index]['text'] = wrong
            with self.subTest(index=index), self.assertRaises(CheckFailure):
                pair.generated(broken)
        tree[0]['states'].add('CHECKED')
        with self.assertRaises(CheckFailure):
            pair.preview(tree, SEED, base.VERSION)

    def test_estimate_allows_only_one_identical_readonly_chain_per_occurrence(self):
        tree = estimate()
        child = node((15, 0), base.REVISED, 'text')
        nested = node((15, 0, 0), base.REVISED, 'static')
        valid = tree[:16] + [child, nested] + tree[16:]
        self.assertEqual(pair.preview(valid, SEED, base.VERSION)['line-6'], [tree[15]])
        for children in ([node((15, 0), base.ORIGINAL, 'text')],
                         [child, node((15, 1), base.REVISED, 'static')],
                         [node((15, 0), base.REVISED, 'text', editable=True)]):
            bad = tree[:16] + children + tree[16:]
            for action in (pair.REVIEW, pair.SAVE):
                window = Mock()
                window.snapshot.return_value = bad + [node((21,), action, 'push button', focused=True)]
                with patch.object(cv, 'focus_choice'), self.assertRaises(CheckFailure):
                    pair.press(window, action, 'pair-cv-preview',
                               verify=lambda rows: pair.preview(rows, SEED, base.VERSION))
                window.key.assert_not_called()

    def test_file_details_do_not_discard_conflicting_text(self):
        tree = estimate()
        tree[18]['text'] = 'another size'
        with self.assertRaises(CheckFailure):
            pair.generated(tree)
        name = 'Saved file version ' + SAVED.graphical_version
        for conflict in ([node((0,), name, text='another version')],
                         [node((0,), name), node((0, 0), 'another version', 'text')]):
            with self.assertRaises(CheckFailure):
                pair.matching(conflict, pair.VERSION, 'pair-cv-save')

    def test_both_layouts_bind_each_occurrence_and_original_file(self):
        for layout in ('Plain', 'Graphical'):
            tree = rows(layout)
            groups = pair.comparison(tree, SEED, SAVED, OPENER, layout)
            self.assertEqual(len({groups[f'word-{i}'][0]['address'] for i in range(5)}), 5)
            for owner in (13, 17):
                changed = deepcopy(tree)
                next(row for row in changed if row['address'] == (1, owner))['states'].add('EDITABLE')
                with self.assertRaises(CheckFailure):
                    pair.comparison(changed, SEED, SAVED, OPENER, layout)
            for address in ((1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 13, 0, 1),
                            (1, 13, 1, 1), (1, 14), (1, 15), (1, 16), (1, 17), (1, 17, 2, 1), (1, 17, 4, 1)):
                changed = deepcopy(tree)
                entry = next(row for row in changed if row['address'] == address)
                entry['name'] = entry['text'] = 'another saved value'
                with self.subTest(layout=layout, address=address), self.assertRaises(CheckFailure):
                    pair.comparison(changed, SEED, SAVED, OPENER, layout)
            for bad in (tree[:-1], tree + [tree[-1]], tree + [node((1, 17, 4, 2), base.REVISED)],
                        tree + [node((1, 18), 'photo', 'image')]):
                with self.assertRaises(CheckFailure):
                    pair.comparison(bad, SEED, SAVED, OPENER, layout)

    def test_closed_requires_the_same_focused_opener(self):
        pair.closed(rows(), SEED, SAVED, OPENER, None)
        for fault in ('changed', 'blur', 'hidden', 'open'):
            tree = rows()
            if fault == 'changed':
                tree[-1]['address'] = (1, 10)
            elif fault == 'open':
                tree.append(node((1, 10), 'Close comparison', 'push button'))
            else:
                tree[-1]['states'].discard('FOCUSED' if fault == 'blur' else 'SHOWING')
            with self.subTest(fault=fault), self.assertRaises(CheckFailure):
                pair.closed(tree, SEED, SAVED, OPENER, None)

    def test_crossed_confirmation_stops_before_entering_history(self):
        pair.check_confirmed(SEED, SAVED)
        for key, wrong in (('graphical_version', SAVED.file_version), ('graphical_operation', SAVED.saved_operation),
                           ('graphical_digest', SAVED.content_digest), ('graphical_bytes', True)):
            saved = deepcopy(SAVED)
            setattr(saved, key, wrong)
            window, mark = Mock(), Mock()
            with self.assertRaises(CheckFailure):
                pair.reopen(window, dict(SEED, validUntil=2**40), saved, mark)
            self.assertFalse(window.mock_calls)
            mark.assert_not_called()

    def test_changed_evidence_refuses_before_action(self):
        window = Mock()
        window.snapshot.return_value = [node((1,), pair.SAVE, 'push button', focused=True)]
        with patch.object(cv, 'focus_choice'), self.assertRaises(CheckFailure):
            pair.press(window, pair.SAVE, 'pair-cv-save', verify=pair.generated)
        window.key.assert_not_called()
