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
    rows = confirmed_rows()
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
    return rows


class PantaCvControls(unittest.TestCase):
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
        self.assertIn('paragraph-5', history.comparison_details(comparison_rows(), SEED, VERSION))
        for address, replacement in [((0, 5, 2, 0), REVISED), ((0, 5, 4, 0), ORIGINAL),
                                     ((0, 5, 2, 1), 'Profile fact 2'), ((0, 6, 1, 1, 1), FACTS[0]['id'])]:
            rows = comparison_rows()
            next(row for row in rows if row['address'] == address).update(name=replacement, text=replacement)
            with self.assertRaises(CheckFailure):
                history.comparison_details(rows, SEED, VERSION)
        with self.assertRaises(CheckFailure):
            history.comparison_details(comparison_rows() + [node((0, 5, 5), '', 'list item')], SEED, VERSION)

    def test_history_row_binds_file_review_and_publication_together(self):
        label = f'CV variant · {TITLE} · File recorded · CV variant.docx · File version {VERSION} · Source lever / fixture / {CHOSEN} · Review ID {REVIEW}'
        exact = node((0, 0), label, 'push button')
        self.assertEqual(history.history_controls([exact], SEED, CONFIRMED), [exact])
        for replacement in (label.replace(REVIEW, ROOT_REVIEW), label.replace(VERSION, LETTER_VERSION), label.replace(CHOSEN, NAMESAKE)):
            self.assertEqual(history.history_controls([node((0, 0), replacement, 'push button')], SEED, CONFIRMED), [])
        self.assertEqual(history.history_controls([exact, exact], SEED, CONFIRMED), [exact, exact])


if __name__ == '__main__':
    unittest.main()
