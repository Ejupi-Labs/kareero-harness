"""Inert tests of the exact input and read ledger."""
from copy import deepcopy
import unittest

import visit


def calls():
    def goal_reads(goal):
        return [[command, goal] for command in visit.GOAL_READS if command != 'get_goal_search']

    return [['get_today', None], ['open_saved_goal_entry', 'recent'], *goal_reads('recent'),
            ['plugin:event|listen', None], ['plugin:event|unlisten', None], ['get_today', None],
            ['list_saved_goals', None], ['open_saved_goal_entry', 'earlier'], *goal_reads('earlier'),
            ['plugin:event|listen', None]]


def gestures():
    return [['Return', 'recent', 7, 'other', 20], ['Return', 'back', 21, 'recent', 8],
            ['Return', 'toggle', 22, 'toggle', 23], ['Return', 'earlier', 24, 'other', 28],
            ['Return', 'group', 30, 'group', 30], ['Tab', 'group', 30, 'assess', 31],
            ['Tab', 'assess', 31, 'prepare', 32], ['shift+Tab', 'prepare', 32, 'assess', 31]]


def edge(kind, key, code, target, *, shift=False, trusted=True):
    number = {'Enter': 13, 'Tab': 9, 'ShiftLeft': 16, '': None}[code]
    return {'kind': kind, 'key': key, 'code': code, 'owner': target[0], 'identity': target[1],
            'trusted': trusted, 'shift': shift, 'control': False, 'alt': False, 'meta': False,
            'repeat': False, 'composing': False, 'detail': 0, 'keyCode': number,
            'focused': True, 'altGraph': False, 'observedAt': 3000}


def check(edges, key, before, after):
    return visit.check_edges(edges, key, before, after, start=2000, end=4000)


class ListingVisitTests(unittest.TestCase):
    def test_exact_focused_listing_handoffs(self):
        rows = gestures()
        self.assertTrue(visit.check_gestures(rows, [30, 31, 32]))
        for mutation in ('extra-tab', 'replace-action', 'backwards-owner', 'earlier-activation'):
            with self.subTest(mutation=mutation):
                changed = deepcopy(rows)
                if mutation == 'extra-tab':
                    changed.insert(-1, ['Tab', 'prepare', 32, 'prepare', 32])
                elif mutation == 'replace-action':
                    changed[-2][-1] = 77
                elif mutation == 'backwards-owner':
                    changed[-1][-1] = 77
                else:
                    changed[3][1] = 'recent'
                self.assertFalse(visit.check_gestures(changed, [30, 31, 32]))

    def test_trusted_return_requires_the_original_activation_target(self):
        owner = ('group', 41)
        edges = [edge('keydown', 'return', 'Enter', owner), edge('click', None, '', owner),
                 edge('keyup', 'return', 'Enter', owner)]
        self.assertTrue(check(edges, 'Return', owner, owner))
        self.assertTrue(check([edges[0], edges[2]], 'Return', owner, owner))
        self.assertFalse(check(edges[:-1], 'Return', owner, owner))
        self.assertFalse(check(edges + [edges[1]], 'Return', owner, owner))
        for changed in ({'identity': 42}, {'trusted': False}, {'detail': 1}, {'owner': 'prepare'}):
            mixed = [edges[0], {**edges[1], **changed}, edges[2]]
            self.assertFalse(check(mixed, 'Return', owner, owner))

    def test_reverse_tab_requires_all_four_physical_edges(self):
        before, after = ('prepare', 32), ('assess', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'shift-tab', 'Tab', before, shift=True),
                 edge('keyup', 'shift-tab', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after)]
        self.assertTrue(check(edges, 'shift+Tab', before, after))
        for logical_name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            qualified = [edges[0], {**edges[1], 'key': logical_name},
                         {**edges[2], 'key': logical_name}, edges[-1]]
            self.assertTrue(check(qualified, 'shift+Tab', before, after))
        for index in range(len(edges)):
            self.assertFalse(check(edges[:index] + edges[index + 1:], 'shift+Tab', before, after))
        self.assertFalse(check(edges, 'shift+Tab', before, ('assess', 33)))
        self.assertFalse(check([edges[0], edges[1], edges[3], edges[2]], 'shift+Tab', before, after))
        for index, changed in ((0, {'code': 'ShiftRight'}), (0, {'keyCode': 9}), (1, {'code': 'other'}),
                               (1, {'keyCode': 0}), (1, {'shift': False}), (2, {'focused': False}),
                               (2, {'altGraph': True}), (2, {'repeat': True}), (2, {'trusted': False}),
                               (2, {'observedAt': 1999}), (2, {'observedAt': 4001}), (3, {'shift': True})):
            with self.subTest(index=index, changed=changed):
                variant = deepcopy(edges)
                variant[index].update(changed)
                self.assertFalse(check(variant, 'shift+Tab', before, after))

    def test_reverse_logical_aliases_cannot_replace_ordinary_keys(self):
        before, after = ('assess', 31), ('prepare', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_read_ledger_rejects_replayed_reads_crossed_goal_and_effects(self):
        rows = calls()
        self.assertTrue(visit.check_calls(rows))
        for change in ([*rows, ['assign_browser_listing', 'earlier']], [*rows, rows[-4]],
                       [row for row in rows if row != ['get_goal_browser_listings', 'recent']],
                       [rows[0], rows[1], *rows[2:4], ['get_goal_browser_listings', 'earlier'], *rows[5:]]):
            self.assertFalse(visit.check_calls(change))
