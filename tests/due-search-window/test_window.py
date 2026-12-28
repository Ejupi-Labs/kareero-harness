"""Inert checks for asset binding, physical keys and adverse layout evidence."""
from hashlib import sha256
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, call

import window


def measurement(box, clip, *, edge=True):
    return {'box': box, 'lines': [box.copy()], 'clip': clip, 'scroll': [],
            'outline': [192, 192] if edge else [0, 0], 'focusVisible': edge, 'unobscured': True,
            'rectangleHits': [True] * 9, 'paintedHits': [True] * 9}


def geometry(appearance='light', focus='heading'):
    width, height = window.SIZES[appearance]
    clip = [0, 0, width * 64, height * 64]
    value = {'viewport': [width * 64, height * 64, width * 64, height * 64, 64, 0, 0],
             'scroll': [width, width, height, height * 2, 0, 0],
             'font': '16px' if appearance == 'light' else '32px', 'dark': appearance != 'light', 'timeZone': True,
             **dict.fromkeys(window.MEASUREMENTS)}
    value[focus] = measurement([1800, 5000, 13000, 7000], clip)
    if focus in ('check', 'listing'):
        context = 'localNote' if focus == 'check' else 'savedListing'
        value[context] = measurement([1800, 8000, 13000, 9500], clip, edge=False)
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    return value


class DueWindowTests(unittest.TestCase):
    def test_lossless_geometry_uses_the_same_closed_measurement_fields(self):
        viewer = object.__new__(window.Window)
        viewer.appearance = 'doubled-dark'
        data = geometry(viewer.appearance, 'prepare')
        data['candidateMatching'] = measurement([1800, 1000, 13000, 2500], data['prepare']['clip'])
        packed = {**data, **{k: [data[k][field] for field in window.MEASURE_FIELDS]
                            for k in window.MEASUREMENTS if data[k] is not None}}
        viewer.read = Mock(return_value=[12, packed.copy()])
        self.assertEqual(viewer.paint_geometry(), [12, data])
        for bad in (None, {**packed, 'other': None}, {**packed, 'prepare': packed['prepare'][:-1]},
                    {**packed, 'prepare': packed['prepare'] + [False]},
                    {**packed, 'prepare': [False, *packed['prepare'][1:]]}):
            viewer.read = Mock(return_value=[12, bad])
            with self.assertRaises(window.Refused):
                viewer.paint_geometry()

    def test_only_the_changed_subject_can_return_through_candidate_controls(self):
        for step in ('candidate-reverse', 'listing-reverse'):
            viewer = object.__new__(window.Window)
            viewer.step, viewer.scope, viewer.keys = step, 'original', 0
            viewer.deadline = time.monotonic() + 42
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            with self.assertRaises(window.Refused):
                viewer.key('shift+Tab', Mock(), Mock())
            viewer.xdo.assert_not_called()
            viewer.scope = 'changed'
            check = Mock()
            viewer.key('shift+Tab', Mock(), check)
            self.assertEqual(check.call_args_list, [call(1), call(2), call(3), call(4)])

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'changed', 'return-controls'
        viewer.deadline = time.monotonic() + 42; viewer.keys = 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        checkpoint, edge = Mock(), Mock()
        viewer.key('shift+Tab', checkpoint, edge)
        self.assertEqual(viewer.xdo.call_args_list, [call('keydown', 'Shift_L', reason='input'),
            call('keydown', 'Tab', reason='input'), call('keyup', 'Tab', reason='input'),
            call('keyup', 'Shift_L', reason='input')])
        self.assertEqual(edge.call_args_list, [call(1), call(2), call(3), call(4)])
        checkpoint.assert_called_once_with(); self.assertEqual(viewer.keys, 1)

    def test_history_returns_in_both_versions_with_all_four_physical_edges(self):
        for scope in ('original', 'changed'):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.step = scope, 'return-history'
            viewer.keys = 0
            viewer.deadline = time.monotonic() + 42
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            edge = Mock()
            viewer.key('shift+Tab', Mock(), edge)
            self.assertEqual(edge.call_args_list, [call(1), call(2), call(3), call(4)])
            self.assertEqual(viewer.xdo.call_args_list[-1], call('keyup', 'Shift_L', reason='input'))
            for step in ('terms', 'history-run', 'records', 'return-activity'):
                viewer.step = step
                with self.assertRaises(window.Refused):
                    viewer.key('shift+Tab', Mock(), edge)
            self.assertEqual(viewer.xdo.call_count, 4)
            self.assertEqual(viewer.keys, 1)

    def test_original_refuses_review_reverse_and_failed_edge_never_sends_later_key(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'original', 'return-controls'
        viewer.keys = 0; viewer.owner, viewer.xdo = Mock(), Mock()
        with self.assertRaises(window.Refused):
            viewer.key('shift+Tab', Mock(), Mock())
        viewer.owner.assert_not_called(); viewer.xdo.assert_not_called()
        viewer.scope = 'changed'; viewer.deadline = time.monotonic() + 42; viewer.pump_after_input = Mock()
        edge = Mock(side_effect=window.Refused('target'))
        with self.assertRaises(window.Refused):
            viewer.key('shift+Tab', Mock(), edge)
        viewer.xdo.assert_called_once_with('keydown', 'Shift_L', reason='input')
        edge.assert_called_once_with(1)

    def test_primary_check_uses_one_owned_visible_center_and_one_preflight(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.appearance = 'changed', 'doubled-dark'
        viewer.width, viewer.height = window.SIZES[viewer.appearance]
        viewer.keys, viewer.primary_used, viewer.xid = 12, False, 77
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        sample = geometry('doubled-dark', 'check')
        viewer.read = Mock(side_effect=[sample, sample])
        preflight = Mock(return_value=True)
        viewer.primary_check(preflight)
        self.assertEqual(viewer.xdo.call_args_list, [call('mousemove', '--window', '77', '115', '93', reason='input'),
                                                     call('click', '1', reason='input')])
        preflight.assert_called_once_with()
        self.assertEqual(viewer.keys, 12)
        with self.assertRaises(window.Refused): viewer.primary_check(preflight)
        self.assertEqual(viewer.xdo.call_count, 2)

    def test_primary_check_refuses_wrong_scope_occlusion_movement_and_failed_preflight(self):
        for fault in ('scope', 'appearance', 'occluded', 'clipped', 'moved', 'preflight'):
            with self.subTest(fault=fault):
                viewer = object.__new__(window.Window)
                viewer.scope, viewer.appearance = ('original' if fault == 'scope' else 'changed'), ('light' if fault == 'appearance' else 'doubled-dark')
                viewer.width, viewer.height = window.SIZES[viewer.appearance]
                viewer.keys, viewer.primary_used, viewer.xid = 0, False, 77
                viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
                first = geometry(viewer.appearance, 'check')
                if fault == 'occluded':
                    first['check']['paintedHits'][4] = False; first['check']['unobscured'] = False
                if fault == 'clipped': first['localNote']['clip'][3] = 100
                second = geometry(viewer.appearance, 'check')
                if fault == 'moved': second['check']['box'][0] += 1
                viewer.read = Mock(side_effect=[first, second])
                with self.assertRaises(window.Refused): viewer.primary_check(Mock(return_value=fault != 'preflight'))
                self.assertFalse(any(c.args[:2] == ('click', '1') for c in viewer.xdo.call_args_list))
                self.assertEqual(viewer.keys, 0)

    def test_check_and_listing_require_owned_context(self):
        for target, label in (('check', 'localNote'), ('listing', 'savedListing')):
            value = geometry('doubled-dark', target)
            self.assertTrue(window.layout(value, target)[label + 'Whole'])
            value[label] = None
            with self.assertRaises(window.Refused): window.layout(value, target)

    def test_asset_inventory_rejects_wrong_bytes_extra_members_and_links(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder); (root / 'assets').mkdir()
            paths = ['index.html', *['assets/' + name for name in ('app.js', 'app.css', 'a.png', 'b.png', 'c.png')]]
            for path in paths: (root / path).write_bytes(path.encode('ascii'))
            expected = {path: sha256(path.encode('ascii')).hexdigest() for path in paths}
            fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
            try:
                self.assertEqual(window.verify_inventory(fd, expected), expected)
                leaf = root / 'assets/app.js'; leaf.write_bytes(b'changed')
                with self.assertRaises(window.Refused): window.verify_inventory(fd, expected)
                leaf.unlink()
                with self.assertRaises(window.Refused): window.verify_inventory(fd, expected)
                leaf.symlink_to(root / 'index.html')
                with self.assertRaises(OSError): window.verify_inventory(fd, expected)
                leaf.unlink(); leaf.write_bytes(b'assets/app.js'); (root / 'assets/surprise.js').write_bytes(b'extra')
                with self.assertRaises(window.Refused): window.verify_inventory(fd, expected)
            finally:
                os.close(fd)

    def test_geometry_each_focus_and_dynamic_viewport(self):
        for appearance in window.SIZES:
            for focus in window.FOCUS:
                with self.subTest(appearance=appearance, focus=focus):
                    value = geometry(appearance, focus)
                    self.assertTrue(window.valid_geometry(value, appearance))
                    result = window.layout(value, focus)
                    self.assertTrue(result['actionWhole'] and result['focusOutline'] and result['noHorizontalOverflow'])
                    self.assertNotIn('limitsWhole', result)
                    self.assertFalse(window.valid_geometry(value, 'doubled-dark' if appearance == 'light' else 'light'))
                    value[focus] = None
                    self.assertTrue(window.valid_geometry(value, appearance))
                    with self.assertRaises(window.Refused): window.layout(value, focus)

    def test_decision_and_history_context_can_be_clipped_while_focus_stays_whole(self):
        for target, label in [('run', 'disclosure'), ('historyRun', 'runOutcome'),
                              ('requestLimits', 'destination'), ('destination', 'authorization'),
                              ('check', 'localNote'), ('listing', 'savedListing')]:
            data = geometry('doubled-dark', focus=target)
            data[label] = measurement([2000, -2000, 10000, 300], data[target]['clip'], edge=False)
            self.assertTrue(window.valid_geometry(data, 'doubled-dark'))
            flags = window.layout(data, target)
            self.assertTrue(flags['actionWhole'])
            self.assertFalse(flags[label + 'Whole'])
            self.assertTrue(flags['clearSeparation'])
            data[label] = measurement([1800, 5000, 9000, 7000], data[target]['clip'], edge=False)
            self.assertFalse(window.layout(data, target)['clearSeparation'])

    def test_painted_and_rectangle_hits_and_clipping_remain_independent(self):
        value = geometry(focus='run'); action = value['run']
        action['rectangleHits'][0] = False
        self.assertTrue(window.valid_geometry(value, 'light'))
        self.assertTrue(window.layout(value, 'run')['actionWhole'])
        action['paintedHits'][4] = False; action['unobscured'] = False
        self.assertTrue(window.valid_geometry(value, 'light'))
        self.assertFalse(window.layout(value, 'run')['actionWhole'])
        action['unobscured'] = True
        self.assertFalse(window.valid_geometry(value, 'light'))
        value = geometry(focus='run'); action = value['run']
        action['lines'][0][2] = action['clip'][2] + 1
        self.assertFalse(window.layout(value, 'run')['actionLinesInside'])
        self.assertTrue(window.layout(value, 'run')['actionBoxInside'])

    def test_context_and_tall_limits_are_bounded_and_honest(self):
        value = geometry('doubled-dark', 'run')
        clip = [0, 0, 600 * 64, 480 * 64]
        value['limits'] = measurement([1000, 1000, 12000, 60000], clip, edge=False)
        value['limits']['lines'] = [[1000, 1000 + n * 100, 12000, 1080 + n * 100] for n in range(30)]
        self.assertTrue(window.valid_geometry(value, 'doubled-dark'))
        self.assertFalse(window.layout(value, 'run')['limitsWhole'])
        value['limits']['lines'] *= 5
        self.assertFalse(window.valid_geometry(value, 'doubled-dark'))
        value = geometry(focus='run'); value['unexpected'] = None
        self.assertFalse(window.valid_geometry(value, 'light'))
        with self.assertRaises(window.Refused): window.layout(value, 'not-a-role')

    def test_non_button_probes_must_not_be_reassigned(self):
        value = geometry(focus='heading')
        value['heading']['rectangleHits'][0] = False
        self.assertFalse(window.valid_geometry(value, 'light'))
        value = geometry(focus='run'); value['run']['paintedHits'] = [True] * 8
        self.assertFalse(window.valid_geometry(value, 'light'))


if __name__ == '__main__':
    unittest.main()
