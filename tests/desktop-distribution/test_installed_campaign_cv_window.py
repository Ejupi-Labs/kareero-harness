"""The real keyboard actor refuses an unrelated control or saved paragraph."""

import sys
import unittest
from types import SimpleNamespace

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

    def test_select_and_checkbox_reacquire_replaced_controls_in_the_same_form(self):
        heading = 'Choose what to include'
        form = row('form', None, 'section')
        title = row('heading', 'form', 'heading', heading)

        def form_rows(suffix, role, name, *, selected=None, checked=False, focused=True, section=form):
            label = row('label-' + suffix, section['id'], 'label', name, position=1)
            states = {'FOCUSABLE', 'ENABLED', 'SENSITIVE'}
            if focused:
                states.add('FOCUSED')
            if checked:
                states.add('CHECKED')
            control = row('control-' + suffix, section['id'], role, name, states=states, position=2)
            control['label_ids'] = (label['id'],)
            if selected is not None:
                control['selection'] = {selected}
            return [section, dict(title, parent=section['id'], actual_parent=section['id']), label, control]

        class Keyboard(cv.Journey):
            def __init__(self, before, after):
                self.before, self.after, self.keys = before, after, []

            def focus(self, selector, reason, reverse=False):
                return selector(self.before)[0]

            def snapshot(self):
                return self.before, (0, 0, 100, 100)

            def key(self, key):
                self.keys.append(key)

            def wait(self, test, reason, limit=15):
                cv.require(test(self.after, (0, 0, 100, 100)), reason)

        before = form_rows('old', 'combo box', 'Document type', selected='Cover letter')
        after = form_rows('new', 'combo box', 'Document type', selected='CV variant')
        app = Keyboard(before, after)
        app.select_last('Document type', 'CV variant', heading=heading)
        self.assertEqual(app.keys, ['End'])

        name = 'I checked 12 deliveries on 8 March 2024. · Source: Warehouse shift note A'
        before = form_rows('old', 'check box', name)
        after = form_rows('new', 'check box', name, checked=True)
        app = Keyboard(before, after)
        app.check_fact(name)
        self.assertEqual(app.keys, ['space'])
        for invalid in (form_rows('new', 'check box', name, checked=False),
                        form_rows('new', 'check box', name, checked=True, focused=False),
                        form_rows('new', 'check box', name, checked=True, section=dict(form, position=1)),
                        form_rows('new', 'check box', name, checked=True) + [dict(after[-1], id='duplicate')]):
            app = Keyboard(before, invalid)
            with self.assertRaises(cv.WindowFailure):
                app.check_fact(name)
            self.assertEqual(app.keys, ['space'])

    def test_document_language_is_entered_before_reviewing_the_real_facts(self):
        class JourneyRecorder:
            def __init__(self):
                self.calls = []

            def __getattr__(self, name):
                return lambda *args, **kwargs: self.calls.append((name, args, kwargs))

        actor = JourneyRecorder()
        inputs = SimpleNamespace(facts=tuple({'contribution': words, 'source': source, 'revision': 'synthetic'}
                                            for words, source in cv.FACTS))
        cv.review_material(actor, inputs)
        language = ('text', ('Document language (language code, for example en or fr-CH)', 'en'), {})
        self.assertIn(language, actor.calls)
        self.assertLess(actor.calls.index(language), next(index for index, call in enumerate(actor.calls)
                                                           if call[0] == 'activate' and call[1][0] == 'Review draft text'))
        self.assertTrue(any(call[0] == 'wait' for call in actor.calls))

    def test_first_confirmed_profile_entries_produce_the_expected_material_order(self):
        class JourneyRecorder:
            def __init__(self):
                self.words = []

            def text(self, label, value):
                if label == 'What did you do?':
                    self.words.append(value)

            def __getattr__(self, name):
                return lambda *args, **kwargs: None

        actor = JourneyRecorder()
        cv.create_inputs(actor)
        self.assertEqual(actor.words, [words for words, _ in reversed(cv.FACTS)])


if __name__ == '__main__':
    unittest.main()
