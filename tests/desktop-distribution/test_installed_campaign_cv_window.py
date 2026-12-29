"""The real keyboard actor refuses an unrelated control or saved paragraph."""

import sys
import unittest
from collections import deque
from contextlib import contextmanager
from types import SimpleNamespace
from unittest.mock import Mock, patch

if sys.platform == 'linux':
    import installed_campaign_cv_window as cv
    import installed_workspace_window as workspace


def row(key, parent, role, name='', text='', states=(), position=0):
    return {'id': key, 'parent': parent, 'actual_parent': parent, 'role': role, 'native_role': role,
            'name': name, 'text': text, 'states': {'VISIBLE', 'SHOWING', *states},
            'position': position, 'rect': (5, 5, 50, 20), 'label_ids': ()}


@unittest.skipUnless(sys.platform == 'linux', 'The installed keyboard actor uses Linux accessibility.')
class KeyboardEvidence(unittest.TestCase):
    @staticmethod
    def owned_rows():
        rows = [row('application', None, 'application', 'Kareero', states={'FOCUSED'}),
                row('frame', 'application', 'frame', 'Kareero', states={'FOCUSED'}),
                row('document', 'frame', 'document web', states={'FOCUSED'}),
                row('form', 'document', 'section'),
                row('heading', 'form', 'heading', 'Today'),
                row('create', 'form', 'push button', 'Create a goal',
                    states={'FOCUSED', 'FOCUSABLE', 'ENABLED', 'SENSITIVE'}, position=1),
                row('label', 'form', 'label', 'Goal title', position=2),
                row('title', 'form', 'entry', 'Goal title', states={'EDITABLE', 'FOCUSABLE', 'ENABLED', 'SENSITIVE'}, position=3)]
        rows[-1]['label_ids'] = ('label',)
        return [dict(item, pid=42 if item['role'] in ('application', 'frame') else 84) for item in rows]

    @staticmethod
    def publication_rows(focused=False):
        context = 'Inspector · greenhouse / synthetic / 42'
        states = {'FOCUSABLE', 'ENABLED', 'SENSITIVE'}
        if focused:
            states.add('FOCUSED')
        return [row('application', None, 'application', 'Kareero'),
                row('frame', 'application', 'frame', 'Kareero'),
                row('document', 'frame', 'document web'),
                row('section', 'document', 'section'),
                row('heading', 'section', 'heading', 'Campaign document packet'),
                row('status', 'section', 'paragraph', text='Current eligible assessment.', position=1),
                row('list', 'section', 'list', position=2),
                row('item', 'list', 'list item'),
                row('caption', 'item', 'paragraph', text=context),
                dict(row('review', 'item', 'push button', 'Review documents for this vacancy', position=1, states=states),
                     description=context, description_ids=('caption',))]

    @staticmethod
    def shortlist_rows():
        context = f'{cv.GOAL} · Employer unknown · https://example.test/one'
        states = {'FOCUSABLE', 'ENABLED', 'SENSITIVE'}
        rows = [row('application', None, 'application'), row('frame', 'application', 'frame', 'Kareero'),
                row('document', 'frame', 'document web'), row('workspace', 'document', 'section'),
                row('goal-header', 'workspace', 'section'),
                row('goal-title', 'goal-header', 'heading', cv.GOAL),
                row('section', 'workspace', 'landmark', 'Campaign shortlist', position=1),
                row('heading', 'section', 'heading', 'Campaign shortlist'),
                row('content', 'section', 'section', position=1),
                row('list', 'content', 'list', 'Eligible vacancies in ranked order'),
                row('item', 'list', 'list item'),
                row('title', 'item', 'heading', cv.ROLE),
                row('caption', 'item', 'paragraph', text=context, position=1),
                row('actions', 'item', 'section', position=2),
                dict(row('prepare', 'actions', 'push button', 'Prepare application', states=states),
                     description=context, description_ids=('caption',))]
        return [dict(item, pid=42 if item['role'] in ('application', 'frame') else 84) for item in rows]

    @staticmethod
    def shortlist_context():
        return f'{cv.GOAL} · Employer unknown · https://example.test/one'

    @staticmethod
    def item_rows(rows):
        owner = cv.index_nodes(rows)['item']
        return [owner, *cv.children(rows, owner)]

    def repeat_item(self, rows):
        original = self.item_rows(rows)
        ids = {item['id'] for item in original}
        copies = [dict(item, id='duplicate-' + item['id'], states=set(item['states'])) for item in original]
        for item in copies:
            if item['parent'] in ids:
                item['parent'] = item['actual_parent'] = 'duplicate-' + item['parent']
        copies[0]['position'] = 1
        copies[-1]['description_ids'] = ('duplicate-caption',)
        return copies

    def embedded_posting(self, shortlist=True):
        rows = self.shortlist_rows() if shortlist else self.publication_rows()
        rows[1]['name'] = 'Kareero'
        rows[2].update(parent='pane', actual_parent='pane')
        rows[2:2] = [
            dict(row('host', 'frame', 'filler'), states=set(), child_count=1),
            dict(row('forward', 'host', 'filler'), states=set(), child_count=1),
            dict(row('pane', 'forward', 'scroll pane'), states={'FOCUSABLE'}, actual_parent='returned', child_count=2),
            row('bar', 'pane', 'scroll bar', position=1),
        ]
        for item in rows:
            item['pid'] = 42 if item['id'] in ('application', 'frame', 'host') else 84
        return workspace.campaign_window_rows(rows, 42)

    def tauri_posting(self, shortlist=True, *, window_role='frame'):
        rows = self.embedded_posting(shortlist)
        index = cv.index_nodes(rows)
        index['frame'].update(role=window_role, native_role=window_role)
        index['host'].update(parent='gtk-layout', actual_parent='gtk-layout')
        rows.insert(2, dict(row('gtk-layout', 'frame', 'filler', states={'ENABLED', 'SENSITIVE'}),
                            pid=42, child_count=1))
        return workspace.campaign_window_rows(rows, 42)

    def native_goal_landmark(self, *, focused=False):
        rows = self.tauri_posting()
        nodes = cv.index_nodes(rows)
        nodes['workspace'].update(role='landmark', native_role='landmark')
        nodes['goal-header'].update(role='header', native_role='header')
        nodes['list'].update(parent='section', actual_parent='section')
        rows.remove(nodes['content'])
        if focused:
            nodes['prepare']['states'].add('FOCUSED')
        return rows

    def text_projection(self, shortlist, projection):
        rows = self.embedded_posting(shortlist)
        index = cv.index_nodes(rows)
        caption, choice = index['caption'], rows[-1]
        expected = choice['description']
        if projection == 'direct':
            caption.update(role='static', native_role='static')
        elif projection in ('paragraph-child', 'related-child'):
            caption['text'] = ''
            child = dict(row('caption-text', caption['id'], 'text', text=expected), pid=caption['pid'])
            rows.insert(rows.index(caption) + 1, child)
            if projection == 'related-child':
                choice['description_ids'] = ('caption-text',)
        return rows, expected

    def test_native_caption_projection_and_layout_whitespace_in_both_views(self):
        for shortlist in (True, False):
            for projection in ('existing', 'direct', 'paragraph-child', 'related-child'):
                with self.subTest(shortlist=shortlist, projection=projection):
                    rows, expected = self.text_projection(shortlist, projection)
                    choice = rows[-1]
                    rendered = ' \t' + expected.replace(' · ', ' \n  ·\t ') + '\r\n'
                    choice['description'] = rendered
                    for member in rows:
                        if member['id'] in ('caption', 'caption-text') and member['text']:
                            member['text'] = rendered
                    self.assertEqual(cv.publication_control(rows, choice['name'], expected, shortlist=shortlist), [choice])

    def test_related_leaf_refuses_conflicting_split_duplicate_detached_or_hidden_caption(self):
        for shortlist in (True, False):
            prefix = 'campaign-shortlist-' if shortlist else 'campaign-picker-'
            for problem, stage in (('wrapper conflict', 'caption-projection'), ('extra projection', 'caption-projection'),
                                    ('detached', 'relation'), ('hidden leaf', 'caption-projection'),
                                    ('editable leaf', 'caption-projection'), ('missing relation', 'relation'),
                                    ('split token', 'caption-projection'), ('nonordinary whitespace', 'caption-projection'),
                                    ('wrong description', 'description'), ('same-title sibling', 'relation'),
                                    ('changed path', 'enclosing-view')):
                with self.subTest(shortlist=shortlist, problem=problem):
                    rows, expected = self.text_projection(shortlist, 'related-child')
                    index = cv.index_nodes(rows)
                    caption, leaf, choice = index['caption'], index['caption-text'], rows[-1]
                    if problem == 'wrapper conflict':
                        caption['text'] = 'Another posting'
                    elif problem == 'extra projection':
                        rows.insert(rows.index(leaf) + 1, dict(leaf, id='extra-text', position=1))
                    elif problem == 'detached':
                        leaf.update(parent='section', actual_parent='section')
                    elif problem == 'hidden leaf':
                        leaf['states'].discard('VISIBLE')
                    elif problem == 'editable leaf':
                        leaf['states'].add('EDITABLE')
                    elif problem == 'missing relation':
                        choice['description_ids'] = ()
                    elif problem == 'split token':
                        leaf['text'] = expected.replace('https://', 'https: //') if shortlist else expected.replace('42', '4 2')
                    elif problem == 'nonordinary whitespace':
                        leaf['text'] = expected.replace(' · ', '\u00a0· ')
                    elif problem == 'wrong description':
                        choice['description'] = expected + ' elsewhere'
                    elif problem == 'same-title sibling':
                        other = row('other', 'list', 'list item', position=1)
                        foreign = dict(leaf, id='foreign-caption', parent='other', actual_parent='other')
                        rows.extend((other, row('other-title', 'other', 'heading', cv.ROLE), foreign))
                        choice['description_ids'] = ('foreign-caption',)
                    elif problem == 'changed path':
                        leaf['actual_parent'] = 'another-parent'
                        if shortlist:
                            stage = 'content-ancestry'
                    with self.assertRaisesRegex(cv.WindowFailure, '^' + prefix + stage + '$'):
                        cv.publication_control(rows, choice['name'], expected, shortlist=shortlist)

    def test_activation_pins_relation_target_and_exact_leaf_after_the_initial_projection(self):
        for shortlist in (True, False):
            prefix = 'campaign-shortlist-' if shortlist else 'campaign-picker-'
            for problem in ('changed relation target', 'replacement leaf', 'changed leaf position', 'changed leaf owner'):
                with self.subTest(shortlist=shortlist, problem=problem):
                    first, expected = self.text_projection(shortlist, 'related-child')
                    later, _ = self.text_projection(shortlist, 'related-child')
                    leaf, choice = cv.index_nodes(later)['caption-text'], later[-1]
                    if problem == 'changed relation target':
                        choice['description_ids'] = ('caption',)
                    elif problem == 'replacement leaf':
                        leaf['id'] = 'replacement-text'
                        choice['description_ids'] = ('replacement-text',)
                    elif problem == 'changed leaf position':
                        leaf['position'] = 1
                    else:
                        leaf['pid'] = 85
                    journey = cv.Journey(Mock(), Mock())
                    view = (0, 0, 100, 100)
                    journey.snapshot = Mock(side_effect=[(first, view), (later, view)])
                    journey.owned_keyboard = Mock()
                    journey.key = Mock()
                    with self.assertRaisesRegex(cv.WindowFailure, '^' + prefix + 'activation$'):
                        cv.activate_publication(journey, first[-1]['name'], expected, shortlist=shortlist)
                    journey.key.assert_not_called()

    def test_failed_publication_wait_keeps_the_fixed_predicate_reason(self):
        for shortlist in (True, False):
            prefix = 'campaign-shortlist-' if shortlist else 'campaign-picker-'
            for issue in ('choice', 'description', 'relation', 'caption-projection', 'enclosing-view'):
                with self.subTest(shortlist=shortlist, issue=issue):
                    rows, context = self.text_projection(shortlist, 'related-child')
                    action = rows[-1]['name']
                    if issue == 'choice':
                        rows.pop()
                    elif issue == 'description':
                        rows[-1]['description'] = 'Wrong listing'
                    elif issue == 'relation':
                        rows[-1]['description_ids'] = ()
                    elif issue == 'caption-projection':
                        cv.index_nodes(rows)['caption-text']['text'] += ' changed'
                    else:
                        next(member for member in rows if member['id'] == 'section')['states'].clear()
                        issue = 'content-ancestry' if shortlist else 'embedding-visibility'
                    journey = cv.Journey(Mock(), Mock())
                    journey.snapshot = Mock(return_value=(rows, (0, 0, 100, 100)))
                    journey.key = Mock()
                    with patch.object(cv.time, 'monotonic', side_effect=[0, 1, 16]), \
                         patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^' + prefix + issue + '$'):
                        cv.activate_publication(journey, action, context, shortlist=shortlist)
                    journey.key.assert_not_called()

    def test_exact_posting_inside_the_verified_native_document(self):
        for shortlist in (True, False):
            with self.subTest(shortlist=shortlist):
                rows = self.embedded_posting(shortlist)
                control = rows[-1]
                self.assertEqual(cv.publication_control(rows, control['name'], control['description'],
                                                        shortlist=shortlist), [control])

    def test_exact_posting_inside_the_owned_tauri_gtk_box(self):
        for shortlist in (True, False):
            for window_role in ('frame', 'window'):
                with self.subTest(shortlist=shortlist, window_role=window_role):
                    rows = self.tauri_posting(shortlist, window_role=window_role)
                    choice = rows[-1]
                    self.assertEqual(cv.publication_control(rows, choice['name'], choice['description'],
                                                            shortlist=shortlist), [choice])

    def test_tauri_gtk_box_requires_one_original_neutral_child_in_the_frame_process(self):
        for detail, changes in (
                ('role', {'role': 'panel', 'native_role': 'panel'}),
                ('role', {'native_role': 'panel'}),
                ('process', {'pid': 84}),
                ('parent', {'actual_parent': 'application'}),
                ('visibility', {'states': {'VISIBLE'}}),
                ('visibility', {'states': set()}),
                ('content', {'name': 'Different panel'}),
                ('content', {'text': 'Different panel'}),
                ('content', {'description': 'Different panel'}),
                ('content', {'label_ids': ('heading',)}),
                ('content', {'description_ids': ('caption',)}),
                ('focus', {'states': {'VISIBLE', 'SHOWING', 'ACTIVE'}}),
                ('focus', {'states': {'VISIBLE', 'SHOWING', 'FOCUSABLE'}}),
                ('focus', {'states': {'VISIBLE', 'SHOWING', 'FOCUSED'}}),
                ('focus', {'states': {'VISIBLE', 'SHOWING', 'DEFUNCT'}}),
                ('focus', {'states': {'VISIBLE', 'SHOWING', 'EDITABLE'}}),
                ('children', {'child_count': 2})):
            for shortlist in (True, False):
                with self.subTest(detail=detail, changes=changes, shortlist=shortlist):
                    rows = self.tauri_posting(shortlist)
                    cv.index_nodes(rows)['gtk-layout'].update(changes)
                    choice = rows[-1]
                    reason = ('campaign-shortlist-' if shortlist else 'campaign-picker-') + 'embedding-layout-' + detail
                    with self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                        cv.publication_control(rows, choice['name'], choice['description'], shortlist=shortlist)

        for problem, detail in (('second owned layer', 'count'), ('second child', 'children'),
                                ('nonleading host', 'children'), ('host returned elsewhere', 'children')):
            with self.subTest(problem=problem):
                rows = self.tauri_posting()
                index = cv.index_nodes(rows)
                if problem == 'second owned layer':
                    rows.insert(3, dict(row('second-layout', 'gtk-layout', 'filler'), pid=42, child_count=1))
                    index['host'].update(parent='second-layout', actual_parent='second-layout')
                elif problem == 'second child':
                    rows.insert(-1, dict(row('second-child', 'gtk-layout', 'filler', position=1), pid=42))
                elif problem == 'nonleading host':
                    index['host']['position'] = 1
                else:
                    index['host']['actual_parent'] = 'frame'
                choice = rows[-1]
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-embedding-layout-' + detail + '$'):
                    cv.publication_control(rows, choice['name'], choice['description'], shortlist=True)

    def test_tauri_gtk_box_identity_stays_pinned_after_focusing_the_action(self):
        for shortlist in (True, False):
            with self.subTest(shortlist=shortlist):
                original = self.tauri_posting(shortlist)
                changed = self.tauri_posting(shortlist)
                focused = self.tauri_posting(shortlist)
                focused[-1]['states'].add('FOCUSED')
                changed[-1]['states'].add('FOCUSED')
                index = cv.index_nodes(changed)
                index['gtk-layout']['id'] = 'replacement-layout'
                index['host'].update(parent='replacement-layout', actual_parent='replacement-layout')
                action, context = original[-1]['name'], original[-1]['description']
                view = (0, 0, 100, 100)
                journey = cv.Journey(Mock(), Mock())
                journey.snapshot = Mock(side_effect=[(node, view) for node in
                    ([original, original, focused, changed] if shortlist else [original, focused, changed])])
                journey.key = Mock()
                reason = 'campaign-shortlist-activation' if shortlist else 'campaign-picker-activation'
                with patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                    cv.activate_publication(journey, action, context, shortlist=shortlist)
                journey.key.assert_not_called()

    def test_a_real_document_cannot_lend_its_identity_across_a_broken_path(self):
        for key, changed, detail in (
                ('document', {'states': {'SHOWING'}}, 'document-visibility'),
                ('section', {'states': set()}, 'embedding-visibility'),
                ('document', {'states': {'VISIBLE'}}, 'document-visibility'),
                ('document', {'pid': 85}, 'embedding-process'),
                ('pane', {'position': 1}, 'embedding-pane-position'),
                ('document', {'actual_parent': 'forward'}, 'embedding-document-parent'),
                ('host', {'name': 'Another view'}, 'embedding-host-content'),
                ('host', {'description': 'Edit'}, 'embedding-host-content'),
                ('host', {'pid': 84}, 'embedding-process'),
                ('host', {'states': {'FOCUSABLE'}}, 'embedding-focus'),
                ('host', {'states': {'ACTIVE'}}, 'embedding-focus'),
                ('forward', {'label_ids': ('heading',)}, 'embedding-forward-content'),
                ('forward', {'states': {'EDITABLE'}}, 'embedding-visibility'),
                ('forward', {'states': {'SENSITIVE'}}, 'embedding-interaction'),
                ('forward', {'position': 1}, 'embedding-children'),
                ('forward', {'actual_parent': 'frame'}, 'embedding-children'),
                ('forward', {'child_count': 2}, 'embedding-children'),
                ('forward', {'pid': 85}, 'embedding-process'),
                ('forward', {'native_role': 'panel'}, 'embedding-shape'),
                ('pane', {'actual_parent': 'forward'}, 'embedding-return-parent'),
                ('pane', {'actual_parent': 'heading'}, 'embedding-return-parent'),
                ('pane', {'actual_parent': None}, 'embedding-return-parent'),
                ('pane', {'pid': 42}, 'embedding-process'),
                ('pane', {'name': 'Editor'}, 'embedding-pane-content'),
                ('caption', {'states': {'SHOWING'}}, 'caption-projection')):
            for shortlist in (True, False):
                prefix = 'campaign-shortlist-' if shortlist else 'campaign-picker-'
                reason = prefix + ('content-ancestry' if shortlist and key == 'section' else detail)
                with self.subTest(key=key, changed=changed, shortlist=shortlist):
                    rows = self.embedded_posting(shortlist)
                    cv.index_nodes(rows)[key].update(changed)
                    with self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                        cv.publication_control(rows, rows[-1]['name'], rows[-1]['description'], shortlist=shortlist)

    def test_embedding_failure_is_fixed_before_activation_and_stops_input_after_focus(self):
        for shortlist in (True, False):
            with self.subTest(shortlist=shortlist):
                prefix = 'campaign-shortlist-' if shortlist else 'campaign-picker-'
                original = self.embedded_posting(shortlist)
                changed = self.embedded_posting(shortlist)
                cv.index_nodes(changed)['pane']['actual_parent'] = None
                action, context = original[-1]['name'], original[-1]['description']
                view = (0, 0, 100, 100)
                journey = cv.Journey(Mock(), Mock())
                journey.snapshot = Mock(return_value=(changed, view))
                journey.key = Mock()
                with patch.object(cv.time, 'monotonic', side_effect=[0, 1, 16]), \
                     patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^' + prefix + 'embedding-return-parent$'):
                    cv.activate_publication(journey, action, context, shortlist=shortlist)
                journey.key.assert_not_called()

                focused = self.embedded_posting(shortlist)
                focused[-1]['states'].add('FOCUSED')
                journey.snapshot = Mock(side_effect=[(node, view) for node in
                    ([original, original, focused, changed] if shortlist else [original, focused, changed])])
                with patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^' + prefix + 'activation$'):
                    cv.activate_publication(journey, action, context, shortlist=shortlist)
                journey.key.assert_not_called()

    def test_an_extra_filler_inside_or_beside_the_posting_document_is_not_a_bridge(self):
        for parent in ('document', 'host'):
            with self.subTest(parent=parent):
                rows = self.embedded_posting()
                extra = dict(row('extra', parent, 'filler', position=1), pid=84, states=set())
                rows.insert(-1, extra)
                if parent == 'document':
                    cv.index_nodes(rows)['workspace'].update(parent='extra', actual_parent='extra')
                reason = 'content-ancestry' if parent == 'document' else 'embedding-children'
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-' + reason + '$'):
                    cv.publication_control(rows, rows[-1]['name'], rows[-1]['description'], shortlist=True)

    def test_shortlist_rechecks_the_document_process_and_embedded_return_before_keyboard_input(self):
        for change in ('pid', 'returned'):
            with self.subTest(change=change):
                rows, later = self.embedded_posting(), self.embedded_posting()
                if change == 'pid':
                    for item in later:
                        if item['pid'] == 84:
                            item['pid'] = 85
                else:
                    cv.index_nodes(later)['pane']['actual_parent'] = 'replacement'
                view = (0, 0, 100, 100)
                journey = cv.Journey(Mock(), Mock())
                journey.snapshot = Mock(side_effect=[(rows, view), (later, view)])
                journey.key = Mock()
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-activation$'):
                    cv.activate_publication(journey, rows[-1]['name'], rows[-1]['description'], shortlist=True)
                journey.key.assert_not_called()

    def test_shortlist_identifies_exact_related_row_even_when_another_action_exists(self):
        rows = self.shortlist_rows()
        rows += [row('other', 'list', 'list item', position=1),
                 row('other-title', 'other', 'heading', cv.ROLE),
                 row('other-caption', 'other', 'paragraph', text='Goal · Other · https://example.test/two', position=1),
                 dict(row('other-prepare', 'other', 'push button', 'Prepare application', position=2,
                          states={'FOCUSABLE', 'ENABLED', 'SENSITIVE'}),
                      description='Goal · Other · https://example.test/two', description_ids=('other-caption',))]
        context = self.shortlist_context()
        self.assertEqual([x['id'] for x in cv.publication_control(rows, 'Prepare application', context, shortlist=True)], ['prepare'])

    def test_shortlist_requires_the_caption_related_to_the_same_action(self):
        context = self.shortlist_context()
        for change, reason in ((lambda rows: rows[-1].update(description_ids=()), 'relation'),
                               (lambda rows: rows[-1].update(description='different'), 'description'),
                               (lambda rows: cv.index_nodes(rows)['caption'].update(parent='section', actual_parent='section'), 'relation')):
            with self.subTest(change=change):
                rows = self.shortlist_rows()
                change(rows)
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-' + reason + '$'):
                    cv.publication_control(rows, 'Prepare application', context, shortlist=True)

    def test_shortlist_can_identify_a_visible_but_offscreen_row_before_reading(self):
        rows = self.shortlist_rows()
        for item in self.item_rows(rows):
            item['states'].discard('SHOWING')
            item['rect'] = (5, 250, 50, 20)
        context = self.shortlist_context()
        self.assertEqual([x['id'] for x in cv.publication_control(rows, 'Prepare application', context, shortlist=True)], ['prepare'])

    def test_shortlist_rechecks_identity_before_any_reading_input(self):
        context = self.shortlist_context()
        initial = self.shortlist_rows()
        for item in self.item_rows(initial):
            item['rect'] = (5, 250, 50, 20)
        changed = [dict(item) for item in initial]
        changed[-1]['parent'] = changed[-1]['actual_parent'] = 'section'
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(initial, (0, 0, 100, 100)), (changed, (0, 0, 100, 100))])
        journey.owned_keyboard = Mock()
        journey.key = Mock()
        with patch.object(cv, 'command') as command, patch.object(cv.time, 'sleep'), \
             self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-activation$'):
            cv.activate_publication(journey, 'Prepare application', context, shortlist=True)
        command.assert_not_called()
        journey.key.assert_not_called()

    def test_shortlist_refuses_ambiguous_exact_rows(self):
        rows = self.shortlist_rows()
        rows += self.repeat_item(rows)
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-choice$'):
            cv.publication_control(rows, 'Prepare application', self.shortlist_context(), shortlist=True)

    def test_shortlist_refuses_title_or_caption_in_nested_list_item(self):
        context = self.shortlist_context()
        for key in ('title', 'caption'):
            with self.subTest(key=key):
                rows = self.shortlist_rows()
                nested = row('nested', 'item', 'list item', position=3)
                target = next(item for item in rows if item['id'] == key)
                target['parent'] = target['actual_parent'] = 'nested'
                rows.insert(-1, nested)
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-' + ('row-title' if key == 'title' else 'relation') + '$'):
                    cv.publication_control(rows, 'Prepare application', context, shortlist=True)

    def test_shortlist_refuses_return_when_owner_stops_showing(self):
        context = self.shortlist_context()
        initial = self.shortlist_rows()
        focused = self.shortlist_rows()
        focused[-1]['states'].add('FOCUSED')
        hidden_owner = self.shortlist_rows()
        hidden_owner[-1]['states'].add('FOCUSED')
        cv.index_nodes(hidden_owner)['item']['states'].discard('SHOWING')
        view = (0, 0, 100, 100)
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(initial, view), (initial, view), (focused, view), (hidden_owner, view)])
        journey.key = Mock()
        with patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-activation$'):
            cv.activate_publication(journey, 'Prepare application', context, shortlist=True)
        journey.key.assert_not_called()

    def test_shortlist_scrolls_then_focuses_and_returns_once(self):
        context = self.shortlist_context()
        offscreen = self.shortlist_rows()
        for item in self.item_rows(offscreen):
            item['rect'] = (5, 250, 50, 20)
            item['states'].discard('SHOWING')
        visible = self.shortlist_rows()
        focused = self.shortlist_rows()
        focused[-1]['states'].add('FOCUSED')
        view = (0, 0, 100, 100)
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(offscreen, view), (offscreen, view), (visible, view),
                                             (visible, view), (focused, view), (focused, view)])
        journey.owned_keyboard = Mock()
        journey.key = Mock()
        with patch.object(cv, 'command') as command, patch.object(cv.time, 'sleep'):
            cv.activate_publication(journey, 'Prepare application', context, shortlist=True)
        command.assert_called_once()
        self.assertEqual([call.args for call in journey.key.call_args_list], [('Tab',), ('Return',)])

    def test_shortlist_reads_and_activates_from_the_original_document_landmark(self):
        initial = self.native_goal_landmark()
        focused = self.native_goal_landmark(focused=True)
        action, context = initial[-1]['name'], initial[-1]['description']
        self.assertEqual(cv.publication_control(initial, action, context, shortlist=True), [initial[-1]])
        self.assertEqual(cv.publication_control(focused, action, context, shortlist=True), [focused[-1]])

        journey = cv.Journey(Mock(), Mock())
        view = (0, 0, 100, 100)
        journey.snapshot = Mock(side_effect=[(rows, view) for rows in (initial, initial, initial, focused, focused)])
        journey.owned_keyboard = Mock()
        journey.key = Mock()
        with patch.object(cv.time, 'sleep'):
            cv.activate_publication(journey, action, context, shortlist=True)
        self.assertEqual([call.args for call in journey.key.call_args_list], [('Tab',), ('Return',)])

    def test_shortlist_landmark_requires_exact_document_and_region_edges(self):
        for key, fields in (
                ('workspace', {'name': cv.GOAL}),
                ('workspace', {'native_role': 'section'}),
                ('workspace', {'actual_parent': 'section'}),
                ('workspace', {'pid': 42}),
                ('section', {'actual_parent': 'document'}),
                ('section', {'pid': 42})):
            with self.subTest(key=key, fields=fields):
                rows = self.native_goal_landmark()
                cv.index_nodes(rows)[key].update(fields)
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-goal-workspace$'):
                    cv.publication_control(rows, rows[-1]['name'], rows[-1]['description'], shortlist=True)
        for parent, key in (('document', 'workspace'), ('workspace', 'section')):
            with self.subTest(parent=parent, key=key):
                rows = self.native_goal_landmark()
                child = cv.index_nodes(rows)[key]
                rows.insert(rows.index(child), dict(row('wrapper', parent, 'section'), pid=84))
                child.update(parent='wrapper', actual_parent='wrapper')
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-goal-workspace$'):
                    cv.publication_control(rows, rows[-1]['name'], rows[-1]['description'], shortlist=True)

    def test_shortlist_landmark_requires_its_own_leading_exact_goal_heading(self):
        for changed, reason in (('different goal', 'selected-goal'), ('borrowed', 'goal-heading-branch'),
                                ('displaced', 'goal-heading-branch')):
            with self.subTest(changed=changed):
                rows = self.native_goal_landmark()
                nodes = cv.index_nodes(rows)
                header = nodes['goal-header']
                if changed == 'different goal':
                    nodes['goal-title']['name'] = 'Another goal'
                elif changed == 'borrowed':
                    header.update(parent='document', actual_parent='document')
                else:
                    rows.remove(header)
                    rows.insert(rows.index(nodes['section']) + 1, header)
                    header['position'], nodes['section']['position'] = 1, 0
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-' + reason + '$'):
                    cv.publication_control(rows, rows[-1]['name'], rows[-1]['description'], shortlist=True)

    def test_shortlist_refuses_a_substituted_document_or_goal_landmark_after_focus(self):
        for key in ('document', 'workspace'):
            with self.subTest(key=key):
                initial = self.native_goal_landmark()
                focused = self.native_goal_landmark(focused=True)
                replacement = self.native_goal_landmark(focused=True)
                replacement_id = 'replacement-' + key
                cv.index_nodes(replacement)[key]['id'] = replacement_id
                for child in replacement:
                    if child['parent'] == key:
                        child.update(parent=replacement_id, actual_parent=replacement_id)
                journey = cv.Journey(Mock(), Mock())
                view = (0, 0, 100, 100)
                journey.snapshot = Mock(side_effect=[(rows, view) for rows in
                    (initial, initial, initial, focused, replacement)])
                journey.owned_keyboard = Mock()
                journey.key = Mock()
                action, context = initial[-1]['name'], initial[-1]['description']
                with patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-activation$'):
                    cv.activate_publication(journey, action, context, shortlist=True)
                self.assertEqual([call.args for call in journey.key.call_args_list], [('Tab',)])

    def test_shortlist_proves_each_named_structure_and_the_separate_saved_goal(self):
        for changed, reason in (
                ('row', 'row-owner'), ('title', 'row-title'), ('list', 'ranked-list'),
                ('region', 'region'), ('borrowed-heading', 'region'), ('goal', 'selected-goal'),
                ('borrowed-goal', 'goal-heading-branch'), ('action-ancestry', 'content-ancestry')):
            with self.subTest(changed=changed):
                rows = self.shortlist_rows()
                nodes = cv.index_nodes(rows)
                if changed == 'row':
                    nodes['prepare'].update(parent='content', actual_parent='content')
                elif changed == 'title':
                    nodes['title']['name'] = 'A different vacancy'
                elif changed == 'list':
                    nodes['list']['name'] = 'Another set of vacancies'
                elif changed == 'region':
                    nodes['section']['name'] = 'A different section'
                elif changed == 'borrowed-heading':
                    nodes['heading'].update(parent='workspace', actual_parent='workspace')
                elif changed == 'goal':
                    nodes['goal-title']['name'] = 'Another saved goal'
                elif changed == 'borrowed-goal':
                    nodes['goal-header'].update(parent='document', actual_parent='document')
                    rows.insert(rows.index(nodes['section']), dict(row('empty-header', 'workspace', 'section'), pid=84))
                else:
                    nodes['actions']['states'].discard('VISIBLE')
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-' + reason + '$'):
                    cv.publication_control(rows, 'Prepare application', self.shortlist_context(), shortlist=True)

    def test_shortlist_projects_the_exact_heading_leaf_without_requiring_it_on_screen(self):
        rows = self.shortlist_rows()
        for key in ('goal-title', 'heading', 'title'):
            title = cv.index_nodes(rows)[key]
            text, title['name'] = title['name'], ''
            title['text'] = '\ufffc'
            title['states'].discard('SHOWING')
            title['rect'] = (5, -180, 50, 20)
            child = dict(row(key + '-text', key, 'static', text=text), pid=84)
            child['states'].discard('SHOWING')
            child['rect'] = (5, -180, 50, 20)
            rows.insert(rows.index(title) + 1, child)
        self.assertEqual(cv.publication_control(rows, 'Prepare application', self.shortlist_context(), shortlist=True), [rows[-1]])

    def test_shortlist_ignores_nested_requirements_and_hidden_sibling_controls(self):
        rows = self.shortlist_rows()
        context = self.shortlist_context()
        shadow = self.repeat_item(rows)
        shadow[0]['states'].discard('VISIBLE')
        rows += shadow
        rows += [
            dict(row('requirements', 'item', 'section', position=3), pid=84),
            dict(row('requirements-list', 'requirements', 'list'), pid=84),
            dict(row('requirement-item', 'requirements-list', 'list item'), pid=84),
            dict(row('requirement-title', 'requirement-item', 'heading', cv.ROLE), pid=84),
            dict(row('requirement-action', 'requirement-item', 'push button', 'Prepare application', position=1),
                 pid=84, description=context, description_ids=('caption',)),
        ]
        self.assertEqual([x['id'] for x in cv.publication_control(rows, 'Prepare application', context, shortlist=True)], ['prepare'])

    def test_shortlist_keeps_the_goal_heading_identity_until_reading_and_activation(self):
        first, later = self.shortlist_rows(), self.shortlist_rows()
        cv.index_nodes(later)['goal-title']['id'] = 'a-replaced-goal-heading'
        view = (0, 0, 100, 100)
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(first, view), (later, view)])
        journey.key = Mock()
        with patch.object(cv, 'command') as command, self.assertRaisesRegex(cv.WindowFailure, '^campaign-shortlist-activation$'):
            cv.activate_publication(journey, 'Prepare application', self.shortlist_context(), shortlist=True)
        command.assert_not_called()
        journey.key.assert_not_called()

    def test_selected_publication_requires_its_separate_exact_related_caption(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        tree = self.publication_rows()
        self.assertEqual(cv.publication_control(tree, action, context), [tree[-1]])
        for change, reason in ((lambda rows: rows.pop(-2), 'relation'),
                               (lambda rows: rows[-2].update(text='A different vacancy'), 'caption-projection'),
                               (lambda rows: rows[-1].update(description_ids=()), 'relation'),
                               (lambda rows: rows[-2]['states'].add('EDITABLE'), 'caption-projection'),
                               (lambda rows: rows[-1].update(description='A different vacancy'), 'description')):
            with self.subTest(change=change):
                rows = self.publication_rows()
                rows[-3]['name'] = context
                change(rows)
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-picker-' + reason + '$'):
                    cv.publication_control(rows, action, context)

    def test_selected_publication_requires_one_visible_heading_status_and_action_context(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        for changed in ('hidden action path', 'hidden caption path', 'separate heading', 'separate status', 'absent status'):
            with self.subTest(changed=changed):
                rows = self.publication_rows()
                if changed.startswith('hidden'):
                    target = rows[-1] if changed == 'hidden action path' else rows[-2]
                    intermediate = row('hidden', 'item', 'section', position=target['position'])
                    intermediate['states'].clear()
                    target.update(parent='hidden', actual_parent='hidden', position=0)
                    rows.insert(-1 if changed == 'hidden action path' else -2, intermediate)
                elif changed == 'absent status':
                    rows.pop(5)
                else:
                    target = rows[4] if changed == 'separate heading' else rows[5]
                    target.update(parent='document', actual_parent='document')
                detail = 'embedding-shape' if changed == 'hidden caption path' else 'enclosing-view'
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-picker-' + detail + '$'):
                    cv.publication_control(rows, action, context)

    def test_verified_publication_cannot_move_through_a_retired_action_caption_or_row(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        for changed in ('missing action', 'different action', 'different caption', 'different row'):
            with self.subTest(changed=changed):
                initial = self.publication_rows()
                replacement = self.publication_rows()
                if changed == 'missing action':
                    replacement.pop()
                elif changed == 'different action':
                    replacement[-1]['id'] = 'another-review'
                elif changed == 'different caption':
                    replacement[-2]['id'] = 'another-caption'
                    replacement[-1]['description_ids'] = ('another-caption',)
                else:
                    replacement[-3]['id'] = 'another-item'
                    for node in replacement[-2:]:
                        node['parent'] = node['actual_parent'] = 'another-item'
                journey = cv.Journey(Mock(), Mock())
                view = (0, 0, 100, 100)
                journey.snapshot = Mock(side_effect=[(initial, view), (replacement, view)])
                journey.key = Mock()
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-picker-activation$'):
                    cv.activate_publication(journey, action, context)
                journey.key.assert_not_called()

    def test_verified_publication_rechecks_the_exact_binding_before_return(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        initial = self.publication_rows(focused=True)
        replacement = self.publication_rows(focused=True)
        replacement[-2]['id'] = 'changed-caption'
        replacement[-1]['description_ids'] = ('changed-caption',)
        journey = cv.Journey(Mock(), Mock())
        view = (0, 0, 100, 100)
        journey.snapshot = Mock(side_effect=[(initial, view), (initial, view), (replacement, view)])
        journey.key = Mock()
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-picker-activation$'):
            cv.activate_publication(journey, action, context)
        journey.key.assert_not_called()

    def test_verified_publication_allows_one_return_for_exact_current_focused_binding(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        initial = self.publication_rows()
        focused = self.publication_rows(focused=True)
        view = (0, 0, 100, 100)
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(initial, view), (initial, view), (focused, view), (focused, view)])
        journey.key = Mock()
        with patch.object(cv.time, 'sleep'):
            cv.activate_publication(journey, action, context)
        self.assertEqual([call.args for call in journey.key.call_args_list], [('Tab',), ('Return',)])

    def test_verified_publication_stops_after_first_tab_if_binding_retires(self):
        context = 'Inspector · greenhouse / synthetic / 42'
        action = 'Review documents for this vacancy'
        initial = self.publication_rows()
        replacement = self.publication_rows()
        replacement[-1]['id'] = 'another-review'
        view = (0, 0, 100, 100)
        journey = cv.Journey(Mock(), Mock())
        journey.snapshot = Mock(side_effect=[(initial, view), (initial, view), (replacement, view)])
        journey.key = Mock()
        with patch.object(cv.time, 'sleep'), self.assertRaisesRegex(cv.WindowFailure, '^campaign-picker-activation$'):
            cv.activate_publication(journey, action, context)
        journey.key.assert_called_once_with('Tab')

    def test_real_campaign_projection_keeps_the_application_and_only_frame_controls(self):
        rows = self.owned_rows()
        rows.append(dict(row('outside', 'application', 'label', 'Goal title'), pid=42))
        app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(return_value=(rows, (0, 0, 100, 100))))
        journey = cv.Journey(app, Mock())
        projected, _ = journey.snapshot()
        self.assertEqual([item['id'] for item in projected], [item['id'] for item in rows[:-1]])
        self.assertEqual(cv.focus_leaf(projected)['id'], 'create')
        self.assertEqual(cv.named_buttons(projected, 'Create a goal'), [rows[5]])
        self.assertEqual(cv.named_input(projected, 'Goal title', ('entry',)), [rows[7]])
        self.assertEqual(cv.ancestors(cv.index_nodes(projected), rows[5]), ['form', 'document', 'frame', 'application'])
        app.snapshot.assert_called_once_with(today=True, interactive=True)

    def test_campaign_projection_refuses_full_tree_ownership_and_outside_focus_before_any_input(self):
        for short, change in (
                ('missing owner', lambda rows: rows.pop(0)),
                ('wrong owner', lambda rows: rows[0].update(pid=91)),
                ('foreign frame', lambda rows: rows[1].update(pid=91)),
                ('other role', lambda rows: rows[1].update(role='window')),
                ('changed actual frame parent', lambda rows: rows[1].update(actual_parent='foreign')),
                ('repeat owner', lambda rows: rows.append(dict(rows[0], id='other-app'))),
                ('duplicate identity', lambda rows: rows.append(dict(rows[-1]))),
                ('cycle', lambda rows: rows[3].update(parent='title')),
                ('missing parent', lambda rows: rows[6].update(parent='missing')),
                ('outside focus', lambda rows: rows.append(dict(row('outside', 'application', 'push button', 'Other',
                                                                     states={'FOCUSED'}), pid=42))),
                ('other window', lambda rows: rows.append(dict(row('other-frame', 'application', 'frame', 'Other'), pid=42)))):
            with self.subTest(short=short):
                rows = self.owned_rows()
                change(rows)
                app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(return_value=(rows, (0, 0, 100, 100))))
                journey = cv.Journey(app, Mock())
                with patch.object(cv, 'command') as key, self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                    journey.activate('Create a goal')
                key.assert_not_called()

    def test_reacquisition_does_not_replace_the_original_application_or_frame(self):
        for changed in ('application', 'frame'):
            first = self.owned_rows()
            second = self.owned_rows()
            for item in second:
                if item['id'] == changed:
                    item['id'] = 'replacement'
                for key in ('parent', 'actual_parent'):
                    if item[key] == changed:
                        item[key] = 'replacement'
            app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(side_effect=[
                (first, (0, 0, 100, 100)), (second, (0, 0, 100, 100))]))
            journey = cv.Journey(app, Mock())
            journey.snapshot()
            with self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                journey.snapshot()

    def test_ordinary_start_can_wait_for_first_frame_but_cannot_replace_the_ready_identity(self):
        rows = self.owned_rows()
        app = SimpleNamespace(process=SimpleNamespace(pid=42), window=None, title=None,
            owned_windows=Mock(return_value=[('0x002a', 42, 'Kareero')]), foreground=Mock(return_value=True),
            snapshot=Mock(side_effect=[([], (0, 0, 100, 100)), (rows, (0, 0, 100, 100))]))
        with patch.object(workspace.time, 'monotonic', side_effect=[0, 0, 1]), patch.object(workspace.time, 'sleep'):
            workspace.Window.ready_ordinary(app)
        self.assertEqual(app.window, '0x002a')
        self.assertEqual(app.campaign_ancestry, workspace.campaign_ancestry(rows))
        changed = self.owned_rows()
        changed[0]['id'] = changed[1]['parent'] = changed[1]['actual_parent'] = 'replacement'
        app.snapshot = Mock(return_value=(changed, (0, 0, 100, 100)))
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
            cv.Journey(app, Mock()).snapshot()

    def empty_today_rows(self):
        rows = self.owned_rows()[:6]
        rows.extend([dict(row('nav', 'form', 'push button', 'Today', states=cv.AVAILABLE, position=2), pid=84),
                     dict(row('empty', 'form', 'paragraph', 'No saved goals yet.', position=3), pid=84)])
        return rows

    def fresh_start(self, snapshots):
        app = SimpleNamespace(process=SimpleNamespace(pid=42), window=None, title=None,
            owned_windows=Mock(return_value=[('0x002a', 42, 'Kareero')]),
            foreground=Mock(return_value=True),
            snapshot=Mock(side_effect=[(rows, (0, 0, 100, 100)) for rows in snapshots]))
        return app

    def checking_today_rows(self):
        return [dict(item, name='Checking saved goals…') if item['id'] == 'empty' else item
                for item in self.empty_today_rows()]

    def test_initial_session_waits_until_empty_today_and_the_create_action_are_live(self):
        settled = self.empty_today_rows()
        app = self.fresh_start([settled[:2], self.checking_today_rows(), settled, settled])
        with patch.object(workspace.time, 'monotonic', return_value=0), \
             patch.object(workspace.time, 'sleep'), \
             patch.object(workspace, 'check_today', wraps=workspace.check_today) as today:
            workspace.Window.ready_ordinary(app, empty_today=True)
        self.assertEqual([entry.kwargs for entry in app.snapshot.call_args_list], [
            {'today': True, 'empty_readiness': True},
            {'today': True, 'empty_readiness': True},
            {'today': True, 'empty_readiness': True},
            {'today': True, 'interactive': True},
        ])
        today.assert_called_once_with(settled, (0, 0, 100, 100), 42)
        self.assertEqual(app.campaign_ancestry, workspace.campaign_ancestry(settled))

    def test_initial_owned_document_and_heading_may_mount_before_the_first_exact_cue(self):
        for fault in ('direct empty', 'checking then empty', 'heading replaced', 'lost observed cue'):
            with self.subTest(fault=fault):
                settled = self.empty_today_rows()
                document = settled[:3]
                heading_without_cue = settled[:-1]
                next_rows = self.checking_today_rows() if fault == 'checking then empty' else self.empty_today_rows()
                if fault == 'heading replaced':
                    next_rows[4]['id'] = 'another-heading'
                if fault == 'lost observed cue':
                    snapshots = [self.checking_today_rows(), heading_without_cue, settled, settled]
                    expected_reads = 2
                else:
                    snapshots = [document, heading_without_cue, next_rows, settled]
                    expected_reads = 3 if fault == 'heading replaced' else 4
                    if fault == 'checking then empty':
                        snapshots.append(settled)
                        expected_reads += 1
                app = self.fresh_start(snapshots)
                with patch.object(workspace.time, 'monotonic', return_value=0), patch.object(workspace.time, 'sleep'):
                    if fault in ('heading replaced', 'lost observed cue'):
                        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                            workspace.Window.ready_ordinary(app, empty_today=True)
                    else:
                        workspace.Window.ready_ordinary(app, empty_today=True)
                self.assertEqual(app.snapshot.call_count, expected_reads)

    def test_initial_workspace_refuses_expiration_at_each_read_and_at_admission(self):
        for deadline_at, expected_reads in (('passive', 1), ('full', 2), ('admission', 2)):
            with self.subTest(deadline_at=deadline_at):
                settled = self.empty_today_rows()
                app = self.fresh_start([settled, settled])
                now = 0

                def snapshot(**kwargs):
                    nonlocal now
                    if deadline_at == ('passive' if kwargs.get('empty_readiness') else 'full'):
                        now = 35
                    return settled, (0, 0, 100, 100)

                def check_today(*args):
                    nonlocal now
                    verified = original_check(*args)
                    if deadline_at == 'admission':
                        now = 35
                    return verified

                app.snapshot.side_effect = snapshot
                original_check = workspace.check_today
                with (patch.object(workspace.time, 'monotonic', side_effect=lambda: now),
                      patch.object(workspace, 'check_today', side_effect=check_today),
                      self.assertRaisesRegex(cv.WindowFailure, '^campaign-readiness$')):
                    workspace.Window.ready_ordinary(app, empty_today=True)
                self.assertEqual(app.snapshot.call_count, expected_reads)
                self.assertIsNone(getattr(app, 'campaign_document_ancestry', None))

    def test_initial_session_cannot_accept_missing_disabled_or_duplicate_controls(self):
        for change in (lambda rows: rows.pop(),
                       lambda rows: rows.pop(5),
                       lambda rows: rows[5]['states'].discard('ENABLED'),
                       lambda rows: rows[6]['states'].discard('SENSITIVE'),
                       lambda rows: rows.append(dict(rows[5], id='duplicate', position=4,
                                                     states=rows[5]['states'] - {'FOCUSED'}))):
            with self.subTest(change=change):
                settled = self.empty_today_rows()
                rows = self.empty_today_rows()
                change(rows)
                app = self.fresh_start([settled, rows, settled])
                with patch.object(workspace.time, 'monotonic', return_value=0), \
                     patch.object(workspace.time, 'sleep'), self.assertRaises(cv.WindowFailure):
                    workspace.Window.ready_ordinary(app, empty_today=True)
                self.assertEqual(app.snapshot.call_count, 2)

    def test_initial_session_refuses_replaced_application_frame_or_document_while_loading(self):
        for changed in ('application', 'frame', 'document'):
            with self.subTest(changed=changed):
                first = self.checking_today_rows()
                second = self.empty_today_rows()
                for item in second:
                    for key in ('id', 'parent', 'actual_parent'):
                        if item[key] == changed:
                            item[key] = 'replacement'
                app = self.fresh_start([first, second])
                with patch.object(workspace.time, 'monotonic', return_value=0), \
                     patch.object(workspace.time, 'sleep'), \
                     self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                    workspace.Window.ready_ordinary(app, empty_today=True)
                self.assertTrue(all(call.kwargs.get('empty_readiness') for call in app.snapshot.call_args_list))

    def test_initial_session_refuses_loss_of_foreground_or_competing_focus(self):
        app = self.fresh_start([self.checking_today_rows(), self.empty_today_rows()])
        app.foreground.side_effect = [True, False]
        with patch.object(workspace.time, 'monotonic', return_value=0), \
             patch.object(workspace.time, 'sleep'), \
             self.assertRaisesRegex(cv.WindowFailure, '^window-identity$'):
            workspace.Window.ready_ordinary(app, empty_today=True)
        app.snapshot.assert_called_once_with(today=True, empty_readiness=True)

        settled = self.empty_today_rows()
        competing = self.empty_today_rows()
        competing[6]['states'].add('FOCUSED')
        app = self.fresh_start([settled, competing])
        with patch.object(workspace.time, 'monotonic', return_value=0), \
             self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
            workspace.Window.ready_ordinary(app, empty_today=True)

    def test_initial_session_refuses_conflicting_cues_before_a_full_inventory(self):
        for fault in ('duplicate', 'pending-and-empty', 'foreign', 'unavailable', 'empty-and-unavailable',
                      'empty-and-populated', 'empty-and-draft'):
            with self.subTest(fault=fault):
                rows = self.empty_today_rows()
                if fault == 'foreign':
                    rows[-1]['parent'] = rows[-1]['actual_parent'] = 'frame'
                elif fault == 'unavailable':
                    rows[-1]['name'] = 'Can’t check saved goals right now.'
                else:
                    competing = {
                        'pending-and-empty': 'Checking saved goals…',
                        'empty-and-unavailable': 'Can’t check saved goals right now. Your saved work has not been changed.',
                        'empty-and-populated': 'Most recent goal · January 2, 2026',
                        'empty-and-draft': 'Resume draft',
                    }
                    rows.append(dict(rows[-1], id='extra-cue', position=4, name=competing.get(fault, 'No saved goals yet.'),
                                     role='push button' if fault == 'empty-and-draft' else 'paragraph'))
                app = self.fresh_start([rows])
                with patch.object(workspace.time, 'monotonic', return_value=0), \
                     self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                    workspace.Window.ready_ordinary(app, empty_today=True)
                app.snapshot.assert_called_once_with(today=True, empty_readiness=True)

    def replacement_today_document(self):
        rows = self.empty_today_rows()
        for item in rows:
            for key in ('id', 'parent', 'actual_parent'):
                if item[key] == 'document':
                    item[key] = 'replacement-document'
        return rows

    def test_initial_create_refuses_replaced_document_at_every_acquisition_after_readiness(self):
        for acquisition in range(3):
            with self.subTest(acquisition=acquisition):
                settled = self.empty_today_rows()
                replacement = self.replacement_today_document()
                app = self.fresh_start([settled, settled] + [settled] * acquisition + [replacement] * (3 - acquisition))
                with patch.object(workspace.time, 'monotonic', return_value=0):
                    workspace.Window.ready_ordinary(app, empty_today=True)
                app.active = Mock()
                journey = cv.Journey(app, Mock())
                with patch.object(cv, 'command', return_value='42') as command, \
                     self.assertRaisesRegex(cv.WindowFailure, '^campaign-tree$'):
                    journey.activate('Create a goal')
                command.assert_not_called()

    def test_initial_create_rechecks_same_available_action_and_empty_proof_before_each_key(self):
        for at in ('first observation', 'before first Tab', 'after first Tab', 'before Return'):
            for fault in ('missing', 'disabled', 'replaced', 'clipped', 'populated', 'draft', 'unavailable'):
                with self.subTest(at=at, fault=fault):
                    settled, unfocused, invalid = (self.empty_today_rows() for _ in range(3))
                    unfocused[5]['states'].discard('FOCUSED')
                    unfocused[6]['states'].add('FOCUSED')
                    if at in ('first observation', 'before first Tab'):
                        invalid[5]['states'].discard('FOCUSED')
                        invalid[6]['states'].add('FOCUSED')
                    if fault == 'missing':
                        invalid.pop(5)
                    elif fault == 'disabled':
                        invalid[5]['states'].discard('ENABLED')
                    elif fault == 'replaced':
                        invalid[5]['id'] = 'another-create'
                    elif fault == 'clipped':
                        invalid[5]['rect'] = (150, 150, 20, 20)
                    elif fault == 'unavailable':
                        invalid.append(dict(invalid[-1], id='unavailable', position=4,
                                            name='Can’t check saved goals right now.'))
                    elif fault == 'draft':
                        invalid.append(dict(invalid[-1], id='draft', position=4,
                                            role='push button', name='Resume draft'))
                    elif fault == 'populated':
                        invalid.append(dict(invalid[-1], id='open-goal', position=4, role='push button',
                                            name='Open goal, Earlier synthetic goal, Most recent goal'))
                    stages = {
                        'first observation': [],
                        'before first Tab': [unfocused],
                        'after first Tab': [unfocused, unfocused],
                        'before Return': [settled, settled],
                    }
                    app = self.fresh_start([settled, settled, *stages[at], invalid, settled, settled])
                    with patch.object(workspace.time, 'monotonic', return_value=0):
                        workspace.Window.ready_ordinary(app, empty_today=True)
                    app.active = Mock()
                    journey = cv.Journey(app, Mock())
                    with (patch.object(cv, 'command', return_value='42') as command,
                          patch.object(cv.time, 'sleep'),
                          self.assertRaises(cv.WindowFailure)):
                        journey.activate('Create a goal')
                    keys = [entry.args[-1] for entry in command.call_args_list if entry.args[:2] == ('xdotool', 'key')]
                    self.assertEqual(keys, ['Tab'] if at == 'after first Tab' else [])
                    self.assertIsNotNone(journey.starting_document_path)

    def test_initial_create_can_tab_to_the_admitted_action_before_return(self):
        settled, unfocused = self.empty_today_rows(), self.empty_today_rows()
        unfocused[5]['states'].discard('FOCUSED')
        unfocused[6]['states'].add('FOCUSED')
        app = self.fresh_start([settled, settled, unfocused, unfocused, settled, settled])
        with patch.object(workspace.time, 'monotonic', return_value=0):
            workspace.Window.ready_ordinary(app, empty_today=True)
        app.active = Mock()
        journey = cv.Journey(app, Mock())
        with patch.object(cv, 'command', return_value='42') as command, patch.object(cv.time, 'sleep'):
            journey.activate('Create a goal')
        self.assertEqual([entry.args[-1] for entry in command.call_args_list if entry.args[:2] == ('xdotool', 'key')],
                         ['Tab', 'Return'])
        self.assertIsNone(journey.starting_document_path)

    def test_create_releases_the_starting_document_only_after_return_and_later_sessions_have_no_pin(self):
        settled, replacement = self.empty_today_rows(), self.replacement_today_document()
        app = self.fresh_start([settled] * 5 + [replacement])
        with patch.object(workspace.time, 'monotonic', return_value=0):
            workspace.Window.ready_ordinary(app, empty_today=True)
        app.active = Mock()
        journey = cv.Journey(app, Mock())
        with patch.object(cv, 'command', return_value='42') as command:
            journey.activate('Create a goal')
            self.assertEqual([entry.args[:2] for entry in command.call_args_list],
                             [('xdotool', 'getwindowfocus'), ('xdotool', 'key')])
            self.assertEqual(command.call_args.args[-1], 'Return')
        self.assertEqual(journey.snapshot()[0], replacement)

        later = self.fresh_start([settled, replacement])
        with patch.object(workspace.time, 'monotonic', return_value=0):
            workspace.Window.ready_ordinary(later)
        self.assertEqual(cv.Journey(later, Mock()).snapshot()[0], replacement)

    def test_x_keyboard_ownership_remains_required_before_each_input(self):
        app = SimpleNamespace(window='0x002a', active=Mock())
        journey = cv.Journey(app, Mock())
        with patch.object(cv, 'command', return_value='43') as command:
            with self.assertRaisesRegex(cv.WindowFailure, '^campaign-keyboard$'):
                journey.key('Return')
            command.assert_called_once_with('xdotool', 'getwindowfocus', reason='campaign-keyboard')
        app.active.assert_called_once_with()
        with patch.object(cv, 'command', side_effect=['42', '']) as command:
            journey.key('Return')
            self.assertEqual([entry.args[:2] for entry in command.call_args_list], [('xdotool', 'getwindowfocus'), ('xdotool', 'key')])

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

    @staticmethod
    def numbered_passages():
        expected = [(f'Saved words {number}', f'Profile fact {number}') for number in range(1, 11)]
        tree = [dict(row('list', None, 'list'), pid=84, child_count=len(expected))]
        for number, (words, caption) in enumerate(expected, 1):
            item = f'item{number}'
            tree.append(dict(row(item, 'list', 'list item', position=number - 1), pid=84, child_count=3))
            leaves = [
                row(f'marker{number}', item, 'text', text=f'{number}. '),
                row(f'words{number}', item, 'paragraph', text=words, position=1),
                row(f'caption{number}', item, 'paragraph', text=caption, position=2),
            ]
            if number == 10:
                for leaf in leaves:
                    leaf['states'] = {'VISIBLE'}
                    leaf['rect'] = None
            tree.extend(dict(leaf, pid=84, child_count=0) for leaf in leaves)
        return tree, expected

    def test_exact_native_list_ordinals_leave_the_original_words_and_sources_separate(self):
        tree, expected = self.numbered_passages()
        groups = cv.paragraph_groups(tree, tree[0], expected)
        self.assertEqual([[node['id'] for node in group] for group in groups],
                         [[f'words{number}', f'caption{number}'] for number in range(1, 11)])

    def test_native_list_ordinal_requires_three_exact_direct_leaves(self):
        tree, expected = self.numbered_passages()
        mutations = [
            ('wrong ordinal', 'marker10', {'text': '9. '}),
            ('leading zero', 'marker10', {'text': '010. '}),
            ('non-ASCII digits', 'marker10', {'text': '１０. '}),
            ('missing full stop', 'marker10', {'text': '10 '}),
            ('two spaces', 'marker10', {'text': '10.  '}),
            ('tab', 'marker10', {'text': '10.\t'}),
            ('nonbreaking space', 'marker10', {'text': '10.\u00a0'}),
            ('accessible name', 'marker10', {'name': '10. '}),
            ('non-text role', 'marker10', {'role': 'static', 'native_role': 'static'}),
            ('projected role alias', 'marker10', {'native_role': 'list marker'}),
            ('reordered sibling', 'marker10', {'position': 1}),
            ('unreported direct leaf', 'item10', {'child_count': 2}),
            ('extra unobserved child', 'item10', {'child_count': 4}),
            ('marker with child', 'marker10', {'child_count': 1}),
            ('caption with child', 'caption10', {'child_count': 1}),
            ('foreign process', 'words10', {'pid': 42}),
            ('stale actual owner', 'marker10', {'actual_parent': 'item9'}),
            ('stale logical owner', 'caption10', {'parent': 'item9'}),
            ('hidden ordinal', 'marker10', {'states': set()}),
            ('editable words', 'words10', {'states': {'VISIBLE', 'EDITABLE'}}),
            ('actionable caption', 'caption10', {'role': 'push button', 'native_role': 'push button'}),
            ('source substituted', 'caption10', {'text': 'Profile fact 9'}),
            ('source has competing value', 'caption10', {'name': 'Profile fact 9'}),
        ]
        for label, key, change in mutations:
            with self.subTest(label=label), self.assertRaisesRegex(cv.WindowFailure, '^campaign-comparison$'):
                cv.paragraph_groups([dict(node, **change) if node['id'] == key else node for node in tree],
                                    tree[0], expected)

        item, marker, words, caption = tree[-4:]
        extra_rows = [
            ('intervening text', dict(marker, id='extra', text='Unrelated passage')),
            ('duplicate marker', dict(marker, id='extra')),
            ('competing caption', dict(caption, id='extra', text='Profile fact 9')),
            ('hidden sibling', dict(marker, id='extra', text='', states=set())),
        ]
        for label, extra in extra_rows:
            with self.subTest(label=label), self.assertRaisesRegex(cv.WindowFailure, '^campaign-comparison$'):
                cv.paragraph_groups([*tree[:-4], dict(item, child_count=4), marker,
                                     dict(extra, position=1), dict(words, position=2), dict(caption, position=3)],
                                    tree[0], expected)
        with self.subTest('marker after words'), self.assertRaisesRegex(cv.WindowFailure, '^campaign-comparison$'):
            cv.paragraph_groups([*tree[:-3], dict(words, position=0), dict(marker, position=1), caption],
                                tree[0], expected)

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

    @staticmethod
    def draft_comparison_rows():
        facts = tuple({'id': f'fact-{n}', 'revision': f'revision-{n}', 'contribution': words, 'source': source}
                      for n, (words, source) in enumerate(cv.FACTS, 1))
        order = [{'id': fact['id'], 'revision': fact['revision']} for fact in facts]
        file = SimpleNamespace(document=SimpleNamespace(version='original-version'),
                               original_revision={'ordinal': 1, 'order': order},
                               later_revision={'ordinal': 2, 'order': list(reversed(order))})
        summary = '2 sections changed · Revision 2'
        rows = [row('root', None, 'section'), row('draft', 'root', 'section'),
                row('close', 'draft', 'push button', cv.action_label('Close comparison', file.document.version),
                    states=cv.AVAILABLE), row('group', 'draft', 'panel', summary,
                    states={'FOCUSED', 'FOCUSABLE'}), row('summary', 'group', 'paragraph', text=summary),
                row('version', 'group', 'paragraph', text='Saved Word · CV variant.docx · Version original-version'),
                row('scope', 'group', 'paragraph', text='Only saved text and order are compared. Unsaved edits and page layout are excluded.')]
        rows[3]['label_ids'] = ('summary',)
        for number, fact in enumerate(facts):
            block = f'block-{number}'
            rows.extend([row(block, 'group', 'section'), row(f'kind-{number}', block, 'heading', 'Order changed'),
                         row(f'old-{number}', block, 'section'), row(f'old-label-{number}', f'old-{number}', 'text', text=f'Saved Word · Paragraph {number+2}'),
                         row(f'old-words-{number}', f'old-{number}', 'paragraph', text=fact['contribution']),
                         row(f'new-{number}', block, 'section'), row(f'new-label-{number}', f'new-{number}', 'text', text=f'Current draft · Paragraph {3-number}'),
                         row(f'new-words-{number}', f'new-{number}', 'paragraph', text=fact['contribution'])])
        return rows, file, SimpleNamespace(facts=facts)

    def test_draft_comparison_requires_both_reversed_sections_and_original_version(self):
        rows, file, inputs = self.draft_comparison_rows()
        groups = cv.draft_comparison_groups(rows, file, inputs)
        ids = {node['id'] for group in groups for node in group}
        self.assertTrue({'summary', 'version', 'scope', 'kind-0', 'kind-1', 'old-label-0', 'old-label-1',
                         'new-label-0', 'new-label-1', 'old-words-0', 'old-words-1', 'new-words-0', 'new-words-1'} <= ids)
        for key, change in [('summary', {'text': '1 section changed · Revision 2'}),
                            ('version', {'text': 'Saved Word · CV variant.docx · Version peer'}),
                            ('new-label-0', {'text': 'Current draft · Paragraph 2'}),
                            ('new-words-0', {'text': inputs.facts[1]['contribution']}),
                            ('kind-0', {'name': 'Wording changed'}),
                            ('new-words-1', {'parent': 'root'}),
                            ('new-words-1', {'states': {'VISIBLE', 'EDITABLE'}}),
                            ('group', {'label_ids': ('version',)}),
                            ('close', {'parent': 'root'}),
                            ('close', {'name': cv.action_label('Close comparison', 'peer')})]:
            with self.subTest(key=key, change=change):
                broken = [dict(item, **change) if item['id'] == key else item for item in rows]
                with self.assertRaises(cv.WindowFailure):
                    cv.draft_comparison_groups(broken, file, inputs)
        for broken in (rows[:-1], rows + [row('extra', 'block-1', 'paragraph', text='Unattributed wording')],
                       rows + [row('extra', 'group', 'heading', 'Order changed')]):
            with self.assertRaises(cv.WindowFailure):
                cv.draft_comparison_groups(broken, file, inputs)

    def test_draft_result_structure_can_be_read_while_its_close_is_below_or_above_view(self):
        rows, file, inputs = self.draft_comparison_rows()
        rows[2] = dict(rows[2], states=rows[2]['states'] - {'SHOWING'})
        self.assertTrue(cv.draft_comparison_groups(rows, file, inputs))

    def test_return_requires_same_visible_comparison_control_without_keyboard_navigation(self):
        rows, file, _ = self.draft_comparison_rows()
        label = cv.action_label('Compare with current draft', file.document.version)
        node = row('compare', 'draft', 'push button', label, states=cv.AVAILABLE | {'FOCUSED'})
        view = (0, 0, 960, 700)
        base = rows[:2] + [node]
        self.assertTrue(cv.draft_comparison_returned(base, view, file))
        for broken in (base + [rows[3]], base + [row('orphan', 'draft', 'heading', 'Order changed')],
                       base + [row('orphan', 'draft', 'text', 'Current draft · Paragraph 3')],
                       base[:-1] + [dict(node, states=cv.AVAILABLE)],
                       base[:-1] + [dict(node, name=cv.action_label('Compare with current draft', 'peer'))],
                       base[:-1] + [dict(node, rect=(5, 800, 50, 20))]):
            self.assertFalse(cv.draft_comparison_returned(broken, view, file))

    def test_cold_comparison_opens_and_closes_without_replacing_approved_text(self):
        rows, file, inputs = self.draft_comparison_rows()
        actor, workspace = Mock(), Mock()
        workspace.snapshot.return_value = 'same native originals'
        def activate(*args, **kwargs):
            if 'witness' in kwargs:
                kwargs['witness'](rows, rows[2], (0, 0, 960, 700))
        actor.activate.side_effect = activate
        with patch.object(cv, 'comparison_groups', return_value=[[rows[4]]]):
            cv.compare_current_draft(actor, workspace, file, inputs)
        labels = [call.args[0] for call in actor.activate.call_args_list]
        self.assertEqual(labels, [cv.action_label('Compare with current draft', file.document.version),
                                  cv.action_label('Close comparison', file.document.version)])
        self.assertEqual([call.args[0] for call in actor.mark.call_args_list],
                         ['cold-draft-comparison-confirmed', 'cold-draft-comparison-closed'])
        self.assertTrue(actor.wait.called)
        self.assertGreaterEqual(actor.scan.call_count, 2)
        actor.key.assert_not_called()

    def test_after_the_focused_compare_return_approved_text_closes_in_forward_order(self):
        _, file, inputs = self.draft_comparison_rows()
        file.document.operation = 'original-review'
        file.document.digest = 'a' * 64
        actor, workspace = Mock(), Mock()
        workspace.snapshot.return_value = 'same native originals'
        with patch.object(cv, 'open_goal'), patch.object(cv, 'inspect_and_compare') as approved, \
                patch.object(cv, 'compare_current_draft') as compared, patch.object(cv, 'check_record'):
            cv.cold_history(actor, workspace, file, inputs)
        approved.assert_called_once_with(actor, file, inputs, 'cold', keep_open=True)
        compared.assert_called_once_with(actor, workspace, file, inputs)
        matching = [call for call in actor.activate.call_args_list
                    if call.args[0] == cv.action_label('Back to file check', file.document.version)]
        self.assertEqual(len(matching), 1)
        self.assertFalse(matching[0].kwargs.get('reverse', False))

    def test_cold_history_finds_the_named_row_by_the_full_review_reference_beside_it(self):
        version, review = '00000000-0000-4000-8000-000000000010', '00000000-0000-4000-8000-000000000011'
        document = SimpleNamespace(version=version, operation=review, digest='a' * 64)
        name = f'Open CV review · {cv.ROLE} · File recorded · Version ending 0010 · CV variant.docx'
        lines = [f'File version {version}', f'Review ID {review}', f'CV variant · {cv.ROLE}',
                 'Filename CV variant.docx', 'Source greenhouse / synthetic / 42']

        def history_row(key, name=name, lines=lines):
            return [row(key, None, 'list item'), row(key + '-open', key, 'push button', name),
                    *(row(f'{key}-{index}', key, 'paragraph', text=line) for index, line in enumerate(lines))]

        actor, workspace = Mock(), Mock()
        workspace.snapshot.return_value = 'same native originals'
        with patch.object(cv, 'open_goal'), patch.object(cv, 'inspect_and_compare'), \
                patch.object(cv, 'compare_current_draft'), patch.object(cv, 'check_record'):
            cv.cold_history(actor, workspace, SimpleNamespace(document=document), Mock())
        selector = next(call.kwargs['selector'] for call in actor.activate.call_args_list if 'selector' in call.kwargs)
        rows = history_row('other', name.replace('0010', '0015'),
                           [line.replace(review, version) for line in lines]) + history_row('exact')
        self.assertEqual([item['id'] for item in selector(rows)], ['exact-open'])
        for position in range(len(lines)):
            changed = [*lines[:position], lines[position] + '0', *lines[position + 1:]]
            self.assertEqual(selector(history_row('changed', lines=changed) + history_row('beside', 'Another')), [])
        with self.assertRaises(cv.WindowFailure):
            selector(history_row('first') + history_row('second'))

    def test_draft_entry_refusal_survives_timeout_and_preserves_a_real_window_failure(self):
        journey = cv.Journey(Mock(), Mock())
        reason = 'campaign-draft-material-arrival'
        journey.snapshot = Mock(return_value=([], (0, 0, 960, 700)))
        with patch.object(cv.time, 'monotonic', side_effect=[0, 0, 16]), patch.object(cv.time, 'sleep'):
            with self.assertRaises(workspace.WindowFailure) as timeout:
                journey.wait(lambda tree, view: False, reason)
        self.assertEqual(timeout.exception.reason, reason)
        self.assertEqual(workspace.WindowFailure(reason).reason, 'window-identity')

        journey.snapshot.side_effect = workspace.WindowFailure('window-identity')
        with self.assertRaises(workspace.WindowFailure) as lost:
            journey.wait(lambda tree, view: False, reason)
        self.assertEqual(lost.exception.reason, 'window-identity')

    def test_packet_entry_requires_a_unique_enabled_button_inside_the_original_section(self):
        action = 'Prepare a document from confirmed facts'
        rows = [row('document', None, 'document web'),
                row('packet', 'document', 'section'),
                row('heading', 'packet', 'heading', 'Prepare documents'),
                row('intro', 'packet', 'paragraph', text=cv.PACKET_INTRO, position=1),
                row('prepare', 'packet', 'push button', action, states=cv.AVAILABLE, position=2)]
        self.assertEqual(cv.ready_packet_entry(rows), [rows[-1]])
        for controls in (rows[:-1], [*rows[:-1], dict(rows[-1], states={'VISIBLE', 'SHOWING', 'FOCUSABLE'})],
                         [*rows[:-1], dict(rows[-1], parent='document')],
                         [*rows, dict(rows[-1], id='duplicate', position=3)]):
            with self.subTest(controls=len(controls)), self.assertRaises(cv.WindowFailure) as failure:
                cv.ready_packet_entry(controls)
            self.assertEqual(failure.exception.reason, 'campaign-draft-packet-control')

    def test_packet_focus_refuses_replaced_control_or_document_before_return(self):
        rows = [row('document', None, 'document web'),
                row('packet', 'document', 'section'),
                row('heading', 'packet', 'heading', 'Prepare documents'),
                row('intro', 'packet', 'paragraph', text=cv.PACKET_INTRO, position=1),
                row('prepare', 'packet', 'push button', cv.PREPARE_MATERIAL,
                    states=cv.AVAILABLE | {'FOCUSED'}, position=2)]
        base = [dict(item, pid=42) for item in rows]
        view = (0, 0, 960, 700)
        for changes in ({'prepare': {'id': 'new'}},
                        {'document': {'id': 'other'}, 'packet': {'parent': 'other', 'actual_parent': 'other'}},
                        {'prepare': {'states': {'VISIBLE', 'SHOWING', 'FOCUSED'}}}, {}):
            with self.subTest(changes=changes):
                changed = [dict(item, **changes.get(item['id'], {})) for item in base]
                journey = cv.Journey(Mock(), Mock())
                journey.snapshot = Mock(side_effect=[(base, view), (base, view), (changed, view)])
                journey.key = Mock()
                activation = lambda: journey.activate(
                    cv.PREPARE_MATERIAL, 'campaign-draft-packet-control', selector=cv.ready_packet_entry,
                    retain=True, focus_reason='campaign-draft-packet-focus')
                if changes:
                    with self.assertRaises(cv.WindowFailure) as failure:
                        activation()
                    self.assertEqual(failure.exception.reason, 'campaign-draft-packet-focus')
                    journey.key.assert_not_called()
                else:
                    activation()
                    journey.key.assert_called_once_with('Return')

    def test_review_verifies_the_opportunity_and_each_fact_in_order_in_one_section(self):
        facts = tuple({'contribution': words, 'source': source, 'revision': f'revision-{n}'}
                      for n, (words, source) in enumerate(cv.FACTS))
        inputs = SimpleNamespace(facts=facts)
        expected = [f'{cv.ROLE} · greenhouse / synthetic / 42',
                    'Document language: en. Selected text is not translated.', cv.ROLE, 'Verified opportunity']
        for fact in facts:
            expected.extend([fact['contribution'], f"Confirmed fact · {fact['source']} · Revision {fact['revision']}"])
        rows = [row('document', None, 'document web'), row('area', 'document', 'section'),
                row('review', 'area', 'heading', 'Review draft text'),
                *[row(str(n), 'area', 'paragraph', text=text, position=n + 1) for n, text in enumerate(expected)]]
        self.assertEqual([group[0] for group in cv.material_review_groups(rows, inputs)], rows[2:])
        for broken in (rows[:5] + rows[6:], rows[:5] + [dict(rows[5], parent='document')] + rows[6:],
                       rows[:-2] + list(reversed(rows[-2:]))):
            with self.subTest(broken=len(broken)), self.assertRaises(cv.WindowFailure) as failure:
                cv.material_review_groups(broken, inputs)
            self.assertEqual(failure.exception.reason, 'campaign-draft-review-evidence')

    def takeover_review_rows(self):
        facts = tuple({'contribution': words, 'source': source, 'revision': f'revision-{n}'}
                      for n, (words, source) in enumerate(cv.FACTS))
        inputs = SimpleNamespace(facts=facts)
        expected = [f'{cv.ROLE} · greenhouse / synthetic / 42',
                    'Document language: en. Selected text is not translated.', cv.ROLE, 'Verified opportunity']
        for fact in facts:
            expected.extend([fact['contribution'], f"Confirmed fact · {fact['source']} · Revision {fact['revision']}"])
        expected.extend(['Review ID: 12345678-1234-4234-8234-123456789abc',
                         'Check the wording and sources. This text review does not preview the Word document layout.'])
        rows = [row('document', None, 'document web'), row('area', 'document', 'section'),
                row('review', 'area', 'heading', 'Review draft text'),
                *[row(str(n), 'area', 'paragraph', text=text, position=n + 1) for n, text in enumerate(expected)],
                row('takeover', 'area', 'push button', 'Take over editing', states=cv.AVAILABLE, position=len(expected) + 1)]
        return inputs, [dict(item, pid=42) for item in rows]

    def preparing_choices(self, loading=False):
        inputs, _ = self.takeover_review_rows()
        tree = [row('document', None, 'document web'), row('area', 'document', 'section'),
                row('title', 'area', 'heading', 'Prepare a document'),
                row('form', 'area', 'section', position=1),
                row('form-heading', 'form', 'heading', cv.MATERIAL_FORM)]
        if loading:
            tree.append(row('progress', 'form', 'paragraph', text='Loading confirmed facts and saved sources…'))
        def choice(key, name, role):
            label = row('label-' + key, 'form', 'label', name, position=len(tree))
            states = set() if loading else cv.AVAILABLE.copy()
            if role == 'entry' and not loading:
                states.add('EDITABLE')
            control = row(key, 'form', role, name, states=states, position=len(tree) + 1)
            control['label_ids'] = (label['id'],)
            tree.extend((label, control))
            return control
        choice('language', cv.LANGUAGE, 'entry')
        choice('type', 'Document type', 'combo box')['selection'] = {'Cover letter'}
        if not loading:
            for index, fact in enumerate(inputs.facts):
                choice('fact' + str(index), f"{fact['contribution']} · Source: {fact['source']}", 'check box')
        tree.append(row('review', 'form', 'push button', 'Review draft text',
                        states={'FOCUSABLE'}, position=len(tree)))
        return inputs, tree

    def test_enter_material_only_after_enabled_choice_and_two_exact_original_facts(self):
        inputs, loading = self.preparing_choices(loading=True)
        _, ready = self.preparing_choices()
        view = (0, 0, 960, 700)
        actor = cv.Journey(Mock(), Mock())
        actor.snapshot = Mock(side_effect=[(loading, view), (ready, view)])
        actor.key = Mock()
        with patch.object(cv.time, 'sleep'), patch.object(cv, 'command') as command:
            first = actor.material_entry(inputs)
            self.assertEqual(first, (ready, view))
            actor.scan(lambda rows: cv.material_form(rows, inputs), 'campaign-draft-material-arrival', first=first)
        self.assertEqual(actor.snapshot.call_count, 2)
        actor.key.assert_not_called()
        command.assert_not_called()

    def test_material_input_does_not_wait_through_contradiction_or_replay_a_failed_tree(self):
        inputs, ready = self.preparing_choices()
        _, loading = self.preparing_choices(loading=True)
        view = (0, 0, 960, 700)
        def change(key, **updates):
            return [dict(item, **updates) if item['id'] == key else item for item in ready]
        for rows in (ready[:-3] + ready[-1:], ready + [dict(ready[-2], id='another')],
                     change('fact0', parent='area'), change('fact0', states={'VISIBLE'}),
                     change('fact0', states=cv.AVAILABLE | {'CHECKED'}),
                     change('type', selection={'CV variant'}), change('language', text='wrong'),
                     change('language', states={'VISIBLE', 'EDITABLE'}), change('review', states=cv.AVAILABLE),
                     [*ready[:-5], *ready[-3:-1], *ready[-5:-3], ready[-1]],
                     [*ready, loading[5]], [dict(r, parent='area') if r['id'] == 'progress' else r for r in loading]):
            actor = cv.Journey(Mock(), Mock())
            actor.snapshot = Mock(side_effect=[(rows, view), (ready, view)])
            with self.subTest(length=len(rows)), self.assertRaises(cv.WindowFailure) as failure:
                actor.material_entry(inputs)
            self.assertEqual(failure.exception.reason, 'campaign-draft-material-arrival')
            self.assertEqual(actor.snapshot.call_count, 1)
        actor = cv.Journey(Mock(), Mock())
        actor.snapshot = Mock(side_effect=[cv.WindowFailure('campaign-tree'), (ready, view)])
        with self.assertRaises(cv.WindowFailure) as failure:
            cv.review_material(actor, inputs)
        self.assertEqual(failure.exception.reason, 'campaign-draft-form-tree')
        self.assertEqual(actor.snapshot.call_count, 1)

    def test_form_wait_has_one_deadline_and_preserves_a_disputed_identity(self):
        inputs, loading = self.preparing_choices(loading=True)
        view = (0, 0, 960, 700)
        actor = cv.Journey(Mock(), Mock())
        actor.snapshot = Mock(return_value=(loading, view))
        with patch.object(cv.time, 'monotonic', side_effect=[0, 1, 16]), patch.object(cv.time, 'sleep'), \
             self.assertRaises(cv.WindowFailure) as refused:
            actor.material_entry(inputs)
        self.assertEqual(refused.exception.reason, 'campaign-draft-material-arrival')
        self.assertEqual(actor.snapshot.call_count, 1)
        for stage in ('packet', 'form', 'review', 'takeover'):
            with self.subTest(stage=stage), self.assertRaises(cv.WindowFailure) as tree:
                with cv.draft_tree(stage):
                    raise cv.WindowFailure('campaign-tree')
            self.assertEqual(tree.exception.reason, 'campaign-draft-' + stage + '-tree')
            with self.assertRaisesRegex(cv.WindowFailure, '^window-identity$'):
                with cv.draft_tree(stage):
                    raise cv.WindowFailure('window-identity')

    def test_compact_review_reveals_takeover_below_the_last_fact_without_activating(self):
        inputs, visible = self.takeover_review_rows()
        target = visible[-1]
        clipped = [*visible[:-1], dict(target, rect=(5, 720, 140, 25), states=target['states'] - {'SHOWING'})]
        view = (0, 0, 960, 700)
        actor = cv.Journey(Mock(), Mock())
        actor.snapshot = Mock(side_effect=[(clipped, view), (clipped, view), (visible, view)])
        actor.owned_keyboard = Mock()
        actor.key = Mock()
        with patch.object(cv, 'command') as scroll, patch.object(cv.time, 'sleep'):
            actor.scan(lambda tree: cv.review_takeover_groups(tree, inputs),
                       'campaign-draft-takeover-position', settle_last=True)
        scroll.assert_called_once()
        actor.key.assert_not_called()

    def test_review_takeover_refuses_an_unrelated_missing_or_disabled_control(self):
        inputs, rows = self.takeover_review_rows()
        for change, reason in (
                (rows[:-1], 'campaign-draft-takeover-control'),
                ([*rows[:-1], dict(rows[-1], states={'VISIBLE', 'SHOWING', 'FOCUSABLE'})],
                 'campaign-draft-takeover-held'),
                ([*rows[:-1], dict(rows[-1], name='Check saved CV draft status')],
                 'campaign-draft-takeover-held'),
                ([*rows[:-1], dict(rows[-1], parent='document')], 'campaign-draft-takeover-review'),
                ([item for item in rows if not item['text'].startswith('Review ID:')],
                 'campaign-draft-takeover-review')):
            with self.subTest(reason=reason), self.assertRaises(cv.WindowFailure) as failure:
                cv.review_takeover_groups(change, inputs)
            self.assertEqual(failure.exception.reason, reason)

    def test_review_takeover_holds_the_scanned_identity_at_native_focus_handoff(self):
        inputs, initial = self.takeover_review_rows()
        for replacement in ('review-id', 'button'):
            with self.subTest(replacement=replacement):
                actor = Mock()

                def scan(proof, reason, **options):
                    if reason == 'campaign-draft-takeover-position':
                        self.assertTrue(options['settle_last'])
                        proof(initial)

                def activate(name, reason, **options):
                    if name != 'Take over editing':
                        return
                    changed = [dict(item) for item in initial]
                    if replacement == 'review-id':
                        next(item for item in changed if item['text'].startswith('Review ID:'))['text'] = (
                            'Review ID: 12345678-1234-4234-8234-123456789abd')
                    else:
                        changed[-1]['id'] = 'another-takeover'
                    options['selector'](changed)
                    self.fail('a changed proof reached the takeover action')

                actor.scan.side_effect = scan
                actor.activate.side_effect = activate
                with self.assertRaises(cv.WindowFailure) as failure:
                    cv.review_material(actor, inputs)
                self.assertEqual(failure.exception.reason, 'campaign-draft-takeover-review')
                actor.read.assert_not_called()
                actor.mark.assert_not_called()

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
        language = ('text', ('Document language (language code, for example en or fr-CH)', 'en'),
                    {'heading': 'Choose what to include'})
        self.assertIn(language, actor.calls)
        self.assertLess(actor.calls.index(language), next(index for index, call in enumerate(actor.calls)
                                                           if call[0] == 'activate' and call[1][0] == 'Review draft text'))
        review = next(call for call in actor.calls if call[0] == 'activate' and call[1][0] == 'Review draft text')
        self.assertTrue(review[2]['retain'])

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



class PostDraftTreeDiagnostics(unittest.TestCase):
    def test_acquisition_failure_has_a_closed_reason_and_never_acts(self):
        app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(
            side_effect=cv.WindowFailure('campaign-draft-tree-recheck-content')))
        journey = cv.Journey(app, Mock())
        journey.after_draft = True
        with patch.object(cv, 'command') as command, self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-tree-recheck-content$'):
            journey.wait(lambda *_: self.fail('Incomplete acquisition reached the consumer'), 'campaign-draft')
        command.assert_not_called()
        app.snapshot.assert_called_once_with(today=True, interactive=True, interactive_diagnostics=True)

    def test_distinguishes_acquisition_projection_and_pinned_document(self):
        app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(side_effect=cv.WindowFailure('today-tree')))
        journey = cv.Journey(app, Mock())
        journey.after_draft = True
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-tree-acquisition$'):
            journey.snapshot()
        app.snapshot.side_effect = None
        app.snapshot.return_value = ([], (0, 0, 100, 100))
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-tree-projection$'):
            journey.snapshot()
        owned = KeyboardEvidence
        rows = owned().owned_rows()
        app.snapshot.return_value = (rows, (0, 0, 100, 100))
        journey.starting_document_path = ('foreign-document',)
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-tree-document$'):
            journey.snapshot()


class ArrivalNode:
    def __init__(self, role, name='', parent=None, pid=84, states=()):
        self.role, self.name, self.parent, self.pid = role, name, parent, pid
        self.children = []
        self.states = {'VISIBLE', 'SHOWING', *states}
        if parent is not None:
            parent.children.append(self)
        self.registration = parent.registration if parent is not None else self

    @property
    def childCount(self):
        return len(self.children)

    def getChildAtIndex(self, index):
        return self.children[index]

    def get_index_in_parent(self):
        return -1 if self.parent is None else self.parent.children.index(self)

    def getRoleName(self):
        return self.role

    def get_parent(self):
        return self.parent

    def get_process_id(self):
        return self.pid

    def getApplication(self):
        return self.registration

    def getState(self):
        return SimpleNamespace(contains=self.states.__contains__)

    def clear_cache(self):
        pass

    def queryText(self):
        raise NotImplementedError


class ArrivalValue:
    def __init__(self, value):
        self.value = value

    def get_value(self):
        return self.value


@unittest.skipUnless(sys.platform == 'linux', 'The installed keyboard actor uses Linux accessibility.')
class OriginalDraftArrival(unittest.TestCase):
    reviewed = 'Save this document Reviewed revision 1. File not yet saved.'
    version = '12345678-1234-4234-8234-123456789abc'

    def fixture(self, *, flat_editor=False, flat_file=False):
        events = deque()
        context = SimpleNamespace(pending=lambda: bool(events), iteration=lambda _: events.popleft()())
        listener = SimpleNamespace(register_with_app=Mock(return_value=True), deregister=Mock(return_value=True))
        acquire = Mock(return_value=listener)
        atspi = SimpleNamespace(EventListener=SimpleNamespace(new=acquire), Accessible=ArrivalNode)
        at = SimpleNamespace(**{f'STATE_{value}': value for value in cv.AVAILABLE | {'FOCUSED', 'DEFUNCT'}})
        host = ArrivalNode('application', pid=42)
        frame = ArrivalNode('frame', parent=host, pid=42)
        doc = ArrivalNode('document web', parent=frame)
        worker = ArrivalNode('application')
        doc.registration = worker
        draft = doc if flat_editor else ArrivalNode('section', parent=doc)
        ArrivalNode('heading', 'Campaign CV draft', draft)
        earlier_status = ArrivalNode('paragraph', 'A previous editor status', draft)
        editor = draft if flat_file else ArrivalNode('section', parent=draft)
        ArrivalNode('heading', 'CV file', editor)
        activation = ArrivalNode('push button', 'Review CV file', editor, states={'FOCUSED', *cv.AVAILABLE})

        def projection(node=host):
            data = dict(row(node, node.parent, node.role, name=node.name, states=node.states,
                            position=max(0, node.get_index_in_parent())), pid=node.pid, child_count=node.childCount)
            return [data, *(item for child in node.children for item in projection(child))]

        tree = projection()
        app = SimpleNamespace(process=SimpleNamespace(pid=42), active=Mock(), window='0x12')
        journey = cv.Journey(app, Mock())
        journey.after_draft = True
        journey.starting_document_path = cv.campaign_document_path(tree)
        journey.snapshot = Mock(return_value=(tree, (0, 0, 100, 100)))
        journey.focus = Mock(return_value=tree[-1])
        journey.key = Mock()
        return SimpleNamespace(
            events=events, context=context, listener=listener, acquire=acquire, tree=tree, journey=journey,
            api=(atspi, context, at, ArrivalValue), doc=doc, activation=activation, editor=editor, worker=worker,
            draft=draft, earlier_status=earlier_status, projection=projection,
        )

    def replace_section(self, fixture):
        old = fixture.draft.children.pop()
        self.assertIs(old, fixture.editor)
        old.parent = None
        fixture.editor = ArrivalNode('section', parent=fixture.draft)
        ArrivalNode('heading', 'CV file', fixture.editor)
        return fixture.editor

    @staticmethod
    def event(fixture, source, kind='object:state-changed:focused', child=None):
        callback, data = fixture.acquire.call_args.args
        callback(SimpleNamespace(type=kind, source=source, detail1=1, any_data=child), data)

    def activate(self, fixture, stage='review'):
        start = fixture.activation.name
        with (patch.object(cv, 'native_arrival_api', return_value=fixture.api),
              patch.object(cv, 'belongs', side_effect=lambda pid, owner: owner == 42 and pid in (42, 84))):
            return fixture.journey.activate(start, retain=False, verified=True, arrival=stage)

    @contextmanager
    def clock(self, after_first_sleep=None):
        tick = [0.0]
        def sleep(amount):
            first = tick[0] == 0
            tick[0] += amount
            if first and after_first_sleep is not None:
                after_first_sleep()
        with (patch.object(cv.time, 'monotonic', side_effect=lambda: tick[0]),
              patch.object(cv.time, 'sleep', side_effect=sleep)):
            yield tick

    def test_immediate_review_and_deferred_saved_section_each_require_one_return(self):
        for stage in ('review', 'save'):
            with self.subTest(stage=stage):
                fixture = self.fixture()
                if stage == 'save':
                    fixture.activation.name = self.reviewed
                    fixture.tree[-1]['name'] = self.reviewed

                def key(_):
                    if stage == 'review':
                        button = ArrivalNode('push button', self.reviewed, fixture.editor, states={'FOCUSED', *cv.AVAILABLE})
                        self.event(fixture, button)
                    else:
                        section = self.replace_section(fixture)
                        waiting = ArrivalNode('push button', 'Check this file save', section, states={'FOCUSED', *cv.AVAILABLE})
                        saved = ArrivalNode('grouping', f'CV variant.docx Saved file version {self.version} Revision 1 · 42 bytes',
                                            section, states={'FOCUSED'})
                        fixture.events.append(lambda: self.event(fixture, waiting))
                        fixture.events.append(lambda: self.event(fixture, fixture.draft, 'object:children-changed:add', section))
                        fixture.events.append(lambda: self.event(fixture, saved))

                fixture.journey.key.side_effect = key
                deadline = self.activate(fixture, stage)
                self.assertGreater(deadline, cv.time.monotonic())
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.journey.after_draft, stage)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)
                registered = fixture.listener.register_with_app.call_args_list
                self.assertTrue(registered)
                self.assertTrue(all(call.args[-1] is fixture.worker for call in registered))
                self.assertEqual(fixture.listener.deregister.call_count, len(registered))

    def test_stale_focus_and_wrong_owned_document_never_prove_arrival(self):
        for problem, detail in (('stale', 'no-signal-timeout'), ('wrong document', 'document'),
                                ('changed owner', 'owner'), ('competing', 'conflict')):
            with self.subTest(problem=problem):
                fixture = self.fixture()
                stale = ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)
                fixture.events.append(lambda: self.event(fixture, stale))

                def key(_):
                    if problem == 'stale':
                        self.event(fixture, stale)
                    elif problem == 'wrong document':
                        foreign = ArrivalNode('document web', parent=fixture.doc.parent)
                        foreign.registration = fixture.worker
                        self.event(fixture, ArrivalNode('push button', self.reviewed, foreign, states=cv.AVAILABLE))
                    elif problem == 'changed owner':
                        self.event(fixture, ArrivalNode('push button', self.reviewed, fixture.editor, pid=86, states=cv.AVAILABLE))
                    else:
                        for _ in range(2):
                            self.event(fixture, ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE))

                fixture.journey.key.side_effect = key
                tick = [0]
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: tick[0]),
                      patch.object(cv.time, 'sleep', side_effect=lambda amount: tick.__setitem__(0, tick[0] + amount)),
                      self.assertRaisesRegex(cv.WindowFailure, f'^campaign-draft-original-review-arrival-{detail}$')):
                    self.activate(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertGreater(fixture.listener.deregister.call_count, 0)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)

    def test_progress_can_be_followed_by_a_newly_shown_review_section_or_an_added_control_in_place(self):
        for transition in ('shown section', 'in place'):
            with self.subTest(transition=transition):
                fixture = self.fixture()

                def progress(_):
                    section = self.replace_section(fixture)
                    ArrivalNode('paragraph', 'Reviewing the retained CV file…', section)
                    ArrivalNode('push button', 'Review CV file', section, states={'FOCUSED'})
                    self.event(fixture, fixture.draft, 'object:children-changed:add', section)

                def present():
                    self.assertEqual(fixture.journey.snapshot.call_count, 1)
                    destination = fixture.editor if transition == 'in place' else self.replace_section(fixture)
                    ArrivalNode('paragraph', 'Reviewed revision 1. File not yet saved.', destination)
                    button = ArrivalNode('push button', self.reviewed, destination, states=cv.AVAILABLE)
                    if transition == 'shown section':
                        fixture.events.append(lambda: self.event(fixture, destination, 'object:state-changed:showing'))
                    else:
                        fixture.events.append(lambda: self.event(
                            fixture, destination, 'object:children-changed:add', ArrivalValue(button)))

                fixture.journey.key.side_effect = progress
                with self.clock(present):
                    self.assertEqual(self.activate(fixture), 15)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_owned_progress_and_mismatched_review_cannot_trigger_the_first_whole_read(self):
        for problem, detail in (('progress', 'progress-timeout'), ('wrong revision', 'presentation-timeout'),
                                ('not ready', 'presentation-timeout'), ('refused', 'refused')):
            with self.subTest(problem=problem):
                fixture = self.fixture()

                def key(_):
                    section = self.replace_section(fixture)
                    ArrivalNode('paragraph', 'Reviewing the retained CV file…', section)
                    if problem == 'wrong revision':
                        ArrivalNode('push button', self.reviewed.replace('revision 1', 'revision 2'), section,
                                    states=cv.AVAILABLE)
                    elif problem == 'not ready':
                        ArrivalNode('push button', self.reviewed, section, states={'FOCUSABLE'})
                    elif problem == 'refused':
                        ArrivalNode('paragraph', 'This CV file could not be reviewed. Try again.', section)
                    self.event(fixture, fixture.draft, 'object:children-changed:add', section)

                fixture.journey.key.side_effect = key
                with (self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, f'^campaign-draft-original-review-arrival-{detail}$')):
                    self.activate(fixture)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_named_file_region_waits_for_the_settled_saved_view_after_a_current_notification(self):
        fixture = self.save_fixture()
        fixture.editor.role = 'landmark'
        fixture.editor.name = 'CV file'
        fixture.tree[:] = fixture.projection()
        fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)
        editor_heading = fixture.draft.children[0]
        read_editor_heading = editor_heading.getState
        early_reads = []
        recognized = []
        notify = cv.DraftArrival.save_notification

        def observe(arrival, target):
            result = notify(arrival, target)
            if result:
                recognized.append(target)
            return result

        def save(_):
            group = ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                fixture.editor)
            ArrivalNode('paragraph', f'Saved file version {self.version}', group)
            ArrivalNode('push button', cv.action_label('Inspect exported CV', self.version),
                        fixture.editor, states=cv.AVAILABLE)

            def during_save():
                early_reads.append(True)
                raise RuntimeError('the editor is between presentations')

            editor_heading.getState = during_save
            self.event(fixture, group, 'object:state-changed:showing')

        fixture.journey.key.side_effect = save
        with (self.clock(lambda: setattr(editor_heading, 'getState', read_editor_heading)),
              patch.object(cv.DraftArrival, 'save_notification', observe)):
            self.assertEqual(self.activate(fixture, 'save'), 15)
        self.assertEqual(early_reads, [])
        self.assertEqual(recognized, [fixture.editor.children[-2]])
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_named_file_region_rejects_an_early_refusal_before_a_later_healthy_view(self):
        for wrapped in (False, True):
            with self.subTest(wrapped=wrapped):
                fixture = self.save_fixture()
                fixture.editor.role = 'landmark'
                fixture.editor.name = 'CV file'
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)
                transient = []
                replaced = []

                def save(_):
                    parent = ArrivalNode('section', parent=fixture.editor) if wrapped else fixture.editor
                    status = ArrivalNode('paragraph', 'This file save is unconfirmed. Check this file save for its receipt.', parent)
                    transient.append(parent if wrapped else status)
                    self.event(fixture, status, 'object:state-changed:showing')

                def replace_refusal():
                    node = transient[0]
                    fixture.editor.children.remove(node)
                    node.parent = None
                    ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                fixture.editor)
                    replaced.append(True)

                fixture.journey.key.side_effect = save
                with (self.clock(replace_refusal), self.assertRaisesRegex(
                        cv.WindowFailure, '^campaign-draft-original-save-arrival-refused$')):
                    self.activate(fixture, 'save')
                self.assertEqual(replaced, [])
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_a_named_file_region_must_keep_its_own_name_and_current_heading(self):
        for changed in ('name', 'heading'):
            with self.subTest(changed=changed):
                fixture = self.save_fixture()
                fixture.editor.role = 'landmark'
                fixture.editor.name = 'CV file'
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

                def save(_):
                    target = fixture.editor if changed == 'name' else fixture.editor.children[0]
                    target.name = 'Different file'
                    ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                fixture.editor)

                fixture.journey.key.side_effect = save
                detail = 'file-section' if changed == 'name' else 'file-heading'
                with (self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, f'^campaign-draft-original-save-arrival-{detail}$')):
                    self.activate(fixture, 'save')
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_reads_the_same_final_file_section_when_editor_status_is_hidden_then_added(self):
        for stage in ('review', 'save'):
            with self.subTest(stage=stage):
                fixture = self.fixture()
                if stage == 'review':
                    def present():
                        fixture.draft.children.remove(fixture.earlier_status)
                        fixture.earlier_status.parent = None
                        ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
                else:
                    fixture.activation.name = self.reviewed
                    fixture.tree[-1]['name'] = self.reviewed

                    def present():
                        section = self.replace_section(fixture)
                        status = ArrivalNode('paragraph', 'CV file saved on this device.', fixture.draft)
                        fixture.draft.children.remove(status)
                        fixture.draft.children.insert(len(fixture.draft.children) - 1, status)
                        ArrivalNode('grouping', f'CV variant.docx Saved file version {self.version} Revision 1 · 42 bytes', section)

                def key(_):
                    # The actual scoped notification can arrive before its new
                    # descendant exists, or can continue to name the old region.
                    self.event(fixture, fixture.editor, 'object:state-changed:showing')

                fixture.journey.key.side_effect = key
                with self.clock(present):
                    self.assertEqual(self.activate(fixture, stage), 15)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_both_unnamed_sections_can_share_a_workspace_with_other_headings(self):
        for flat_editor, flat_file in ((False, True), (True, False), (True, True)):
            with self.subTest(flat_editor=flat_editor, flat_file=flat_file):
                fixture = self.fixture(flat_editor=flat_editor, flat_file=flat_file)
                preceding = ArrivalNode('heading', 'Fact sections', fixture.draft)
                fixture.draft.children.remove(preceding)
                fixture.draft.children.insert(1, preceding)
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

                def present(_):
                    fixture.draft.children.remove(fixture.earlier_status)
                    fixture.earlier_status.parent = None
                    ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)

                fixture.journey.key.side_effect = present
                with self.clock():
                    self.assertEqual(self.activate(fixture), 15)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()

    def test_pre_input_binding_refuses_a_crossed_ambiguous_or_foreign_review_action(self):
        for problem in ('before file heading', 'after another heading', 'duplicate heading', 'different branch'):
            with self.subTest(problem=problem):
                fixture = self.fixture(flat_file=problem != 'different branch')
                if problem in ('after another heading', 'duplicate heading'):
                    title = 'CV file' if problem == 'duplicate heading' else 'Other file'
                    heading = ArrivalNode('heading', title, fixture.editor)
                    fixture.editor.children.remove(heading)
                    fixture.editor.children.insert(-1, heading)
                else:
                    fixture.editor.children.remove(fixture.activation)
                    if problem == 'different branch':
                        fixture.activation.parent = ArrivalNode('section', parent=fixture.draft)
                        fixture.activation.parent.children.append(fixture.activation)
                    else:
                        fixture.editor.children.insert(-1, fixture.activation)
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

                with (self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, '^campaign-draft-original-review-arrival-binding$')):
                    self.activate(fixture)
                fixture.journey.key.assert_not_called()

    def test_a_retained_handle_can_present_a_genuinely_new_review_or_saved_version(self):
        for stage in ('review', 'save'):
            with self.subTest(stage=stage):
                fixture = self.fixture(flat_editor=True, flat_file=True)
                retained = fixture.activation
                result = self.reviewed
                if stage == 'save':
                    fixture.activation.name = self.reviewed
                    retained = ArrivalNode('paragraph', 'Saving the retained file…', fixture.editor)
                    result = f'Saved file version {self.version}'
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

                def present(_):
                    retained.name = result

                fixture.journey.key.side_effect = present
                with self.clock():
                    self.assertEqual(self.activate(fixture, stage), 15)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()

    def test_retained_result_from_a_different_path_does_not_schedule_a_read(self):
        fixture = self.fixture(flat_file=True)
        other = ArrivalNode('push button', 'Earlier action', fixture.editor, states=cv.AVAILABLE)
        fixture.editor.children.remove(other)
        fixture.editor.children.insert(1, other)
        fixture.tree[:] = fixture.projection()
        fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

        def move(_):
            fixture.editor.children.remove(other)
            fixture.editor.children.append(other)
            other.name = self.reviewed

        fixture.journey.key.side_effect = move
        with (self.clock(), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-no-signal-timeout$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()

    def test_changed_presentation_during_recheck_refuses_without_a_second_return(self):
        fixture = self.fixture(flat_file=True)

        def present(_):
            button = ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
            fixture.journey.app.active.side_effect = lambda: setattr(button, 'name', 'Another action')

        fixture.journey.key.side_effect = present
        with (self.clock(), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-presentation$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_named_sibling_branches_cannot_supply_a_review_or_save_action(self):
        for role in ('article', 'form', 'section'):
            for stage in ('binding', 'arrival'):
                with self.subTest(role=role, stage=stage):
                    fixture = self.fixture(flat_file=True)
                    outside = ArrivalNode(role, 'Another activity', fixture.editor)
                    if stage == 'binding':
                        fixture.editor.children.remove(fixture.activation)
                        fixture.activation.parent = outside
                        outside.children.append(fixture.activation)
                        reason = 'binding'
                    else:
                        fixture.journey.key.side_effect = lambda _: ArrivalNode(
                            'push button', self.reviewed, outside, states=cv.AVAILABLE)
                        reason = 'no-signal-timeout'
                    # Both cases begin with the sibling already in the document.
                    # Only the second adds its misleading button after Return.
                    fixture.tree[:] = fixture.projection()
                    fixture.journey.focus.return_value = next(
                        item for item in fixture.tree if item['id'] is fixture.activation)

                    with (self.clock(), self.assertRaisesRegex(
                            cv.WindowFailure, f'^campaign-draft-original-review-arrival-{reason}$')):
                        self.activate(fixture)
                    self.assertEqual(fixture.journey.key.call_count, int(stage == 'arrival'))
                    fixture.journey.snapshot.assert_called_once_with()

    def test_anonymous_layout_wrapper_can_present_the_reviewed_save_action(self):
        fixture = self.fixture(flat_file=True)
        layout = ArrivalNode('section', parent=fixture.editor)
        fixture.editor.children.remove(fixture.activation)
        fixture.activation.parent = layout
        layout.children.append(fixture.activation)
        fixture.tree[:] = fixture.projection()
        fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)
        fixture.journey.key.side_effect = lambda _: ArrivalNode(
            'push button', self.reviewed, layout, states=cv.AVAILABLE)

        with self.clock():
            self.assertEqual(self.activate(fixture), 15)
        fixture.journey.key.assert_called_once_with('Return')

    def test_result_already_in_the_native_pre_input_read_is_not_new_on_return(self):
        fixture = self.fixture(flat_file=True)
        previous = ArrivalNode('push button', 'Earlier action', fixture.editor, states=cv.AVAILABLE)
        fixture.tree[:] = fixture.projection()
        fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

        def register(kind, *_):
            if kind == cv.ARRIVAL_EVENTS[-1]:
                fixture.editor.children.remove(previous)
                previous.parent = None
                ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
            return True

        fixture.listener.register_with_app.side_effect = register
        with (self.clock(), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-no-signal-timeout$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()

    def test_post_input_presentation_cannot_cross_the_next_heading(self):
        fixture = self.fixture(flat_editor=True, flat_file=True)

        def present(_):
            boundary = ArrivalNode('section', parent=fixture.editor)
            ArrivalNode('heading', 'Another file', boundary)
            ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)

        fixture.journey.key.side_effect = present
        with (self.clock(), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-no-signal-timeout$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')

    def test_saved_read_requires_the_unique_inspection_action_after_file_evidence_in_the_same_region(self):
        def owned_row(*args):
            return dict(row(*args), pid=84)

        inspect_name = cv.action_label('Inspect exported CV', self.version)
        start = [owned_row('editor', 'doc', 'section'),
                 owned_row('editor-heading', 'editor', 'heading', 'Campaign CV draft'),
                 owned_row('file', 'editor', 'section'),
                 owned_row('file-heading', 'file', 'heading', 'CV file')]
        evidence = [owned_row('name', 'file', 'paragraph', cv.FILENAME),
                    owned_row('version', 'file', 'paragraph', f'Saved file version {self.version}'),
                    owned_row('length', 'file', 'paragraph', 'Revision 1 · 42 bytes')]
        name = f'Saved Word file · {cv.FILENAME} · Version {self.version}'
        receipt = owned_row('receipt', 'file', 'grouping', name)
        inspect = owned_row('inspect', 'receipt', 'push button', inspect_name)
        tree = [owned_row('doc', None, 'document web'), *start]
        self.assertEqual(cv.saved_file([*tree, *evidence, receipt, inspect])[:2], (self.version, 42))
        evidence_group = owned_row('evidence', 'file', 'grouping',
                             f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes')
        grouped = [dict(item, parent='evidence', actual_parent='evidence') for item in evidence]
        self.assertEqual(cv.saved_file([*tree, evidence_group, *grouped, receipt, inspect])[:2], (self.version, 42))
        foreign = owned_row('outside', 'file', 'article', 'Another activity')
        for action_region in (
                [dict(inspect, parent='evidence', actual_parent='evidence')],
                [foreign, dict(inspect, parent='outside', actual_parent='outside')],
                [dict(receipt, name=''), inspect],
                [dict(receipt, name=name + ' other'), inspect],
                [dict(receipt, name=name[:-1] + 'd'), inspect],
                [dict(receipt, native_role='section'), inspect],
                [dict(receipt, actual_parent='editor'), inspect],
                [dict(receipt, pid=999), inspect],
                [receipt, dict(receipt, id='copy'), inspect],
                [receipt, dict(inspect, actual_parent='editor')]):
            with self.subTest(action_region=action_region), self.assertRaisesRegex(
                    cv.WindowFailure, '^campaign-draft-original-file-inspect$'):
                cv.saved_file([*tree, evidence_group, *grouped, *action_region])
        for invalid in (
                [receipt, inspect, *evidence],
                [*evidence, owned_row('next', 'file', 'heading', 'Another file'), receipt, inspect],
                [*evidence, dict(receipt, parent='editor', actual_parent='editor'), inspect]):
            with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-file-inspect$'):
                cv.saved_file([*tree, *invalid])

    def save_fixture(self):
        fixture = self.fixture()
        fixture.activation.name = self.reviewed
        fixture.tree[-1]['name'] = self.reviewed
        return fixture

    def show_saved_section(self, fixture):
        section = self.replace_section(fixture)
        ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes', section)
        return section

    @staticmethod
    def heading_text(node, text, *, name=''):
        node.name = name
        node.queryText = lambda: SimpleNamespace(characterCount=len(text), getText=lambda start, end: text[start:end])

    def test_flat_save_waits_on_an_exact_text_only_file_heading(self):
        for notified in (False, True):
            with self.subTest(notified=notified):
                fixture = self.fixture(flat_file=True)
                fixture.activation.name = self.reviewed
                fixture.tree[-1]['name'] = self.reviewed
                editor_heading, _, file_heading = fixture.draft.children[:3]
                pending = []
                premature = []
                tick = [0.0]
                editor_state = editor_heading.getState

                def save(_):
                    for heading in (editor_heading, file_heading):
                        self.heading_text(heading, heading.name)
                    wrapper = ArrivalNode('section', parent=fixture.editor)
                    progress = ArrivalNode('paragraph', 'Saving the CV file…', wrapper)
                    ArrivalNode('push button', 'Check this file save', wrapper, states={'FOCUSED'})
                    pending.append(wrapper)

                    def during_save():
                        premature.append(tick[0])
                        raise RuntimeError('the editor heading is not readable during replacement')

                    editor_heading.getState = during_save
                    if notified:
                        self.event(fixture, progress, 'object:state-changed:showing')

                def advance(amount):
                    tick[0] += amount
                    if tick[0] < .80 or not pending:
                        return
                    wrapper = pending.pop()
                    fixture.editor.children.remove(wrapper)
                    wrapper.parent = None
                    editor_heading.getState = editor_state
                    saved = ArrivalNode('grouping',
                                        f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                        fixture.editor)
                    if notified:
                        self.event(fixture, saved, 'object:state-changed:showing')

                fixture.journey.key.side_effect = save
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: tick[0]),
                      patch.object(cv.time, 'sleep', side_effect=advance)):
                    self.assertEqual(self.activate(fixture, 'save'), 15)
                self.assertEqual(premature, [])
                self.assertGreaterEqual(tick[0], .80)
                fixture.journey.snapshot.assert_called_once_with()
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_refuses_wrong_or_contradictory_headings_in_their_own_slots(self):
        for target in ('editor', 'file'):
            for contradicted in (False, True):
                with self.subTest(target=target, contradicted=contradicted):
                    fixture = self.save_fixture()

                    def save(_):
                        file = self.show_saved_section(fixture)
                        heading = (fixture.draft if target == 'editor' else file).getChildAtIndex(0)
                        self.heading_text(heading, 'Unexpected synthetic heading', name=heading.name if contradicted else '')

                    fixture.journey.key.side_effect = save
                    with (self.clock(), self.assertRaisesRegex(
                            cv.WindowFailure, f'^campaign-draft-original-save-arrival-{target}-heading$')):
                        self.activate(fixture, 'save')
                    fixture.journey.snapshot.assert_called_once_with()
                    fixture.journey.key.assert_called_once_with('Return')
                    self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_flat_save_does_not_recover_a_changed_count_or_invalid_child(self):
        for fault, detail in (('count', 'flat-count'), ('defunct', 'invalid-child'), ('replacement', 'invalid-child')):
            with self.subTest(fault=fault):
                fixture = self.fixture(flat_file=True)
                fixture.activation.name = self.reviewed
                fixture.tree[-1]['name'] = self.reviewed
                interrupted = []

                def save(_):
                    file = fixture.editor
                    ArrivalNode('push button', 'Check this file save', file, states={'FOCUSED'})
                    child = file.getChildAtIndex

                    def change(index):
                        node = child(index)
                        if index != 1 or interrupted:
                            return node
                        interrupted.append(index)
                        if fault == 'count':
                            ArrivalNode('paragraph', 'A new synthetic sibling', file)
                        elif fault == 'defunct':
                            node.states.add('DEFUNCT')
                        else:
                            fixture.doc.children.remove(file)
                            file.parent = None
                            replacement = ArrivalNode('section', parent=fixture.doc)
                            ArrivalNode('heading', 'Campaign CV draft', replacement)
                            ArrivalNode('paragraph', 'A settled editor status', replacement)
                            ArrivalNode('heading', 'CV file', replacement)
                            ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                        replacement)
                        return node

                    file.getChildAtIndex = change

                fixture.journey.key.side_effect = save
                with (self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, f'^campaign-draft-original-save-arrival-{detail}$')):
                    self.activate(fixture, 'save')
                self.assertEqual(interrupted, [1])
                fixture.journey.snapshot.assert_called_once_with()
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_avoids_inspecting_the_transient_pending_section_before_it_is_replaced(self):
        for notified in (False, True):
            with self.subTest(notified=notified):
                fixture = self.save_fixture()
                attempted = []

                def save(_):
                    pending = self.replace_section(fixture)
                    waiting = ArrivalNode('push button', 'Check this file save', pending,
                                          states={'FOCUSED', *cv.AVAILABLE})
                    child = pending.getChildAtIndex

                    def during_replacement(index):
                        if index > 0:
                            attempted.append(index)
                            raise RuntimeError('the editor detached during this structural read')
                        return child(index)

                    pending.getChildAtIndex = during_replacement
                    if notified:
                        self.event(fixture, pending, 'object:state-changed:showing')
                        self.event(fixture, waiting)

                fixture.journey.key.side_effect = save
                with self.clock(lambda: self.show_saved_section(fixture)):
                    self.assertEqual(self.activate(fixture, 'save'), 15)
                self.assertEqual(attempted, [])
                self.assertEqual(fixture.journey.snapshot.call_count, 1)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_slow_save_waits_for_the_replaced_editor_and_file_after_pending(self):
        for flat_file in (False, True):
            for signal in (None, 'group', 'version', 'inspect action'):
                with self.subTest(flat_file=flat_file, signal=signal):
                    fixture = self.fixture(flat_file=flat_file)
                    fixture.activation.name = self.reviewed
                    fixture.tree[-1]['name'] = self.reviewed
                    attempted = []
                    tick = [0.0]
                    replacements = []

                    def replace_editor():
                        old = fixture.doc.children.pop()
                        old.parent = None
                        draft = ArrivalNode('section', parent=fixture.doc)
                        editor_heading = ArrivalNode('heading', 'Campaign CV draft', draft)
                        ArrivalNode('paragraph', 'A previous editor status', draft)
                        file = draft if flat_file else ArrivalNode('section', parent=draft)
                        ArrivalNode('heading', 'CV file', file)
                        replacements.append((draft, file))
                        return editor_heading, file

                    def save(_):
                        editor_heading, file = replace_editor()
                        feedback = ArrivalNode('section', parent=file)
                        progress = ArrivalNode('paragraph', 'Saving the CV file…', feedback)
                        waiting = ArrivalNode('push button', 'Check this file save', feedback, states={'FOCUSED'})

                        def unreadable_heading():
                            attempted.append(tick[0])
                            raise RuntimeError('the editor detached during this structural read')

                        editor_heading.getState = unreadable_heading
                        if signal is not None:
                            self.event(fixture, waiting)
                            self.event(fixture, progress, 'object:state-changed:showing')

                    def advance(duration):
                        tick[0] += duration
                        if tick[0] < .80 or len(replacements) != 1:
                            return
                        _, file = replace_editor()
                        group = ArrivalNode('grouping',
                                            f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes', file)
                        version = ArrivalNode('paragraph', f'Saved file version {self.version}', group)
                        action = ArrivalNode('push button', cv.action_label('Inspect exported CV', self.version), file,
                                             states=cv.AVAILABLE)
                        if signal is not None:
                            result = {'group': group, 'version': version, 'inspect action': action}[signal]
                            self.event(fixture, result, 'object:state-changed:showing')

                    fixture.journey.key.side_effect = save
                    with (patch.object(cv.time, 'monotonic', side_effect=lambda: tick[0]),
                          patch.object(cv.time, 'sleep', side_effect=advance)):
                        self.assertEqual(self.activate(fixture, 'save'), 15)
                    self.assertEqual(attempted, [])
                    self.assertEqual(len(replacements), 2)
                    self.assertGreaterEqual(tick[0], .80)
                    self.assertLess(tick[0], 15)
                    fixture.journey.snapshot.assert_called_once_with()
                    fixture.journey.key.assert_called_once_with('Return')
                    self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_observes_an_owned_refusal_even_during_coalescing(self):
        fixture = self.save_fixture()

        def save(_):
            refusal = ArrivalNode('paragraph', 'This file save is unconfirmed. Check this file save for its receipt.',
                                  fixture.editor)
            self.event(fixture, refusal, 'object:state-changed:showing')

        fixture.journey.key.side_effect = save
        with (self.clock(lambda: self.show_saved_section(fixture)), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-save-arrival-refused$')):
            self.activate(fixture, 'save')
        self.assertEqual(fixture.journey.snapshot.call_count, 1)
        fixture.journey.key.assert_called_once_with('Return')
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_refuses_a_wrapped_status_even_when_the_flat_file_region_is_replaced(self):
        for retained in (False, True):
            with self.subTest(retained=retained):
                fixture = self.fixture(flat_file=True)
                fixture.activation.name = self.reviewed
                feedback = []
                refusal = 'This file save is unconfirmed. Check this file save for its receipt.'

                def add_feedback(message):
                    wrapper = ArrivalNode('section', parent=fixture.editor)
                    status = ArrivalNode('paragraph', message, wrapper)
                    ArrivalNode('push button', 'Check this file save', wrapper, states=cv.AVAILABLE)
                    feedback[:] = [wrapper, status]

                if retained:
                    add_feedback('Waiting for the original document.')
                fixture.tree[:] = fixture.projection()
                fixture.journey.focus.return_value = next(row for row in fixture.tree if row['id'] == fixture.activation)

                def save(_):
                    if not retained:
                        add_feedback(refusal)
                    else:
                        feedback[1].name = refusal
                    self.event(fixture, feedback[1], 'object:state-changed:showing')

                def replace_feedback():
                    fixture.editor.children.remove(feedback[0])
                    feedback[0].parent = None
                    ArrivalNode('grouping',
                                f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                fixture.editor)

                fixture.journey.key.side_effect = save
                with (self.clock(replace_feedback), self.assertRaisesRegex(
                        cv.WindowFailure, '^campaign-draft-original-save-arrival-refused$')):
                    self.activate(fixture, 'save')
                fixture.journey.snapshot.assert_called_once_with()
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_does_not_attribute_wrapped_feedback_after_a_different_heading(self):
        fixture = self.fixture(flat_file=True)
        fixture.activation.name = self.reviewed
        fixture.tree[-1]['name'] = self.reviewed
        next_heading = []

        def save(_):
            next_heading.append(ArrivalNode('heading', 'Another file', fixture.editor))
            wrapper = ArrivalNode('section', parent=fixture.editor)
            refusal = ArrivalNode('paragraph', 'This file save is unconfirmed. Check this file save for its receipt.',
                                  wrapper)
            self.event(fixture, refusal, 'object:state-changed:showing')

        def present():
            result = ArrivalNode('grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                 fixture.editor)
            fixture.editor.children.remove(result)
            fixture.editor.children.insert(fixture.editor.children.index(next_heading[0]), result)

        fixture.journey.key.side_effect = save
        with self.clock(present):
            self.assertEqual(self.activate(fixture, 'save'), 15)
        fixture.journey.snapshot.assert_called_once_with()
        fixture.journey.key.assert_called_once_with('Return')
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_refuses_a_detached_notification_even_after_the_file_appears(self):
        fixture = self.save_fixture()
        prior = []

        def save(_):
            pending = self.replace_section(fixture)
            prior.append(pending)
            self.event(fixture, pending, 'object:state-changed:showing')

        def replace_then_notify():
            self.show_saved_section(fixture)
            self.event(fixture, prior[0], 'object:state-changed:showing')

        fixture.journey.key.side_effect = save
        with (self.clock(replace_then_notify), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-save-arrival-document$')):
            self.activate(fixture, 'save')
        fixture.journey.snapshot.assert_called_once_with()
        fixture.journey.key.assert_called_once_with('Return')
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_save_coalesces_repeated_notifications_for_only_a_small_part_of_the_deadline(self):
        fixture = self.save_fixture()

        def save(_):
            saved = self.show_saved_section(fixture)
            self.event(fixture, saved, 'object:state-changed:showing')

        fixture.journey.key.side_effect = save
        ticks = [0.0]

        def advance(duration):
            ticks[0] += duration
            self.event(fixture, fixture.editor, 'object:state-changed:showing')

        with (patch.object(cv.time, 'monotonic', side_effect=lambda: ticks[0]),
              patch.object(cv.time, 'sleep', side_effect=advance)):
            self.assertEqual(self.activate(fixture, 'save'), 15)
        self.assertGreater(ticks[0], .10)
        self.assertLess(ticks[0], 1)
        self.assertEqual(fixture.journey.snapshot.call_count, 1)
        fixture.journey.key.assert_called_once_with('Return')

    def test_save_a_structural_failure_is_final_and_labels_the_failed_read(self):
        for origin, detail in (('editor', 'editor'), ('section', 'file-section'), ('heading', 'file-heading'),
                               ('children', 'children-child-read'), ('recheck', 'recheck')):
            with self.subTest(origin=origin):
                fixture = self.save_fixture()
                failed = []
                confirmation_reads = []
                inspect_file = cv.DraftArrival.inspect_file

                def inspect(arrival, file, title, *, before=False, confirming=False):
                    if confirming:
                        confirmation_reads.append(file)
                    return inspect_file(arrival, file, title, before=before, confirming=confirming)

                def save(_):
                    section = self.show_saved_section(fixture)
                    if origin == 'editor':
                        node, index = fixture.doc, 0
                    elif origin == 'section':
                        node, index = fixture.draft, fixture.draft.children.index(section)
                    elif origin == 'heading':
                        node, index = section, 0
                    elif origin == 'children':
                        node, index = section, 1
                    else:
                        node, index = section, 1
                    read = node.getChildAtIndex

                    def broken(position):
                        if position == index and (origin != 'recheck' or confirmation_reads) and not failed:
                            failed.append(position)
                            raise RuntimeError('the original structure is unreadable')
                        return read(position)

                    node.getChildAtIndex = broken

                fixture.journey.key.side_effect = save
                with (patch.object(cv.DraftArrival, 'inspect_file', inspect), self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, f'^campaign-draft-original-save-arrival-{detail}$')):
                    self.activate(fixture, 'save')
                self.assertEqual(len(failed), 1)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_original_save_reports_the_first_unverified_child_in_each_read(self):
        def unreadable():
            raise RuntimeError('private accessible error')

        cases = (
            ('children-count-invalid', 'count', lambda: None),
            ('signal', 'text-probe-count', lambda: None),
            ('children-count-read', 'count', unreadable),
            ('children-count-changed', 'changed-count', lambda: 2),
            ('children-child-missing', 'getChildAtIndex', lambda: None),
            ('children-child-read', 'getChildAtIndex', unreadable),
            ('children-edge-stale', 'get_parent', lambda: None),
            ('children-edge-stale', 'get_index_in_parent', lambda: 1),
            ('children-edge-read', 'get_parent', unreadable),
            ('children-role-invalid', 'getRoleName', lambda: 'document web'),
            ('children-role-read', 'getRoleName', unreadable),
            ('children-state-invalid', 'getState', lambda: None),
            ('children-state-invalid', 'getState', lambda: SimpleNamespace(contains=lambda state: state == 'DEFUNCT')),
            ('children-state-read', 'getState', unreadable),
            ('children-presentation-read', 'name', unreadable),
        )
        for read in ('pending', 'presentation'):
            for detail, operation, damaged in cases:
                with self.subTest(read=read, detail=detail, operation=operation):
                    fixture = self.save_fixture()
                    reads = []
                    counts = []

                    def fault():
                        reads.append(operation)
                        return damaged()

                    class Branch(ArrivalNode):
                        @property
                        def childCount(self):
                            counts.append(True)
                            if operation in ('count', 'text-probe-count') and len(counts) == 1:
                                return fault()
                            if operation == 'changed-count' and len(counts) == 2:
                                return fault()
                            return super().childCount

                    class Result(ArrivalNode):
                        @property
                        def name(self):
                            if operation == 'name' and not reads:
                                return fault()
                            return self.saved_name

                        @name.setter
                        def name(self, value):
                            self.saved_name = value

                    def save(_):
                        section = self.replace_section(fixture)
                        role = 'section' if operation == 'text-probe-count' else 'grouping'
                        branch = Branch(role, parent=section)
                        child = Result('paragraph', 'Saving this file', branch)
                        if operation not in ('count', 'changed-count', 'name', 'text-probe-count'):
                            target = branch if operation == 'getChildAtIndex' else child
                            original = getattr(target, operation)

                            def read_value(*args):
                                return fault() if not reads else original(*args)

                            setattr(target, operation, read_value)
                        if read == 'presentation':
                            complete = ArrivalNode(
                                'grouping', f'{cv.FILENAME} Saved file version {self.version} Revision 1 · 42 bytes',
                                section)
                            self.event(fixture, complete, 'object:state-changed:showing')

                    fixture.journey.key.side_effect = save
                    with (self.clock(), self.assertRaisesRegex(
                            cv.WindowFailure, f'^campaign-draft-original-save-arrival-{detail}$')):
                        self.activate(fixture, 'save')
                    self.assertEqual(reads, [operation])
                    fixture.journey.snapshot.assert_called_once_with()
                    fixture.journey.key.assert_called_once_with('Return')
                    self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_reads_a_new_editor_in_the_original_slot_without_a_notification(self):
        fixture = self.fixture()

        def key(_):
            fixture.doc.children.remove(fixture.draft)
            fixture.draft.parent = None
            draft = ArrivalNode('section', parent=fixture.doc)
            ArrivalNode('heading', 'Campaign CV draft', draft)
            section = ArrivalNode('section', parent=draft)
            ArrivalNode('heading', 'CV file', section)
            ArrivalNode('push button', self.reviewed, section, states=cv.AVAILABLE)

        fixture.journey.key.side_effect = key
        with self.clock():
            self.assertEqual(self.activate(fixture), 15)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()

    def test_unrelated_focus_and_an_old_control_do_not_make_a_direct_arrival(self):
        fixture = self.fixture()
        old = ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
        fixture.tree[:] = fixture.projection()
        fixture.journey.focus.return_value = next(item for item in fixture.tree if item['id'] is fixture.activation)

        def key(_):
            unrelated = ArrivalNode('section', parent=fixture.doc)
            false_result = ArrivalNode('push button', self.reviewed, unrelated, states={'FOCUSED', *cv.AVAILABLE})
            self.event(fixture, old)
            self.event(fixture, false_result)

        fixture.journey.key.side_effect = key
        with (self.clock(), self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-no-signal-timeout$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()

    def test_direct_arrival_refuses_moved_wrong_or_unreadable_file_sections(self):
        for problem, detail in (('trailing section', 'section'), ('wrong heading', 'section'),
                                ('changed owner', 'owner'), ('broken read', 'signal'), ('detached', 'section')):
            with self.subTest(problem=problem):
                fixture = self.fixture()

                def key(_):
                    ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
                    if problem == 'trailing section':
                        ArrivalNode('section', parent=fixture.draft)
                    elif problem == 'wrong heading':
                        fixture.editor.children[0].name = 'Another file'
                    elif problem == 'changed owner':
                        fixture.editor.pid = 86
                    elif problem == 'broken read':
                        fixture.editor.getChildAtIndex = Mock(side_effect=RuntimeError('unreadable'))
                    else:
                        fixture.editor.children[-1].parent = None

                fixture.journey.key.side_effect = key
                with (self.clock(), self.assertRaisesRegex(
                        cv.WindowFailure, f'^campaign-draft-original-review-arrival-{detail}$')):
                    self.activate(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.snapshot.assert_called_once_with()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_recognized_refusal_stops_before_a_direct_positive_can_schedule_a_read(self):
        fixture = self.fixture()

        def key(_):
            refusal = ArrivalNode('paragraph', 'This CV file could not be reviewed. Try again.', fixture.editor)
            ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
            self.event(fixture, refusal)

        fixture.journey.key.side_effect = key
        with (self.clock(), self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-review-arrival-refused$')):
            self.activate(fixture)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.snapshot.assert_called_once_with()

    def test_registration_and_teardown_fail_closed(self):
        for step in ('registration', 'teardown'):
            with self.subTest(step=step):
                fixture = self.fixture()
                if step == 'registration':
                    fixture.listener.register_with_app.side_effect = [True, False]
                else:
                    fixture.listener.deregister.side_effect = [False, True, True]
                fixture.journey.key.side_effect = lambda _: self.event(
                    fixture, ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE))
                with self.assertRaisesRegex(cv.WindowFailure, f'^campaign-draft-original-review-arrival-{step}$'):
                    self.activate(fixture)
                self.assertGreater(fixture.listener.deregister.call_count, 0)
                self.assertEqual(fixture.journey.key.call_count, int(step == 'teardown'))

    def test_arrival_does_not_replace_the_original_window_or_registration(self):
        for problem, reason in (
                ('window', 'window-identity'),
                ('registration', 'campaign-draft-original-review-arrival-registration')):
            with self.subTest(problem=problem):
                fixture = self.fixture()

                def key(_):
                    button = ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE)
                    if problem == 'window':
                        fixture.journey.app.active.side_effect = cv.WindowFailure('window-identity')
                    else:
                        fixture.doc.registration = ArrivalNode('application')
                    self.event(fixture, button)

                fixture.journey.key.side_effect = key
                with self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                    self.activate(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertTrue(fixture.listener.deregister.called)
                self.assertEqual(fixture.journey.snapshot.call_count, 1)

    def test_first_complete_arrival_failure_does_not_wait_for_restoration(self):
        fixture = self.fixture()
        fixture.journey.key.side_effect = lambda _: self.event(
            fixture, ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE))
        deadline = self.activate(fixture)
        self.assertTrue(fixture.listener.deregister.called)
        refusal = cv.WindowFailure('campaign-draft-tree-recheck-content')
        fixture.journey.snapshot.side_effect = [refusal, (fixture.tree, (0, 0, 100, 100))]
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-tree-recheck-content$'):
            fixture.journey.arrival_snapshot(deadline, 'review')
        self.assertEqual(fixture.journey.snapshot.call_count, 2)
        fixture.journey.key.assert_called_once_with('Return')

    def test_presented_review_does_not_restart_the_budget_for_its_first_whole_read(self):
        fixture = self.fixture()
        fixture.journey.key.side_effect = lambda _: self.event(
            fixture, ArrivalNode('push button', self.reviewed, fixture.editor, states=cv.AVAILABLE))
        with (self.clock() as tick, self.assertRaisesRegex(
                cv.WindowFailure, '^campaign-draft-original-review-arrival-read-timeout$')):
            deadline = self.activate(fixture)

            def expired_read():
                tick[0] = deadline
                return fixture.tree, (0, 0, 100, 100)

            fixture.journey.snapshot.side_effect = expired_read
            fixture.journey.arrival_snapshot(deadline, 'review')
        self.assertEqual(fixture.journey.snapshot.call_count, 2)
        self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))
        fixture.journey.key.assert_called_once_with('Return')

    def test_positioning_uses_the_same_arrival_deadline_after_the_first_read(self):
        fixture = self.fixture()
        first = fixture.tree, (0, 0, 100, 100)
        proof = dict(fixture.tree[-1], rect=(0, 120, 25, 20))
        fixture.journey.after_draft = 'review'
        fixture.journey.owned_keyboard = Mock()
        with (self.clock() as tick, patch.object(cv, 'command'),
              self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-review-arrival-position-timeout$')):
            def expired_position():
                tick[0] = 15
                return first

            fixture.journey.snapshot.side_effect = expired_position
            fixture.journey.scan(lambda _: [[proof]], 'campaign-draft-original-review-arrival', first=first, arrival=15)
        fixture.journey.snapshot.assert_called_once_with()
        fixture.journey.key.assert_not_called()

    def test_other_activations_do_not_install_arrival_listeners(self):
        fixture = self.fixture()
        with patch.object(cv, 'native_arrival_api') as api:
            fixture.journey.activate('Review CV file', verified=True)
        api.assert_not_called()
        fixture.journey.key.assert_called_once_with('Return')

    def test_save_uses_each_original_action_then_its_own_arrival_deadline(self):
        journey = Mock()
        reviewed, saved = (object(), (0, 0, 100, 100)), (object(), (0, 0, 100, 100))
        journey.activate.side_effect = [100, 200]
        journey.arrival_snapshot.side_effect = [reviewed, saved]
        with patch.object(cv, 'saved_file', return_value=(self.version, 42, [])):
            self.assertEqual(cv.save_original(journey, object()), (self.version, 42))
        self.assertEqual([entry[0] for entry in journey.mock_calls],
                         ['scan', 'activate', 'arrival_snapshot', 'scan', 'activate', 'arrival_snapshot', 'scan', 'mark'])
        self.assertEqual([(entry.args[0], entry.kwargs['arrival']) for entry in journey.activate.call_args_list],
                         [('Review CV file', 'review'), (self.reviewed, 'save')])
        self.assertEqual([entry.args for entry in journey.arrival_snapshot.call_args_list],
                         [(100, 'review'), (200, 'save')])
        self.assertEqual([entry.kwargs.get('arrival') for entry in journey.scan.call_args_list], [None, 100, 200])
        journey.mark.assert_called_once_with('campaign-file-saved')


@unittest.skipUnless(sys.platform == 'linux', 'The installed keyboard actor uses Linux accessibility.')
class LiveInspect(unittest.TestCase):
    version = OriginalDraftArrival.version
    fixture = OriginalDraftArrival.fixture
    event = staticmethod(OriginalDraftArrival.event)
    clock = OriginalDraftArrival.clock

    def saved(self):
        fixture = self.fixture()
        name = f'Saved Word file · {cv.FILENAME} · Version {self.version}'
        fixture.panel = ArrivalNode('grouping', name, fixture.editor)
        fixture.editor.children.remove(fixture.activation)
        fixture.activation.parent = fixture.panel
        fixture.panel.children.append(fixture.activation)
        fixture.activation.name = cv.action_label('Inspect exported CV', self.version)
        for index, name in enumerate((cv.FILENAME, f'Saved file version {self.version}', 'Revision 1 · 42 bytes')):
            child = ArrivalNode('paragraph', name, fixture.editor)
            fixture.editor.children.remove(child)
            fixture.editor.children.insert(index + 1, child)
        fixture.file = SimpleNamespace(
            document=SimpleNamespace(version=self.version, size=42, digest='a' * 64),
            lineage={'lineage': {'draftId': 'original-draft', 'revisionId': 'original-revision',
                                 'root': {'operationId': 'original-review', 'reviewDigest': 'review-digest'},
                                 'exportedReview': {'reviewDigest': 'export-review-digest'}}},
        )
        fixture.current = Mock(return_value=True)
        fixture.journey.focus.side_effect = lambda *_args, **_kwargs: next(
            node for node in fixture.projection() if node['id'] is fixture.activation)
        fixture.journey.snapshot.side_effect = lambda: (fixture.projection(), (0, 0, 100, 100))
        fixture.journey.activate = Mock()
        scan = fixture.journey.scan
        fixture.journey.scan = Mock(side_effect=lambda *args, **kwargs: scan(*args, **kwargs)
                                   if args[1] != 'campaign-comparison' else None)
        return fixture

    def outcome(self, fixture, name, *, handoff=False):
        group = ArrivalNode('grouping', name, fixture.panel, states={'FOCUSABLE'})
        ArrivalNode('paragraph', name, group)
        if handoff:
            fixture.activation.states.discard('FOCUSED')
            group.states.add('FOCUSED')
        return group

    def confirmed(self, fixture, *, version=None, handoff=False, pending=None, compare_parent=None):
        version = version or self.version
        name = f'File confirmed · {cv.FILENAME} · Version {version}. This check verifies the file only.'
        if pending is None:
            outcome = self.outcome(fixture, name, handoff=handoff)
        else:
            outcome = pending
            outcome.name = outcome.children[0].name = name
        compare = ArrivalNode('push button', cv.action_label('Compare saved text', version),
                              compare_parent or fixture.panel, states=cv.AVAILABLE)
        details = ArrivalNode('section', parent=fixture.panel)
        ArrivalNode('heading', 'Confirmed file details', details)
        for label, value in (('Size', '42 bytes'), ('SHA-256', 'a' * 64),
                             ('Save-time lineage', 'Saved from a reviewed CV draft'), ('Draft', 'original-draft'),
                             ('Saved revision and export claim', 'original-revision'), ('Original review', 'original-review'),
                             ('Original review digest', 'review-digest'), ('Exported review digest', 'export-review-digest')):
            ArrivalNode('term', label, details)
            ArrivalNode('definition', value, details)
        return outcome, compare, details

    @staticmethod
    def native_pairs(details, *, wrapped):
        leaves = details.children[1:]
        details.children[1:] = []
        container = ArrivalNode('description list', parent=details)
        for offset in range(0, len(leaves), 2):
            term, value = leaves[offset:offset + 2]
            pair = ArrivalNode('section', parent=container) if wrapped else container
            term.role, value.role = 'description term', 'description value'
            term.parent = value.parent = pair
            pair.children.extend((term, value))
        return leaves

    def test_native_description_values_complete_the_original_receipt_after_one_return(self):
        for wrapped in (True, False):
            with self.subTest(wrapped=wrapped):
                fixture = self.saved()
                lineage = fixture.file.lineage['lineage']
                lineage['exportedReview']['reviewDigest'] = lineage['root']['reviewDigest']

                def key(_):
                    self.back(fixture)
                    _, _, details = self.confirmed(fixture)
                    details.children[-1].name = lineage['root']['reviewDigest']
                    self.native_pairs(details, wrapped=wrapped)

                fixture.journey.key.side_effect = key
                with self.clock():
                    self.run_live(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual([call.args[0] for call in fixture.journey.mark.call_args_list],
                                 ['live-file-confirmed', 'live-original-text-compared'])

    def test_native_description_values_stay_with_their_exact_pairs_and_receipt(self):
        for fault in ('missing', 'duplicate', 'wrong term', 'foreign owner', 'wrong position',
                      'sibling list', 'sibling receipt', 'conflicting value', 'other role'):
            with self.subTest(fault=fault):
                fixture = self.saved()

                def key(_):
                    self.back(fixture)
                    _, _, details = self.confirmed(fixture)
                    term, value, next_term, next_value, *_ = self.native_pairs(details, wrapped=True)
                    pair = term.parent
                    if fault == 'missing':
                        pair.children.remove(value)
                    elif fault == 'duplicate':
                        ArrivalNode('description value', value.name, pair)
                    elif fault == 'wrong term':
                        pair.children[1], next_term.parent.children[1] = next_value, value
                        value.parent, next_value.parent = next_term.parent, pair
                    elif fault == 'foreign owner':
                        value.pid = 86
                    elif fault == 'wrong position':
                        pair.children.reverse()
                    elif fault == 'sibling list':
                        pair.children.remove(value)
                        value.parent = ArrivalNode('description list', parent=details)
                        value.parent.children.append(value)
                    elif fault == 'sibling receipt':
                        pair.children.remove(value)
                        value.parent = ArrivalNode('grouping', parent=fixture.editor)
                        value.parent.children.append(value)
                    elif fault == 'conflicting value':
                        value.name += ' mismatched'
                    else:
                        value.role = 'push button'

                fixture.journey.key.side_effect = key
                with self.clock(), self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-read$'):
                    self.run_live(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()

    def test_compare_reads_repeated_fact_revision_labels_in_their_own_pairs(self):
        fixture = self.saved()
        self.back(fixture)
        _, compare, details = self.confirmed(fixture)
        compare.name = cv.action_label('Back to file check', self.version)
        self.native_pairs(details, wrapped=True)
        ArrivalNode('paragraph', cv.MATCHES, fixture.panel)
        inputs = SimpleNamespace(facts=[
            {'id': 'first-fact', 'revision': 'first-revision', 'contribution': 'First original contribution'},
            {'id': 'second-fact', 'revision': 'second-revision', 'contribution': 'Second original contribution'},
        ])
        passages = ArrivalNode('list', parent=fixture.panel)
        for wording, caption in [(cv.ROLE, 'Opportunity'), *[
            (item['contribution'], f'Profile fact {n}') for n, item in enumerate(inputs.facts, 1)
        ]]:
            item = ArrivalNode('list item', parent=passages)
            ArrivalNode('paragraph', wording, item)
            ArrivalNode('paragraph', caption, item)
        sources = ArrivalNode('section', parent=fixture.panel)
        ArrivalNode('heading', 'Text sources', sources)
        for number, item in enumerate(inputs.facts, 1):
            ArrivalNode('term', f'Profile fact {number}', sources)
            ArrivalNode('definition', item['id'], sources)
            ArrivalNode('term', 'Fact revision', sources)
            ArrivalNode('definition', item['revision'], sources)
        leaves = self.native_pairs(sources, wrapped=False)
        groups = cv.comparison_groups(fixture.projection(), fixture.file, inputs)
        self.assertEqual([[row['id'] for row in pair] for pair in groups[-4:]],
                         [leaves[i:i + 2] for i in range(0, 8, 2)])
        leaves[3].name, leaves[7].name = leaves[7].name, leaves[3].name
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-comparison$'):
            cv.comparison_groups(fixture.projection(), fixture.file, inputs)

    def test_description_value_cannot_supply_a_generic_file_identity(self):
        fixture = self.saved()
        original = next(child for child in fixture.editor.children if child.name == cv.FILENAME)
        original.role = 'description value'
        with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-file-name$'):
            cv.saved_file_identity(fixture.projection())

    def back(self, fixture):
        fixture.activation.name = cv.action_label('Back', self.version)

    def run_live(self, fixture):
        with (patch.object(cv, 'native_arrival_api', return_value=fixture.api),
              patch.object(cv, 'belongs', side_effect=lambda pid, owner: owner == 42 and pid in (42, 84))):
            cv.inspect_and_compare(fixture.journey, fixture.file, object(), 'live', current=fixture.current)

    def test_exact_fresh_inspect_can_settle_immediately_later_or_without_a_notification(self):
        for transition in ('immediate', 'delayed', 'without notification'):
            with self.subTest(transition=transition):
                fixture = self.saved()
                pending = []

                def confirm():
                    outcome, _, _ = self.confirmed(fixture, handoff=transition == 'immediate',
                                                    pending=pending[0] if pending else None)
                    if transition != 'without notification':
                        self.event(fixture, outcome, 'object:state-changed:showing')

                def key(_):
                    self.back(fixture)
                    if transition == 'delayed':
                        name = f'Checking the saved file… {cv.FILENAME} · Version {self.version}'
                        pending.append(self.outcome(fixture, name))
                    else:
                        confirm()

                fixture.journey.key.side_effect = key
                with self.clock(confirm if transition == 'delayed' else None):
                    self.run_live(fixture)
                fixture.current.assert_called_once_with()
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.journey.snapshot.call_count, 3)
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))
                self.assertEqual([call.args[0] for call in fixture.journey.activate.call_args_list],
                                 [cv.action_label('Compare saved text', self.version),
                                  cv.action_label('Back to file check', self.version)])
                self.assertEqual([call.args[0] for call in fixture.journey.mark.call_args_list],
                                 ['live-file-confirmed', 'live-original-text-compared'])

    def test_live_inspect_coalesces_only_before_its_first_complete_read(self):
        for notifications in ('absent', 'delayed', 'burst'):
            with self.subTest(notifications=notifications):
                fixture = self.saved()
                ticks, reads = [0.0], []
                inspect = cv.LiveInspectArrival.inspect_file

                def observe_result(arrival, file, title, *, before=False):
                    if not before:
                        reads.append(ticks[0])
                    return inspect(arrival, file, title, before=before)

                def key(_):
                    self.back(fixture)
                    self.confirmed(fixture)

                def advance(duration):
                    first = ticks[0] == 0
                    ticks[0] += duration
                    if notifications == 'burst' or (notifications == 'delayed' and first):
                        self.event(fixture, fixture.panel, 'object:state-changed:showing')

                fixture.journey.key.side_effect = key
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: ticks[0]),
                      patch.object(cv.time, 'sleep', side_effect=advance),
                      patch.object(cv.LiveInspectArrival, 'inspect_file', observe_result),
                      patch.object(cv.DraftArrival, 'save_notification', side_effect=AssertionError),
                      patch.object(cv.DraftArrival, 'save_still_pending', side_effect=AssertionError)):
                    self.run_live(fixture)
                self.assertEqual(len(reads), 2)
                self.assertGreaterEqual(reads[0], cv.SAVE_QUIET)
                self.assertLessEqual(reads[0], cv.SAVE_COALESCING_LIMIT)
                self.assertEqual(reads[0], reads[1])
                fixture.journey.key.assert_called_once_with('Return')

    def expanded_controls(self, fixture):
        version = self.version
        ArrivalNode('push button', cv.action_label('View saved pages', version), fixture.panel, states=cv.AVAILABLE)
        draft = ArrivalNode('section', parent=fixture.panel)
        ArrivalNode('push button', cv.action_label('Open current CV draft', version), draft, states=cv.AVAILABLE)
        ArrivalNode('paragraph', 'Continue editing the latest saved draft for this opportunity.', draft)
        ArrivalNode('push button', cv.action_label('Compare with current draft', version), draft, states=cv.AVAILABLE)

    def test_pinned_pending_receipt_can_defer_once_for_its_exact_native_append(self):
        for expanded in (False, True):
            with self.subTest(expanded=expanded):
                self.exercise_inspect_append(expanded=expanded)

    def test_inspect_append_cannot_rescue_missing_proof_or_wrong_child_changes(self):
        for fault in ('missing pending proof', 'earlier refusal', 'file children', 'shrink',
                      'prefix replaced', 'prefix reordered', 'foreign suffix',
                      'extra suffix', 'wrong suffix order', 'duplicate Compare'):
            with self.subTest(fault=fault):
                self.exercise_inspect_append(fault=fault)

    def test_confirmed_append_cannot_erase_a_wrong_pending_read(self):
        for fault in ('transient returned identity', 'transient refusal', 'transient earlier identity',
                      'unrelated pending child'):
            with self.subTest(fault=fault):
                self.exercise_inspect_append(fault=fault)

    def test_confirmed_inspect_cannot_revert_to_pending_during_a_native_append(self):
        fixture = self.saved()
        pending_name = f'Checking the saved file… {cv.FILENAME} · Version {self.version}'
        confirmed_name = cv.file_confirmation(self.version)
        readiness = cv.LiveInspectArrival.inspect_readiness
        inspect = cv.LiveInspectArrival.inspect_file
        get_child = fixture.panel.getChildAtIndex
        outcome = None
        observed_phases, full_reads = [], []
        reading = False
        appended = False
        reverted = False

        def key(_):
            nonlocal outcome
            self.back(fixture)
            outcome = self.outcome(fixture, pending_name)

        def observe_readiness(arrival, file):
            nonlocal reading
            reading = True
            try:
                ready = readiness(arrival, file)
                observed_phases.append(arrival.readiness_phase)
                if observed_phases == [2]:
                    outcome.name = outcome.children[0].name = confirmed_name
                return ready
            finally:
                reading = False

        def get(position):
            nonlocal appended, reverted
            if reverted:
                outcome.name = outcome.children[0].name = confirmed_name
                reverted = False
            child = get_child(position)
            if reading and observed_phases == [2, 3] and position == 1 and not appended:
                self.confirmed(fixture, pending=outcome)
                outcome.name = outcome.children[0].name = pending_name
                appended = reverted = True
            return child

        def observe_full(arrival, file, title, *, before=False, **kwargs):
            if not before:
                full_reads.append(file)
            return inspect(arrival, file, title, before=before, **kwargs)

        fixture.journey.key.side_effect = key
        with (self.clock(), patch.object(fixture.panel, 'getChildAtIndex', side_effect=get),
              patch.object(cv.LiveInspectArrival, 'inspect_readiness', observe_readiness),
              patch.object(cv.LiveInspectArrival, 'inspect_file', observe_full),
              self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-arrival-')):
            self.run_live(fixture)
        self.assertTrue(appended)
        self.assertEqual(observed_phases, [2, 3])
        self.assertEqual(full_reads, [])
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.activate.assert_not_called()
        fixture.journey.mark.assert_not_called()

    def exercise_inspect_append(self, *, expanded=False, fault=None):
        fixture = self.saved()
        readiness = cv.LiveInspectArrival.inspect_readiness
        inspect = cv.LiveInspectArrival.inspect_file
        parent = fixture.editor if fault == 'file children' else fixture.panel
        get_child = parent.getChildAtIndex
        pending = None
        attempts, full, deadlines = [], [], []
        complete_pending = False
        in_readiness = False
        changes = 0
        last_child_name = None

        def substitute_at(child, position):
            substitute = ArrivalNode(child.role, child.name, states=child.states)
            substitute.parent, substitute.registration = child.parent, child.registration
            substitute.get_index_in_parent = lambda: position
            return substitute

        def key(_):
            nonlocal pending
            self.back(fixture)
            cue = 'Checking the saved file… ' if fault != 'earlier refusal' else 'Unconfirmed · '
            pending = self.outcome(fixture, f'{cue}{cv.FILENAME} · Version {self.version}')
            if fault == 'unrelated pending child':
                ArrivalNode('paragraph', 'Unrelated pending child', fixture.panel)

        def observe_readiness(arrival, file):
            nonlocal in_readiness, complete_pending
            attempts.append(complete_pending)
            deadlines.append(arrival.deadline)
            in_readiness = True
            try:
                ready = readiness(arrival, file)
                if ready is None and not changes:
                    complete_pending = True
                return ready
            finally:
                in_readiness = False

        def observe_full(arrival, file, title, *, before=False, **kwargs):
            if not before:
                full.append(len(attempts))
                deadlines.append(arrival.deadline)
            return inspect(arrival, file, title, before=before, **kwargs)

        def get(position):
            nonlocal changes, last_child_name
            if last_child_name is not None:
                # The next acquisition is healthy. Only the returned edge in
                # the interrupted read exposes this original contradiction.
                pending.name = last_child_name
                last_child_name = None
            child = get_child(position)
            if not in_readiness or changes or (not complete_pending and fault != 'missing pending proof'):
                return child
            if fault == 'transient refusal' and position != 1:
                return child
            if fault == 'transient earlier identity' and position == 0:
                replacement = substitute_at(child, position)
                replacement.role, replacement.name = 'paragraph', 'Temporary projected evidence'
                return replacement
            changes += 1
            if fault == 'file children':
                ArrivalNode('paragraph', 'Unrelated file child', fixture.editor)
                return child
            if fault == 'shrink':
                fixture.panel.children.remove(pending)
                return child
            _, compare, details = self.confirmed(fixture, pending=pending)
            if expanded:
                fixture.panel.children.remove(details)
                ArrivalNode('push button', cv.action_label('View saved pages', self.version),
                            fixture.panel, states=cv.AVAILABLE)
                ArrivalNode('status', parent=fixture.panel)
                draft = ArrivalNode('section', parent=fixture.panel)
                ArrivalNode('paragraph', 'Continue editing the latest saved draft for this opportunity. Earlier Word version: '
                            f'{cv.FILENAME} · Version {self.version}.', draft)
                ArrivalNode('push button', cv.action_label('Open current CV draft', self.version),
                            draft, states=cv.AVAILABLE)
                ArrivalNode('push button', cv.action_label('Compare with current draft', self.version),
                            draft, states=cv.AVAILABLE)
                ArrivalNode('paragraph', parent=draft)
                fixture.panel.children.append(details)
            if fault == 'prefix replaced':
                replacement = ArrivalNode(pending.role, pending.name, states={'FOCUSABLE'})
                replacement.parent, replacement.registration = fixture.panel, pending.registration
                fixture.panel.children[fixture.panel.children.index(pending)] = replacement
            elif fault == 'prefix reordered':
                fixture.panel.children[:2] = reversed(fixture.panel.children[:2])
            elif fault == 'foreign suffix':
                compare.pid = 86
            elif fault == 'extra suffix':
                ArrivalNode('push button', 'Unrelated action', fixture.panel, states=cv.AVAILABLE)
            elif fault == 'wrong suffix order':
                fixture.panel.children[-2:] = [details, compare]
            elif fault == 'duplicate Compare':
                ArrivalNode(compare.role, compare.name, fixture.panel, states=cv.AVAILABLE)
            elif fault == 'transient returned identity':
                return substitute_at(child, position)
            elif fault == 'transient refusal':
                last_child_name = pending.name
                pending.name = f'Unconfirmed · {cv.FILENAME} · Version {self.version}'
            return child

        fixture.journey.key.side_effect = key
        with (self.clock(), patch.object(parent, 'getChildAtIndex', side_effect=get),
              patch.object(cv.LiveInspectArrival, 'inspect_readiness', observe_readiness),
              patch.object(cv.LiveInspectArrival, 'inspect_file', observe_full)):
            if fault is None:
                self.run_live(fixture)
            else:
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-arrival-'):
                    self.run_live(fixture)

        fixture.journey.key.assert_called_once_with('Return')
        self.assertEqual(len(set(deadlines)), 1)
        if fault in ('unrelated pending child', 'transient earlier identity'):
            # A strict prefix read can stop before the native append.
            self.assertLessEqual(changes, 1)
        else:
            self.assertEqual(changes, int(fault != 'earlier refusal'))
        if fault is None:
            self.assertEqual(attempts, [False, True, True])
            self.assertEqual(full, [3, 3])
            self.assertEqual([call.args[0] for call in fixture.journey.mark.call_args_list],
                             ['live-file-confirmed', 'live-original-text-compared'])
        else:
            if fault == 'unrelated pending child':
                self.assertIn(len(attempts), (1, 2))
            else:
                self.assertEqual(len(attempts), 1 if fault in ('missing pending proof', 'earlier refusal') else 2)
            self.assertEqual(full, [])
            fixture.journey.activate.assert_not_called()
            fixture.journey.mark.assert_not_called()

    def test_completed_inspect_reads_never_defer_a_direct_receipt_count_change(self):
        for changed_read in (1, 2):
            with self.subTest(changed_read=changed_read):
                fixture = self.saved()
                inspect = cv.LiveInspectArrival.inspect_file
                get_child = fixture.panel.getChildAtIndex
                full = 0
                mutated = False
                in_full = False

                def key(_):
                    self.back(fixture)
                    self.confirmed(fixture)

                def observe_full(arrival, file, title, *, before=False, **kwargs):
                    nonlocal full, in_full
                    if not before:
                        full += 1
                        in_full = True
                    try:
                        return inspect(arrival, file, title, before=before, **kwargs)
                    finally:
                        in_full = False

                def get(position):
                    nonlocal mutated
                    child = get_child(position)
                    if in_full and full == changed_read and not mutated:
                        mutated = True
                        ArrivalNode('paragraph', 'A new direct child during the full read', fixture.panel)
                    return child

                fixture.journey.key.side_effect = key
                stage = 'first' if changed_read == 1 else 'second'
                with (self.clock(), patch.object(fixture.panel, 'getChildAtIndex', side_effect=get),
                      patch.object(cv.LiveInspectArrival, 'inspect_file', observe_full),
                      self.assertRaisesRegex(cv.WindowFailure, f'^campaign-draft-original-inspect-arrival-{stage}-section$')):
                    self.run_live(fixture)
                self.assertTrue(mutated)
                self.assertEqual(full, changed_read)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()

    def test_inspect_reads_a_full_section_only_after_the_expanded_receipt_confirms(self):
        for staged in (False, True):
            with self.subTest(staged=staged):
                fixture = self.saved()
                ticks, reads, changes, pending = [0.0], [], [], []
                inspect = cv.LiveInspectArrival.inspect_file

                def observe_result(arrival, file, title, *, before=False, **kwargs):
                    if not before:
                        reads.append(ticks[0])
                    return inspect(arrival, file, title, before=before, **kwargs)

                def show_pending():
                    pending.append(self.outcome(
                        fixture, f'Checking the saved file… {cv.FILENAME} · Version {self.version}'))

                def show_confirmation():
                    self.expanded_controls(fixture)
                    result = self.confirmed(fixture, pending=pending[0] if pending else None)
                    if staged:
                        _, compare, details = result
                        fixture.panel.children.remove(compare)
                        fixture.panel.children.remove(details)
                        changes.append((.70, lambda: fixture.panel.children.extend((compare, details))))

                def key(_):
                    if staged:
                        changes.extend(((.20, lambda: self.back(fixture)), (.35, show_pending),
                                        (.50, show_confirmation)))
                    else:
                        self.back(fixture)
                        show_confirmation()

                def advance(duration):
                    ticks[0] += duration
                    while changes and ticks[0] >= changes[0][0]:
                        changes.pop(0)[1]()

                fixture.journey.key.side_effect = key
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: ticks[0]),
                      patch.object(cv.time, 'sleep', side_effect=advance),
                      patch.object(cv.LiveInspectArrival, 'inspect_file', observe_result)):
                    self.run_live(fixture)
                self.assertEqual(len(reads), 2)
                self.assertGreaterEqual(reads[0], .70 if staged else cv.SAVE_QUIET)
                fixture.journey.key.assert_called_once_with('Return')
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))
                self.assertEqual([call.args[0] for call in fixture.journey.mark.call_args_list],
                                 ['live-file-confirmed', 'live-original-text-compared'])

    def test_pending_inspect_refuses_lost_registration_reversion_or_timeout_before_any_full_read(self):
        for fault in ('registration', 'reverted', 'timeout'):
            with self.subTest(fault=fault):
                fixture = self.saved()
                ticks, reads = [0.0], []
                inspect = cv.LiveInspectArrival.inspect_file

                def observe_result(arrival, file, title, *, before=False, **kwargs):
                    if not before:
                        reads.append(ticks[0])
                    return inspect(arrival, file, title, before=before, **kwargs)

                def key(_):
                    self.back(fixture)
                    self.outcome(fixture, f'Checking the saved file… {cv.FILENAME} · Version {self.version}')

                def advance(duration):
                    ticks[0] += duration
                    if ticks[0] >= .30:
                        if fault == 'registration':
                            fixture.doc.registration = ArrivalNode('application')
                        elif fault == 'reverted':
                            fixture.activation.name = cv.action_label('Inspect exported CV', self.version)

                fixture.journey.key.side_effect = key
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: ticks[0]),
                      patch.object(cv.time, 'sleep', side_effect=advance),
                      patch.object(cv.LiveInspectArrival, 'inspect_file', observe_result),
                      self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-arrival-')):
                    self.run_live(fixture)
                self.assertEqual(reads, [])
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_inspect_stops_on_a_changed_control_before_the_second_complete_section(self):
        fixture = self.saved()
        reads = []
        inspect = cv.LiveInspectArrival.inspect_file
        confirmed = []

        def observe_result(arrival, file, title, *, before=False, **kwargs):
            result = inspect(arrival, file, title, before=before, **kwargs)
            if not before:
                reads.append(result)
                if len(reads) == 1:
                    compare = confirmed[0]
                    replacement = ArrivalNode(compare.role, compare.name, states=cv.AVAILABLE)
                    replacement.parent, replacement.registration = fixture.panel, compare.registration
                    fixture.panel.children[fixture.panel.children.index(compare)] = replacement
            return result

        def key(_):
            self.back(fixture)
            _, compare, _ = self.confirmed(fixture)
            confirmed.append(compare)

        fixture.journey.key.side_effect = key
        with (self.clock(), patch.object(cv.LiveInspectArrival, 'inspect_file', observe_result),
              self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-arrival-second-section$')):
            self.run_live(fixture)
        self.assertEqual(len(reads), 2)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.activate.assert_not_called()
        fixture.journey.mark.assert_not_called()

    def test_coalesced_inspect_never_restarts_a_failed_first_native_result_read(self):
        fixture = self.saved()
        read_times = []
        inspect = cv.LiveInspectArrival.inspect_file

        def observe_result(arrival, file, title, *, before=False):
            if not before:
                read_times.append(cv.time.monotonic())
                arrival.need(False, 'section')
            return inspect(arrival, file, title, before=before)

        def key(_):
            self.back(fixture)
            self.confirmed(fixture)
            self.event(fixture, fixture.panel, 'object:state-changed:showing')

        fixture.journey.key.side_effect = key
        with (self.clock(), patch.object(cv.LiveInspectArrival, 'inspect_file', observe_result),
              self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-arrival-first-section$')):
            self.run_live(fixture)
        self.assertEqual(len(read_times), 1)
        self.assertGreaterEqual(read_times[0], cv.SAVE_QUIET)
        fixture.journey.key.assert_called_once_with('Return')
        fixture.journey.activate.assert_not_called()
        fixture.journey.mark.assert_not_called()

    def test_setup_reads_the_full_current_offer_and_refuses_earlier_copy_and_a_different_workspace(self):
        file = SimpleNamespace(document=SimpleNamespace(version=self.version))
        identity = f'{cv.FILENAME} · Version {self.version}'
        setup_available = (f'Setup available · {identity}. Inspection records have not been set up for this workspace. '
                           'Setting them up here supports recording required passages for each saved version. '
                           'Earlier inspection records keep their original capabilities. Page inspection is unavailable.')
        prepared = (f'Set up inspection records · {identity}. Workspace location · /synthetic/workspace. '
                    'This establishes one local workspace record with support for confirming required passages. '
                    'Page inspection is unavailable.')
        cancelled = (f'Setup cancelled · {identity}. The setup confirmation was withdrawn. Page inspection is unavailable. '
                     'Choose Check inspection record to check this version.')
        finished = (f'Inspection records were set up · {identity}. Page inspection is unavailable. '
                    'Choose Check inspection record to check this version.')
        uninspected = (f'Uninspected · {identity}. No inspection attempt is recorded for this version. '
                       'Page inspection is unavailable.')
        for fault in ('none', 'old available', 'old offer', 'other workspace'):
            with self.subTest(fault=fault):
                seen = [setup_available, prepared, cancelled, setup_available, prepared, finished, uninspected]
                if fault == 'old available':
                    seen[0] = (f'Setup available · {identity}. Inspection records have not been set up for this workspace. '
                               'Page inspection is unavailable.')
                elif fault == 'old offer':
                    seen[1] = (f'Set up inspection records · {identity}. Workspace location: /synthetic/workspace. '
                               'This establishes one local workspace record. Page inspection is unavailable.')
                elif fault == 'other workspace':
                    seen[1] = prepared.replace('/synthetic/workspace', '/synthetic/other')
                journey = Mock()
                journey.read.side_effect = lambda value, *, reason: cv.require(value == seen.pop(0), reason)
                workspace = Mock(root='/synthetic/workspace')
                workspace.snapshot.return_value = 'baseline'

                def confirm_setup(previous, document):
                    self.assertEqual(previous, 'baseline')
                    self.assertIs(document, file)
                    self.assertEqual(journey.activate.call_args.args[0],
                                     cv.action_label('Confirm setup', self.version))
                    workspace.snapshot.return_value = 'settled'
                    return 'generation', 'settled'

                workspace.setup.side_effect = confirm_setup
                if fault == 'none':
                    self.assertEqual(cv.setup_record(journey, workspace, file), 'generation')
                    workspace.setup.assert_called_once_with('baseline', file)
                    self.assertEqual(workspace.snapshot.call_count, 7)
                    self.assertEqual(seen, [])
                    self.assertEqual([entry.args[0] for entry in journey.activate.call_args_list],
                                     [cv.action_label(action, self.version) for action in
                                      ('Check inspection record', 'Set up inspection records', 'Cancel',
                                       'Check inspection record', 'Set up inspection records', 'Confirm setup',
                                       'Check inspection record')])
                else:
                    with self.assertRaisesRegex(cv.WindowFailure, '^campaign-setup$'):
                        cv.setup_record(journey, workspace, file)
                    self.assertEqual(journey.activate.call_count, 1 if fault == 'old available' else 2)
                    workspace.setup.assert_not_called()

    def test_stale_confirmation_missing_original_or_changed_native_focus_stops_before_return(self):
        for fault in ('stale confirmation', 'missing original', 'changed focus'):
            with self.subTest(fault=fault):
                fixture = self.saved()
                if fault == 'stale confirmation':
                    self.confirmed(fixture)
                elif fault == 'missing original':
                    fixture.current.return_value = False
                else:
                    def lose_focus():
                        fixture.activation.states.discard('FOCUSED')
                        return True
                    fixture.current.side_effect = lose_focus
                with self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-'):
                    self.run_live(fixture)
                fixture.journey.key.assert_not_called()
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()

    def test_wrong_version_wrong_owner_refusal_pending_duplicate_or_crossed_controls_stop(self):
        for fault in ('wrong version', 'wrong owner', 'refusal', 'pending', 'duplicate', 'late duplicate', 'crossed'):
            with self.subTest(fault=fault):
                fixture = self.saved()

                def key(_):
                    self.back(fixture)
                    if fault == 'refusal':
                        self.outcome(fixture, f'Unconfirmed · {cv.FILENAME} · Version {self.version}. The original '
                                              'save could not be verified. Choose Back to check the receipt again.')
                    elif fault == 'pending':
                        self.outcome(fixture, f'Checking the saved file… {cv.FILENAME} · Version {self.version}')
                    else:
                        other = '22345678-1234-4234-8234-123456789abc' if fault == 'wrong version' else None
                        parent = ArrivalNode('section', parent=fixture.editor) if fault == 'crossed' else None
                        _, compare, _ = self.confirmed(fixture, version=other, compare_parent=parent)
                        if fault == 'wrong owner':
                            compare.pid = 86
                        elif fault in ('duplicate', 'late duplicate'):
                            duplicate = ArrivalNode('push button', compare.name, fixture.panel, states=cv.AVAILABLE)
                            if fault == 'duplicate':
                                fixture.panel.children.remove(duplicate)
                                fixture.panel.children.insert(fixture.panel.children.index(compare), duplicate)

                # Readiness inspects all immediate receipt controls, including
                # a competing Compare after the details heading.
                refusal = 'arrival-conflict$' if fault in ('duplicate', 'late duplicate') else 'arrival-'
                fixture.journey.key.side_effect = key
                with self.clock(), self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-' + refusal):
                    self.run_live(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()
                self.assertEqual(fixture.listener.deregister.call_count, len(cv.ARRIVAL_EVENTS))

    def test_inspect_pins_the_original_receipt_group_at_every_read(self):
        for stage in ('before Return', 'pending', 'confirmed', 'final projection'):
            for fault in ('renamed', 'replacement', 'duplicate', 'foreign owner'):
                with self.subTest(stage=stage, fault=fault):
                    fixture = self.saved()

                    def change():
                        panel = fixture.panel
                        if fault == 'renamed':
                            panel.name = panel.name[:-1] + 'd'
                        elif fault == 'replacement':
                            replacement = ArrivalNode(panel.role, panel.name)
                            replacement.parent, replacement.registration = panel.parent, panel.registration
                            replacement.children = panel.children
                            for child in replacement.children:
                                child.parent = replacement
                            panel.parent.children[panel.get_index_in_parent()] = replacement
                        elif fault == 'duplicate':
                            ArrivalNode(panel.role, panel.name, panel.parent)
                        else:
                            panel.pid = 86

                    def key(_):
                        self.back(fixture)
                        if stage == 'pending':
                            name = f'Checking the saved file… {cv.FILENAME} · Version {self.version}'
                            self.outcome(fixture, name)
                        else:
                            self.confirmed(fixture)
                        if stage != 'final projection':
                            change()

                    if stage == 'before Return':
                        focus = fixture.journey.focus.side_effect

                        def focus_then_change(*args, **kwargs):
                            node = focus(*args, **kwargs)
                            change()
                            return node

                        fixture.journey.focus.side_effect = focus_then_change
                    elif stage == 'final projection':
                        snapshot = fixture.journey.snapshot.side_effect

                        def project():
                            if fixture.journey.key.called:
                                change()
                            return snapshot()

                        fixture.journey.snapshot.side_effect = project
                    fixture.journey.key.side_effect = key
                    with self.clock(), self.assertRaisesRegex(cv.WindowFailure, '^campaign-draft-original-inspect-'):
                        self.run_live(fixture)
                    if stage == 'before Return':
                        fixture.journey.key.assert_not_called()
                    else:
                        fixture.journey.key.assert_called_once_with('Return')
                    fixture.journey.activate.assert_not_called()
                    fixture.journey.mark.assert_not_called()

    def test_compare_input_rechecks_the_original_receipt_and_complete_result(self):
        for fault, reason in (('replacement', 'campaign-comparison'), ('copied compare', 'campaign-control')):
            with self.subTest(fault=fault):
                fixture = self.saved()

                def key(_):
                    self.back(fixture)
                    self.confirmed(fixture)

                def activate(name, reason, *, selector, **_):
                    self.assertEqual(name, cv.action_label('Compare saved text', self.version))
                    if fault == 'replacement':
                        panel = fixture.panel
                        replacement = ArrivalNode(panel.role, panel.name)
                        replacement.parent, replacement.registration = panel.parent, panel.registration
                        replacement.children = panel.children
                        for child in replacement.children:
                            child.parent = replacement
                        panel.parent.children[panel.get_index_in_parent()] = replacement
                    else:
                        ArrivalNode('push button', name, fixture.editor, states=cv.AVAILABLE)
                    selector(fixture.projection())
                    self.fail('Changed receipt reached Compare')

                fixture.journey.key.side_effect = key
                fixture.journey.activate.side_effect = activate
                with self.clock(), self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                    self.run_live(fixture)
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.mark.assert_called_once_with('live-file-confirmed')

    def test_first_inspect_positions_from_current_receipt_and_requires_progress(self):
        for case in ('already visible', 'below', 'above', 'no progress', 'changed pair', 'expired before movement'):
            with self.subTest(case=case):
                fixture = self.saved()
                leaves = []
                movement = []

                def key(_):
                    self.back(fixture)
                    _, _, details = self.confirmed(fixture)
                    leaves.extend(self.native_pairs(details, wrapped=True))

                def snapshot():
                    rows = fixture.projection()
                    if leaves:
                        pair = leaves[-2:]
                        value = next(row for row in rows if row['id'] is pair[-1])
                        term = next(row for row in rows if row['id'] is pair[0])
                        if case != 'already visible' and (not movement or case == 'no progress'):
                            # Keep the term in the viewport. The entire pair
                            # only qualifies after the original value comes in.
                            term['rect'] = (10, 70, 25, 16) if case != 'above' else (10, 10, 25, 16)
                            value['rect'] = (40, 92, 40, 16) if case != 'above' else (40, -8, 40, 16)
                        if movement and case == 'changed pair':
                            value['name'] += ' changed'
                    return rows, (0, 0, 100, 100)

                def scroll(*args, **_):
                    self.assertEqual(args[:2], ('xdotool', 'mousemove'))
                    self.assertEqual(args[-1], '4' if case == 'above' else '5')
                    self.assertLess(int(args[-2]), 36)
                    movement.append(args[-1])
                    self.assertLessEqual(len(movement), 2)

                fixture.journey.key.side_effect = key
                fixture.journey.snapshot.side_effect = snapshot
                with self.clock() as tick, patch.object(cv, 'command', side_effect=scroll) as command:
                    fixture.journey.owned_keyboard = Mock(
                        side_effect=lambda: tick.__setitem__(0, 15) if case == 'expired before movement' else None)
                    if case in ('already visible', 'below', 'above'):
                        self.run_live(fixture)
                        self.assertEqual(movement, [] if case == 'already visible' else ['4' if case == 'above' else '5'])
                        self.assertEqual(fixture.journey.activate.call_count, 2)
                    else:
                        reason = ('campaign-draft-original-inspect-arrival-position-timeout'
                                  if case == 'expired before movement' else 'campaign-draft-original-inspect-position')
                        with self.assertRaisesRegex(cv.WindowFailure, '^' + reason + '$'):
                            self.run_live(fixture)
                        fixture.journey.activate.assert_not_called()
                        fixture.journey.mark.assert_not_called()
                        if case == 'expired before movement':
                            command.assert_not_called()
                fixture.journey.key.assert_called_once_with('Return')

    def test_ordinary_scan_keeps_its_original_initial_movement(self):
        fixture = self.saved()
        fixture.journey.after_draft = 'save'
        fixture.journey.owned_keyboard = Mock()
        item = fixture.projection()[-1]
        first = ([dict(item, rect=(5, 110, 30, 20))], (0, 0, 100, 100))
        fixture.journey.snapshot.side_effect = [([dict(item, rect=(5, 20, 30, 20))], first[1])]
        with self.clock(), patch.object(cv, 'command') as command:
            fixture.journey.scan(lambda rows: [rows], 'campaign-file', first=first, arrival=15)
        self.assertEqual(command.call_args.args[-2:], ('36', '4'))
        fixture.journey.key.assert_not_called()

    def test_broken_read_and_interrupted_scan_are_terminal_with_recovery_queued(self):
        for stage, failure_read in (('read', 3), ('position', 4)):
            with self.subTest(stage=stage):
                fixture = self.saved()
                clipped_pair = []

                def key(_):
                    self.back(fixture)
                    _, _, details = self.confirmed(fixture)
                    clipped_pair.extend(details.children[-2:])

                def snapshot():
                    rows = fixture.projection()
                    call = fixture.journey.snapshot.call_count
                    if call == failure_read:
                        raise cv.WindowFailure('campaign-draft-tree-recheck-content')
                    if stage == 'position' and call == 3:
                        term, value = clipped_pair
                        next(row for row in rows if row['id'] is term)['rect'] = (5, 95, 25, 20)
                        next(row for row in rows if row['id'] is value)['rect'] = (35, 95, 40, 20)
                    return rows, (0, 0, 100, 100)

                fixture.journey.key.side_effect = key
                fixture.journey.snapshot.side_effect = snapshot
                fixture.journey.owned_keyboard = Mock()
                with (self.clock(), patch.object(cv, 'command') as command,
                      self.assertRaisesRegex(cv.WindowFailure, f'^campaign-draft-original-inspect-{stage}$')):
                    self.run_live(fixture)
                self.assertEqual(fixture.journey.snapshot.call_count, failure_read)
                if stage == 'position':
                    command.assert_called_once_with('xdotool', 'mousemove', '8', '50', 'click', '--repeat', '1', '5',
                                                    reason='campaign-input')
                else:
                    command.assert_not_called()
                fixture.journey.key.assert_called_once_with('Return')
                fixture.journey.activate.assert_not_called()
                fixture.journey.mark.assert_not_called()


@unittest.skipUnless(sys.platform == 'linux', 'The installed keyboard actor uses Linux accessibility.')
class InitialWordInputDiagnostics(unittest.TestCase):
    def test_exact_input_step_attribution_keeps_the_original_operations(self):
        class Recorder:
            def __init__(self):
                self.input_tree_step = None
                self.calls = []
            def __getattr__(self, name):
                def record(*args, **kwargs):
                    self.calls.append((name, args, kwargs, self.input_tree_step))
                return record

        def run(word_copy):
            actor = Recorder()
            def profile(journey, words, source, caption):
                journey.calls.append(('profile_read', (words, source, caption), {}, journey.input_tree_step))
            with (patch.object(cv, 'read_profile_source', side_effect=profile),
                  patch.object(cv, 'read_saved_profile_fact', side_effect=profile)):
                if word_copy:
                    cv.create_inputs(actor, word_copy=True)
                else:
                    cv.create_inputs(actor)
            self.assertIsNone(actor.input_tree_step)
            return actor.calls

        ordinary, checked = run(False), run(True)
        self.assertEqual([call[:3] for call in checked], [call[:3] for call in ordinary])
        def stage(name, value, occurrence=0):
            return [call[3] for call in checked if call[0] == name and call[1] and call[1][0] == value][occurrence]
        for name, value, occurrence, expected in (
            ('activate', 'Create a goal', 0, 'create'), ('text', 'Goal title', 0, 'goal-title'),
            ('activate', 'Save goal', 0, 'goal-save'), ('activate', 'Career profile', 0, 'profile'),
            ('activate', 'Add a fact', 0, 'fact-two-entry'), ('activate', 'Review fact', 0, 'fact-two-review'),
            ('activate', 'Confirm and save', 0, 'fact-two-save'), ('activate', 'Add a fact', 1, 'fact-one-entry'),
            ('activate', 'Review fact', 1, 'fact-one-review'), ('activate', 'Confirm and save', 1, 'fact-one-save'),
            ('activate', 'Back to Today', 1, 'today'), ('read', 'Today', 0, 'today'),
        ):
            with self.subTest(step=expected):
                self.assertEqual(stage(name, value, occurrence), expected)
        for index, phase in enumerate(cv.FACT_READBACK_STEPS):
            saved = [call for call in checked if call[0] == 'profile_read' and call[1][-1] == 'Source:'][index]
            self.assertEqual(saved[3], phase)
        facts = [call[1][1] for call in checked if call[0] == 'text' and call[1][0] == 'What did you do?']
        self.assertEqual(facts, [words for words, _ in reversed(cv.FACTS)])

    def test_native_tree_failure_preserves_first_guard_and_dispatches_no_key(self):
        for native_reason, guard in (('campaign-draft-tree-recheck-content', 'recheck-content'),
                                     ('today-tree', 'acquisition')):
            with self.subTest(guard=guard):
                app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(
                    side_effect=cv.WindowFailure(native_reason)))
                journey = cv.Journey(app, Mock())
                self.assertIsNone(journey.input_tree_step)
                journey.input_tree_step = 'create'
                with patch.object(cv, 'command') as command, self.assertRaises(cv.InputTreeFailure) as caught:
                    journey.wait(lambda *_: self.fail('read after refusal'), 'campaign-control')
                self.assertEqual(caught.exception.reason, f'word-copy-input-create-{guard}')
                app.snapshot.assert_called_once_with(today=True, interactive=True, interactive_diagnostics='word-copy')
                command.assert_not_called()

    def test_projection_ancestry_document_and_initial_binding_refuse_once(self):
        app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(return_value=([], (0, 0, 100, 100))))
        for guard in ('projection', 'ancestry', 'document'):
            with self.subTest(guard=guard):
                journey = cv.Journey(app, Mock())
                journey.input_tree_step = 'create' if guard == 'document' else 'fact-two-review'
                journey.ancestry = 'prior' if guard == 'ancestry' else None
                journey.starting_document_path = ('old',) if guard == 'document' else None
                projection = Mock(side_effect=cv.WindowFailure('campaign-tree')) if guard == 'projection' else Mock(return_value=[])
                app.snapshot.reset_mock()
                with patch.object(cv, 'campaign_window_rows', projection), \
                     patch.object(cv, 'campaign_ancestry', return_value='new'), \
                     patch.object(cv, 'campaign_document_path', return_value=('other',)), \
                     self.assertRaises(cv.InputTreeFailure) as caught:
                    journey.snapshot()
                self.assertEqual(caught.exception.reason, f'word-copy-input-{journey.input_tree_step}-{guard}')
                app.snapshot.assert_called_once_with(today=True, interactive=True, interactive_diagnostics='word-copy')
        journey = cv.Journey(app, Mock())
        journey.input_tree_step = 'create'
        journey.starting_document_path = ('old',)
        with patch.object(journey, 'snapshot', return_value=([], (0, 0, 100, 100))) as snapshot, \
             patch.object(cv, 'verify_initial_empty_today', return_value=(object(), 'different')), \
             patch.object(journey, 'key') as key, self.assertRaises(cv.InputTreeFailure) as caught:
            journey.activate_initial_goal('expected', 'campaign-control', False)
        self.assertEqual(caught.exception.reason, 'word-copy-input-create-binding')
        snapshot.assert_called_once()
        key.assert_not_called()

    def test_refused_wait_is_not_retried_after_a_transition(self):
        app = SimpleNamespace(process=SimpleNamespace(pid=42), snapshot=Mock(
            side_effect=cv.WindowFailure('campaign-draft-tree-recheck-content')))
        journey = cv.Journey(app, Mock())
        journey.input_tree_step = 'fact-one-save'
        with patch.object(cv.time, 'sleep') as sleep, patch.object(journey, 'key') as key, \
             self.assertRaises(cv.InputTreeFailure) as caught:
            journey.wait(lambda *_: True, 'campaign-control')
        self.assertEqual(caught.exception.reason, 'word-copy-input-fact-one-save-recheck-content')
        app.snapshot.assert_called_once()
        sleep.assert_not_called()
        key.assert_not_called()


    @staticmethod
    def saved_fact(words, source, *, split=False):
        result = [row('profile', None, 'landmark', 'Career profile'),
                  row('profile-title', 'profile', 'heading', 'Career profile'),
                  row('record', 'profile', 'article'), row('kind', 'record', 'heading', 'Employment'),
                  row('words', 'record', 'paragraph', text=words)]
        if split:
            result.extend((row('source', 'record', 'paragraph'), row('prefix', 'source', 'static', 'Source:'),
                           row('citation', 'source', 'text', source)))
        else:
            result.append(row('source', 'record', 'paragraph', text='Source: ' + source))
        result.append(row('confirmed', 'record', 'paragraph', text='Confirmed by you · Saved on this device'))
        return result

    def test_both_saved_fact_readbacks_are_owned_bounded_and_do_not_activate(self):
        for index, (words, source) in enumerate(reversed(cv.FACTS)):
            with self.subTest(index=index):
                saved = self.saved_fact(words, source, split=index == 1)
                journey = cv.Journey(Mock(), Mock())
                journey.input_tree_step = cv.FACT_READBACK_STEPS[index]
                journey.owned_keyboard = Mock()
                journey.snapshot = Mock(return_value=(saved, (0, 0, 100, 100)))
                with (patch.object(cv.time, 'monotonic', return_value=0),
                      patch.object(cv.time, 'sleep') as sleep, patch.object(journey, 'key') as key,
                      patch.object(cv, 'command') as command):
                    cv.read_saved_profile_fact(journey, words, source, 'Source:')
                sleep.assert_called_once_with(cv.FACT_REDRAW_PAUSE)
                self.assertEqual(journey.owned_keyboard.call_count, 2)
                journey.snapshot.assert_called_once_with()
                key.assert_not_called()
                command.assert_not_called()

    def test_readback_refuses_wrong_source_review_caption_and_crossed_record(self):
        words, source = cv.FACTS[0]
        for kind in ('wrong-source', 'review-caption', 'crossed-record', 'malformed-source', 'changed-wording'):
            with self.subTest(kind=kind):
                saved = self.saved_fact(words, source)
                if kind == 'wrong-source':
                    saved[-2]['text'] = 'Source: Other record'
                elif kind == 'review-caption':
                    saved[-2]['text'] = 'Source reference: ' + source
                elif kind == 'crossed-record':
                    saved[-2]['parent'] = 'other-record'
                    saved.append(row('other-record', 'profile', 'article'))
                elif kind == 'malformed-source':
                    saved.append(row('contradiction', 'source', 'text', 'Other record'))
                else:
                    saved[-3]['text'] = 'Other wording'
                journey = cv.Journey(Mock(), Mock())
                journey.input_tree_step = 'fact-one-readback'
                journey.owned_keyboard = Mock()
                journey.snapshot = Mock(return_value=(saved, (0, 0, 100, 100)))
                with (patch.object(cv.time, 'monotonic', return_value=0), patch.object(cv.time, 'sleep'),
                      patch.object(cv, 'command') as command,
                      self.assertRaisesRegex(cv.InputTreeFailure, '^word-copy-input-fact-one-readback-binding$')):
                    cv.read_saved_profile_fact(journey, words, source, 'Source:')
                journey.snapshot.assert_called_once_with()
                command.assert_not_called()

    def test_pre_dispatch_failure_never_changes_to_readback(self):
        class Recorder:
            input_tree_step = None
            stopped = None
            def activate(self, label):
                if label == 'Confirm and save':
                    self.stopped = self.input_tree_step
                    raise cv.WindowFailure('campaign-input')
            def __getattr__(self, _name):
                return Mock()

        journey = Recorder()
        with (patch.object(cv, 'read_profile_source'), patch.object(cv, 'read_saved_profile_fact') as result,
              self.assertRaisesRegex(cv.WindowFailure, '^campaign-input$')):
            cv.create_inputs(journey, word_copy=True)
        self.assertEqual(journey.stopped, 'fact-two-save')
        self.assertIsNone(journey.input_tree_step)
        result.assert_not_called()

    def test_passive_pause_failure_and_first_structure_refusal_never_retry(self):
        words, source = cv.FACTS[0]
        for case in ('owner', 'deadline', 'structure'):
            with self.subTest(case=case):
                journey = cv.Journey(Mock(), Mock())
                journey.input_tree_step = 'fact-one-readback'
                expired = [0]
                journey.owned_keyboard = Mock(side_effect=[None, cv.WindowFailure('campaign-keyboard')]
                                              if case == 'owner' else None)
                journey.snapshot = Mock(side_effect=cv.InputTreeFailure('fact-one-readback', 'recheck-structure'))
                expected = {'owner': 'campaign-keyboard', 'deadline': 'word-copy-input-fact-one-readback-deadline',
                            'structure': 'word-copy-input-fact-one-readback-recheck-structure'}[case]

                def sleep(seconds):
                    expired[0] += 15 if case == 'deadline' else seconds

                with (patch.object(cv.time, 'monotonic', side_effect=lambda: expired[0]),
                      patch.object(cv.time, 'sleep', side_effect=sleep) as pause,
                      patch.object(cv, 'command') as command,
                      self.assertRaisesRegex(cv.WindowFailure, '^' + expected + '$')):
                    cv.read_saved_profile_fact(journey, words, source, 'Source:')
                pause.assert_called_once()
                self.assertEqual(journey.snapshot.call_count, int(case == 'structure'))
                command.assert_not_called()

    def test_unchanged_pending_review_never_satisfies_saved_readback(self):
        words, source = cv.FACTS[0]
        pending = [row('review', None, 'section'), row('title', 'review', 'heading', 'Review fact'),
                   row('words', 'review', 'paragraph', text=words),
                   row('source', 'review', 'paragraph', text='Source reference: ' + source),
                   row('save', 'review', 'push button', 'Saving…')]
        journey = cv.Journey(Mock(), Mock())
        journey.input_tree_step = 'fact-one-readback'
        journey.owned_keyboard = Mock()
        journey.snapshot = Mock(return_value=(pending, (0, 0, 100, 100)))
        clock = [0]
        def sleep(seconds):
            clock[0] += seconds

        with (patch.object(cv.time, 'monotonic', side_effect=lambda: clock[0]),
              patch.object(cv.time, 'sleep', side_effect=sleep),
              patch.object(journey, 'scan') as scan,
              self.assertRaisesRegex(cv.InputTreeFailure, '^word-copy-input-fact-one-readback-deadline$')):
            cv.read_saved_profile_fact(journey, words, source, 'Source:')
        scan.assert_not_called()
        self.assertGreater(journey.snapshot.call_count, 1)


    def test_returned_record_positioning_shares_deadline_and_retains_native_leaves(self):
        words, source = cv.FACTS[0]
        original = self.saved_fact(words, source)
        original[-2]['rect'] = (10, 160, 50, 20)
        moved = [dict(item) for item in original]
        moved[-2]['id'] = 'another-source'
        moved[-2]['rect'] = (5, 5, 50, 20)
        for variant in ('deadline', 'replaced-source'):
            with self.subTest(variant=variant):
                journey = cv.Journey(Mock(), Mock())
                journey.input_tree_step = 'fact-one-readback'
                clock = [0]
                journey.snapshot = Mock(side_effect=[(original, (0, 0, 100, 100)), (moved, (0, 0, 100, 100))])
                journey.owned_keyboard = Mock(side_effect=lambda: None)

                def sleep(seconds):
                    clock[0] += seconds

                def owner():
                    if variant == 'deadline' and journey.owned_keyboard.call_count == 3:
                        clock[0] = 15

                journey.owned_keyboard.side_effect = owner
                expected = 'deadline' if variant == 'deadline' else 'binding'
                with (patch.object(cv.time, 'monotonic', side_effect=lambda: clock[0]),
                      patch.object(cv.time, 'sleep', side_effect=sleep),
                      patch.object(cv, 'command') as command,
                      self.assertRaisesRegex(cv.InputTreeFailure, '^word-copy-input-fact-one-readback-' + expected + '$')):
                    cv.read_saved_profile_fact(journey, words, source, 'Source:')
                if variant == 'deadline':
                    command.assert_not_called()
                    journey.snapshot.assert_called_once_with()
                else:
                    command.assert_called_once()
                    self.assertEqual(journey.snapshot.call_count, 2)


    def test_returned_profile_refresh_is_pending_until_one_exact_complete_record(self):
        words, source = cv.FACTS[0]
        ready = self.saved_fact(words, source)
        refreshing = self.saved_fact(words, source)
        refreshing[2]['parent'] = refreshing[2]['actual_parent'] = 'session-results'
        refreshing[2:2] = [row('refresh', 'profile', 'paragraph', text=cv.FACT_REFRESHING),
                           row('session-results', 'profile', 'section'),
                           row('session-notice', 'session-results', 'paragraph', text=cv.FACT_SESSION_ONLY)]
        journey = cv.Journey(Mock(), Mock())
        journey.input_tree_step = 'fact-one-readback'
        journey.owned_keyboard = Mock()
        journey.snapshot = Mock(side_effect=[(refreshing, (0, 0, 100, 100)), (ready, (0, 0, 100, 100))])
        with (patch.object(cv.time, 'monotonic', return_value=0),
              patch.object(cv.time, 'sleep'), patch.object(journey, 'key') as key, patch.object(cv, 'command') as command):
            cv.read_saved_profile_fact(journey, words, source, 'Source:')
        self.assertEqual(journey.snapshot.call_count, 2)
        key.assert_not_called()
        command.assert_not_called()


    def test_exact_fact_in_refused_refresh_is_never_a_durable_readback(self):
        words, source = cv.FACTS[0]
        for positioning in (False, True):
            notices = (*cv.FACT_READBACK_REFUSALS, cv.FACT_REFRESHING) if positioning else cv.FACT_READBACK_REFUSALS
            for notice in notices:
                with self.subTest(positioning=positioning, notice=notice):
                    ready = self.saved_fact(words, source)
                    fallback = self.saved_fact(words, source)
                    fallback[2]['parent'] = 'session-results'
                    fallback[2]['actual_parent'] = 'session-results'
                    fallback[2:2] = [row('session-results', 'profile', 'section'),
                                     row('refresh-notice', 'session-results', 'paragraph', text=notice)]
                    acquisition = [(fallback, (0, 0, 100, 100))]
                    if positioning:
                        ready[-2]['rect'] = (10, 160, 50, 20)
                        acquisition.insert(0, (ready, (0, 0, 100, 100)))
                    journey = cv.Journey(Mock(), Mock())
                    journey.input_tree_step = 'fact-one-readback'
                    journey.owned_keyboard = Mock()
                    journey.snapshot = Mock(side_effect=acquisition)
                    with (patch.object(cv.time, 'monotonic', return_value=0), patch.object(cv.time, 'sleep'),
                          patch.object(journey, 'key') as key, patch.object(cv, 'command') as command,
                          self.assertRaisesRegex(cv.InputTreeFailure, '^word-copy-input-fact-one-readback-binding$')):
                        cv.read_saved_profile_fact(journey, words, source, 'Source:')
                    self.assertEqual(journey.snapshot.call_count, len(acquisition))
                    self.assertEqual(command.call_count, int(positioning))
                    key.assert_not_called()


    def test_fact_readback_has_no_initial_document_refusal_label(self):
        for step in cv.FACT_READBACK_STEPS:
            with self.subTest(step=step):
                self.assertEqual(cv.InputTreeFailure(step, 'document').reason, 'campaign-tree')


    def test_conflicting_failed_refresh_precedes_a_loading_frame(self):
        words, source = cv.FACTS[0]
        contradictory = self.saved_fact(words, source)
        contradictory.extend((row('loading', 'profile', 'paragraph', text=cv.FACT_REFRESHING),
                              row('failure', 'profile', 'paragraph', text=cv.FACT_REFRESH_FAILED),
                              row('notice', 'profile', 'paragraph', text=cv.FACT_SESSION_ONLY)))
        journey = cv.Journey(Mock(), Mock())
        journey.input_tree_step = 'fact-one-readback'
        journey.owned_keyboard = Mock()
        journey.snapshot = Mock(return_value=(contradictory, (0, 0, 100, 100)))
        with (patch.object(cv.time, 'monotonic', return_value=0), patch.object(cv.time, 'sleep'),
              patch.object(cv, 'command') as command,
              self.assertRaisesRegex(cv.InputTreeFailure, '^word-copy-input-fact-one-readback-binding$')):
            cv.read_saved_profile_fact(journey, words, source, 'Source:')
        journey.snapshot.assert_called_once_with()
        command.assert_not_called()


if __name__ == '__main__':
    unittest.main()
