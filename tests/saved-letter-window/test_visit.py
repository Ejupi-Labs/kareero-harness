"""Inert proofs of the exact keyboard journey and its terminal owners."""
from copy import deepcopy
import unittest

import visit


def ledger(scope, appearance='light', *, arrows=False):
    goal = [[name, None] for name in ('list_goal_campaign_shortlist', 'get_goal_browser_listings',
            'list_goal_manual_listings', 'list_goal_vacancies', 'plugin:event|listen',
            'get_goal_search', 'return_to_goal_search')]
    calls = [['get_today', None], ['open_saved_goal_entry', None], *goal,
             ['manage_goal_packet_candidate', 'get'], ['manage_goal_packet_candidate', 'adopt'],
             ['list_career_documents', None], ['list_campaign_document_packets', None],
             ['list_profile_facts', None], ['list_career_documents', None], ['list_campaign_materials', None],
             ['read_campaign_cv_draft', None], ['read_campaign_standalone_letter', None],
             ['list_career_documents', None], ['list_campaign_document_packets', None]]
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

    stop('Tab navToday 2', 'Tab navSettings 3', 'Tab goalEntry 4', 'Return heading 5', 'Tab todayBack 6',
         'Tab browser 7', 'Tab manual 8', 'Tab panta 9', 'Tab agent 10', 'Tab historyEntry 11',
         'Tab inbox 12', 'Tab add 13', 'Tab prepare 14')
    stop('Return heading 15', *(['Down heading 15'] if arrows else []))
    stop('Tab adopt 16')
    stop('Return heading 17', 'Tab packetBack 18', 'Tab prepareMaterial 19', 'Tab copy 20')
    stop('space copy 21')
    stop('Tab cv 22')
    stop('Down cover 23')
    stop('Down other 24')
    stop('shift+Tab copy 25', 'shift+Tab prepareMaterial 26')
    stop('Return heading 27')
    stop('Tab back 28', 'Tab language 29', 'Tab kind 30', 'Tab fact 31', 'Tab reviewDraft 32', 'Tab open 33')
    stop('Return reviewHeading 34')
    stop('Tab edit 35', *(['Down edit 35'] if arrows else []))
    if scope == 'changed':
        stop(*(['Up edit 35'] if arrows else []))
        stop('Tab locate 36')
        stop('Return original 37')
        stop('shift+Tab clear 38', 'shift+Tab other 39', 'shift+Tab copy 40', 'shift+Tab stop 41', 'shift+Tab go 42')
        stop()
        stop('Tab stop 41', 'Tab copy 40', 'Tab other 39', 'Tab clear 38', 'Tab original 37')
    else:
        stop('shift+Tab reviewDraft 36', 'shift+Tab fact 37', 'shift+Tab kind 38',
             'shift+Tab language 39', 'shift+Tab back 40')
        stop('Return prepareMaterial 41')
    return {'calls': calls, 'keys': keys, 'focusIds': ids, 'positions': positions, 'offsets': offsets}


def edge(kind, key, code, target, *, shift=False, trusted=True):
    number = {'Enter': 13, 'Tab': 9, 'ShiftLeft': 16, 'ArrowUp': 38, 'ArrowDown': 40, 'Space': 32, '': None}[code]
    return {'kind': kind, 'key': key, 'code': code, 'owner': target[0], 'identity': target[1],
            'trusted': trusted, 'shift': shift, 'control': False, 'alt': False, 'meta': False,
            'repeat': False, 'composing': False, 'detail': 0, 'keyCode': number,
            'focused': True, 'altGraph': False, 'observedAt': 3000}


def check(edges, key, before, after):
    return visit.check_edges(edges, key, before, after, start=2000, end=4000)


class PacketVisitTests(unittest.TestCase):
    def test_exact_journey_rejects_missing_steps_and_foreign_commands(self):
        for scope in ('original', 'changed'):
            for appearance in ('light', 'doubled-dark'):
                proof = ledger(scope, appearance)
                self.assertTrue(visit.valid_ledger(proof, scope, appearance))
                for field in proof:
                    for index in range(len(proof[field])):
                        broken = deepcopy(proof)
                        broken[field].pop(index)
                        self.assertFalse(visit.valid_ledger(broken, scope, appearance))
                for field in ('calls', 'keys'):
                    broken = deepcopy(proof)
                    broken[field].append(broken[field][-1])
                    self.assertFalse(visit.valid_ledger(broken, scope, appearance))
                self.assertFalse(visit.valid_ledger({**proof, 'extra': []}, scope, appearance))

    def test_stale_return_or_substituted_choice_fails(self):
        for scope in visit.SCOPES:
            for index in (9, 10, 17, 18, 19):
                proof = ledger(scope)
                proof['calls'][index] = ['list_campaign_materials', None]
                self.assertFalse(visit.valid_ledger(proof, scope, 'light'))
            for role in ('cover', 'other', 'copy'):
                proof = ledger(scope)
                next(row for row in proof['keys'] if row[3] == role)[3] = 'original'
                self.assertFalse(visit.valid_ledger(proof, scope, 'light'))
            proof = ledger(scope)
            index = visit.SCOPES[scope].index('returned' if scope == 'changed' else 'baseline')
            end = proof['offsets'][index]
            proof['keys'][end - 1][4] = proof['focusIds'][index] = 20
            if end < len(proof['keys']):
                proof['keys'][end][2] = 20
            self.assertFalse(visit.valid_ledger(proof, scope, 'light'))

    def test_check_and_role_activation_require_exact_physical_owners(self):
        copy = ('copy', 4)
        space = [edge(kind, 'space', 'Space', copy) for kind in ('keydown', 'keyup')]
        clicked = edge('click', None, '', copy)
        for events, valid in (([*space, clicked], True), (space, False), ([space[0], clicked, space[1]], False),
                              ([*space, {**clicked, 'identity': 5}], False)):
            self.assertEqual(check(events, 'space', copy, ('copy', 5)), valid)
        for first, last in (('cv', 'cover'), ('cover', 'other')):
            down = edge('keydown', 'down', 'ArrowDown', (first, 6))
            up = edge('keyup', 'down', 'ArrowDown', (last, 8))
            click = edge('click', None, '', (last, 7))
            for middle, valid in (([], True), ([click], True), ([click, click], False),
                                  ([{**click, 'identity': 8}], False), ([{**click, 'trusted': False}], False)):
                self.assertEqual(visit.check_edges([down, *middle, up], 'Down', (first, 6), (last, 8),
                                                  start=2000, end=4000, radio=7), valid)

    def test_arrows_require_real_progress_on_the_same_reading_anchor(self):
        proof = ledger('changed', arrows=True)
        self.assertTrue(visit.valid_ledger(proof, 'changed', 'doubled-dark'))
        for i, row in enumerate(proof['keys']):
            if row[0] in ('Up', 'Down') and row[1] == row[3]:
                for field, value in ((0, 'Tab'), (0, 'Down' if row[0] == 'Up' else 'Up'),
                                     (4, 99), (6, row[5])):
                    changed = deepcopy(proof)
                    changed['keys'][i][field] = value
                    self.assertFalse(visit.valid_ledger(changed, 'changed', 'doubled-dark'))
        owner = ('prepareMaterial', 24)
        for key in ('Up', 'Down'):
            pair = [edge(kind, key.lower(), 'Arrow' + key, owner) for kind in ('keydown', 'keyup')]
            self.assertTrue(check(pair, key, owner, owner))
            for change in ({'control': True}, {'identity': 25}, {'repeat': True}, {'trusted': False}):
                self.assertFalse(check([pair[0], {**pair[1], **change}], key, owner, owner))

    def test_phase_identity_stays_bound_through_returns(self):
        controls = {name: {'id': i, 'visible': True, 'disabled': False}
                    for i, name in enumerate(('heading', 'adopt', 'check', 'candidatesBack'), 3)}
        state = {'qualified': True, 'phase': 'picker', 'route': 'picker', 'identity': [1, 2, 3],
                 'focus': 'check', 'focused': 5, 'controls': controls, 'scroll': [0, 64]}
        owners = {}
        self.assertTrue(visit.matches(state, 'changed', 'picker', 'check', owners))
        for changed in ({'identity': [1, 7, 3]}, {'qualified': False}, {'focused': 6}, {'phase': 'reviewed'}):
            self.assertFalse(visit.matches({**state, **changed}, 'changed', 'picker', 'check', owners))
        for changed in ({'id': 8}, {'visible': False}, {'disabled': True}):
            stale = deepcopy(state)
            stale['controls']['adopt'].update(changed)
            self.assertFalse(visit.matches(stale, 'changed', 'picker', 'check', owners))

    def test_campaign_and_packet_refuse_lost_focus_and_report_only_closed_reasons(self):
        for frame, phase, focus in (('picker', 'picker', 'adopt'), ('packet', 'packet', 'copy')):
            controls = {name: {'id': i, 'visible': True, 'disabled': visit.disabled(phase, name)}
                        for i, name in enumerate(('heading', *visit.CONTROLS[phase]), 3)}
            state = {'qualified': True, 'phase': phase, 'route': visit.ROUTE[phase], 'identity': [1, 2, 3],
                     'focus': focus, 'focused': controls[focus]['id'], 'controls': controls, 'scroll': [0, 64]}
            self.assertTrue(visit.matches(state, 'changed', phase, focus, {}))
            for change, reason in (({'focus': 'picker', 'focused': 22}, 'owner'), ({'focused': 15}, 'owner'),
                                   ({'phase': 'reviewed'}, 'phase'), ({'issue': 'phase'}, 'phase'),
                                   ({'issue': 'identity'}, 'identity'), ({'issue': 'status'}, 'status'),
                                   ({'issue': 'files'}, 'files'),
                                   ({'issue': 'untrusted text'}, 'owner')):
                failed = {**state, **change}
                self.assertFalse(visit.matches(failed, 'changed', phase, focus, {}))
                self.assertEqual(visit.content_reason(frame, failed, phase), 'content-' + reason)
                self.assertIn(frame, visit.CONTENT_PHASES['content-' + reason])
                self.assertEqual(visit.content_reason('history', failed, phase), 'content')

    def test_trusted_return_requires_the_original_activation_target(self):
        owner = ('locate', 41)
        edges = [edge('keydown', 'return', 'Enter', owner), edge('click', None, '', owner),
                 edge('keyup', 'return', 'Enter', owner)]
        self.assertTrue(check(edges, 'Return', owner, owner))
        self.assertFalse(check([edges[0], edges[2]], 'Return', owner, owner))
        self.assertFalse(check(edges[:-1], 'Return', owner, owner))
        self.assertFalse(check(edges + [edges[1]], 'Return', owner, owner))
        for changed in ({'identity': 42}, {'trusted': False}, {'detail': 1}, {'owner': 'prepareMaterial'}):
            mixed = [edges[0], {**edges[1], **changed}, edges[2]]
            self.assertFalse(check(mixed, 'Return', owner, owner))

    def test_reverse_tab_requires_all_four_physical_edges(self):
        before, after = ('copy', 32), ('prepareMaterial', 31)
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
        self.assertFalse(check(edges, 'shift+Tab', before, ('prepareMaterial', 33)))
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
        before, after = ('prepareMaterial', 31), ('copy', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_reverse_ledger_reports_the_first_closed_bad_edge(self):
        before, after = ('copy', 32), ('prepareMaterial', 31)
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

        before, after = ('copy', 32), ('prepareMaterial', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after, shift=shift)]
        identity = [21, 22, 23]
        controls = {name: {'id': {'heading': 23, 'copy': 32, 'prepareMaterial': 31}.get(name, i),
                           'visible': True, 'disabled': False}
                    for i, name in enumerate(visit.control_names('changed', 'assigned'), 50)}
        now = [1]
        sampled = []

        def state_for(role, identifier):
            if changed == 'focus' and sampled:
                role, identifier = before
            return {'route': 'packet', 'qualified': True, 'phase': 'assigned', 'scroll': [0, 0],
                    'identity': identity, 'controls': controls, 'focus': role, 'focused': identifier}

        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys, viewer.deadline = 'changed', 0, 43
        viewer.step = 'prepare'
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        ui = Mock(key=viewer.key, require=window.require, owner=viewer.owner, deadline=viewer.deadline)
        traveler = visit.Journey(ui, 'changed')
        traveler.calls = traveler.plan[:13]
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
                self.assertEqual(traveler.send('shift+Tab', state_for(*before), expect='prepareMaterial', phase='assigned', count=13), state_for(*after))
                self.assertEqual(traveler.trace.call_count, 8)
                self.assertEqual(traveler.offset, 4)

            else:
                with self.assertRaisesRegex(window.Refused, '^' + error + '$'):
                    traveler.send('shift+Tab', state_for(*before), expect='prepareMaterial', phase='assigned', count=13)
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
