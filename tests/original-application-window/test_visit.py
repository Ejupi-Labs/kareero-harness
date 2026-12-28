"""Inert proofs of the exact keyboard journey and its terminal owners."""
from copy import deepcopy
import unittest

import visit


def ledger(scope, appearance='light', *, arrows=False, segments=0):
    listing = ['list_application_followup_history', None]
    calls = [['get_today', None], listing, ['get_application_followup', 'unconfirmed']]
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

    stop('Tab navToday 2', 'Tab navSettings 3', 'Tab create 4', 'Tab inbox 5', 'Tab listings 6',
         'Tab applications 7')
    stop('Return heading 8')
    stop('Tab sent 9', 'Tab unconfirmed 10')
    stop('Return heading 8')
    stop()
    stop()
    if scope == 'changed':
        calls.extend(['read_approved_application', tag] for tag in ('crossed', 'retry', 'moved', 'closed'))
        stop('Tab open 11', 'Tab kind 12', 'Tab note 13', 'a note 13', 's note 13', 'k note 13')
        stop('shift+Tab kind 12', 'shift+Tab open 11')
        stop('Return review 14')
        stop()
        stop('Tab close 15', 'Tab retry 16')
        stop('Return review 14')
        stop()
        stop()
        stop()
        stop('Tab close 15', 'Tab cv 17')
        stop('Return cv 17')
        stop(*(['Down cv 17'] if arrows else []))
        stop(*(['Up cv 17'] if arrows else []))
        stop()
        stop()
        stop('Tab letter 18')
        stop('Return letter 18')
        stop()
        stop()
        stop()
        stop('shift+Tab cv 17', 'shift+Tab close 15')
        stop('Return open 11')
        stop('Tab kind 12', 'Tab note 13')
        stop('a note 13')
        stop('shift+Tab kind 12', 'shift+Tab open 11')
        stop('Return review 19')
        stop('Tab close 20')
        stop()
        stop('Return open 11')
        stop('Return review 21')
        stop('Tab close 22')
        stop('Return open 11')
        stop()
    calls.extend([listing.copy(), ['get_application_followup', 'sent'], listing.copy()])
    stop('Tab kind 12', 'Tab note 13', 'Tab save 23', 'Tab date 24', *(['Tab date 24'] * segments),
         'Tab next 25', 'Tab remind 26', 'Tab back 27')
    stop('Return unconfirmed 28')
    stop('shift+Tab sent 29')
    stop('Return heading 8')
    stop()
    stop()
    stop()
    stop(*(['Tab open 30'] if scope == 'changed' else []),
         'Tab kind 31', 'Tab note 32', 'Tab save 33', 'Tab date 34', *(['Tab date 34'] * segments),
         'Tab next 35', 'Tab remind 36', 'Tab back 37')
    stop('Return sent 38')
    notes = []
    if scope == 'changed':
        for name, calls_at, value in (('draft',3,'ask'),('departure',3,'ask'),
                                     ('retained',5,'ask'),('continued',5,'aska')):
            frame = 'draft' if name == 'departure' else name
            notes.append([name, offsets[visit.FRAMES.index(frame)], calls_at,
                          [13, value, len(value), len(value), 'forward']])
    return {'calls': calls, 'keys': keys, 'focusIds': ids, 'positions': positions, 'offsets': offsets, 'notes': notes}


def edge(kind, key, code, target, *, shift=False, trusted=True):
    number = {'Enter': 13, 'Tab': 9, 'ShiftLeft': 16, 'ArrowUp': 38, 'ArrowDown': 40, '': None, 'KeyA': 65, 'KeyS': 83, 'KeyK': 75}[code]
    return {'kind': kind, 'key': key, 'code': code, 'owner': target[0], 'identity': target[1],
            'trusted': trusted, 'shift': shift, 'control': False, 'alt': False, 'meta': False,
            'repeat': False, 'composing': False, 'detail': 0, 'keyCode': number,
            'focused': True, 'altGraph': False, 'observedAt': 3000}


def check(edges, key, before, after):
    return visit.check_edges(edges, key, before, after, start=2000, end=4000)


class ApplicationVisitTests(unittest.TestCase):
    def test_only_reading_can_extend_the_changed_doubled_journey(self):
        def tall(scope, number):
            proof = ledger(scope, segments=4)
            at = visit.SCOPES[scope].index('receipt')
            start = proof['offsets'][at]
            remaining = number - len(proof['keys'])
            rows = [['Down','heading',8,'heading',8,[0,i*64],[0,(i+1)*64]] for i in range(remaining)]
            proof['keys'][start][5] = proof['positions'][at] = rows[-1][-1]
            proof['keys'][start:start] = rows
            for index in range(at, len(proof['offsets'])):
                proof['offsets'][index] += remaining
            return proof

        for scope in ('original','changed'):
            for appearance in ('light','doubled-dark'):
                limit = 111 if (scope,appearance) == ('changed','doubled-dark') else 100
                self.assertTrue(visit.valid_ledger(tall(scope,limit),scope,appearance))
                self.assertFalse(visit.valid_ledger(tall(scope,limit+1),scope,appearance))
        proof = tall('changed',111)
        keys = [row[0] for row in proof['keys']]
        self.assertEqual(keys.count('Return'),14)
        self.assertEqual(keys.count('shift+Tab'),7)
        self.assertEqual(2*len(keys)+keys.count('Return')+2*keys.count('shift+Tab'),250)
        for key in ('Tab','Return','shift+Tab','k'):
            crossed = keys.copy()
            crossed[crossed.index('Down')] = key
            self.assertFalse(visit.within_budget(crossed,'changed','doubled-dark'))

    def test_first_refusal_precedes_input_and_no_other_visit_can_start(self):
        from unittest.mock import Mock
        import window

        for scope, appearance in (('other','light'),('original','dark'),('changed','unknown')):
            ui = Mock(require=window.require, appearance=appearance)
            with self.assertRaisesRegex(window.Refused, '^environment$'):
                visit.visit(ui,scope)
            ui.phase.assert_not_called()
        ui = Mock(require=window.require,appearance='doubled-dark')
        before = {'focus':'heading','focused':8}
        for state, used, reason in (({'focused':None},0,'missing-focus'),
                                    (before,111,'gesture-limit'),(before,100,'preflight-changed')):
            journey = visit.Journey(ui,'changed')
            journey.gestures = [['Down']]*used
            journey.state = Mock(return_value={**before,'focused':9})
            with self.assertRaisesRegex(window.Refused,'^'+reason+'$'):
                journey.send('Tab',state,'open','sent',9)
            ui.key.assert_not_called()

    def test_note_readings_bind_owner_offsets_range_direction_and_issued_calls(self):
        for i in range(4):
            for field, value in enumerate((50, 'other', 0, 0, 'unknown')):
                proof = ledger('changed')
                proof['notes'][i][3][field] = value
                self.assertFalse(visit.valid_ledger(proof,'changed','light'))
            for field, value in enumerate(('unknown', 0, 4)):
                proof = ledger('changed')
                proof['notes'][i][field] = value
                self.assertFalse(visit.valid_ledger(proof,'changed','light'))
        proof = ledger('changed')
        proof['notes'][2][3][4] = 'backward'
        self.assertFalse(visit.valid_ledger(proof,'changed','doubled-dark'))
        proof = ledger('original')
        proof['notes'] = ledger('changed')['notes']
        self.assertFalse(visit.valid_ledger(proof,'original','light'))

    def test_diagnostic_character_cannot_repair_the_first_mismatch(self):
        from unittest.mock import Mock
        import window

        for returned, result, refusal in (
                ([3,3,'forward'], ['aska',4,4], None),
                ([0,3,'backward'], ['a',1,1], 'note-return-range-replacement'),
                ([0,0,'forward'], ['aska',4,4], 'note-return-range-end'),
                ([3,3,'none'], ['aska',4,4], 'note-return-direction-end'),
                ([3,3,'forward'], ['aask',1,1], 'note-insertion-start-or-second'),
                ([3,3,'forward'], ['aska',0,0], 'note-insertion-caret')):
            trip = visit.Journey(Mock(require=window.require, appearance='light'), 'changed')
            trip.owners['earlier.note'] = 13
            state = {'focus':'note','focused':13,'phase':'unconfirmed',
                     'controls':{'note':{'id':13,'visible':True,'disabled':False}},
                     'note':[13,'ask',3,3,'forward']}
            trip.calls = trip.plan[:3]
            trip.observe_note('draft',state)
            trip.observe_note('departure',state)
            trip.calls = trip.plan[:5]
            trip.observe_note('retained',dict(state,note=[13,'ask',*returned]))
            final = dict(state,note=[13,*result,'forward'])
            if refusal:
                with self.assertRaisesRegex(window.Refused,'^'+refusal+'$'):
                    trip.observe_note('continued',final)
            else:
                trip.observe_note('continued',final)
        for sample in ([13,'ask',4,4,'none'],[13,'ask',3,2,'none'],[13,'ask',True,2,'none'],
                       [13,'unknown',3,3,'forward'],[14,'ask',3,3,'none'],[13,'ask',3,3,False]):
            self.assertFalse(visit.valid_note(sample,13))

    def test_departure_is_sampled_once_at_the_native_dispatch_boundary(self):
        from unittest.mock import Mock
        import window

        before = {'focus':'note','focused':13,'phase':'unconfirmed',
                  'controls':{key:{'id':identity,'visible':True,'disabled':False}
                              for key,identity in (('note',13),('kind',12))},
                  'note':[13,'ask',3,3,'forward']}
        trip = visit.Journey(Mock(require=window.require, appearance='light'), 'changed')
        trip.calls = trip.plan[:3]
        trip.owners['earlier.note'] = 13
        trip.observe_note('draft',before)
        trip.state = Mock(return_value=before)
        trip.frozen = Mock(return_value={'observedAt':100})

        def dispatch(key, checkpoint, reverse_edge):
            self.assertEqual(len(trip.notes),1)
            checkpoint()
            self.assertEqual(trip.notes[1],['departure',0,3,before['note']])
            raise window.Refused('input')

        trip.ui.key.side_effect = dispatch
        with self.assertRaisesRegex(window.Refused,'^input$'):
            trip.send('shift+Tab',before,'kind','unconfirmed',3)
        trip.ui.key.assert_called_once()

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

    def test_underlying_note_and_opener_survive_but_new_panels_and_rows_do_not_reuse_owners(self):
        for frame, substitute in (('closed', 40), ('retained', 41), ('moving', 14),
                                  ('closing', 19), ('earlier-return', 10), ('sent-return', 29)):
            proof = ledger('changed')
            index = visit.FRAMES.index(frame)
            end = proof['offsets'][index]
            proof['keys'][end - 1][4] = proof['focusIds'][index] = substitute
            if end < len(proof['keys']):
                proof['keys'][end][2] = substitute
            self.assertFalse(visit.valid_ledger(proof, 'changed', 'light'))

    def test_date_subfields_are_bounded_and_only_share_the_date_owner(self):
        for scope in ('original', 'changed'):
            for count in range(6):
                proof = ledger(scope, segments=count)
                self.assertEqual(visit.valid_ledger(proof, scope, 'light'), count <= 4)
            proof = ledger(scope, segments=1)
            index = next(i for i, row in enumerate(proof['keys']) if row[1] == row[3] == 'date')
            proof['keys'][index][4] = proof['keys'][index + 1][2] = 77
            self.assertFalse(visit.valid_ledger(proof, scope, 'light'))

    def test_only_literal_unmodified_note_edges_are_accepted(self):
        owner = ('note', 13)
        for key in 'ask':
            pair = [edge(kind, key, 'Key' + key.upper(), owner) for kind in ('keydown', 'keyup')]
            self.assertTrue(check(pair, key, owner, owner))
            for change in ({'shift': True}, {'owner': 'next'}, {'code': 'other'}, {'repeat': True},
                           {'keyCode': 0}, {'trusted': False}, {'composing': True}):
                self.assertFalse(check([pair[0], {**pair[1], **change}], key, owner, owner))
        proof = ledger('changed')
        next(row for row in proof['keys'] if row[0] == 's')[0] = 'a'
        self.assertFalse(visit.valid_ledger(proof, 'changed', 'light'))

    def test_arrows_require_real_progress_on_the_same_reading_anchor(self):
        proof = ledger('changed', arrows=True)
        self.assertTrue(visit.valid_ledger(proof, 'changed', 'doubled-dark'))
        for i, row in enumerate(proof['keys']):
            if row[0] in ('Up', 'Down'):
                for field, value in ((0, 'Tab'), (0, 'Down' if row[0] == 'Up' else 'Up'),
                                     (4, 99), (6, row[5])):
                    changed = deepcopy(proof)
                    changed['keys'][i][field] = value
                    self.assertFalse(visit.valid_ledger(changed, 'changed', 'doubled-dark'))
        owner = ('cv', 17)
        for key in ('Up', 'Down'):
            pair = [edge(kind, key.lower(), 'Arrow' + key, owner) for kind in ('keydown', 'keyup')]
            self.assertTrue(check(pair, key, owner, owner))
            for change in ({'control': True}, {'identity': 25}, {'repeat': True}, {'trusted': False}):
                self.assertFalse(check([pair[0], {**pair[1], **change}], key, owner, owner))

    def test_application_heading_stays_bound_but_returned_rows_are_fresh(self):
        controls = {name: {'id': i, 'visible': True, 'disabled': False}
                    for i, name in enumerate(('heading', 'sent', 'unconfirmed', 'todayBack'), 3)}
        state = {'qualified': True, 'phase': 'list', 'route': 'list', 'identity': [1, 2, 3],
                 'focus': 'sent', 'focused': 4, 'controls': controls, 'scroll': [0, 64]}
        owners = {}
        self.assertTrue(visit.matches(state, 'changed', 'list', 'sent', owners, 2))
        for changed in ({'identity': [1, 7, 3]}, {'qualified': False}, {'focused': 6}, {'phase': 'pending'}):
            self.assertFalse(visit.matches({**state, **changed}, 'changed', 'list', 'sent', owners, 2))
        for changed in ({'id': 8}, {'visible': False}, {'disabled': True}):
            stale = deepcopy(state)
            stale['controls']['todayBack'].update(changed)
            self.assertFalse(visit.matches(stale, 'changed', 'list', 'sent', owners, 2))
        self.assertFalse(visit.matches(state, 'changed', 'list', 'sent', owners, 8))
        for name in ('sent', 'unconfirmed', 'todayBack'):
            controls[name]['id'] += 10
        self.assertTrue(visit.matches({**state, 'focused': 14}, 'changed', 'list', 'sent', owners, 8))

    def test_reply_boundaries_require_one_release_unchanged_ownership_and_no_gesture(self):
        from unittest.mock import Mock
        import window

        def state(phase, focus):
            labels = sorted(visit.names('changed', phase))
            controls = {label: {'id': ids[label], 'visible': True, 'disabled': False} for label in labels}
            return {'phase': phase, 'route': 'detail', 'qualified': True, 'focus': focus,
                    'focused': ids[focus], 'identity': [1, 2, ids['heading']], 'scroll': [0, 64], 'controls': controls}

        for name, (phase, expected, count) in visit.REPLIES.items():
            focus = visit.FOCUS['changed'][name]
            ids = {label: i for i, label in enumerate(sorted(visit.names('changed', phase)
                                                            | visit.names('changed', expected)), 3)}
            for fault in ('none', 'release', 'scroll', 'focus', 'remount', 'unexpected'):
                ui = Mock(require=window.require)
                ui.read.return_value = fault != 'release'
                traveler = visit.Journey(ui, 'changed')
                traveler.calls = traveler.plan[:count]
                before, after = state(phase, focus), state(expected, focus)
                self.assertTrue(visit.matches(before, 'changed', phase, focus, traveler.owners, count))
                if fault == 'scroll':
                    after['scroll'][1] += 1
                elif fault == 'focus':
                    after['focus'] = 'note'
                elif fault == 'remount':
                    after['controls']['note']['id'] = 499
                elif fault == 'unexpected':
                    after['phase'] = 'other'
                traveler.state = Mock(side_effect=[before, after])
                traveler.frozen = Mock()
                if fault == 'none':
                    self.assertEqual(traveler.reply(before, name), after)
                    self.assertEqual(traveler.frozen.call_count, 2)
                else:
                    with self.assertRaises(window.Refused):
                        traveler.reply(before, name)
                ui.read.assert_called_once_with('window.applicationVisit.release()')
                ui.key.assert_not_called()

    def test_trusted_return_requires_the_original_activation_target(self):
        owner = ('kind', 41)
        edges = [edge('keydown', 'return', 'Enter', owner), edge('click', None, '', owner),
                 edge('keyup', 'return', 'Enter', owner)]
        self.assertTrue(check(edges, 'Return', owner, owner))
        self.assertFalse(check([edges[0], edges[2]], 'Return', owner, owner))
        self.assertFalse(check(edges[:-1], 'Return', owner, owner))
        self.assertFalse(check(edges + [edges[1]], 'Return', owner, owner))
        for changed in ({'identity': 42}, {'trusted': False}, {'detail': 1}, {'owner': 'open'}):
            mixed = [edges[0], {**edges[1], **changed}, edges[2]]
            self.assertFalse(check(mixed, 'Return', owner, owner))

    def test_reverse_tab_requires_all_four_physical_edges(self):
        before, after = ('kind', 32), ('open', 31)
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
        self.assertFalse(check(edges, 'shift+Tab', before, ('open', 33)))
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
        before, after = ('open', 31), ('kind', 32)
        for name in ('shift-tab', 'unidentified', 'empty', 'x11-reverse-tab'):
            self.assertFalse(check([edge('keydown', name, 'Tab', before), edge('keyup', name, 'Tab', after)],
                                   'Tab', before, after))

    def test_reverse_ledger_reports_the_first_closed_bad_edge(self):
        before, after = ('kind', 32), ('open', 31)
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

        before, after = ('kind', 32), ('open', 31)
        edges = [edge('keydown', 'shift', 'ShiftLeft', before, shift=True),
                 edge('keydown', 'x11-reverse-tab', 'Tab', before, shift=True),
                 edge('keyup', 'unidentified', 'Tab', after, shift=True),
                 edge('keyup', 'shift', 'ShiftLeft', after, shift=shift)]
        identity = [21, 22, 23]
        controls = {label: {'id': i, 'visible': True, 'disabled': False}
                    for i, label in enumerate(sorted(visit.names('changed', 'unconfirmed')), 41)}
        controls['heading']['id'], controls['kind']['id'], controls['open']['id'] = 23, 32, 31
        now = [1]
        sampled = []

        def state_for(role, identifier):
            if changed == 'focus' and sampled:
                role, identifier = before
            return {'route': 'detail', 'qualified': True, 'phase': 'unconfirmed', 'scroll': [0, 0],
                    'identity': identity, 'controls': controls, 'focus': role, 'focused': identifier}

        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys, viewer.deadline, viewer.appearance = 'changed', [], 43, 'doubled-dark'
        viewer.step = 'opener'
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        ui = Mock(key=viewer.key, require=window.require, owner=viewer.owner, deadline=viewer.deadline)
        traveler = visit.Journey(ui, 'changed')
        traveler.calls = traveler.plan[:3]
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
                self.assertEqual(traveler.send('shift+Tab', state_for(*before), expect='open', phase='unconfirmed', count=3), state_for(*after))
                self.assertEqual(traveler.trace.call_count, 8)
                self.assertEqual(traveler.offset, 4)

            else:
                with self.assertRaisesRegex(window.Refused, '^' + error + '$'):
                    traveler.send('shift+Tab', state_for(*before), expect='open', phase='unconfirmed', count=3)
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
