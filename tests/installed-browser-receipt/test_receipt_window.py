"""Synthetic accessibility samples only. No desktop, GI connection or input."""
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import receipt_window as view
from installed_inbox_check import CheckFailure


EXPECTED = dict(publicationId='3e4be417-5d1b-4797-a7fe-48ef6c20f5aa', attemptId='attempt-1',
                packetVersionId='packet-1', fileVersionId='file-1', fileSha256='a'*64)
VIEW = (0, 0, 960, 700)


def row(name, role='paragraph', *, focused=False, disabled=False):
    states = {'VISIBLE', 'SHOWING'}
    if not disabled:
        states.update(('SENSITIVE', 'ENABLED'))
    if focused:
        states.add('FOCUSED')
    return dict(name=name, role=role, text='', states=states, rect=(24, 82, 200, 46))


def receipt():
    return [row(view.APPLY, 'heading'), row('Synthetic bakery'),
            row('Verified publication: lever · fixture · ' + EXPECTED['publicationId']),
            row('Browser form', 'heading'), row(view.CHECK, 'push button', focused=True),
            row(view.UNCERTAIN), row('Last saved browser status', 'heading'), row('Unconfirmed', 'heading'),
            row('Attempt: attempt-1'), row('Documents selected for this attempt', 'heading'),
            row('• synthetic.pdf · CV · SHA-256 ' + 'a'*64, 'list item'),
            row('Saved documents', 'heading'), row('synthetic.pdf · CV', 'list item'),
            row(view.BACK, 'button'), row(view.GMAIL, 'button', disabled=True)]


def restored():
    return [row('Prepare documents', 'heading'), row('Saved packet', 'heading'), row('Packet version packet-1'),
            row('Opportunity: Synthetic bakery'),
            row('Verified source: lever · fixture · Posting reference: ' + EXPECTED['publicationId']),
            row('synthetic.pdf · CV · Version file-1 · ' + 'a'*64, 'list item'),
            row(view.CHANNELS, 'button', focused=True), row('Saved reviews and packets', 'heading'),
            row('Saved · Packet version packet-1'), row('Open review · Saved · Packet version packet-1', 'button'),
            row('CV · synthetic.pdf · Version file-1', 'list item')]


class ReceiptTests(unittest.TestCase):
    def test_exact_cold_review_and_return(self):
        rows = restored()
        for step in (4, 7):
            view._evidence(rows, EXPECTED, step)
            for key in ('fileVersionId', 'packetVersionId', 'publicationId', 'fileSha256'):
                with self.subTest(step=step, key=key), self.assertRaises(CheckFailure):
                    view._evidence(rows, {**EXPECTED, key: 'other'}, step)
        rows.insert(5, rows[5].copy())
        with self.assertRaises(CheckFailure):
            view._packet(rows, EXPECTED)

    def test_return_requires_a_completed_reload_and_current_focus(self):
        rows = restored()
        rows[6]['states'].difference_update(('ENABLED', 'SENSITIVE'))
        self.assertFalse(view._restored(rows, EXPECTED))
        rows[6]['states'].update(('ENABLED', 'SENSITIVE'))
        rows.append(row('Loading saved documents and reviews…'))
        self.assertFalse(view._restored(rows, EXPECTED))
        rows.pop()
        self.assertTrue(view._restored(rows, EXPECTED))
        rows[6]['states'].remove('FOCUSED')
        self.assertFalse(view._restored(rows, EXPECTED))
        for index in (8, 9, 10):
            stale = restored()
            stale[index]['name'] = 'another record'
            with self.assertRaises(CheckFailure):
                view._restored(stale, EXPECTED)

    def test_conflicting_projection_cannot_borrow_the_correct_name_or_text(self):
        for make, step, indices in ((restored, 7, (2, 3, 4, 5, 8, 10)),
                                    (receipt, 6, (1, 2, 5, 7, 8, 10, 12))):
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
                  [row('Campaign document packet', 'heading'), row('Current eligible assessment.'),
                   row('• Synthetic bakery · lever / fixture / ' + EXPECTED['publicationId'] + '\ufffc', 'list item')],
                  [row('Prepare documents', 'heading'), row('Saved reviews and packets', 'heading'),
                   row('Saved · Packet version packet-1'), row('CV · synthetic.pdf · Version file-1', 'list item')]]
        for step, rows in enumerate(stages):
            view._evidence(rows, EXPECTED, step)
            with self.subTest(step=step), self.assertRaises(CheckFailure):
                view._evidence(rows[:-1], EXPECTED, step)

    def test_only_the_uncertain_record_and_one_selected_cv(self):
        for step in (5, 6):
            view._evidence(receipt(), EXPECTED, step)
        for index, value in ((2, 'Other publication'), (5, view.PENDING), (7, 'Confirmed'),
                             (8, 'Attempt: attempt-2'), (10, 'synthetic.pdf · CV · SHA-256 ' + 'b'*64),
                             (12, 'synthetic.pdf · Cover letter')):
            rows = receipt()
            rows[index]['name'] = value
            with self.subTest(index=index), self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for extra in (row('Provider receipt: other'), row('Attempt: attempt-2'), row('Confirmed'),
                      row('Submit', 'button'), receipt()[10], receipt()[4]):
            rows = receipt()
            rows.insert(9, extra)
            with self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for state in ('ENABLED', 'SENSITIVE', 'FOCUSED'):
            rows = receipt()
            rows[-1]['states'].add(state)
            with self.assertRaises(CheckFailure):
                view._receipt(rows, EXPECTED)
        for index in (4, 8, 10, 12, 14):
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
                    patch.object(view, '_evidence'), patch.object(view, '_guard') as guard, \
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
