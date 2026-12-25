"""Controls for the installed company draft driver's exact visible selection."""

import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import installed_company_draft_window as driver
from installed_applicant_check import CheckFailure


def row(path, role, name='', text='', *, showing=True):
    return {'path': path, 'role': role, 'name': name, 'text': text, 'states': {'VISIBLE', 'ENABLED', 'SENSITIVE'}
            | ({'SHOWING'} if showing else set())}


def document(end):
    return {'filename': 'CV.pdf', 'fileVersionId': f'123e4567-e89b-42d3-a456-{end:012d}', 'contentDigest': str(end) * 64}


class CompanyDraftWindowTests(unittest.TestCase):
    def native_tree(self):
        def node(*children, owner=7):
            item = Mock()
            item.get_process_id.return_value = owner
            item.childCount = len(children)
            item.getChildAtIndex.side_effect = children.__getitem__
            return item

        leaf = node()
        root = node(leaf)
        display = node(root)
        desktop = SimpleNamespace(
            pyatspi=SimpleNamespace(Registry=SimpleNamespace(getDesktop=Mock(return_value=display))),
            belongs=lambda observed, expected: observed == expected,
            describe=Mock(side_effect=lambda item, *, strict=False: row((), 'section')),
            ACCESS_ERRORS=(RuntimeError,),
        )
        app = Mock()
        app.process.pid = 7
        app.client.return_value = (0, 0, 960, 700)
        app._word_draft_company = None
        return app, desktop, display, root, leaf, node

    def test_goal_observation_requires_a_complete_owned_tree(self):
        cases = {
            'desktop': 'desktop', 'missing root child': 'node', 'multiple owned roots': 'roots',
            'no owned root': 'roots', 'missing descendant': 'node', 'foreign descendant': 'owner',
            'over node budget': 'nodes', 'over depth budget': 'depth', 'negative inventory': 'inventory',
            'changed root count': 'inventory', 'changed child at same count': 'inventory',
            'changed desktop child at same count': 'inventory',
            'repeated child': 'inventory', 'read error in child': 'read',
        }
        for fault in ('none', *cases):
            with self.subTest(fault=fault):
                app, desktop, display, root, leaf, node = self.native_tree()
                if fault == 'desktop':
                    desktop.pyatspi.Registry.getDesktop.return_value = None
                elif fault == 'missing root child':
                    display.getChildAtIndex.side_effect = [None]
                elif fault == 'multiple owned roots':
                    display.childCount = 2
                    display.getChildAtIndex.side_effect = [root, node()]
                elif fault == 'no owned root':
                    root.get_process_id.return_value = 8
                elif fault == 'missing descendant':
                    root.getChildAtIndex.side_effect = [None]
                elif fault == 'foreign descendant':
                    leaf.get_process_id.return_value = 8
                elif fault == 'over node budget':
                    root.childCount = 1600
                elif fault == 'over depth budget':
                    branch = leaf
                    for _ in range(48):
                        branch = node(branch)
                    root.getChildAtIndex.side_effect = [branch]
                elif fault == 'negative inventory':
                    root.childCount = -1
                elif fault == 'changed root count':
                    def change_count():
                        root.childCount = 0
                    leaf.clear_cache.side_effect = change_count
                elif fault == 'changed child at same count':
                    root.getChildAtIndex.side_effect = [leaf, node()]
                elif fault == 'changed desktop child at same count':
                    display.getChildAtIndex.side_effect = [root, node()]
                elif fault == 'repeated child':
                    root.childCount = 2
                    root.getChildAtIndex.side_effect = [leaf, leaf]
                elif fault == 'read error in child':
                    leaf.get_process_id.side_effect = RuntimeError('private native diagnostic')
                with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
                    if fault == 'none':
                        tree = driver.snapshot(app, visit='writer', surface='today')
                        self.assertEqual([item['identity'] for item in tree], [root, leaf])
                    else:
                        reason = f'^company-draft-tree-writer-today-{cases[fault]}$'
                        with self.assertRaisesRegex(CheckFailure, reason):
                            driver.open_goal(app, visit='writer')
                        desktop.pyatspi.Registry.getDesktop.assert_called_once_with(0)
                app.key.assert_not_called()

    def test_reader_goal_failure_is_bound_to_the_surface_being_observed(self):
        app, desktop, display, _, _, _ = self.native_tree()
        display.getChildAtIndex.side_effect = [None]
        with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
            with self.assertRaisesRegex(CheckFailure, '^company-draft-tree-reader-today-node$'):
                driver.read_drafts(app, [document(1), document(2)], Mock())
        app.key.assert_not_called()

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
