"""Closed input and bridge evidence exercises without a real display."""
from copy import deepcopy
from itertools import product as cases
import unittest

import visit


def calls(product, source):
    prefix = ['get_today', 'open_saved_goal_entry', *sorted(visit.PASSIVE)]
    panta = source == 'panta'
    if panta:
        prefix += ['plugin:event|unlisten', 'get_goal_agent_session', 'get_goal_agent_choices']
    return [*prefix, visit.PORT, visit.PORT, 'list_career_documents', 'list_campaign_document_packets',
            *([visit.PORT] if panta else []), 'list_profile_facts', 'list_career_documents',
            'list_campaign_materials', 'read_campaign_cv_draft',
            *([visit.REVIEW] * visit.expected_checks(product, source)),
            'list_career_documents', 'list_campaign_document_packets']


def edge(kind, key, code, number, owner, shift=False):
    item = {'kind': kind, 'trusted': True, 'owner': owner[0], 'identity': owner[1],
            'key': key, 'code': code, 'keyCode': number, 'shift': shift, 'control': False,
            'alt': False, 'meta': False, 'altGraph': False, 'repeat': False, 'composing': False,
            'focused': True, 'observedAt': 10, 'detail': 0}
    if not kind.startswith('key'):
        item.update(controlFocus=True, button=0, buttons=int(kind == 'mousedown'), clientX=115, clientY=93)
    return item


def gesture(key, before, after, source=None, toggle=0):
    point = None
    if key == 'primary':
        events = [edge(kind, None, '', None, before) for kind in ('mousedown', 'mouseup', 'click')]
        for item in events:
            item['detail'] = 1
        point = [115, 93]
    elif key == 'shift+Tab':
        events = [edge('keydown', 'shift', 'ShiftLeft', 16, before, True),
                  edge('keydown', 'unidentified', 'Tab', 9, before, True),
                  edge('keyup', 'unidentified', 'Tab', 9, after, True),
                  edge('keyup', 'shift', 'ShiftLeft', 16, after)]
    else:
        logical, code, number = visit.KEYBOARD_EDGES[key]
        shifted = key.startswith('shift+')
        events = [edge('keydown', logical, code, number, before, shifted),
                  edge('keyup', logical, code, number, before if key == 'space' else after, shifted)]
        if shifted:
            events = [edge('keydown', 'shift', 'ShiftLeft', 16, before, True), *events,
                      edge('keyup', 'shift', 'ShiftLeft', 16, after)]
        if key in ('Return', 'space'):
            events.insert(1 if key == 'Return' else 2, edge('click', None, '', None, before))
    edit = None
    if key in ('End', 'BackSpace'):
        language = 'fr-CH' if source == 'panta' else 'it'
        length = len(language)
        end = [language, [length, length]]
        edit = ([[language, [0, length]], end] if key == 'End'
                else [end, [language[:-1], [length - 1, length - 1]]])
    fact = None
    if key == 'space':
        from test_window import measurement
        pairs = [[False, False], [True, False], [False, False], [False, True]]
        fact = {'prior': pairs[toggle], 'result': pairs[toggle + 1],
                'sample': measurement([1800, 5000, 13000, 7000], [0, 0, 20000, 20000])}
    return {'key': key, 'fact': fact, 'edit': edit, 'before': before, 'after': after, 'start': 10, 'end': 10,
            'fromBox': [1800, 5000, 13000, 7000], 'toBox': [1800, 5000, 13000, 7000],
            'point': point, 'native': key.startswith('shift+'), 'events': events}


def ledger(product, source, appearance):
    identity = {label: n + 2 for n, label in enumerate(visit.CONTROLS)}
    active = ['other', 1]
    result = []
    for key, label in visit.expected_actions(product, source, appearance):
        target = [label, identity[label]]
        if target != active:
            result.append(gesture('Tab', active, target))
        successor = target if label != 'back' else ['prepare', identity['prepare']]
        result.append(gesture(key, target, successor, source, sum(r['key'] == 'space' for r in result)))
        active = successor
        if key == 'primary':
            review = ['review', identity['review']]
            result.append(gesture('shift+Tab', active, review))
            active = review
    return {'calls': calls(product, source), 'keys': result}


def edges_for(row):
    return visit.valid_edges(**{key: value for key, value in row.items() if key not in ('fromBox', 'toBox', 'edit', 'fact')})


class VisitTests(unittest.TestCase):
    def test_first_reverse_observes_final_flags_motion_and_same_review(self):
        before = {'controls': {'review': {'id': 11}, 'check': {'id': 10}}, 'focus': 'check', 'focused': 10}
        arrived = dict(before, focus='review', focused=11)
        for mouse, tab, moved in cases((False, True), repeat=3):
            step = dict(mouse=mouse, tab=tab, focus='check', moved=moved)
            suffix = (f"mouse-{'cancelled' if mouse else 'uncancelled'}-tab-{'cancelled' if tab else 'uncancelled'}"
                      f"-{'moved' if moved else 'still'}")
            for after, path, outcome in ((before, 'check', 'stationary'), (before, 'transient', 'transient'),
                                         (arrived, 'transient', 'transient'),
                                         (dict(before, focus='other', focused=13), 'transient', 'different')):
                issue = visit.first_return_issue(before, after, dict(step, focus=path), False)
                self.assertEqual(issue, f'first-{outcome}-{suffix}')
                self.assertIn(issue, visit.FIRST_REASONS)
            self.assertIsNone(visit.first_return_issue(before, arrived, dict(step, focus='review'), False))
        self.assertTrue(visit.first_return_issue(before, before, dict(step, moved=False), True).endswith('-moved'))
        for broken in (None, step, dict(step, mouse=1), dict(step, tab=None), dict(step, raw='')):
            self.assertEqual(visit.first_return_issue(before, arrived, broken, False), 'first-evidence')
        for name in ('review', 'check'):
            changed = deepcopy(arrived)
            changed['controls'][name]['id'] += 10
            self.assertEqual(visit.first_return_issue(before, changed, dict(step, focus='review'), False),
                             'first-replaced')

    def test_exact_actions_and_route_for_all_eight_cases(self):
        for product, source, appearance in cases(visit.PRODUCTS, visit.SOURCES, visit.FONTS):
            with self.subTest(product=product, source=source, appearance=appearance):
                proof = ledger(product, source, appearance)
                self.assertTrue(visit.valid_gestures(proof['keys'], product, source, appearance))
                self.assertTrue(visit.valid_calls(proof['calls'], product, source, complete=True))
                for extra in ('save_campaign_material', visit.REVIEW, visit.PORT, 'get_today'):
                    self.assertFalse(visit.valid_calls([*proof['calls'], extra], product, source, complete=True))
                self.assertFalse(visit.valid_gestures(proof['keys'][:-1], product, source, appearance))

    def test_toggles_require_the_indexed_focus_selection_and_review_state(self):
        from unittest.mock import Mock
        import window
        ui = Mock(appearance='light', require=window.require)
        journey = visit.Journey(ui, 'current', 'panta')
        for index, name in enumerate(('first', 'first', 'second')):
            item = gesture('space', [name, 4], [name, 8], toggle=index)
            self.assertTrue(edges_for(item))
            for edge in item['events']:
                edge['identity'] = 8
                self.assertFalse(edges_for(item))
                edge['identity'] = 4
            for stage in ('prior', 'result'):
                pair = item['fact'][stage]
                state = {'focus': name, 'focused': 4, 'facts': True, 'letter': True, 'languageLabel': True,
                         'language': 'fr-CH', 'selected': pair, 'pending': False,
                         'controls': {name: {'id': 4, 'disabled': False, 'held': False},
                                      'review': {'disabled': False, 'held': not any(pair)}}}
                journey.verify_fact(state, name, pair)
                for change, reason in (({'facts': False}, 'fact-restoration'), ({'focused': 5}, 'fact-restoration'),
                                       ({'selected': [True, True]}, 'fact-state'), ({'pending': True}, 'fact-state')):
                    with self.assertRaisesRegex(window.Refused, reason):
                        journey.verify_fact({**state, **change}, name, pair, restored=True)
                state['controls']['review']['held'] = any(pair)
                with self.assertRaisesRegex(window.Refused, 'fact-review'):
                    journey.verify_fact(state, name, pair)
        ui.key.assert_not_called()

    def test_language_selection_must_collapse_before_any_delete_is_sent(self):
        from unittest.mock import Mock
        import window
        ui = Mock(appearance='light', require=window.require)
        journey = visit.Journey(ui, 'current', 'campaign')
        journey.gestures = [{'key': 'End'}]
        for caret in ([0, 2], [1, 1], None, [True, 2]):
            with self.subTest(caret=caret), self.assertRaises(window.Refused):
                journey.send('BackSpace', {'focus': 'language', 'focused': 4, 'language': 'it', 'caret': caret})
        ui.key.assert_not_called()

    def test_reverse_chord_needs_real_physical_release_and_exact_owner(self):
        row = gesture('shift+Tab', ['check', 1], ['language', 2])
        for number, name, replacement in ((0, 'trusted', False), (1, 'keyCode', 0),
                (2, 'identity', 3), (3, 'code', 'ShiftRight'), (3, 'focused', False), (3, 'altGraph', True)):
            wrong = deepcopy(row)
            wrong['events'][number][name] = replacement
            self.assertFalse(edges_for(wrong))
        self.assertTrue(edges_for(row))
        row['native'] = False
        self.assertFalse(edges_for(row))

    def test_primary_edges_refuse_wrong_center_target_or_late_activation(self):
        row = gesture('primary', ['check', 1], ['check', 1])
        self.assertTrue(edges_for(row))
        for index, name, replacement in ((0, 'clientX', 1), (1, 'owner', 'other'), (2, 'focused', False),
                                          (0, 'controlFocus', False), (2, 'detail', 0)):
            wrong = deepcopy(row)
            wrong['events'][index][name] = replacement
            self.assertFalse(edges_for(wrong))
        duplicate = deepcopy(row)
        duplicate['events'].append(duplicate['events'][-1])
        self.assertFalse(edges_for(duplicate))

    def test_checks_cannot_precede_the_real_saved_fact_and_material_reads(self):
        surface = calls('current', 'campaign')
        surface.remove(visit.REVIEW)
        surface.insert(surface.index('list_profile_facts'),visit.REVIEW)
        self.assertFalse(visit.valid_calls(surface,'current','campaign',complete=False))

    def test_shifted_typing_renews_only_the_letter_check_under_the_same_language_field(self):
        for key, initial, final, status in (('shift+c', 'fr-', 'fr-C', 'language'), ('shift+h', 'fr-C', 'fr-CH', 'fact')):
            controls = dict.fromkeys(visit.CONTROLS)
            controls.update(language={'id': 42}, check={'id': 57, 'held': True, 'disabled': False})
            before = {'controls': controls, 'calls': [], 'main': 1, 'form': 2, 'selected': [False, False],
                      'language': initial, 'status': 'language', 'statusId': 4, 'checks': 0, 'pending': False}
            fresh = {**before, 'language': final, 'statusId': 5, 'status': status, 'description': True,
                     'controls': {**controls, 'check': {'id': 59, 'held': True, 'disabled': False}}}
            self.assertTrue(visit.shifted_state(before, before, key, 1))
            self.assertTrue(visit.shifted_state(before, fresh, key, 2))
            for change in ({'statusId': 4}, {'language': initial}, {'checks': 1}, {'controls': controls},
                           {'controls': {**fresh['controls'], 'language': {'id': 84}}}):
                self.assertFalse(visit.shifted_state(before, {**fresh, **change}, key, 2))
            row = gesture(key, ['language', 42], ['language', 42])
            self.assertTrue(edges_for(row))
            row['native'] = False
            self.assertFalse(edges_for(row))

    def test_no_packet_reload_or_extra_fact_read_before_check_and_return(self):
        original = calls('current', 'panta')
        for index in (original.index('list_profile_facts'), original.index('read_campaign_cv_draft'),
                      original.index(visit.REVIEW), len(original) - 2):
            changed = original.copy()
            changed.insert(index, changed.pop())
            self.assertFalse(visit.valid_calls(changed, 'current', 'panta', complete=True))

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


if __name__ == '__main__':
    unittest.main()
