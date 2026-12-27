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
        self.assertTrue(visit.check_gestures(rows, [30, 31, 32], 'complete'))
        self.assertTrue(visit.check_gestures(rows[:-1], [30, 31, 32], 'forward'))
        self.assertFalse(visit.check_gestures(rows, [30, 31, 32], 'forward'))
        self.assertFalse(visit.check_gestures(rows[:-1], [30, 31, 32], 'complete'))
        self.assertFalse(visit.check_gestures(rows[:-1], [30, 31, 32], 'unknown'))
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
                self.assertFalse(visit.check_gestures(changed, [30, 31, 32], 'complete'))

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
        self.assertTrue(check([*edges[:3], {**edges[3], 'shift': True}], 'shift+Tab', before, after))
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
                               (2, {'observedAt': 1999}), (2, {'observedAt': 4001}), (3, {'shift': 1})):
            with self.subTest(index=index, changed=changed):
                variant = deepcopy(edges)
                variant[index].update(changed)
                self.assertFalse(check(variant, 'shift+Tab', before, after))

    def test_reverse_logical_aliases_cannot_replace_ordinary_keys(self):
        before, after = ('assess', 31), ('prepare', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_reverse_ledger_reports_the_first_closed_bad_edge(self):
        before, after = ('prepare', 32), ('assess', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after)]

        def issue(rows, start=2000, end=4000):
            return visit.reverse_issue(rows, before, after, start=start, end=end)

        self.assertIsNone(issue(edges))
        self.assertEqual(issue(edges, end=1999), 'reverse-time')
        self.assertEqual(issue(edges[:-1]), 'reverse-event-count')
        self.assertEqual(issue([*edges, edge('click', None, '', after)]), 'reverse-activation')
        changes = (
            (0, {'code': 'ShiftRight'}, 'physical-code'), (0, {'keyCode': 9}, 'key-code'),
            (1, {'key': 'private'}, 'key-name'), (1, {'shift': False}, 'shift'),
            (2, {'altGraph': True}, 'alt-graph'), (2, {'repeat': True}, 'repeat'),
            (2, {'focused': False}, 'trust-focus'), (2, {'trusted': False}, 'trust-focus'),
            (2, {'observedAt': 1999}, 'time'), (2, {'observedAt': 4001}, 'time'),
            (3, {'identity': 77}, 'owner'), (3, {'kind': 'keydown'}, 'edge-order'),
        )
        changes += tuple((3, {flag: True, 'shift': True}, reason) for flag, reason in visit.REVERSE_FLAGS)
        changes += ((3, {'control': True, 'alt': True}, 'control'), (3, {'shift': None}, 'shift'))
        for index, fields, reason in changes:
            with self.subTest(fields=fields):
                variant = deepcopy(edges)
                variant[index].update(fields)
                self.assertEqual(issue(variant), f'reverse-{reason}-{index + 1}')
        self.assertEqual(issue([{**edges[0], 'trusted': False}, *edges[1:3],
                                {**edges[3], 'identity': 77}]), 'reverse-trust-focus-1')
        click = edge('click', None, '', after)
        self.assertEqual(issue([{**edges[0], 'code': 'ShiftRight'}, *edges[1:], click]),
                         'reverse-physical-code-1')
        self.assertEqual(issue([edges[0], click, {**edges[2], 'trusted': False}, edges[3]]),
                         'reverse-activation')
        self.assertIsNone(visit.reverse_issue(edges[:2], before, after, through=2, start=2000, end=4000))
        self.assertEqual(visit.reverse_issue(edges[:1], before, after, through=2, start=2000, end=4000),
                         'reverse-event-count')

    def test_bad_reverse_prefix_stops_the_real_dispatcher_before_later_edges(self):
        for bad_at in (0, 1, 2, 3):
            with self.subTest(bad_at=bad_at):
                self.exercise_physical_release(bad_at=bad_at, error=f'reverse-key-code-{bad_at + 1}')

    def test_both_fourth_edge_conventions_require_one_native_release_sample(self):
        for shift in (False, True):
            with self.subTest(shift=shift):
                self.exercise_physical_release(shift=shift)
                self.exercise_physical_release(shift=shift, native='keys', error='reverse-release-keys-4')
        for native, error in (('mask', 'reverse-release-mask-4'), ('unavailable', 'reverse-release-unavailable-4'),
                              ('deadline', 'reverse-time-4')):
            with self.subTest(native=native):
                self.exercise_physical_release(native=native, error=error)

    def test_release_requires_unchanged_owned_assess_and_full_edge_timestamps(self):
        for changed, error in (('focus', 'reverse-owner-4'), ('time', 'reverse-release-trace-4'),
                               ('field-type', 'reverse-release-trace-4'),
                               ('calls', 'reverse-changed-call-4'), ('extra', 'reverse-event-count'),
                               ('late', 'reverse-time-4')):
            with self.subTest(changed=changed):
                self.exercise_physical_release(changed=changed, error=error)

    def exercise_physical_release(self, *, bad_at=None, shift=False, native='released', changed=None, error=None):
        import time
        from unittest.mock import Mock, call, patch

        import window

        before, after = ('prepare', 32), ('assess', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after, shift=shift)]
        identity = [21, 22, 23, 30, 24, 25, 26, 27, 31, 32]
        controls = {'prepare': {'id': 32, 'visible': True}, 'assess': {'id': 31, 'visible': True}}
        now = [1]
        sampled = []

        def state_for(role, identifier):
            if changed == 'focus' and sampled:
                role, identifier = before
            return {'route': 'earlier', 'group': 'linked', 'count': 1, 'listing': True, 'expanded': True,
                    'identity': identity, 'controls': controls, 'focus': role, 'focused': identifier}

        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys, viewer.deadline = 'complete', 0, 43
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        ui = Mock(key=viewer.key, require=window.require, owner=viewer.owner, deadline=viewer.deadline)
        traveler = visit.Journey(ui, 'complete')
        traveler.original, traveler.calls = identity, calls()
        traveler.state = Mock(side_effect=lambda *_: state_for(*(after if viewer.xdo.call_count >= 2 else before)))

        def ledger(**_):
            observed = deepcopy(edges[:viewer.xdo.call_count])
            current_calls = traveler.calls
            if bad_at is not None and len(observed) > bad_at:
                observed[bad_at]['keyCode'] = 0
            if sampled and changed == 'time':
                observed[3]['observedAt'] += 1
            if sampled and changed == 'field-type':
                observed[3]['detail'] = False
            if sampled and changed == 'extra':
                observed.append(deepcopy(observed[3]))
            if sampled and changed == 'calls':
                current_calls = [*traveler.calls, ['unknown', None]]
            return {'events': observed, 'calls': current_calls, 'count': len(observed),
                    'observedAt': (4100 + len(sampled)) if observed else 2000}

        def release(deadline):
            self.assertEqual(deadline, viewer.deadline)
            self.assertEqual(viewer.xdo.call_count, 4)
            self.assertGreater(viewer.owner.call_count, 1)
            sampled.append(True)
            if changed == 'late':
                now[0] = deadline
            return native

        traveler.trace = Mock(side_effect=ledger)
        with patch.object(time, 'monotonic', side_effect=lambda: now[0]), patch.object(visit, 'native_release', release):
            if error is None:
                self.assertEqual(traveler.send('shift+Tab', state_for(*before), expect='assess'), state_for(*after))
                self.assertEqual(traveler.trace.call_count, 8)
                self.assertEqual(traveler.offset, 4)
                self.assertEqual(traveler.shift_release, 'reported-shift' if shift else 'reported-up')
            else:
                with self.assertRaisesRegex(window.Refused, '^' + error + '$'):
                    traveler.send('shift+Tab', state_for(*before), expect='assess')
                self.assertEqual(traveler.offset, 0)
                self.assertEqual(traveler.gestures, [])
                self.assertEqual(traveler.shift_release, 'not-requested')
        self.assertEqual(sampled, [True] if bad_at is None else [])
        sequence = [call('keydown', 'Shift_L', reason='input'), call('keydown', 'Tab', reason='input'),
                    call('keyup', 'Tab', reason='input'), call('keyup', 'Shift_L', reason='input')]
        self.assertEqual(viewer.xdo.call_args_list, sequence if bad_at is None else sequence[:bad_at + 1])

    def test_x11_reader_requires_zero_keys_and_zero_pointer_mask(self):
        import ctypes
        from unittest.mock import Mock, patch

        for keys, mask, valid, expected in ((0, 0, True, 0), (1, 0, True, 81),
                                             (0, 256, True, 82), (0, 0, False, 83)):
            with self.subTest(keys=keys, mask=mask, valid=valid):
                lib = Mock()
                lib.XOpenDisplay.return_value = 22
                lib.XDefaultRootWindow.return_value = 99
                def keymap(_, data):
                    data[31] = keys
                    return 1
                def pointer(_display, _root, returned_root, _child, *position_and_mask):
                    ctypes.cast(returned_root, ctypes.POINTER(ctypes.c_ulong))[0] = 99
                    ctypes.cast(position_and_mask[-1], ctypes.POINTER(ctypes.c_uint))[0] = mask
                    return int(valid)
                lib.XQueryKeymap.side_effect = keymap
                lib.XQueryPointer.side_effect = pointer
                with (patch.dict(visit.os.environ, {'DISPLAY': ':86', 'XAUTHORITY': visit.XAUTHORITY}, clear=True),
                      patch.object(visit.os, 'getuid', return_value=61004),
                      patch.object(visit.os, 'getgid', return_value=61004),
                      patch.object(ctypes, 'CDLL', return_value=lib) as library):
                    self.assertEqual(visit.x11_release_code(), expected)
                library.assert_called_once_with(visit.X11_LIBRARY)
                lib.XOpenDisplay.assert_called_once_with(b':86')
                lib.XQueryKeymap.assert_called_once()
                lib.XQueryPointer.assert_called_once()
                lib.XCloseDisplay.assert_called_once_with(22)

    def test_x11_child_cannot_inherit_a_foreign_display_or_input_and_is_deadline_bound(self):
        from unittest.mock import Mock, patch

        for display, expected in ((':12', 'unavailable'), (':86', 'released')):
            with (patch.dict(visit.os.environ, {'DISPLAY': display, 'XAUTHORITY': visit.XAUTHORITY,
                                               'DBUS_SESSION_BUS_ADDRESS': 'foreign'}, clear=True),
                  patch.object(visit.time, 'monotonic', return_value=1),
                  patch.object(visit.subprocess, 'run', return_value=Mock(returncode=0)) as run):
                self.assertEqual(visit.native_release(4), expected)
                if display != ':86':
                    run.assert_not_called()
                else:
                    self.assertEqual(run.call_args.args[0],
                                     ('/usr/bin/python3', '-ISB', '/visit/check/visit.py', '--read-shift-release'))
                    self.assertEqual(run.call_args.kwargs['timeout'], 3)
                    self.assertEqual(run.call_args.kwargs['env'],
                                     {'DISPLAY': ':86', 'XAUTHORITY': visit.XAUTHORITY, 'LC_ALL': 'C.UTF-8'})
                    self.assertEqual(run.call_args.kwargs['stdin'], visit.subprocess.DEVNULL)
        with (patch.dict(visit.os.environ, {'DISPLAY': ':86', 'XAUTHORITY': visit.XAUTHORITY}, clear=True),
              patch.object(visit.time, 'monotonic', side_effect=[1, 4]),
              patch.object(visit.subprocess, 'run', return_value=Mock(returncode=0))):
            self.assertEqual(visit.native_release(4), 'deadline')

    def test_forward_run_never_dispatches_the_reverse_or_captures_its_frame(self):
        from unittest.mock import Mock, call

        for scope in visit.SCOPES:
            traveler = visit.Journey(Mock(), scope)
            traveler.ready = Mock()
            traveler.state = Mock(return_value={})
            traveler.shelf = Mock(return_value=[26, 27, 28, 30, 29, 33, 34, 35, 31, 32])
            traveler.trace = Mock(return_value={'calls': calls()})
            traveler.check_frozen_trace = Mock()
            traveler.focus = Mock(return_value={})
            traveler.send = Mock()
            traveler.capture = Mock()
            traveler.gestures = gestures() if scope == 'complete' else gestures()[:-1]
            traveler.shift_release = 'reported-up' if scope == 'complete' else 'not-requested'
            result = traveler.run()
            self.assertEqual(result['shiftRelease'], traveler.shift_release)
            self.assertEqual([row.args[0] for row in traveler.send.call_args_list],
                             ['Return'] * 5 + ['Tab', 'Tab'] + (['shift+Tab'] if scope == 'complete' else []))
            self.assertEqual(traveler.capture.call_args_list, [call('group', 'group'), call('assess', 'assess'),
                call('prepare', 'prepare'), *([call('reverse-assess', 'assess')] if scope == 'complete' else [])])
            self.assertEqual(result['keys'], traveler.gestures)

    def test_changed_reverse_call_and_post_capture_activity_are_distinct(self):
        from unittest.mock import Mock

        def insist(ok, reason):
            if not ok:
                raise ValueError(reason)

        traveler = visit.Journey(Mock(require=insist), 'complete')
        traveler.calls = calls()
        traveler.trace = Mock(return_value={'calls': [], 'events': []})
        with self.assertRaisesRegex(ValueError, '^reverse-changed-call$'):
            traveler.check_frozen_trace(reverse=True)
        with self.assertRaisesRegex(ValueError, '^reverse-post-capture-trace$'):
            traveler.check_frozen_trace(reverse=True, after_capture=True)
        traveler.trace.return_value = {'calls': calls(), 'events': [{'kind': 'click'}]}
        with self.assertRaisesRegex(ValueError, '^reverse-activation$'):
            traveler.check_frozen_trace(reverse=True)

    def test_read_ledger_rejects_replayed_reads_crossed_goal_and_effects(self):
        rows = calls()
        self.assertTrue(visit.check_calls(rows))
        for change in ([*rows, ['assign_browser_listing', 'earlier']], [*rows, rows[-4]],
                       [row for row in rows if row != ['get_goal_browser_listings', 'recent']],
                       [rows[0], rows[1], *rows[2:4], ['get_goal_browser_listings', 'earlier'], *rows[5:]]):
            self.assertFalse(visit.check_calls(change))
