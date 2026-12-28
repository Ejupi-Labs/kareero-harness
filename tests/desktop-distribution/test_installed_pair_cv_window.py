"""Inert accessibility evidence for the saved pair, with no installed application."""

from copy import deepcopy
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import test_installed_panta_cv_window as base
from installed_pair_cv_phases import FAILURES
from test_installed_sourced_cv_window import CheckFailure, cv, node

with patch.dict(sys.modules, {
        'installed_desktop_window': SimpleNamespace(DISCLOSURES=(*cv.BUTTONS, 'toggle button'),
                                                    SELECTS=('combo box', 'list box')),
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
            tree.append(node((*item, 1), entry, 'paragraph' if name else 'text'))

    listing(13, '', ['Plain · CV variant.docx · File version ' + SAVED.file_version,
                     'Graphical · CV variant.docx · File version ' + SAVED.graphical_version])
    tree.extend([node((1, 14), f'Shared source revision {base.REVIEW} · 5 paragraphs'),
                 node((1, 15), 'Plain · single column' if layout == 'Plain' else 'Graphical · two columns', 'heading'),
                 node((1, 16), 'No photo in this file.')])
    listing(17, 'Text in the saved ' + layout + ' file',
            [base.TITLE, base.ORIGINAL, base.ORIGINAL, base.ORIGINAL, base.REVISED])
    return tree


def saved_rows(token):
    return [node((0,), pair.SAVED, 'status bar'), node((1,), f'CV variant.docx · {token} bytes'),
            node((2,), 'Saved file version ' + SAVED.graphical_version)]


def estimate():
    labels = ['Plain', 'Graphical', 'Let sections flow in their saved order.', 'Photo off',
              'Equal · Automatic flow · Photo off', f'Existing Plain file: CV variant.docx · Version {base.VERSION}',
              'Layout ready for revision 3. The actual pages have not been inspected.',
              'Graphical · Estimated layout', 'Estimated columns. Word can wrap text and move it between pages differently.',
              base.TITLE, 'Left column', base.ORIGINAL, base.ORIGINAL, 'Right column', base.ORIGINAL, base.REVISED,
              'Reading order', 'Generated file details · DOCX', '2,345 bytes · Editable Word document.',
              'SHA-256', SAVED.graphical_digest]
    tree = [node((i,), label, {0: 'radio button', 1: 'radio button', 7: 'heading', 10: 'heading', 13: 'heading',
                               16: 'push button', 17: 'push button'}.get(i, 'paragraph'))
            for i, label in enumerate(labels)]
    tree[1]['states'].add('CHECKED')
    for label, selection in (('Column widths', 'Equal'), ('Section placement', 'Automatic flow')):
        tree.append(dict(node((len(tree),), label, 'combo box', text=''), selected={selection}))
    return tree


class PairWindow(unittest.TestCase):
    def test_column_names_belong_to_visible_headings_with_one_painted_projection(self):
        for index, name, key in ((10, 'Left column', 'line-1'), (13, 'Right column', 'line-4')):
            tree = estimate()
            tree[index]['text'] = ''
            child = node((index, 0), name, 'static')
            tree.insert(index + 1, child)
            self.assertEqual(pair.preview(tree, SEED, base.VERSION)[key], [child])
            child['rect'] = None
            self.assertEqual(pair.preview(tree, SEED, base.VERSION)[key], [tree[index]])
            for role in ('paragraph', 'label', 'static', 'text', 'section', 'section-text'):
                bad = deepcopy(tree)
                bad[index]['role'] = role
                with self.subTest(name=name, role=role), self.assertRaisesRegex(
                        CheckFailure, '^pair-cv-preview-changed-markers$'):
                    pair.preview(bad, SEED, base.VERSION)

    def test_column_headings_cannot_be_missing_unnamed_reordered_or_duplicated(self):
        for index in (10, 13):
            for fault in ('missing', 'unnamed', 'switched', 'duplicate', 'editable', 'hidden'):
                tree = estimate()
                if fault == 'missing':
                    tree.pop(index)
                elif fault == 'unnamed':
                    tree[index]['name'] = ''
                elif fault == 'switched':
                    tree[10], tree[13] = tree[13], tree[10]
                elif fault == 'duplicate':
                    tree.insert(index + 1, node((index, 0), tree[index]['name'], 'heading'))
                elif fault == 'editable':
                    tree[index]['states'].add('EDITABLE')
                else:
                    tree[index]['states'].discard('VISIBLE')
                    tree.insert(index + 1, node((index, 0), tree[index]['name'], 'static'))
                for phase in ('wait', 'changed'):
                    with self.subTest(index=index, fault=fault, phase=phase), self.assertRaisesRegex(
                            CheckFailure, f'^pair-cv-preview-{phase}-markers$'):
                        pair.preview(tree, SEED, base.VERSION, phase)

    def test_exact_choice_columns_and_expanded_details(self):
        tree = estimate()
        self.assertEqual(pair.preview(tree, SEED, base.VERSION)['line-6'], [tree[15]])
        self.assertEqual(pair.generated(tree)[0], (2345, SAVED.graphical_digest, '2,345'))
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
        self.assertEqual(pair.preview(valid, SEED, base.VERSION)['line-6'], [nested])
        nested['rect'] = None
        self.assertEqual(pair.preview(valid, SEED, base.VERSION)['line-6'], [child])
        for children in ([node((15, 0), base.ORIGINAL, 'text')],
                         [child, node((15, 1), base.REVISED, 'static')],
                         [node((15, 0), base.REVISED, 'text', editable=True)]):
            bad = tree[:16] + children + tree[16:]
            for action in (pair.REVIEW, pair.SAVE):
                window = Mock()
                window.snapshot.return_value = bad + [node((23,), action, 'push button', focused=True)]
                with patch.object(cv, 'focus_choice'), self.assertRaises(CheckFailure):
                    pair.press(window, action, 'pair-cv-preview',
                               verify=lambda rows: pair.preview(rows, SEED, base.VERSION))
                window.key.assert_not_called()

    def test_preview_stops_are_closed_and_preserve_the_same_ordered_evidence(self):
        for index, key in ((1, 'appearance'), (21, 'selector'), (7, 'heading'), (8, 'note'), (4, 'choice'),
                           (3, 'photo'), (5, 'plain'), (6, 'ready'), (16, 'order'), (17, 'generated'),
                           (10, 'markers'), (14, 'count'), (15, 'words')):
            tree = estimate()
            if key == 'words':
                tree[index]['name'] = tree[index]['text'] = base.ORIGINAL
            else:
                tree.pop(index)
            for phase in ('wait', 'changed'):
                expected = f'pair-cv-preview-{phase}-{key}'
                with self.subTest(expected=expected), self.assertRaises(CheckFailure) as failure:
                    pair.preview(tree, SEED, base.VERSION, phase)
                self.assertEqual(str(failure.exception), expected)
                self.assertIn(expected, FAILURES)

    def test_effective_choice_does_not_override_a_conflicting_select(self):
        tree = estimate()
        tree[21]['selected'] = tree[22]['selected'] = set()
        pair.preview(tree, SEED, base.VERSION)
        for index, selection in ((21, {'Equal', 'Wider left'}), (22, {'Start section 2'}), (21, None)):
            broken = deepcopy(tree)
            broken[index]['selected'] = selection
            with self.assertRaisesRegex(CheckFailure, '^pair-cv-preview-changed-selector$'):
                pair.preview(broken, SEED, base.VERSION)
        for broken in (tree + [tree[22]], tree[:4] + tree[5:], tree[:3] + tree[4:]):
            with self.assertRaises(CheckFailure):
                pair.preview(broken, SEED, base.VERSION)

    def test_markers_and_ancestor_conflicts_are_not_paragraphs(self):
        for fault in ('duplicate', 'moved', 'conflicting', 'hidden', 'parent'):
            tree = estimate()
            if fault == 'duplicate':
                tree.insert(11, node((10, 1), 'Left column', 'static'))
                tree.insert(12, node((10, 2), 'Left column', 'static'))
            elif fault == 'moved':
                tree[12], tree[13] = tree[13], tree[12]
            elif fault == 'conflicting':
                tree[10]['text'] = 'Right column'
            elif fault == 'hidden':
                tree[10]['states'].discard('VISIBLE')
            else:
                tree[15]['address'] = (15, 0)
                tree.insert(15, node((15,), 'Other words', showing=False))
            with self.subTest(fault=fault), self.assertRaises(CheckFailure):
                pair.preview(tree, SEED, base.VERSION)

    def test_only_the_initial_wait_can_settle_and_every_group_must_be_seen(self):
        ready = estimate()
        pending = ready[:6] + ready[7:]
        for fault, expected in (('delayed', None), ('pending', 'wait-ready'), ('changed', 'changed-ready'),
                                ('partial', 'view-words'), ('blank', 'changed-markers')):
            window = Mock()

            def wait(predicate, reason):
                for tree in ([pending] if fault == 'pending' else [pending, ready]):
                    if predicate(tree):
                        return tree
                raise CheckFailure(reason)

            def scan(collect, done, reason, incomplete_reason):
                rows = deepcopy(ready)
                if fault == 'partial':
                    rows[15]['states'].discard('SHOWING')
                if fault == 'blank':
                    rows[13]['rect'] = (0, 0, 0, 0)
                collect(pending if fault == 'changed' else rows, None)
                if not done():
                    raise CheckFailure(incomplete_reason())

            window.wait.side_effect = wait
            window.scan.side_effect = scan

            def observe():
                pair.read_groups(window, lambda tree: pair.preview(tree, SEED, base.VERSION), 'pair-cv-preview',
                                 lambda tree: pair.preview(tree, SEED, base.VERSION, 'wait'))

            if expected:
                with self.subTest(expected=expected), self.assertRaises(CheckFailure) as failure:
                    observe()
                self.assertEqual(str(failure.exception), 'pair-cv-preview-' + expected)
                self.assertIn(str(failure.exception), FAILURES)
            else:
                observe()
            window.wait.assert_called_once()
            self.assertEqual(window.scan.call_count, int(fault != 'pending'))
            window.key.assert_not_called()

    def test_changed_preview_revokes_the_pending_detail_action(self):
        tree = estimate()
        tree[17]['states'].add('FOCUSED')
        tree[3]['text'] = 'Photo unavailable'
        window = Mock()
        window.snapshot.return_value = tree
        with patch.object(cv, 'focus_choice'), self.assertRaisesRegex(CheckFailure, '^pair-cv-preview-changed-photo$'):
            pair.expand(window, pair.GENERATED, verify=lambda rows: pair.preview(rows, SEED, base.VERSION))
        window.key.assert_not_called()
        window.snapshot.assert_called_once()

    def test_file_wait_and_return_cannot_recover_a_changed_preview(self):
        broken = estimate()
        broken[5]['text'] = 'Different Plain file'
        window = Mock()
        window.wait.side_effect = lambda ready, reason: ready(broken)
        verify = lambda rows: pair.preview(rows, SEED, base.VERSION)
        with self.assertRaisesRegex(CheckFailure, '^pair-cv-preview-changed-plain$'):
            pair.wait_groups(window, verify, 'pair-cv-save')
        window.snapshot.return_value = broken + [node((23,), 'Back to CV', 'push button', focused=True)]
        with patch.object(cv, 'focus_choice'), self.assertRaisesRegex(CheckFailure, '^pair-cv-preview-changed-plain$'):
            pair.press(window, 'Back to CV', 'pair-cv-return', reverse=True, verify=verify)
        window.key.assert_not_called()
        window.scan.assert_not_called()

    def test_only_exact_locked_review_and_save_can_keep_their_own_wait_open(self):
        for action, notice, final in (
                (pair.REVIEW, 'Reviewing the exact two-column CV…', pair.REVIEWED),
                (pair.SAVE, 'Saving the reviewed file locally…', pair.SAVED)):
            identity = (2345, SAVED.graphical_digest, '2,345')
            stage = 'pair-cv-layout-review' if action == pair.REVIEW else 'pair-cv-save'
            busy = estimate() + [node((23,), notice, 'status bar')]
            done = estimate() + [node((23,), final, 'status bar')]
            for index in (0, 1, 21, 22):
                busy[index]['states'].difference_update({'ENABLED', 'SENSITIVE'})

            def pending(tree):
                return pair.file_pending(tree, action, SEED, base.VERSION, identity)

            def complete(tree):
                pair.preview(tree, SEED, base.VERSION)
                pair.value(tree, final, stage)
                self.assertEqual(pair.generated(tree)[0], identity)

            def wait(predicate, reason):
                self.assertFalse(predicate(first))
                self.assertTrue(predicate(done))
                return done

            window = Mock()
            window.wait.side_effect = wait
            first = busy
            self.assertIs(pair.wait_groups(window, complete, stage, pending=pending), done)
            window.wait.assert_called_once()
            for fault in ('word', 'choice', 'photo', 'selection', 'one-lock', 'unlock', 'digest', 'size', 'format',
                          'wrong-action', 'mixed', 'duplicate', 'missing', 'locked-completion'):
                first = deepcopy(busy)
                if fault in ('word', 'choice', 'photo', 'digest', 'size'):
                    index = {'word': 15, 'choice': 4, 'photo': 3, 'digest': 20, 'size': 18}[fault]
                    text = {'digest': 'a' * 64, 'size': '2,346 bytes · Editable Word document.'}.get(fault, 'Different')
                    first[index]['name'] = first[index]['text'] = text
                elif fault == 'format':
                    first[18] = node((18,), '2345 bytes · Editable Word document.')
                elif fault == 'selection':
                    first[21]['selected'] = {'Wider right'}
                elif fault in ('one-lock', 'unlock'):
                    first[0]['states'].update(cv.AVAILABLE)
                    if fault == 'unlock':
                        first[1]['states'].update(cv.AVAILABLE)
                elif fault == 'wrong-action':
                    first[-1] = node((23,), pair.PENDING[pair.SAVE if action == pair.REVIEW else pair.REVIEW], 'status bar')
                elif fault in ('mixed', 'duplicate'):
                    first.append(node((24,), final if fault == 'mixed' else notice, 'status bar'))
                elif fault == 'missing':
                    first.pop()
                else:
                    first[-1] = done[-1]
                with self.subTest(action=action, fault=fault), self.assertRaises(CheckFailure) as failure:
                    pair.wait_groups(window, complete, stage, pending=pending)
                self.assertIn(str(failure.exception), FAILURES)

            def expired(predicate, reason):
                self.assertFalse(predicate(busy))
                raise CheckFailure(reason)

            window.wait.side_effect = expired
            with self.assertRaisesRegex(CheckFailure, '^' + stage + '$'):
                pair.wait_groups(window, complete, stage, pending=pending)
            window.key.assert_not_called()
            window.scan.assert_not_called()

    def test_size_spelling_survives_review_save_and_both_history_labels(self):
        for token, other in (('2345', '2,345'), ('2,345', '2345')):
            preview = estimate()
            preview[18] = node((18,), token + ' bytes · Editable Word document.')
            identity, _ = pair.generated(preview)
            self.assertEqual(identity, (2345, SAVED.graphical_digest, token))
            tree = saved_rows(token)
            version, groups = pair.saved_file(tree, SEED, base.VERSION, identity[2])
            self.assertEqual(version, SAVED.graphical_version)
            self.assertEqual(groups['name'], [tree[1]])
            with self.assertRaisesRegex(CheckFailure, '^pair-cv-save-file$'):
                pair.saved_file(tree, SEED, base.VERSION, other)
            cold = rows()
            for index in (3, 7):
                cold[index] = node((1, index), cold[index]['name'].replace('2,345', token))
            pair.receipt(cold, SEED, SAVED, token)
            for index in (3, 7):
                bad = deepcopy(cold)
                bad[index] = node((1, index), cold[index]['name'].replace(token, other))
                with self.assertRaises(CheckFailure):
                    pair.receipt(bad, SEED, SAVED, token)
            with self.assertRaises(CheckFailure):
                pair.receipt(cold, SEED, SAVED, other)
            with self.assertRaises(CheckFailure):
                pair.receipt(cold, SEED, SimpleNamespace(graphical_bytes=2346), token)

    def test_save_status_name_and_distinct_version_are_mandatory(self):
        for index, suffix in enumerate(('status', 'file', 'version')):
            reason = 'pair-cv-save-' + suffix
            self.assertIn(reason, FAILURES)
            tree = saved_rows('2345')
            tree.pop(index)
            with self.assertRaisesRegex(CheckFailure, '^' + reason + '$'):
                pair.saved_file(tree, SEED, base.VERSION, '2345')
        for wrong in ('2346', '02,345', '23,45', '2 345'):
            with self.assertRaisesRegex(CheckFailure, '^pair-cv-save-file$'):
                pair.saved_file(saved_rows(wrong), SEED, base.VERSION, '2345')
        for wrong in (base.VERSION, base.LETTER_VERSION, 'unknown'):
            tree = saved_rows('2345')
            tree[2] = node((2,), 'Saved file version ' + wrong)
            with self.assertRaisesRegex(CheckFailure, '^pair-cv-save-version$'):
                pair.saved_file(tree, SEED, base.VERSION, '2345')

    def test_unbounded_filename_owner_requires_one_painted_chain(self):
        tree = saved_rows('2345')
        tree[1]['rect'] = None
        child = node((1, 0), tree[1]['name'], 'static')
        tree.insert(2, child)
        self.assertIs(pair.saved_file(tree, SEED, base.VERSION, '2345')[1]['name'][0], child)
        for fault in ('unpainted', 'conflicting', 'sibling', 'editable', 'hidden', 'second-size'):
            bad = deepcopy(tree)
            if fault == 'unpainted':
                bad[2]['rect'] = None
            elif fault == 'conflicting':
                bad[2]['text'] = 'another file'
            elif fault == 'sibling':
                bad.insert(3, node((1, 1), child['name'], 'static'))
            elif fault == 'editable':
                bad[2]['states'].add('EDITABLE')
            elif fault == 'hidden':
                bad[2]['states'].discard('VISIBLE')
            else:
                bad.append(node((3,), 'CV variant.docx · 2,345 bytes'))
            with self.subTest(fault=fault), self.assertRaisesRegex(CheckFailure, '^pair-cv-save-file$'):
                pair.saved_file(bad, SEED, base.VERSION, '2345')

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
            groups = pair.comparison(tree, SEED, SAVED, OPENER, layout, '2,345')
            self.assertEqual(len({groups[f'word-{i}'][0]['address'] for i in range(5)}), 5)
            for owner in (13, 17):
                changed = deepcopy(tree)
                next(row for row in changed if row['address'] == (1, owner))['states'].add('EDITABLE')
                with self.assertRaises(CheckFailure):
                    pair.comparison(changed, SEED, SAVED, OPENER, layout, '2,345')
            for address in ((1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 13, 0, 1),
                            (1, 13, 1, 1), (1, 14), (1, 15), (1, 16), (1, 17), (1, 17, 2, 1), (1, 17, 4, 1)):
                changed = deepcopy(tree)
                entry = next(row for row in changed if row['address'] == address)
                entry['name'] = entry['text'] = 'another saved value'
                with self.subTest(layout=layout, address=address), self.assertRaises(CheckFailure):
                    pair.comparison(changed, SEED, SAVED, OPENER, layout, '2,345')
            for bad in (tree[:-1], tree + [tree[-1]], tree + [node((1, 17, 4, 2), base.REVISED)],
                        tree + [node((1, 18), 'photo', 'image')]):
                with self.assertRaises(CheckFailure):
                    pair.comparison(bad, SEED, SAVED, OPENER, layout, '2,345')

    def test_one_real_paragraph_per_number_with_or_without_a_separate_marker(self):
        for layout in ('Plain', 'Graphical'):
            tree = rows(layout)
            item, marker, paragraph = tree[-3:]
            item['text'] = '\ufffc'
            paragraph['name'] = ''
            paragraph['text'] = '\ufffc'
            leaf = node((*paragraph['address'], 0), base.REVISED, 'static')
            tree.append(leaf)
            for marked in (True, False):
                if not marked:
                    tree.remove(marker)
                    item['name'] = base.REVISED
                groups = pair.comparison(tree, SEED, SAVED, OPENER, layout, '2,345')
                self.assertIs(groups['word-4'][0], leaf)
                self.assertEqual(len({groups[f'word-{i}'][0]['address'] for i in (1, 2, 3)}), 3)

    def test_native_number_and_direct_paragraph_are_independent_at_every_position(self):
        for layout in ('Plain', 'Graphical'):
            tree = rows(layout)
            paragraphs = []
            for index in range(5):
                item, marker, paragraph = tree[-15 + 3 * index:][:3]
                item.update(name=paragraph['text'], text='\ufffc' + paragraph['text'])
                marker.update(role='text', name='')
                paragraph['name'] = ''
                paragraphs.append(paragraph)
            groups = pair.comparison(tree, SEED, SAVED, OPENER, layout, '2,345')
            for index, paragraph in enumerate(paragraphs):
                self.assertIs(groups[f'word-{index}'][0], paragraph)
            self.assertEqual([row['text'] for row in paragraphs[1:4]], [base.ORIGINAL] * 3)
            self.assertEqual(len({row['address'] for row in paragraphs}), 5)

    def test_native_number_cannot_replace_or_reassign_repeated_words(self):
        tree = rows('Plain')
        # Position three is surrounded by identical text at positions two and four.
        item, marker, paragraph = tree[-9:-6]
        item.update(name=base.ORIGINAL, text='\ufffc' + base.ORIGINAL)
        marker.update(role='text', name='')
        paragraph['name'] = ''
        self.assertIs(pair.comparison(tree, SEED, SAVED, OPENER, 'Plain', '2,345')['word-2'][0], paragraph)
        for part, changes in (
                (0, dict(name='')), (0, dict(name=base.REVISED)),
                (0, dict(text='\ufffc\ufffc' + base.ORIGINAL)), (0, dict(text='\ufffc ' + base.ORIGINAL)),
                (0, dict(text='\ufffc' + base.REVISED)), (0, dict(states={'VISIBLE', 'FOCUSED'})),
                (1, dict(text='2.')), (1, dict(text='03.')), (1, dict(name='3.')),
                (1, dict(role='static')), (1, dict(role='list marker')), (1, dict(states={'VISIBLE', 'EDITABLE'})),
                (1, dict(address=(1, 17, 1, 2))), (1, dict(address=(1, 17, 2, 0, 0))),
                (2, dict(name=base.ORIGINAL)), (2, dict(text='')), (2, dict(text=base.REVISED)),
                (2, dict(role='text')), (2, dict(states=set())), (2, dict(states={'VISIBLE', 'FOCUSABLE'})),
                (2, dict(address=(1, 17, 2, 2))), (2, dict(address=(1, 17, 2, 0, 1)))):
            bad = deepcopy(tree)
            bad[-9 + part].update(changes)
            with self.subTest(part=part, changes=changes), self.assertRaises(CheckFailure):
                pair.comparison(bad, SEED, SAVED, OPENER, 'Plain', '2,345')
        wrapped = deepcopy(tree)
        for row in wrapped[-9:-6]:
            row['address'] = (*item['address'], 0, *row['address'][3:])
        wrapped.insert(-9, node(item['address'], '', 'section'))
        with self.assertRaises(CheckFailure):
            pair.comparison(wrapped, SEED, SAVED, OPENER, 'Plain', '2,345')
        for children in ([paragraph], [marker], [paragraph, marker], [marker, marker, paragraph],
                         [marker, paragraph, paragraph],
                         [marker, paragraph, node((*paragraph['address'], 0), base.ORIGINAL, 'text')],
                         [marker, paragraph, node((*item['address'], 2), '', 'static')]):
            with self.assertRaises(CheckFailure):
                pair.comparison(tree[:-8] + children + tree[-6:], SEED, SAVED, OPENER, 'Plain', '2,345')

    def test_refuse_substituted_or_ambiguous_numbered_paragraphs(self):
        for fault in ('item alone', 'prefixed', 'item name', 'item text', 'orphan', 'double placeholder',
                      'placeholder name', 'displaced', 'wrong role', 'two paragraphs', 'nested paragraph',
                      'two leaves', 'empty sibling', 'late marker', 'combined marker', 'wrong position',
                      'hidden', 'focusable', 'leaf conflict', 'wrong words'):
            tree = rows('Plain')
            item, marker, paragraph = tree[-3:]
            item['text'] = '\ufffc'
            leaf = node((*paragraph['address'], 0), base.REVISED, 'text')
            if fault == 'item alone':
                item['text'] = base.REVISED
                tree.pop()
            elif fault == 'prefixed':
                paragraph['name'] = paragraph['text'] = '5. ' + base.REVISED
            elif fault == 'item name':
                item['name'] = base.ORIGINAL
            elif fault == 'item text':
                item['text'] = base.ORIGINAL
            elif fault == 'orphan':
                paragraph['text'] = '\ufffc'
            elif fault == 'double placeholder':
                item['text'] *= 2
            elif fault == 'placeholder name':
                item['name'] = '\ufffc'
            elif fault == 'displaced':
                paragraph['address'] = (1, 17, 3, 2)
            elif fault == 'wrong role':
                paragraph['role'] = 'text'
            elif fault == 'two paragraphs':
                tree.append(node((*item['address'], 2), base.REVISED))
            elif fault == 'nested paragraph':
                tree.append(node(leaf['address'], base.REVISED))
            elif fault == 'two leaves':
                tree.extend([leaf, node((*paragraph['address'], 1), base.REVISED, 'static')])
            elif fault == 'empty sibling':
                tree.append(node((*item['address'], 2), '', 'text'))
            elif fault == 'late marker':
                tree[-1], tree[-2] = marker, paragraph
            elif fault == 'combined marker':
                item['text'] = '5. \ufffc'
            elif fault == 'wrong position':
                marker['address'] = (*item['address'], 2)
            elif fault == 'hidden':
                paragraph['states'].discard('VISIBLE')
            elif fault == 'focusable':
                paragraph['states'].add('FOCUSABLE')
            elif fault == 'leaf conflict':
                leaf['text'] = base.ORIGINAL
                tree.append(leaf)
            else:
                paragraph['name'] = paragraph['text'] = base.ORIGINAL
            with self.subTest(fault=fault), self.assertRaises(CheckFailure):
                pair.comparison(tree, SEED, SAVED, OPENER, 'Plain', '2,345')

    def test_numbered_paragraph_reports_only_the_first_closed_conflict(self):
        item, marker, paragraph = rows('Plain')[-3:]
        child = node((*paragraph['address'], 0), base.REVISED, 'text')
        sibling = node((*item['address'], 2), '', 'static')
        ordinal = dict(item, text='5. \ufffc')
        for owner, content, part in (
                (item, [], 'missing'),
                (item, [dict(paragraph, role='text')], 'first-role'),
                (item, [dict(paragraph, address=child['address'])], 'ancestry'),
                (item, [paragraph, sibling], 'extra'),
                (item, [paragraph, dict(child, role='paragraph')], 'child-role'),
                (dict(item, name=base.ORIGINAL), [paragraph], 'parent-name'),
                (dict(item, text='4. \ufffc'), [paragraph], 'item-text'),
                (dict(item, text='\ufffc\ufffc'), [paragraph], 'item-pair'),
                (dict(item, text='\ufffc\ufffc'), [marker, paragraph], 'item-marked-pair'),
                (dict(item, text='\ufffc\ufffc'), [dict(marker, text='4.'), paragraph], 'marker'),
                (dict(item, text='\ufffc \ufffc'), [paragraph], 'item-text'),
                (dict(item, text='5.'), [paragraph], 'item-number'),
                (dict(item, text='5.' + base.REVISED), [paragraph], 'item-number-words'),
                (dict(item, text='5. ' + base.REVISED), [marker, paragraph], 'item-number-words'),
                (dict(item, text='5. ' + base.ORIGINAL), [paragraph], 'item-text'),
                (item, [dict(paragraph, text='\ufffc\ufffc'), child], 'nested-pair'),
                (item, [dict(paragraph, text='5. ' + base.REVISED), child], 'nested-text'),
                (item, [dict(paragraph, text='5.\ufffc'), child], 'text-ordinal'),
                (item, [paragraph, dict(child, text='\ufffc\ufffc'),
                        node((*child['address'], 0), base.REVISED, 'static')], 'nested-pair'),
                (item, [dict(paragraph, text='\ufffc\ufffc')], 'terminal'),
                (dict(item, name='5.\ufffc'), [paragraph], 'name-ordinal'),
                (ordinal, [paragraph], 'text-ordinal'),
                (item, [paragraph, dict(child, text=base.ORIGINAL)], 'terminal'),
                (ordinal, [marker], 'marker'),
                (ordinal, [dict(marker, states={'FOCUSED'})], 'owner')):
            reason = 'pair-cv-words-word-' + part
            self.assertIn(reason, FAILURES)
            self.assertIn('pair-cv-words-wait-word-' + part, FAILURES)
            with self.subTest(part=part), self.assertRaisesRegex(CheckFailure, '^'+reason+'$'):
                pair.numbered_paragraph(owner, content, 5, base.REVISED)

    def test_both_lists_have_separate_closed_refusals(self):
        for layout in ('Plain', 'Graphical'):
            for owner, group in ((13, 'file'), (17, 'word')):
                for fault in ('owner', 'order', 'count', 'marker', 'text'):
                    tree = rows(layout)
                    by_address = {row['address']: row for row in tree}
                    item = by_address[(1, owner, 0)]
                    if fault == 'owner':
                        by_address[(1, owner)]['states'].discard('VISIBLE')
                    elif fault == 'order':
                        other = by_address[(1, owner, 1)]
                        first, second = tree.index(item), tree.index(other)
                        tree[first], tree[second] = tree[second], tree[first]
                    elif fault == 'count':
                        tree.remove(item)
                    elif fault == 'marker':
                        tree.insert(tree.index(item)+1, node((1, owner, 0, 3), '9.', 'static'))
                    else:
                        by_address[(1, owner, 0, 1)]['text'] = 'conflicting projection'
                    part = 'terminal' if group == 'word' and fault == 'text' else fault
                    reason = f'pair-cv-words-{group}-{part}'
                    self.assertIn(reason, FAILURES)
                    with self.subTest(layout=layout, reason=reason), self.assertRaisesRegex(CheckFailure, '^'+reason+'$'):
                        pair.comparison(tree, SEED, SAVED, OPENER, layout, '2,345')

    def test_comparison_wait_only_reports_the_last_unresolved_predicate_at_expiry(self):
        ready = rows('Plain')
        missing = [row for row in ready if row['address'] != (1, 13)]
        label = deepcopy(ready)
        next(row for row in label if row['address'] == (1, 17))['name'] = 'another file'
        switched = deepcopy(ready)
        next(row for row in switched if row['address'] == OPENER)['address'] = (1, 25)
        ordinal = deepcopy(ready)
        ordinal[-3]['text'] = '5. \ufffc'
        marked = deepcopy(ready)
        marked[-3]['text'] = '\ufffc\ufffc'
        partial = deepcopy(ready)
        partial[-1]['states'].discard('SHOWING')

        def details(tree):
            return pair.comparison(tree, SEED, SAVED, OPENER, 'Plain', '2,345')

        for initial, sweep, expected in (
                ([], [], 'pair-cv-words-wait-empty'),
                ([missing], [], 'pair-cv-words-wait-lists'),
                ([missing, label], [], 'pair-cv-words-wait-label'),
                ([label, ordinal], [], 'pair-cv-words-wait-word-text-ordinal'),
                ([ordinal, marked], [], 'pair-cv-words-wait-word-item-marked-pair'),
                ([ready], [marked, ordinal], 'pair-cv-words-word-item-marked-pair'),
                ([ordinal, ready], [ready], None),
                ([ready], [ordinal, label], 'pair-cv-words-word-text-ordinal'),
                ([missing, switched, ready], [], 'pair-cv-identity'),
                ([missing, ready], [ready], None),
                ([ready], [partial], 'pair-cv-words-viewport'),
                ([ready], [partial, label, ready], 'pair-cv-words-label')):
            window = Mock()

            def wait(predicate, reason):
                for tree in initial:
                    if predicate(tree):
                        return tree
                raise CheckFailure(reason)

            def scan(collect, done, reason, incomplete_reason):
                for tree in sweep:
                    collect(tree, None)
                    if done():
                        return
                raise CheckFailure(incomplete_reason())

            window.wait.side_effect = wait
            window.scan.side_effect = scan
            if expected:
                self.assertIn(expected, FAILURES)
                with self.subTest(reason=expected), self.assertRaisesRegex(CheckFailure, '^'+expected+'$'):
                    pair.read_comparison(window, details)
            else:
                pair.read_comparison(window, details)
            self.assertEqual(window.scan.call_count, int(bool(sweep)))
            window.wait.assert_called_once()

    def test_closed_requires_the_same_focused_opener(self):
        pair.closed(rows(), SEED, SAVED, OPENER, None, '2,345')
        for fault in ('changed', 'blur', 'hidden', 'open'):
            tree = rows()
            if fault == 'changed':
                tree[-1]['address'] = (1, 10)
            elif fault == 'open':
                tree.append(node((1, 10), 'Close comparison', 'push button'))
            else:
                tree[-1]['states'].discard('FOCUSED' if fault == 'blur' else 'SHOWING')
            with self.subTest(fault=fault), self.assertRaises(CheckFailure):
                pair.closed(tree, SEED, SAVED, OPENER, None, '2,345')

    def test_crossed_confirmation_stops_before_entering_history(self):
        pair.check_confirmed(SEED, SAVED)
        for key, wrong in (('graphical_version', SAVED.file_version), ('graphical_operation', SAVED.saved_operation),
                           ('graphical_digest', SAVED.content_digest), ('graphical_bytes', True)):
            saved = deepcopy(SAVED)
            setattr(saved, key, wrong)
            window, mark = Mock(), Mock()
            with self.assertRaises(CheckFailure):
                pair.reopen(window, dict(SEED, validUntil=2**40), saved, mark, '2,345')
            self.assertFalse(window.mock_calls)
            mark.assert_not_called()

    def test_changed_evidence_refuses_before_action(self):
        window = Mock()
        window.snapshot.return_value = [node((1,), pair.SAVE, 'push button', focused=True)]
        with patch.object(cv, 'focus_choice'), self.assertRaises(CheckFailure):
            pair.press(window, pair.SAVE, 'pair-cv-save', verify=pair.generated)
        window.key.assert_not_called()
