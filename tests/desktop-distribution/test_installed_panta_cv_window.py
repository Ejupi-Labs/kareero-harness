"""Pure control checks for the retained Panta earlier CV file journey."""

import copy
import importlib.util
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from test_installed_sourced_cv_window import CheckFailure, FACTS, ORIGINAL, REVISED, cv, node


def load(name):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


with patch.dict(sys.modules, {'installed_sourced_cv_window': cv}):
    history = load('installed_panta_cv_history')
    with patch.dict(sys.modules, {'installed_panta_cv_history': history}):
        driver = load('installed_panta_cv_window')


GOAL = 'Synthetic warehouse goal'
TITLE = 'Synthetic warehouse role'
CHOSEN = '280cdf28-5512-45da-94fa-bada56fdd88f'
NAMESAKE = '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa'
VERSION = '00000000-0000-4000-8000-000000000010'
REVIEW = '00000000-0000-4000-8000-000000000011'
ROOT_REVIEW = '00000000-0000-4000-8000-000000000012'
DRAFT = '00000000-0000-4000-8000-000000000013'
PARENT = '00000000-0000-4000-8000-000000000014'
LETTER_VERSION = '00000000-0000-4000-8000-000000000015'
DIGEST = 'a' * 64
ROOT_DIGEST = 'b' * 64
SAVED_DIGEST = 'c' * 64
SIZE = 1842


def publication(posting):
    return {'observation': {'title': TITLE, 'organization': None, 'location': None,
                            'identity': {'authority': 'lever', 'tenant': 'fixture', 'postingId': posting}}}


SEED = {'goalTitle': GOAL, 'chosen': publication(CHOSEN), 'namesake': publication(NAMESAKE), 'facts': FACTS,
        'binding': {'draftId': DRAFT}, 'root': {'operationId': ROOT_REVIEW, 'reviewDigest': ROOT_DIGEST},
        'letter': {'file': {'fileVersionId': LETTER_VERSION}}}
CONFIRMED = SimpleNamespace(saved_operation=REVIEW, file_version=VERSION, byte_length=SIZE, content_digest=DIGEST)


def pair_rows(root, heading, pairs):
    rows = [node(root + (0,), heading, 'heading')]
    for index, (term, value) in enumerate(pairs, 1):
        rows.extend([node(root + (1, index, 0), term, 'description term'),
                     node(root + (1, index, 1), value, 'description value')])
    return rows


def file_rows(version=VERSION, byte_length=SIZE):
    return [node((0, 0), 'CV file', 'heading'), node((0, 1, 0), 'CV variant.docx'),
            node((0, 1, 1), 'Saved file version ' + version),
            node((0, 1, 2), f'Revision 3 · {byte_length} bytes'),
            node((0, 2), history.action_label('Inspect exported CV', version), 'push button')]


def confirmed_rows():
    return [node((0, 0), history.action_label('Back', VERSION), 'push button'),
            node((0, 1), f'File confirmed · CV variant.docx · Version {VERSION}. This check verifies the file only.'),
            node((0, 2), history.action_label('Compare saved text', VERSION), 'push button'),
            *pair_rows((0, 3), 'Confirmed file details', [
                ('Size', f'{SIZE} bytes'), ('SHA-256', DIGEST), ('Save-time lineage', 'Saved from a reviewed CV draft'),
                ('Draft', DRAFT), ('Saved revision and export claim', REVIEW), ('Parent revision', PARENT),
                ('Original review', ROOT_REVIEW), ('Original review digest', ROOT_DIGEST),
                ('Exported review digest', SAVED_DIGEST)])]


def comparison_rows():
    confirmed = confirmed_rows()
    rows = confirmed[:3]
    rows[2] = node((0, 2), history.action_label('Back to file check', VERSION), 'push button')
    rows += [node((0, 4), 'Text matches · 5 paragraphs. Page layout and CV approval require separate checks.'),
             node((0, 5), '', 'list')]
    for index, (words, source) in enumerate([(TITLE, 'Opportunity'), (ORIGINAL, 'Profile fact 1'),
             (ORIGINAL, 'Profile fact 1'), (ORIGINAL, 'Profile fact 2'), (REVISED, 'Profile fact 2')]):
        root = (0, 5, index)
        rows.extend([node(root, '', 'list item'), node(root + (0,), words), node(root + (1,), source, 'text')])
    rows.extend(pair_rows((0, 6), 'Text sources', [
        ('Profile fact 1', FACTS[1]['id']), ('Fact revision', FACTS[1]['revision']),
        ('Profile fact 2', FACTS[0]['id']), ('Fact revision', FACTS[0]['revision'])]))
    rows.extend(dict(row, address=(0, 7, *row['address'][2:])) for row in confirmed[3:])
    return rows


class PantaCvControls(unittest.TestCase):
    def failure(self, category):
        return self.assertRaisesRegex(CheckFailure, '^panta-cv-compare-' + category + '$')

    def test_exact_agent_candidate_excludes_namesake_and_checks_both_rows(self):
        title = lambda chosen: TITLE + ' · Publication lever / fixture / ' + chosen
        other = node((0, 0), title(NAMESAKE), 'push button', focused=True)
        target = node((0, 1), title(CHOSEN), 'push button')
        self.assertEqual(driver.agent_candidate([other, target], SEED), target)
        for rows in ([other], [target], [other, target, target], [other, node((0, 1), TITLE, 'push button')]):
            with self.assertRaises(CheckFailure):
                driver.agent_candidate(rows, SEED)
        window = Mock()
        window.snapshot.return_value = [other, target, target]
        with self.assertRaises(CheckFailure):
            driver.focus_agent_candidate(window, SEED)
        window.key.assert_not_called()

    def test_review_requires_combined_save_name_and_readonly_unsaved_state(self):
        rows = [node((0, 0), 'CV file', 'heading'), node((0, 1), 'Reviewed revision 3. File not yet saved.'),
                node((0, 2), 'Save this document Reviewed revision 3. File not yet saved.', 'push button', focused=True)]
        self.assertEqual(history.reviewed_file(rows), rows[-1])
        for altered in ([rows[0], rows[-1]], rows + [rows[-1]],
                        [rows[0], rows[1], node((0, 2), 'Save this document', 'push button')],
                        rows + [node((0, 3), f'Saved file version {VERSION}')]):
            with self.assertRaises(CheckFailure):
                history.reviewed_file(altered)

    def test_saved_file_requires_exact_unique_version_revision_and_integer_byte_count(self):
        self.assertEqual(history.live_file(file_rows(), SEED)[0], (VERSION, SIZE))
        for rows in (file_rows(), file_rows(LETTER_VERSION), file_rows(byte_length='01'), file_rows(byte_length=0)):
            changed = copy.deepcopy(rows)
            if rows == file_rows():
                changed[3] = node((0, 1, 2), f'Revision 4 · {SIZE} bytes')
            with self.assertRaises(CheckFailure):
                history.live_file(changed, SEED)
        with self.assertRaises(CheckFailure):
            history.live_file(file_rows() + [node((0, 4), 'Saved file version ' + VERSION)], SEED)

    def test_confirmed_lineage_uses_the_original_draft_and_saved_review(self):
        self.assertIn('Saved revision and export claim', history.inspected_file(confirmed_rows(), SEED, VERSION, SIZE, CONFIRMED))
        for term, replacement in [('Size', '1 bytes'), ('SHA-256', 'd' * 64), ('Draft', PARENT),
                                  ('Saved revision and export claim', ROOT_REVIEW), ('Original review', REVIEW)]:
            rows = confirmed_rows()
            label = next(row for row in rows if row['name'] == term)
            value = next(row for row in rows if row['address'] == label['address'][:-1] + (1,))
            value.update(name=replacement, text=replacement)
            with self.assertRaises(CheckFailure):
                history.inspected_file(rows, SEED, VERSION, SIZE, CONFIRMED)

    def test_saved_text_requires_order_and_distinct_source_identity(self):
        _, groups = history.comparison_details(comparison_rows(), SEED, VERSION)
        self.assertIn('paragraph-5', groups)
        for address, replacement in [((0, 5, 2, 0), REVISED), ((0, 5, 4, 0), ORIGINAL),
                                     ((0, 5, 2, 1), 'Profile fact 2'), ((0, 6, 1, 1, 1), FACTS[0]['id'])]:
            rows = comparison_rows()
            next(row for row in rows if row['address'] == address).update(name=replacement, text=replacement)
            with self.assertRaises(CheckFailure):
                history.comparison_details(rows, SEED, VERSION)
        with self.assertRaises(CheckFailure):
            history.comparison_details(comparison_rows() + [node((0, 5, 5), '', 'list item')], SEED, VERSION)

    def test_native_caption_as_paragraph_and_text_child_keep_five_distinct_passages(self):
        rows = comparison_rows()
        for index in range(5):
            words = next(row for row in rows if row['address'] == (0, 5, index, 0))
            attribution = next(row for row in rows if row['address'] == (0, 5, index, 1))
            attribution['role'] = 'paragraph'
            words['name'] = ''
            if index % 2:
                # An exact child may be the only textual projection.
                text = words.pop('text')
                words['text'] = ''
            else:
                text = words['text']
            rows.insert(rows.index(words) + 1, node(words['address'] + (0,), text, 'static'))
            rows.insert(rows.index(attribution) + 1, node(attribution['address'] + (0,), attribution['text'], 'text'))
        _, groups = history.comparison_details(rows, SEED, VERSION)
        self.assertEqual(len([key for key in groups if key.startswith('paragraph-')]), 5)
        self.assertEqual([groups['paragraph-' + str(index)][0]['text'] for index in (2, 3, 4)], [ORIGINAL] * 3)
        self.assertEqual([groups['paragraph-' + str(index)][1]['text'] for index in (2, 3, 4, 5)],
                         ['Profile fact 1', 'Profile fact 1', 'Profile fact 2', 'Profile fact 2'])

    def test_each_occurrence_refuses_duplicate_conflicting_mixed_and_editable_projections(self):
        for change, category in (('duplicate-words', 'paragraph'), ('duplicate-caption', 'attribution'),
                                 ('actual-repeat', 'paragraph'), ('mixed-word-node', 'paragraph'),
                                 ('same-ancestor', 'attribution'), ('extra-text', 'paragraph'),
                                 ('missing-words', 'paragraph'), ('missing-caption', 'attribution'),
                                 ('swapped', 'attribution'), ('editable', 'paragraph')):
            rows = comparison_rows()
            words = next(row for row in rows if row['address'] == (0, 5, 1, 0))
            caption = next(row for row in rows if row['address'] == (0, 5, 1, 1))
            if change == 'duplicate-words':
                rows.insert(rows.index(caption), node((0, 5, 1, 0, 1), ORIGINAL, 'static'))
                rows.insert(rows.index(words) + 1, node((0, 5, 1, 0, 0), ORIGINAL, 'static'))
                # Equal descendants in different branches are two occurrences.
            elif change == 'duplicate-caption':
                rows.insert(rows.index(caption) + 1, node((0, 5, 1, 2), caption['text']))
            elif change == 'actual-repeat':
                words.update(name=ORIGINAL + ' ' + ORIGINAL, text=ORIGINAL + ' ' + ORIGINAL)
            elif change == 'mixed-word-node':
                words['text'] += ' ' + caption['text']
            elif change == 'same-ancestor':
                caption['address'] = words['address'] + (0,)
            elif change == 'extra-text':
                rows.insert(rows.index(caption), node((0, 5, 1, 0, 0), 'Unexpected words', 'static'))
            elif change == 'missing-words':
                rows.remove(words)
            elif change == 'missing-caption':
                rows.remove(caption)
            elif change == 'swapped':
                words['address'], caption['address'] = caption['address'], words['address']
                first, second = rows.index(words), rows.index(caption)
                rows[first], rows[second] = caption, words
            else:
                words['states'].add('EDITABLE')
            with self.subTest(change=change), self.failure(category):
                history.comparison_details(rows, SEED, VERSION)

    def test_comparison_list_must_be_unique_between_result_and_source_details(self):
        unrelated = [node((0, 8), '', 'list'), node((0, 8, 0), '', 'list item'),
                     node((0, 8, 0, 0), TITLE), node((0, 8, 0, 1), 'Opportunity')]
        history.comparison_details(comparison_rows() + unrelated, SEED, VERSION)
        for change in ('unrelated-list', 'missing-item', 'nested-item', 'duplicate-path', 'out-of-order'):
            rows = comparison_rows()
            root = next(row for row in rows if row['address'] == (0, 5))
            entries = [row for row in rows if row['role'] == 'list item']
            if change == 'unrelated-list':
                rows.insert(rows.index(root), node((0, 4, 1), '', 'list'))
            elif change == 'missing-item':
                rows = [row for row in rows if row['address'][:3] != entries[2]['address']]
            elif change == 'nested-item':
                rows.insert(rows.index(entries[0]) + 1, node(entries[0]['address'] + (3,), '', 'list item'))
            elif change == 'duplicate-path':
                rows.insert(rows.index(entries[0]), dict(entries[0]))
            else:
                heading = next(row for row in rows if row['name'] == 'Text sources')
                rows.remove(heading)
                rows.insert(rows.index(root), heading)
            with self.subTest(change=change), self.failure('list'):
                history.comparison_details(rows, SEED, VERSION)

    def test_comparison_source_details_and_match_status_cannot_be_substituted(self):
        for name, replacement, category in ((history.MATCHES, 'Saved text differs', 'status'),
                                            (FACTS[1]['id'], FACTS[0]['id'], 'sources'),
                                            (FACTS[0]['revision'], FACTS[1]['revision'], 'sources')):
            rows = comparison_rows()
            row = next(item for item in rows if item['name'] == name)
            row.update(name=replacement, text=replacement)
            with self.subTest(name=name), self.failure(category):
                history.comparison_details(rows, SEED, VERSION)
        rows = comparison_rows()
        heading = next(row for row in rows if row['name'] == 'Confirmed file details')
        rows.insert(rows.index(heading), node((0, 6, 2), 'Profile fact 3', 'description term'))
        with self.failure('sources'):
            history.comparison_details(rows, SEED, VERSION)
        rows = comparison_rows()
        status = next(row for row in rows if row['name'] == history.MATCHES)
        status['text'] = 'Comparison unavailable'
        with self.failure('status'):
            history.comparison_details(rows, SEED, VERSION)

    def test_exact_native_list_marker_belongs_to_its_own_item(self):
        for marker_role in ('text', 'static', 'list marker'):
            rows = comparison_rows()
            words = next(row for row in rows if row['address'] == (0, 5, 1, 0))
            caption = next(row for row in rows if row['address'] == (0, 5, 1, 1))
            words['address'] = (0, 5, 1, 1)
            caption['address'] = (0, 5, 1, 2)
            marker = node((0, 5, 1, 0), '2.', marker_role)
            rows.insert(rows.index(words), marker)
            history.comparison_details(rows, SEED, VERSION)
            marker.update(name='1.', text='1.')
            with self.failure('paragraph'):
                history.comparison_details(rows, SEED, VERSION)
            marker.update(name='2.', text='2.', address=(0, 5, 1, 3))
            rows.remove(marker)
            rows.insert(rows.index(caption) + 1, marker)
            with self.failure('paragraph'):
                history.comparison_details(rows, SEED, VERSION)

    def test_comparison_preserves_confirmed_file_lineage(self):
        baseline = history.inspected_file(confirmed_rows(), SEED, VERSION, SIZE, CONFIRMED)
        binding = (SIZE, CONFIRMED, history.visible_file_binding(baseline))
        history.comparison_details(comparison_rows(), SEED, VERSION, binding)
        rows = comparison_rows()
        next(row for row in rows if row['name'] == PARENT).update(name=LETTER_VERSION, text=LETTER_VERSION)
        with self.failure('status'):
            history.comparison_details(rows, SEED, VERSION, binding)

    def test_comparison_sweep_cannot_combine_different_owned_lists_or_incomplete_views(self):
        starting = comparison_rows()
        clipped = copy.deepcopy(starting)
        next(row for row in clipped if row['address'] == (0, 5, 4, 1))['states'].discard('SHOWING')
        changed = copy.deepcopy(starting)
        for row in changed:
            if row['address'][:2] == (0, 5):
                row['address'] = (0, 5, 7, *row['address'][2:])
        wrapper = next(row for row in changed if row['address'] == (0, 5, 7))
        changed.insert(changed.index(wrapper), node((0, 5), '', 'section'))
        history.comparison_details(changed, SEED, VERSION)
        window = Mock()
        window.wait.side_effect = lambda match, reason: starting if match(starting) else cv.require(False, reason)

        def scan(collect, done, reason):
            collect(clipped, None)
            if not done():
                collect(changed, None)
        window.scan.side_effect = scan
        with self.failure('list'):
            history.read_comparison(window, SEED, VERSION)

        def scan_clipped(collect, done, reason):
            collect(clipped, None)
            self.assertFalse(done())
            raise CheckFailure(reason)
        window.scan.side_effect = scan_clipped
        with self.failure('visible'):
            history.read_comparison(window, SEED, VERSION)

        def scan_complete(collect, done, reason):
            collect(clipped, None)
            self.assertFalse(done())
            collect(starting, None)
            self.assertTrue(done())
        window.scan.side_effect = scan_complete
        history.read_comparison(window, SEED, VERSION)

    def test_comparison_activation_and_native_status_are_distinct_refusals(self):
        window, mark = Mock(), Mock()
        with patch.object(cv, 'activate', side_effect=[None, CheckFailure('panta-cv-compare-activation')]), \
             patch.object(cv, 'read_groups', side_effect=lambda window, details, reason: details(confirmed_rows())), \
             self.failure('activation'):
            history.inspect_and_compare(window, SEED, VERSION, SIZE, 'agent', mark)
        mark.assert_called_once_with('agent-file-inspected')
        rows = comparison_rows()
        next(row for row in rows if row['name'] == history.MATCHES).update(name='Saved text differs', text='Saved text differs')

        def wait(predicate, reason):
            self.assertFalse(predicate(rows))
            raise CheckFailure(reason)
        window.wait.side_effect = wait
        with self.failure('status'):
            history.read_comparison(window, SEED, VERSION)
        window.scan.assert_not_called()

    def test_history_row_binds_file_review_and_publication_together(self):
        name = f'Open CV review · {TITLE} · File recorded · Version ending 0010 · CV variant.docx'
        lines = [f'File version {VERSION}', f'Review ID {REVIEW}', f'CV variant · {TITLE}', 'Filename CV variant.docx',
                 f'Source lever / fixture / {CHOSEN}']

        def history_row(index, name=name, lines=lines):
            root = (0, index)
            return [node(root, '', 'list item'), node(root + (0,), name, 'push button'),
                    *(node(root + (1, position), line) for position, line in enumerate(lines))]

        exact = history_row(0)
        self.assertEqual(history.history_controls(exact, SEED, CONFIRMED), [exact[1]])
        for current in (name.replace('ending 0010', 'ending 00010'), name.replace('ending 0010', VERSION),
                        name.replace(' · CV variant.docx', ' · Review ending 0011 · CV variant.docx'),
                        name.replace('File recorded', 'File recorded · Different section order')):
            rows = history_row(0, current)
            self.assertEqual(history.history_controls(rows, SEED, CONFIRMED), [rows[1]], current)
        for other in (name.replace('ending 0010', 'ending 0015'), name.replace(TITLE, 'Another role'),
                      name.replace('Open CV review', 'Check this review'),
                      name.replace(' · CV variant.docx', ' · Review ending 0012 · CV variant.docx')):
            self.assertEqual(history.history_controls(history_row(0, other), SEED, CONFIRMED), [], other)
        for position, replaced in enumerate((lines[0].replace(VERSION, LETTER_VERSION),
                lines[1].replace(REVIEW, ROOT_REVIEW), lines[2].replace(TITLE, 'Another role'),
                lines[3].replace('CV variant', 'Another'), lines[4].replace(CHOSEN, NAMESAKE))):
            changed = [*lines[:position], replaced, *lines[position + 1:]]
            # The right Review ID beside a different row does not prove this one.
            rows = history_row(0, lines=changed) + history_row(1, 'Open cover letter review')
            self.assertEqual(history.history_controls(rows, SEED, CONFIRMED), [], replaced)
        rows = history_row(0) + history_row(1)
        self.assertEqual(history.history_controls(rows, SEED, CONFIRMED), [rows[1], rows[len(exact) + 1]])


if __name__ == '__main__':
    unittest.main()
