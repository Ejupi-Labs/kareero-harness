"""Synthetic accessibility samples only. No desktop, GI connection or input."""
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import receipt_window as view
from installed_inbox_check import CheckFailure


EXPECTED = dict(publicationId='3e4be417-5d1b-4797-a7fe-48ef6c20f5aa', attemptId='attempt-1',
                packetVersionId='packet-1', fileVersionId='file-1', fileSha256='a'*64)
VIEW = (0, 0, 960, 700)


def row(name, role='paragraph', *, focused=False, disabled=False, path=(), count=0):
    states = {'VISIBLE', 'SHOWING'}
    if not disabled:
        states.update(('SENSITIVE', 'ENABLED'))
    if focused:
        states.add('FOCUSED')
    return dict(name=name, role=role, text='', states=states, rect=(24, 82, 200, 46), path=path, count=count)


def files(label, path):
    return [row('', 'list', path=path, count=1), row(label, 'list item', path=path+(0,))]


def assessment():
    label = 'Synthetic bakery · lever / fixture / ' + EXPECTED['publicationId']
    return [row('Campaign document packet', 'heading', path=(0,)),
            row('Current eligible assessment.', path=(1,)), row('', 'list', path=(2,), count=1),
            dict(row(label, 'list item', path=(2, 0), count=2), text='\ufffc'+label+'\ufffc'),
            row('•', 'text', path=(2, 0, 0)), row(view.DOCUMENTS, 'button', path=(2, 0, 1))]


def receipt():
    return [row(view.APPLY, 'heading'), row('Synthetic bakery'),
            row('Verified publication: lever · fixture · ' + EXPECTED['publicationId']),
            row('Browser form', 'heading'), row(view.CHECK, 'push button', focused=True),
            row(view.UNCERTAIN), row('Last saved browser status', 'heading'), row('Unconfirmed', 'heading'),
            row('Attempt: attempt-1'), row('Documents selected for this attempt', 'heading', path=(9,)),
            *files('• synthetic.pdf · CV · SHA-256 ' + 'a'*64, (10,)),
            row('Saved documents', 'heading', path=(11,)), *files('synthetic.pdf · CV', (12,)),
            row(view.BACK, 'button'), row(view.GMAIL, 'button', disabled=True)]


def restored():
    return [row('Prepare documents', 'heading'), row('Saved packet', 'heading', path=(1,)),
            row('Packet version packet-1', path=(2,)), row('Opportunity: Synthetic bakery', path=(3,)),
            row('Verified source: lever · fixture · Posting reference: ' + EXPECTED['publicationId'], path=(4,)),
            *files('synthetic.pdf · CV · Version file-1 · ' + 'a'*64, (5,)),
            row(view.CHANNELS, 'button', focused=True, path=(7,)), row('Saved reviews and packets', 'heading'),
            row('Saved · Packet version packet-1', path=(8, 0)),
            row('Open review · Saved · Packet version packet-1', 'button', path=(8, 1)),
            *files('CV · synthetic.pdf · Version file-1', (8, 2))]


class ReceiptTests(unittest.TestCase):
    def test_exact_native_marker_and_button_are_separate(self):
        rows = assessment()
        view._evidence(rows, EXPECTED, 2)
        rows.pop(4)
        rows[3]['count'] = 1
        rows[4]['path'] = (2, 0, 0)
        with self.assertRaisesRegex(CheckFailure, '^receipt-marker$'):
            view._evidence(rows, EXPECTED, 2)
        rows[3]['text'] = '• ' + rows[3]['name'] + '\ufffc'
        view._evidence(rows, EXPECTED, 2)
        rows[3]['text'] = rows[3]['name']
        view._evidence(rows, EXPECTED, 2)

    def test_assessment_rejects_foreign_or_reordered_objects_and_namesakes(self):
        for change in (
                lambda rows: rows[4].update(path=(1, 0)),
                lambda rows: rows[4].update(text='1.'),
                lambda rows: rows[4].update(role='button'),
                lambda rows: rows[4].update(count=1),
                lambda rows: rows[4]['states'].add('EDITABLE'),
                lambda rows: rows[4]['states'].add('FOCUSABLE'),
                lambda rows: rows[5].update(path=(2, 1, 0)),
                lambda rows: rows[5].update(text='Review adoption'),
                lambda rows: rows[5].update(count=1),
                lambda rows: rows[3].update(text='\ufffc'+rows[3]['text']),
                lambda rows: rows[3].update(text=rows[3]['text']+'\ufffc'),
                lambda rows: rows[3].update(name=rows[3]['name'][:-1]+'b'),
                lambda rows: rows[3].update(text='Synthetic bakery'),
                lambda rows: rows[2].update(count=2),
                lambda rows: rows[2].update(name='other'),
                lambda rows: rows.append(rows[5].copy()),
                lambda rows: rows.append(rows.pop(4))):
            rows = assessment()
            change(rows)
            with self.assertRaises(CheckFailure):
                view._evidence(rows, EXPECTED, 2)

    def test_heading_status_and_identity_fail_separately(self):
        for index, code in ((0, 'heading'), (1, 'status'), (3, 'item-name-other')):
            rows = assessment()
            rows[index]['name'] = 'wrong'
            with self.assertRaisesRegex(CheckFailure, '^receipt-'+code+'$'):
                view._evidence(rows, EXPECTED, 2)

    def test_list_boundary_refuses_the_first_structural_mismatch(self):
        for change, code in (
                (lambda rows: rows[2].update(count=2, name='other'), 'list-count'),
                (lambda rows: rows.append(rows[3].copy()), 'list-count'),
                (lambda rows: rows[2].update(text='other'), 'list-projection'),
                (lambda rows: rows[3].update(path=(1, 0)), 'list-ancestry'),
                (lambda rows: rows.insert(3, row('extra', path=(3,))), 'list-order'),
                (lambda rows: rows[3]['states'].remove('VISIBLE'), 'list-visibility'),
                (lambda rows: rows[4]['states'].add('EDITABLE'), 'list-visibility'),
                (lambda rows: rows[4].update(count=1), 'item-leaves'),
                (lambda rows: rows[4].update(path=(2, 0, 3)), 'item-leaves'),
                (lambda rows: rows[4]['states'].add('FOCUSABLE'), 'marker'),
                (lambda rows: rows[3].update(name='', text=''), 'item-empty')):
            rows = assessment()
            change(rows)
            with self.subTest(code=code), self.assertRaisesRegex(CheckFailure, '^receipt-'+code+'$'):
                view._evidence(rows, EXPECTED, 2)
        with self.assertRaisesRegex(CheckFailure, '^receipt-list-previous$'):
            view._previous(row('', path=(2, 0)))

    def test_item_name_precedes_text_and_neither_can_absorb_the_action(self):
        for field in ('name','text'):
            for suffix, code in ((' '+view.DOCUMENTS, 'action'), (view.DOCUMENTS, 'action'),
                                 (view.OBJECT+'extra', 'object'), ('other', 'other')):
                rows = assessment()
                item = rows[3]
                item[field] = item['name'] + suffix
                if field == 'name':
                    item['text'] = 'another disagreement'
                reason = 'receipt-item-' + field + '-' + code
                self.assertIn(reason, view.FAILURES)
                with self.subTest(reason=reason), self.assertRaisesRegex(CheckFailure, '^'+reason+'$'):
                    view._evidence(rows, EXPECTED, 2)

    def test_residual_child_never_supplies_the_missing_identity(self):
        for role, value, code in (('text', '•', 'marker'), ('text', view.DOCUMENTS, 'label'),
                                  ('text', assessment()[3]['name'], 'label'),
                                  ('text', 'other', 'text'), ('paragraph', '•', 'child')):
            rows = assessment()
            rows[3].update(count=3, name='', text='')
            rows[5]['path'] = (2, 0, 2)
            rows.insert(5, row(value, role, path=(2, 0, 1)))
            with self.subTest(code=code), self.assertRaisesRegex(CheckFailure, '^receipt-extra-'+code+'$'):
                view._evidence(rows, EXPECTED, 2)

    def test_member_diagnostics_apply_to_each_owning_list(self):
        for make, step, index in ((receipt, 5, 11), (receipt, 6, 14), (restored, 7, 6), (restored, 3, 12)):
            rows = make()
            item = rows[index]
            item.update(text=item['name'], name='')
            view._evidence(rows, EXPECTED, step)
            item['text'] += view.OBJECT + 'other'
            with self.subTest(index=index), self.assertRaisesRegex(CheckFailure, '^receipt-item-text-object$'):
                view._evidence(rows, EXPECTED, step)
        rows = receipt()
        rows[9]['path'] = (8,)
        with self.assertRaisesRegex(CheckFailure, '^receipt-list-previous$'):
            view._evidence(rows, EXPECTED, 5)

    def test_history_action_is_a_sibling_before_the_file_list(self):
        for change in (
                lambda rows: rows[10].update(path=(8, 2, 0, 0)),
                lambda rows: rows[10].update(text='View saved packet'),
                lambda rows: rows[11].update(path=(9, 2)),
                lambda rows: rows[12].update(path=(5, 0)),
                lambda rows: rows[10].update(path=(8, 3)),
                lambda rows: rows.append(rows.pop(10))):
            rows = restored()
            change(rows)
            with self.assertRaises(CheckFailure):
                view._evidence(rows, EXPECTED, 7)
        rows = restored()
        for index in (9, 10, 11, 12):
            rows[index]['path'] = (8 + rows[index]['path'][1],) + rows[index]['path'][2:]
        rows[10]['text'] = 'Open review'
        view._evidence(rows, EXPECTED, 7)

    def test_caption_and_files_cannot_be_borrowed_from_a_nearby_owner(self):
        for make, step, index in ((receipt, 5, 9), (receipt, 6, 12), (restored, 7, 1),
                                  (restored, 4, 2), (restored, 4, 3), (restored, 4, 4),
                                  (restored, 4, 7), (assessment, 2, 1)):
            rows = make()
            rows[index]['path'] = (31, 0)
            with self.assertRaises(CheckFailure):
                view._evidence(rows, EXPECTED, step)

    def test_each_file_projection_requires_its_own_list_and_marker(self):
        for make, step, index in ((receipt, 5, 11), (receipt, 6, 14), (restored, 7, 6), (restored, 7, 12)):
            rows = make()
            item = rows[index]
            item.update(name=item['name'].removeprefix('• '), count=1)
            item['text'] = '\ufffc'+item['name']
            marker = row('•', 'text', path=item['path']+(0,))
            rows.insert(index+1, marker)
            view._evidence(rows, EXPECTED, step)
            item['text'] += '\ufffc'
            with self.assertRaisesRegex(CheckFailure, '^receipt-action$'):
                view._evidence(rows, EXPECTED, step)
            item['text'] = item['text'][:-1]
            marker['path'] = (20, 0, 0)
            with self.assertRaises(CheckFailure):
                view._evidence(rows, EXPECTED, step)

    def test_exact_cold_review_and_return(self):
        rows = restored()
        for step in (4, 7):
            view._evidence(rows, EXPECTED, step)
            for key in ('fileVersionId', 'packetVersionId', 'publicationId', 'fileSha256'):
                with self.subTest(step=step, key=key), self.assertRaises(CheckFailure):
                    view._evidence(rows, {**EXPECTED, key: 'other'}, step)
        rows.insert(6, rows[6].copy())
        with self.assertRaises(CheckFailure):
            view._packet(rows, EXPECTED)

    def test_return_requires_a_completed_reload_and_current_focus(self):
        rows = restored()
        rows[7]['states'].difference_update(('ENABLED', 'SENSITIVE'))
        self.assertFalse(view._loaded(rows))
        rows[7]['states'].update(('ENABLED', 'SENSITIVE'))
        rows.append(row('Loading saved documents and reviews…'))
        self.assertFalse(view._loaded(rows))
        rows.pop()
        self.assertTrue(view._loaded(rows))
        view._evidence(rows, EXPECTED, 7)
        rows[7]['states'].remove('FOCUSED')
        self.assertFalse(view._loaded(rows))
        for index in (9, 10, 12):
            stale = restored()
            stale[index]['name'] = 'another record'
            with self.assertRaises(CheckFailure):
                view._evidence(stale, EXPECTED, 7)

    def test_conflicting_projection_cannot_borrow_the_correct_name_or_text(self):
        for make, step, indices in ((restored, 7, (2, 3, 4, 6, 9, 12)),
                                    (receipt, 6, (1, 2, 5, 7, 8, 11, 14))):
            for index in indices:
                for field in ('text', 'name'):
                    rows = make()
                    rows[index]['text'] = rows[index]['name']
                    rows[index][field] = 'contradictory evidence'
                    with self.subTest(step=step, index=index, field=field), self.assertRaises(CheckFailure):
                        view._evidence(rows, EXPECTED, step)

    def test_ordered_cold_entry(self):
        stages = [[row('Today', 'heading'), row(view.GOAL, 'heading')],
                  [row(view.GOAL, 'heading'), row('Campaign shortlist', 'heading'),
                   row('Synthetic bakery', 'heading'), row('Eligible'), row('jobs.lever.co')],
                  assessment(), [restored()[0], *restored()[8:]]]
        for step, rows in enumerate(stages):
            view._evidence(rows, EXPECTED, step)
            with self.subTest(step=step), self.assertRaises(CheckFailure):
                view._evidence(rows[:-1], EXPECTED, step)

    def test_only_the_uncertain_record_and_one_selected_cv(self):
        for step in (5, 6):
            view._evidence(receipt(), EXPECTED, step)
        for index, value in ((2, 'Other publication'), (5, view.PENDING), (7, 'Confirmed'),
                             (8, 'Attempt: attempt-2'), (11, 'synthetic.pdf · CV · SHA-256 ' + 'b'*64),
                             (14, 'synthetic.pdf · Cover letter')):
            rows = receipt()
            rows[index]['name'] = value
            with self.subTest(index=index), self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for extra in (row('Provider receipt: other'), row('Attempt: attempt-2'), row('Confirmed'),
                      row('Submit', 'button'), receipt()[11], receipt()[4]):
            rows = receipt()
            rows.insert(9, extra)
            with self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for state in ('ENABLED', 'SENSITIVE', 'FOCUSED'):
            rows = receipt()
            rows[-1]['states'].add(state)
            with self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for index in (4, 8, 11, 14, 16):
            rows = receipt()
            rows.pop(index)
            with self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)

    def test_focus_must_be_unique_visible_and_enabled(self):
        rows = receipt()
        def verify(visible=True):
            return view._focus(rows, view.CHECK, VIEW, lambda node, box: visible)
        self.assertIs(verify(), rows[4])
        with self.assertRaises(CheckFailure):
            verify(False)
        rows.append(row(view.BACK, 'button', focused=True))
        with self.assertRaises(CheckFailure):
            verify()
        rows.pop()
        rows[4]['states'].remove('ENABLED')
        with self.assertRaises(CheckFailure):
            verify()
        with self.assertRaises(CheckFailure):
            view._viewport(Mock(client=lambda: (0, 0, 600, 480)))

    def test_replaced_native_owner_cannot_reach_return(self):
        window = Mock()
        desktop = SimpleNamespace(in_view=Mock(return_value=True), describe=Mock())
        with patch.dict('sys.modules', installed_desktop_window=desktop), \
                patch.object(view, '_native', return_value=(object(), None)), self.assertRaises(CheckFailure):
            view._guard(window, EXPECTED, 6, view.CHECK, object())
        window.key.assert_not_called()

    def test_no_return_or_back_after_wrong_focus_or_missing_transition(self):
        desktop = SimpleNamespace(in_view=lambda node, bounds: True, describe=Mock())
        for fault in ('focus', 'transition', None):
            window = Mock()
            window.client.return_value = VIEW
            names = (view.OPEN, view.PREPARE, view.DOCUMENTS,
                     'Open review · Saved · Packet version packet-1', view.CHANNELS)
            initial = receipt()
            initial[0]['states'].add('FOCUSED')
            initial[4]['states'].remove('FOCUSED')
            samples = [[row(name, 'button')] for name in names] + [
                initial, [row(view.CHANNELS, 'button', focused=True, disabled=True)], restored()]
            def wait(predicate, reason):
                sample = samples.pop(0)
                if reason == view.FAILURES[7]:
                    self.assertFalse(predicate(sample))
                    sample = samples.pop(0)
                self.assertTrue(predicate(sample))
                return sample
            window.wait.side_effect = wait
            stops = []
            with patch.dict('sys.modules', installed_desktop_window=desktop), \
                    patch.object(view, '_travel'), patch.object(view, '_evidence'), patch.object(view, '_guard') as guard, \
                    patch.object(view, '_check') as check:
                if fault == 'focus':
                    guard.side_effect = CheckFailure(view.OWNER)
                if fault == 'transition':
                    check.side_effect = CheckFailure('receipt-transition')
                if fault:
                    with self.assertRaises(CheckFailure):
                        view.visit(window, EXPECTED, stops.append)
                    self.assertEqual(len(stops), 0 if fault == 'focus' else 6)
                else:
                    view.visit(window, EXPECTED, stops.append)
                    self.assertEqual(tuple(stops), view.STEPS)
                    check.assert_called_once()
                # The separately guarded Check activation is replaced by the inert mock.
                self.assertEqual(window.key.call_count, {'focus': 0, 'transition': 5, None: 6}[fault])
                self.assertTrue(all(call.args[0] == 'Return' for call in window.key.call_args_list))


class Accessible:
    def __init__(self, role, *children, name='', pid=102, focused=False):
        self.row = row(name, role, focused=focused)
        self.pid = pid
        self.children = list(children)
        self.parent = None
        self.clear_cache = Mock()
        for child in children:
            child.parent = self

    @property
    def childCount(self):
        return len(self.children)

    def getChildAtIndex(self, index):
        return self.children[index]

    def get_parent(self):
        return self.parent

    def get_process_id(self):
        return self.pid

    def getRoleName(self):
        return self.row['role']

    def getState(self):
        return SimpleNamespace(contains=self.row['states'].__contains__)

    def get_index_in_parent(self):
        return self.parent.children.index(self)

    def get_application(self):
        return self.pid


class NativeTests(unittest.TestCase):
    def setUp(self):
        self.action = Accessible('push button', name=view.OPEN, focused=True)
        self.action.row['text'] = 'Open goal'
        self.doc = Accessible('document web', self.action, focused=True)
        self.pane = Accessible('scroll pane', self.doc, focused=True)
        self.app = Accessible('application', self.pane, pid=101)
        self.desktop = Accessible('desktop', self.app)
        self.window = Mock()
        self.window.process.pid = 101
        self.window.client.return_value = VIEW
        self.window.snapshot.return_value = [row('Today', 'heading'), row(view.GOAL, 'heading'),
                                             self.pane.row, self.doc.row, self.action.row]
        flags = ('FOCUSED', 'FOCUSABLE', 'ACTIVE', 'EDITABLE', 'DEFUNCT', 'ENABLED', 'SENSITIVE',
                 'VISIBLE', 'SHOWING')
        at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda index: self.desktop),
                             **{'STATE_'+flag: flag for flag in flags})
        self.reader = SimpleNamespace(describe=lambda node: node.row,
                                      belongs=lambda pid, root: pid in (root, 102),
                                      in_view=lambda node, viewport: node['rect'] is not None)
        modules = patch.dict('sys.modules', pyatspi=at, installed_desktop_window=self.reader)
        modules.start()
        self.addCleanup(modules.stop)

    def guard(self):
        return view._guard(self.window, EXPECTED, 0, view.OPEN)

    def bind_assessment(self):
        nodes = [Accessible(row['role']) for row in assessment()]
        for node, value in zip(nodes, assessment()):
            node.row = value
        self.doc.children = nodes[:3]
        for child in self.doc.children:
            child.parent = self.doc
        nodes[2].children = [nodes[3]]
        nodes[3].parent = nodes[2]
        nodes[3].children = nodes[4:]
        nodes[4].parent = nodes[5].parent = nodes[3]
        nodes[5].row['states'].add('FOCUSED')
        self.window.snapshot.return_value = [self.pane.row, self.doc.row, *(node.row for node in nodes)]
        return nodes

    def test_owned_document_and_final_item_read_before_return(self):
        nodes = self.bind_assessment()
        self.assertIs(view._guard(self.window, EXPECTED, 2, view.DOCUMENTS)[0], nodes[5])
        self.window.snapshot.return_value[-3] = {**nodes[3].row, 'text': 'changed'}
        with self.assertRaisesRegex(CheckFailure, '^receipt-readback$'):
            view._guard(self.window, EXPECTED, 2, view.DOCUMENTS)
        self.window.key.assert_not_called()

    def test_detached_marker_or_changed_document_prevents_travel(self):
        nodes = self.bind_assessment()
        nodes[5].row['states'].remove('FOCUSED')
        with self.assertRaisesRegex(CheckFailure, '^receipt-changed$'):
            view._travel(self.window, EXPECTED, 2, view.DOCUMENTS, object())
        nodes[4].parent = self.doc
        with self.assertRaisesRegex(CheckFailure, '^receipt-ancestry$'):
            view._travel(self.window, EXPECTED, 2, view.DOCUMENTS, self.doc)
        nodes[4].parent = nodes[3]
        nodes[4].row['name'] = 'other'
        with self.assertRaises(CheckFailure):
            view._travel(self.window, EXPECTED, 2, view.DOCUMENTS, self.doc)
        self.window.key.assert_not_called()

    def test_travel_never_retargets_or_presses_return(self):
        nodes = self.bind_assessment()
        nodes[5].row['states'].remove('FOCUSED')
        def replace(key, reason):
            self.assertEqual((key, reason), ('Tab', 'receipt-travel'))
            self.bind_assessment()
        self.window.key.side_effect = replace
        with patch.object(view.time, 'sleep'), self.assertRaisesRegex(CheckFailure, '^receipt-changed$'):
            view._travel(self.window, EXPECTED, 2, view.DOCUMENTS, self.doc)
        self.window.key.assert_called_once()

    def refuse(self, suffix):
        reason = 'receipt-' + suffix
        self.assertIn(reason, view.FAILURES)
        with self.assertRaisesRegex(CheckFailure, '^'+reason+'$'):
            self.guard()
        self.window.key.assert_not_called()

    def test_exact_name_with_separate_caption_and_structural_focus(self):
        self.assertEqual(self.guard(), (self.action, None, self.doc, ('scroll pane', 'document web')))
        for node in self.desktop, self.app, self.pane, self.doc, self.action:
            node.clear_cache.assert_called()
        self.action.row['name'] = self.action.row['text']
        self.refuse('missing')

    def test_only_the_stock_reciprocal_bridge_is_accepted(self):
        forward = Accessible('filler', self.pane)
        host = Accessible('filler', forward, pid=101)
        host.parent = self.app
        self.app.children = [host]
        returned = Accessible('filler', self.pane)
        returned.parent = host
        returned.get_index_in_parent = lambda: 0
        for node in forward, returned:
            node.row['states'] = {'VISIBLE', 'SHOWING'}
        self.assertIs(self.guard()[0], self.action)
        returned.row['states'].add('EDITABLE')
        self.refuse('ancestry')

    def test_competing_owners_including_unknown_nonfocusable_role(self):
        for role, reason in (('document web', 'ancestry'), ('scroll pane', 'ancestry'),
                             ('custom control', 'focus'), ('heading', 'focus'), ('button', 'focus')):
            sibling = Accessible(role, focused=True)
            sibling.parent = self.pane
            self.pane.children.append(sibling)
            self.refuse(reason)
            self.pane.children.pop()
        self.doc.row['states'].add('EDITABLE')
        self.refuse('focus')

    def test_broken_and_stale_links(self):
        self.action.parent = None
        self.refuse('ancestry')
        self.action.parent = self.doc
        self.action.row['states'].add('DEFUNCT')
        self.refuse('changed')
        self.action.row['states'].remove('DEFUNCT')
        self.doc.row['role'] = 'section'
        self.doc.row['states'].remove('FOCUSED')
        self.refuse('ancestry')

    def test_duplicate_and_foreign_control(self):
        self.doc.children.append(Accessible('button', name=view.OPEN))
        self.refuse('duplicate')
        self.doc.children.pop()
        self.action.pid = 781
        self.refuse('process')

    def test_failed_traversal_and_refresh_are_distinct(self):
        self.doc.children.append(None)
        self.refuse('traversal')
        self.doc.children.pop()
        self.pane.clear_cache.side_effect = RuntimeError('private')
        self.refuse('refresh')

    def test_clipped_or_changed_final_readback(self):
        self.action.row['rect'] = None
        self.refuse('viewport')
        self.action.row['rect'] = (10, 4, 260, 70)
        self.window.snapshot.return_value[-1] = {**self.action.row, 'text': 'stale'}
        self.refuse('readback')

    def test_heading_must_keep_every_projected_word(self):
        self.action.row.update(role='heading', name=view.APPLY, text=view.APPLY)
        self.assertIs(view._guard(self.window, EXPECTED, 0, view.APPLY, heading=True)[0], self.action)
        self.action.row['text'] = 'changed'
        with self.assertRaisesRegex(CheckFailure, '^receipt-readback$'):
            view._guard(self.window, EXPECTED, 0, view.APPLY, heading=True)


class TransitionTests(unittest.TestCase):
    def setUp(self):
        self.check, self.feedback = object(), object()
        self.change = view._Transition(self.check, self.feedback)
        self.change.armed = True

    def state(self, enabled, source=None):
        self.change.observe(SimpleNamespace(source=source or self.check, type=self.change.types[0], detail1=enabled))

    def insert(self, message):
        self.change.observe(SimpleNamespace(source=self.feedback, type=self.change.types[2] + ':system',
                                            detail1=0, any_data=message))

    def test_real_sequence_can_be_delayed(self):
        signals = iter((None, 0, None, 1))
        def drain():
            value = next(signals)
            if value is not None:
                self.state(value)
        with patch.object(view.time, 'monotonic', side_effect=range(5)), patch.object(view.time, 'sleep'):
            view._settle(self.change, drain, 5)
        self.assertTrue(self.change.settled())

    def test_exact_owned_progress_and_result(self):
        self.insert(view.PENDING)
        self.assertFalse(self.change.settled())
        self.insert(view.UNCERTAIN)
        self.assertTrue(self.change.settled())
        self.insert('unexpected')
        with self.assertRaises(CheckFailure):
            self.change.settled()

    def test_identical_snapshot_foreign_or_unfinished_transition_cannot_pass(self):
        self.state(0, object())
        self.state(1, object())
        for reason in ('receipt-transition', 'receipt-settlement'):
            with patch.object(view.time, 'monotonic', side_effect=[0, 1, 2]), patch.object(view.time, 'sleep'), \
                    self.assertRaisesRegex(CheckFailure, reason):
                view._settle(self.change, lambda: view._receipt(receipt(), EXPECTED), 2)
            if reason == 'receipt-transition':
                self.state(0)

    def test_unarmed_late_or_repeated_events_refuse(self):
        for armed, events in ((False, [0]), (True, [1]), (True, [0, 0]), (True, [0, 1, 0])):
            self.change = view._Transition(self.check, self.feedback)
            self.change.armed = armed
            for event in events:
                self.state(event)
            with self.assertRaises(CheckFailure):
                self.change.settled()


if __name__ == '__main__':
    unittest.main()
