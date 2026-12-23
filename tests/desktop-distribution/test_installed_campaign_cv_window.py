"""The real keyboard actor refuses an unrelated control or saved paragraph."""

import sys
import unittest

if sys.platform == 'linux':
    import installed_campaign_cv_window as cv


def row(key, parent, role, name='', text='', states=(), position=0):
    return {'id': key, 'parent': parent, 'actual_parent': parent, 'role': role, 'native_role': role,
            'name': name, 'text': text, 'states': {'VISIBLE', 'SHOWING', *states},
            'position': position, 'rect': (5, 5, 50, 20), 'label_ids': ()}


@unittest.skipUnless(sys.platform == 'linux', 'The installed keyboard actor uses Linux accessibility.')
class KeyboardEvidence(unittest.TestCase):
    def test_only_the_focused_actual_control_owns_the_key(self):
        tree = [row('scroll', None, 'scroll pane', states={'FOCUSED', 'FOCUSABLE'}),
                row('document', 'scroll', 'document web', states={'FOCUSED', 'FOCUSABLE'}),
                row('bridge', 'document', 'section'),
                row('choice', 'bridge', 'push button', 'Review CV file', states={'FOCUSED', 'FOCUSABLE', 'ENABLED', 'SENSITIVE'})]
        self.assertEqual(cv.focus_leaf(tree), tree[-1])
        for extra in (row('other', 'bridge', 'push button', 'Other', states={'FOCUSED', 'FOCUSABLE'}),
                      row('other', None, 'scroll pane', states={'FOCUSED', 'FOCUSABLE'})):
            with self.assertRaises(cv.WindowFailure):
                cv.focus_leaf(tree + [extra])

    def test_visible_action_cannot_use_another_name_or_relation(self):
        label = row('label', None, 'label', 'Goal title')
        edit = row('entry', None, 'entry', 'Goal title', 'Synthetic text', {'FOCUSABLE', 'FOCUSED', 'EDITABLE', 'ENABLED', 'SENSITIVE'})
        edit['label_ids'] = ('label',)
        self.assertEqual(cv.named_input([label, edit], 'Goal title', ('entry',)), [edit])
        for changed in (dict(edit, label_ids=()), dict(edit, name='Other'), dict(edit, label_ids=('other',))):
            with self.assertRaises(cv.WindowFailure):
                cv.named_input([label, changed], 'Goal title', ('entry',))
        with self.assertRaises(cv.WindowFailure):
            cv.named_input([label, edit, dict(edit, id='duplicate')], 'Goal title', ('entry',))

    def test_saved_paragraphs_are_distinct_owned_ordered_passages(self):
        tree = [row('list', None, 'list')]
        expected = [('Synthetic role', 'Opportunity'), ('First fact', 'Profile fact 1'), ('Second fact', 'Profile fact 2')]
        for index, (words, caption) in enumerate(expected):
            item = f'item{index}'
            tree.extend([row(item, 'list', 'list item', position=index),
                         row(f'words{index}', item, 'paragraph', text=words),
                         row(f'caption{index}', item, 'static', text=caption, position=1)])
        groups = cv.paragraph_groups(tree, tree[0], expected)
        self.assertEqual([[node['id'] for node in group] for group in groups],
                         [['words0', 'caption0'], ['words1', 'caption1'], ['words2', 'caption2']])
        for modified in (tree[:-1], tree + [row('duplicate', 'item1', 'paragraph', text='First fact')],
                         [dict(node, text='Profile fact 2') if node['id'] == 'caption1' else node for node in tree],
                         [dict(node, parent='item0', actual_parent='item0') if node['id'] == 'words1' else node for node in tree]):
            with self.assertRaises(cv.WindowFailure):
                cv.paragraph_groups(modified, tree[0], expected)


if __name__ == '__main__':
    unittest.main()
