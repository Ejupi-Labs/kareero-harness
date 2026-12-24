"""Controls for the installed company draft driver's exact visible selection."""

import unittest
from unittest.mock import Mock

import installed_company_draft_window as driver
from installed_applicant_check import CheckFailure


def row(path, role, name='', text='', *, showing=True):
    return {'path': path, 'role': role, 'name': name, 'text': text, 'states': {'VISIBLE', 'ENABLED', 'SENSITIVE'}
            | ({'SHOWING'} if showing else set())}


def document(end):
    return {'filename': 'CV.pdf', 'fileVersionId': f'123e4567-e89b-42d3-a456-{end:012d}', 'contentDigest': str(end) * 64}


class CompanyDraftWindowTests(unittest.TestCase):
    def test_both_company_cues_include_the_verified_path(self):
        for domain in ("alder.example", "other-alder.example"):
            self.assertEqual(driver.identity_label(domain), domain + " · /works")
            self.assertEqual(driver.company_heading(domain), "Alder Works · " + domain + " · /works")

    def test_selects_an_exact_version_from_namesakes_and_refuses_substitutes(self):
        target, peer = document(1), document(2)
        options = [row((0, 0), 'menu item', 'Choose a CV version'),
                   row((0, 1), 'menu item', driver.document_label(peer)),
                   row((0, 2), 'menu item', driver.document_label(target))]
        self.assertEqual(driver.option_distance(options, target, 'Choose a CV version'), 2)
        with self.assertRaises(CheckFailure):
            driver.option_distance(options[:2], target, 'Choose a CV version')
        with self.assertRaises(CheckFailure):
            driver.option_distance(options + [options[-1]], target, 'Choose a CV version')

    def test_scope_holds_duplicate_or_wrong_company_buttons(self):
        base = [row((0,), 'section'),
                row((0, 0), 'heading', 'Alder Works · alder.example'),
                row((0, 1), 'push button', 'Open private note')]
        peer = [row((1,), 'section'),
                row((1, 0), 'heading', 'Alder Works · other-alder.example'),
                row((1, 1), 'push button', 'Open private note')]
        self.assertEqual(driver.scoped_control(base + peer, 'Alder Works · alder.example',
                                               'Open private note')['path'], (0, 1))
        for tree in (peer, base[:2] + peer, base + [row((0, 2), 'push button', 'Open private note')]):
            with self.assertRaises(CheckFailure):
                driver.scoped_control(tree, 'Alder Works · alder.example', 'Open private note')

    def test_history_binds_exact_id_digest_and_literal_words_within_each_revision(self):
        one, two = document(1), document(2)
        tree = [row((0,), 'section'), row((0, 0), 'heading', 'Saved drafts')]
        for offset, revision, doc, words in ((1, 2, two, driver.INTRODUCTIONS[1]), (2, 1, one, driver.INTRODUCTIONS[0])):
            branch = (0, offset)
            tree.extend([row(branch, 'list item'), row((*branch, 0), 'heading', f'Revision {revision} · 7 UTC'),
                         row((*branch, 1), 'paragraph', driver.history_label(doc)),
                         row((*branch, 2), 'paragraph', words),
                         row((*branch, 3), 'paragraph', driver.DESTINATION)])
        self.assertTrue(driver.history_matches(tree, (one, two)))
        for index, value in ((3, 'Revision 1 · 7 UTC'), (4, driver.history_label(one)), (5, driver.INTRODUCTIONS[0])):
            changed = [dict(node) for node in tree]
            changed[index]['name'] = value
            with self.assertRaises(CheckFailure):
                driver.history_matches(changed, (one, two))

    def test_refuses_a_repeated_document_before_opening_a_window_control(self):
        app = Mock()
        item = document(1)
        with self.assertRaises(CheckFailure):
            driver.write_drafts(app, [item, item], Mock())
        self.assertEqual(app.mock_calls, [])
