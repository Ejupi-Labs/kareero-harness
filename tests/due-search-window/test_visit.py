"""Inert tests of the exact input and read ledger."""
from copy import deepcopy
import unittest

import visit

def ledger(scope, appearance='light'):
    # Independent route template. Only the changed build may issue a run.
    activity, service = 'read_campaign_activity', 'goal_campaign_search'
    history = [[activity, 'runs'], [activity, 'after']]
    calls = [['get_today', None], [activity, 'first'], [activity, 'after']]
    keys = []
    owner = ['other', 1]

    def send(key, target, identity):
        nonlocal owner
        keys.append([key, *owner, target, identity])
        owner = [target, identity]

    send('Tab', 'activity', 2)
    send('Return', 'heading', 3)
    send('Tab', 'activityBack', 4)
    send('Tab', 'refresh', 5)
    send('Tab', 'next', 6)
    send('Return', 'heading', 3)
    send('Tab', 'activityBack', 4)
    send('Tab', 'refresh', 5)
    send('Tab', 'firstPage', 7)
    send('Tab', 'previous', 8)
    if scope == 'changed':
        calls.extend([[activity, 'select'], [service, 'status'], [service, 'run_due'],
                      [activity, 'runs'], [activity, 'run_results'], [activity, 'run_results'],
                      [service, 'status'], [service, 'recorded_candidates'], [activity, 'after']])
        send('Tab', 'due', 9)
        send('Return', 'heading', 10)
        send('Tab', 'reviewBack', 11)
        send('Tab', 'reviewRefs', 12)
        send('Tab', 'authorization', 19)
        send('Tab', 'destination', 20)
        send('Tab', 'requestLimits', 21)
        send('Tab', 'run', 13)
        send('Return', 'run', 13)
        send('Tab', 'check', 26)
        send('primary' if appearance == 'doubled-dark' else 'Return', 'check', 26)
        send('Tab', 'listing', 27)
        send('Tab', 'candidateEntry', 28)
        send('Return', 'heading', 29)
        send('Tab', 'candidateBack', 30)
        send('Tab', 'candidateCheck', 31)
        send('Tab', 'prepare', 32)
        send('shift+Tab', 'candidateCheck', 31)
        send('shift+Tab', 'candidateBack', 30)
        send('Return', 'candidateEntry', 28)
        send('shift+Tab', 'listing', 27)
        send('shift+Tab', 'check', 26)
        send('shift+Tab', 'run', 13)
        send('shift+Tab', 'requestLimits', 21)
        send('shift+Tab', 'destination', 20)
        send('shift+Tab', 'authorization', 19)
        send('shift+Tab', 'reviewRefs', 12)
        send('shift+Tab', 'reviewBack', 11)
        send('Return', 'runs', 14)
        ids = [6, 3, 9, 10, 12, 19, 20, 21, 13, 13, 13, 26, 26, 26, 27,
               28, 29, 29, 30, 31, 32, 31, 30, 28, 27, 11, 14]
    else:
        send('Tab', 'settings', 15)
        send('Tab', 'runs', 14)
        ids = [6, 3, 14]
    send('Return', 'heading', 16)
    send('Tab', 'historyRefs', 17)
    send('Tab', 'historyBack', 18)
    send('Tab', 'historyUnconfirmed', 22)
    send('Tab', 'historyAll', 23)
    send('Tab', 'historyRefresh', 24)
    send('Tab', 'historyRun', 25)
    send('shift+Tab', 'historyRefresh', 24)
    send('shift+Tab', 'historyAll', 23)
    send('shift+Tab', 'historyUnconfirmed', 22)
    send('shift+Tab', 'historyBack', 18)
    send('Return', 'runs', 14)
    return {'calls': calls + history, 'keys': keys, 'focusIds': [*ids, 16, 17, 18, 25, 14]}


def edge(kind, key, code, target, *, shift=False, trusted=True):
    number = {'Enter': 13, 'Tab': 9, 'ShiftLeft': 16, '': None}[code]
    return {'kind': kind, 'key': key, 'code': code, 'owner': target[0], 'identity': target[1],
            'trusted': trusted, 'shift': shift, 'control': False, 'alt': False, 'meta': False,
            'repeat': False, 'composing': False, 'detail': 0, 'keyCode': number,
            'focused': True, 'altGraph': False, 'observedAt': 3000}


def check(edges, key, before, after):
    return visit.check_edges(edges, key, before, after, start=2000, end=4000)


class DueVisitTests(unittest.TestCase):
    def test_candidate_handoff_only_releases_one_held_status_and_reverses_the_same_owners(self):
        from unittest.mock import Mock
        import window

        def control(number, disabled=False):
            return {'id': number, 'visible': True, 'disabled': disabled}

        def focused(state, name):
            return {**state, 'focus': name, 'focused': state['controls'][name]['id']}

        for fault in ('none', 'premature', 'unqualified', 'lost-focus', 'aliased', 'replaced', 'lost-return'):
            ui = Mock(appearance='light', require=window.require)
            route = visit.Journey(ui, 'changed')
            route.calls = route.plan[:8]
            listing = focused({'controls': {'listing': control(27), 'candidateEntry': control(28)},
                               'identity': [1, 2, 3, None], 'candidatePhase': 'none'}, 'listing')
            entry = focused(listing, 'candidateEntry')
            pending = focused({'route': 'candidates', 'candidatePhase': 'pending',
                               'qualified': {'candidates': fault != 'unqualified'}, 'identity': [1, 4, 29, 5],
                               'controls': {'heading': control(29), 'status': control(6),
                                            'candidateBack': control(30), 'candidateCheck': control(31, True),
                                            'prepare': control(32) if fault == 'premature' else None}}, 'heading')
            if fault == 'aliased':
                pending['controls']['candidateBack']['id'] = 27
            if fault == 'lost-focus':
                pending = focused(pending, 'candidateBack')
            selected = {**pending, 'candidatePhase': 'eligible', 'controls': {
                **pending['controls'], 'candidateCheck': control(41 if fault == 'replaced' else 31), 'prepare': control(32)}}
            restored = deepcopy(entry)
            if fault == 'lost-return':
                restored['controls']['candidateEntry']['id'] = restored['focused'] = 42
            moves = []
            def send(key, before, *, expect, add=0):
                moves.append((key, expect, add))
                if add:
                    route.calls = route.plan[:8 + add]
                    return pending
                return restored if key == 'Return' else focused(before, expect)

            route.send, route.capture = send, Mock()
            route.frozen, route.state, route.ready = Mock(), Mock(return_value=pending), Mock(return_value=selected)
            ui.read.return_value = True
            if fault == 'none':
                self.assertEqual(route.candidate_review(listing), listing)
                self.assertEqual([args[0] for args, _ in route.capture.call_args_list], list(visit.CANDIDATES))
                self.assertEqual(moves, [('Tab', 'candidateEntry', 0), ('Return', 'heading', 3),
                                         ('Tab', 'candidateBack', 0), ('Tab', 'candidateCheck', 0),
                                         ('Tab', 'prepare', 0), ('shift+Tab', 'candidateCheck', 0),
                                         ('shift+Tab', 'candidateBack', 0), ('Return', 'candidateEntry', 0),
                                         ('shift+Tab', 'listing', 0)])
            else:
                with self.assertRaises(window.Refused):
                    route.candidate_review(listing)
            if fault in ('none', 'replaced', 'lost-return'):
                ui.read.assert_called_once_with('window.dueVisit.releaseCandidate()')
            else:
                ui.read.assert_not_called()
                self.assertEqual(len(moves), 2)

    def test_exact_transitions_and_each_called_route(self):
        for scope in ('changed', 'original'):
            proof = ledger(scope)
            self.assertTrue(visit.valid_ledger(proof, scope))
            self.assertFalse(visit.valid_ledger(proof, 'changed' if scope == 'original' else 'original'))
            for field in proof:
                for index in range(len(proof[field])):
                    dropped, inserted = deepcopy(proof), deepcopy(proof)
                    dropped[field].pop(index)
                    inserted[field].insert(index, proof[field][index])
                    self.assertFalse(visit.valid_ledger(dropped, scope))
                    self.assertFalse(visit.valid_ledger(inserted, scope))
                    if index and proof[field][index] != proof[field][index-1]:
                        swapped = deepcopy(proof)
                        swapped[field][index-1:index+1] = reversed(swapped[field][index-1:index+1])
                        self.assertFalse(visit.valid_ledger(swapped, scope))
            self.assertFalse(visit.valid_ledger({**proof, 'extra': []}, scope))
            self.assertFalse(visit.valid_ledger(None, scope))

    def test_only_the_compact_changed_visit_uses_a_primary_click(self):
        for appearance in ('light', 'doubled-dark'):
            proof = ledger('changed', appearance)
            self.assertTrue(visit.valid_ledger(proof, 'changed', appearance))
            self.assertFalse(visit.valid_ledger(proof, 'changed',
                                                'light' if appearance == 'doubled-dark' else 'doubled-dark'))
            index = next(i for i, key in enumerate(proof['keys']) if key[1] == key[3] == 'check')
            for replace in ('other', 'Tab', 'shift+Tab'):
                wrong = deepcopy(proof)
                wrong['keys'][index][0] = replace
                self.assertFalse(visit.valid_ledger(wrong, 'changed', appearance))
            for call in ('runs', 'run_results'):
                wrong = deepcopy(proof)
                wrong['calls'].insert(6, ['read_campaign_activity', call])
                self.assertFalse(visit.valid_ledger(wrong, 'changed', appearance))

    def test_checked_primary_edges_belong_to_one_focused_button_at_one_point(self):
        target, point = ('check', 26), (184, 320)
        edges = [{**edge(kind, None, '', target), 'controlFocus': True, 'detail': 1,
                  'buttons': buttons, 'button': 0, 'clientX': point[0], 'clientY': point[1], 'observedAt': stamp}
                 for stamp, kind, buttons in [(101, 'mousedown', 1), (102, 'mouseup', 0), (103, 'click', 0)]]

        def accepted(records):
            return visit.primary_check_edges(records, target, point, start=100, end=104)

        self.assertTrue(accepted(edges))
        self.assertFalse(accepted(edges[::-1]))
        self.assertFalse(accepted(edges + [edges[-1]]))
        for index in range(3):
            self.assertFalse(accepted(edges[:index] + edges[index + 1:]))
            for name, value in [('kind', 'keydown'), ('focused', False), ('controlFocus', False), ('owner', 'run'),
                                ('identity', 27), ('trusted', False), ('observedAt', 99), ('shift', True),
                                ('clientX', 185), ('clientY', 321), ('button', 1), ('buttons', 2), ('detail', 2)]:
                bad = deepcopy(edges)
                bad[index][name] = value
                self.assertFalse(accepted(bad), (index, name))

    def test_focus_must_return_to_the_same_controls_in_the_same_order(self):
        for index in (0, 1, 7, 11, 14, 17, 22):
            for bad in (False, None, 0, '14', 4001):
                proof = ledger('changed')
                proof['keys'][index][4] = bad
                self.assertFalse(visit.valid_ledger(proof, 'changed'))
        for index in range(len(ledger('changed')['focusIds'])):
            proof = ledger('changed')
            proof['focusIds'][index] = 77
            self.assertFalse(visit.valid_ledger(proof, 'changed'))
        proof = ledger('changed')
        proof['keys'][-1][-1] = proof['focusIds'][-1] = 42
        self.assertFalse(visit.valid_ledger(proof, 'changed'))

    def test_disabled_or_hidden_target_cannot_receive_another_attempt(self):
        state = {'focus': 'run', 'focused': 9, 'controls': {'run': {'id': 9, 'visible': True, 'disabled': False}}}
        self.assertTrue(visit.Journey.target(state, 'run'))
        for prop, value in (('visible', False), ('id', 19), ('disabled', True)):
            changed = deepcopy(state)
            changed['controls']['run'][prop] = value
            self.assertFalse(visit.Journey.target(changed, 'run'))
            self.assertEqual(visit.Journey.target(changed, 'run', True), prop == 'disabled')

    def test_trusted_return_requires_the_original_activation_target(self):
        owner = ('run', 41)
        edges = [edge('keydown', 'return', 'Enter', owner), edge('click', None, '', owner),
                 edge('keyup', 'return', 'Enter', owner)]
        self.assertTrue(check(edges, 'Return', owner, owner))
        self.assertFalse(check([edges[0], edges[2]], 'Return', owner, owner))
        self.assertFalse(check(edges[:-1], 'Return', owner, owner))
        self.assertFalse(check(edges + [edges[1]], 'Return', owner, owner))
        for changed in ({'identity': 42}, {'trusted': False}, {'detail': 1}, {'owner': 'reviewRefs'}):
            mixed = [edges[0], {**edges[1], **changed}, edges[2]]
            self.assertFalse(check(mixed, 'Return', owner, owner))

    def test_reverse_tab_requires_all_four_physical_edges(self):
        before, after = ('run', 32), ('reviewRefs', 31)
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
        self.assertFalse(check(edges, 'shift+Tab', before, ('reviewRefs', 33)))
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
        before, after = ('reviewRefs', 31), ('run', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_reverse_ledger_reports_the_first_closed_bad_edge(self):
        before, after = ('run', 32), ('reviewRefs', 31)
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

        before, after = ('run', 32), ('requestLimits', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after, shift=shift)]
        identity = [21, 22, 23, None]
        controls = {'run': {'id': 32, 'visible': True, 'disabled': False}, 'requestLimits': {'id': 31, 'visible': True, 'disabled': False}}
        now = [1]
        sampled = []

        def state_for(role, identifier):
            if changed == 'focus' and sampled:
                role, identifier = before
            return {'route': 'review', 'qualified': {'review': True}, 'progress': 'completed',
                    'identity': identity, 'controls': controls, 'focus': role, 'focused': identifier}

        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys, viewer.deadline = 'changed', 0, 43
        viewer.step = 'return-controls'
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        ui = Mock(key=viewer.key, require=window.require, owner=viewer.owner, deadline=viewer.deadline)
        traveler = visit.Journey(ui, 'changed')
        traveler.calls = traveler.plan[:6]
        traveler.reverse_ids = {'run': 32, 'requestLimits': 31}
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
                self.assertEqual(traveler.send('shift+Tab', state_for(*before), expect='requestLimits'), state_for(*after))
                self.assertEqual(traveler.trace.call_count, 8)
                self.assertEqual(traveler.offset, 4)

            else:
                with self.assertRaisesRegex(window.Refused, '^' + error + '$'):
                    traveler.send('shift+Tab', state_for(*before), expect='requestLimits')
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
