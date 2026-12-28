"""Inert proofs of the exact keyboard journey and its terminal owners."""
from copy import deepcopy
import unittest

import visit


def ledger(scope, appearance='light', *, arrows=False):
    calls = visit.expected_calls(scope)
    keys, ids, positions, offsets = [], [], [], []
    owner, y = ['body', 1], 0

    def stop(*actions):
        nonlocal owner, y
        for action in actions:
            key, name, number = action.split()
            target = [name, int(number)]
            new_y = {'Up': 0, 'Down': 2560}.get(key, 0)
            keys.append([key, *owner, *target, [0, y], [0, new_y]])
            owner, y = target, new_y
        ids.append(owner[1])
        positions.append([0, y])
        offsets.append(len(keys))

    stop('Tab navToday 2', 'Tab navSettings 3', 'Tab goalEntry 4')
    stop('Return heading 5', 'Tab todayBack 6', 'Tab browser 7', 'Tab manual 8', 'Tab panta 9', 'Tab agent 10')
    stop('Return heading 11', 'Tab back 12', 'Tab conversation 13', 'Tab agent-saved-terms 14',
         'Tab search-saved 15', 'Tab choose-source 16', 'Tab agent-instruction 17', 'Tab save-instruction 18',
         'Tab agent-model 19', 'Tab agent-search-first 20', 'Tab review-model 21', 'Tab connections 22',
         'Tab check-session 23', 'Tab campaign 24')
    stop('Return heading 25', 'Tab candidate 26')
    stop('Return heading 27', 'Tab packetBack 28', 'Tab prepare 29', 'Tab cv 30', 'Tab letter 31',
         'Tab start 32', 'Tab open 33')
    stop('Return review 34', 'Tab channels 35')
    if scope == 'original':
        stop('Return status 36')
        stop()
        stop()
        stop('Tab check 37')
        stop('Return status 38')
        owner = ['status', 39]  # Failed read redraws the original panel.
        stop()
    else:
        stop('Return heading 36')
        stop('Tab check 37')
        stop('Return check 37')
        stop()
        stop()
        stop()
        stop(*(['Down check 37'] if arrows else []))
        stop(*(['Up check 37'] if arrows else []))
        stop()
        stop('Tab back 38')
        stop('shift+Tab check 37')
        stop('Return check 37')
        stop()
        stop()
        stop()
        stop()
        stop('Tab back 38')
        stop('Return channels 39')
    return {'calls': calls, 'keys': keys, 'focusIds': ids, 'positions': positions, 'offsets': offsets}


def edge(kind, key, code, target, *, shift=False, trusted=True):
    number = {'Enter': 13, 'Tab': 9, 'ShiftLeft': 16, 'ArrowUp': 38, 'ArrowDown': 40, '': None}[code]
    return {'kind': kind, 'key': key, 'code': code, 'owner': target[0], 'identity': target[1],
            'trusted': trusted, 'shift': shift, 'control': False, 'alt': False, 'meta': False,
            'repeat': False, 'composing': False, 'detail': 0, 'keyCode': number,
            'focused': True, 'altGraph': False, 'observedAt': 3000}


def check(edges, key, before, after):
    return visit.check_edges(edges, key, before, after, start=2000, end=4000)


class ApplicationVisitTests(unittest.TestCase):
    def test_keyboard_visits_stop_at_the_exact_read_boundaries(self):
        for scope, total in (('original', 21), ('changed', 25)):
            proof = ledger(scope, arrows=True)
            self.assertTrue(visit.valid_ledger(proof, scope, 'light'))
            self.assertEqual(len(proof['calls']), total)
            self.assertEqual(proof['calls'][13], ['manage_goal_packet_candidate', 'adopt'])
            self.assertEqual(proof['calls'][20], ['get_companion_application_status', 'check'])
            for index in range(total):
                crossed = deepcopy(proof)
                crossed['calls'][index] = ['manage_companion_application', None]
                self.assertFalse(visit.valid_ledger(crossed, scope, 'light'))
            for index in range(len(proof['keys'])):
                for column, value in ((0, 'a'), (1, 'email'), (2, True), (4, 1)):
                    changed = deepcopy(proof)
                    changed['keys'][index][column] = value
                    self.assertFalse(visit.valid_ledger(changed, scope, 'light'))

    def test_lost_focus_and_unowned_scroll_cannot_hide_behind_the_failed_reply(self):
        for scope, reused in (('original', 38), ('changed', 39)):
            proof = ledger(scope)
            index = visit.SCOPES[scope].index('failed')
            self.assertTrue(visit.valid_ledger(proof, scope, 'light'))
            proof['focusIds'][index] = reused
            self.assertFalse(visit.valid_ledger(proof, scope, 'light'))
        proof = ledger('changed', arrows=True)
        arrow = next(row for row in proof['keys'] if row[0] == 'Down')
        arrow[-1] = arrow[-2]
        self.assertFalse(visit.valid_ledger(proof, 'changed', 'light'))

    def test_check_availability_and_retained_focus_during_release(self):
        owners = {}
        for phase in ('uncertain', 'pending', 'failed', 'confirmed'):
            controls = {name: {'id': i, 'visible': True, 'disabled': name == 'email' or
                               (name == 'check' and phase == 'pending')}
                        for i, name in enumerate(('heading', 'status', 'back', 'check', 'email'), 3)}
            value = {'route': phase, 'phase': phase, 'qualified': True, 'identity': [1, 2, 3],
                     'focus': 'check', 'focused': 6, 'scroll': [0, 0], 'controls': controls}
            self.assertTrue(visit.matches(value, 'changed', phase, 'check', owners, 21))
            for name in controls:
                altered = deepcopy(value)
                altered['controls'][name]['disabled'] = not controls[name]['disabled']
                self.assertFalse(visit.matches(altered, 'changed', phase, 'check', owners, 21))
                altered = deepcopy(value)
                altered['controls'][name]['id'] = 111
                self.assertFalse(visit.matches(altered, 'changed', phase, 'check', owners, 21))

    def test_trusted_return_requires_the_original_activation_target(self):
        owner = ('back', 41)
        edges = [edge('keydown', 'return', 'Enter', owner), edge('click', None, '', owner),
                 edge('keyup', 'return', 'Enter', owner)]
        self.assertTrue(check(edges, 'Return', owner, owner))
        self.assertFalse(check([edges[0], edges[2]], 'Return', owner, owner))
        self.assertFalse(check(edges[:-1], 'Return', owner, owner))
        self.assertFalse(check(edges + [edges[1]], 'Return', owner, owner))
        for changed in ({'identity': 42}, {'trusted': False}, {'detail': 1}, {'owner': 'check'}):
            mixed = [edges[0], {**edges[1], **changed}, edges[2]]
            self.assertFalse(check(mixed, 'Return', owner, owner))

    def test_reverse_tab_requires_all_four_physical_edges(self):
        before, after = ('back', 32), ('check', 31)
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
        self.assertFalse(check(edges, 'shift+Tab', before, ('check', 33)))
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
        before, after = ('check', 31), ('back', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_reverse_ledger_reports_the_first_closed_bad_edge(self):
        before, after = ('back', 32), ('check', 31)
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

    def test_release_requires_unchanged_reference_focus_and_full_edge_timestamps(self):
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

        before, after = ('back', 32), ('check', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after, shift=shift)]
        identity = [21, 22, 23]
        controls = {label: {'id': i, 'visible': True, 'disabled': label == 'email'}
                    for i, label in enumerate(sorted(visit.names('changed', 'failed')), 41)}
        controls['heading']['id'], controls['back']['id'], controls['check']['id'] = 23, 32, 31
        now = [1]
        sampled = []

        def state_for(role, identifier):
            if changed == 'focus' and sampled:
                role, identifier = before
            return {'route': 'failed', 'qualified': True, 'phase': 'failed', 'scroll': [0, 0],
                    'identity': identity, 'controls': controls, 'focus': role, 'focused': identifier}

        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys, viewer.deadline = 'changed', 0, 43
        viewer.step = 'retry'
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        ui = Mock(key=viewer.key, require=window.require, owner=viewer.owner, deadline=viewer.deadline)
        traveler = visit.Journey(ui, 'changed')
        traveler.calls = traveler.plan[:21]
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
                self.assertEqual(traveler.send('shift+Tab', state_for(*before), expect='check', phase='failed', count=21), state_for(*after))
                self.assertEqual(traveler.trace.call_count, 8)
                self.assertEqual(traveler.offset, 4)

            else:
                with self.assertRaisesRegex(window.Refused, '^' + error + '$'):
                    traveler.send('shift+Tab', state_for(*before), expect='check', phase='failed', count=21)
                self.assertEqual(traveler.offset, 0)
                self.assertEqual(traveler.gestures, [])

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
                                     ('/usr/bin/python3', '-ISB', '/visit/check/visit.py', '--read-key-release'))
                    self.assertEqual(run.call_args.kwargs['timeout'], 3)
                    self.assertEqual(run.call_args.kwargs['env'],
                                     {'DISPLAY': ':86', 'XAUTHORITY': visit.XAUTHORITY, 'LC_ALL': 'C.UTF-8'})
                    self.assertEqual(run.call_args.kwargs['stdin'], visit.subprocess.DEVNULL)
        with (patch.dict(visit.os.environ, {'DISPLAY': ':86', 'XAUTHORITY': visit.XAUTHORITY}, clear=True),
              patch.object(visit.time, 'monotonic', side_effect=[1, 4]),
              patch.object(visit.subprocess, 'run', return_value=Mock(returncode=0))):
            self.assertEqual(visit.native_release(4), 'deadline')
