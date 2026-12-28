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


def lookup(clip):
    return {**measurement([1800, 3000, 13000, 4300], clip, edge=False), 'lines': []}


def geometry(appearance='light', focus='heading'):
    width, height = window.SIZES[appearance]
    clip = [0, 0, width * 64, height * 64]
    value = {'viewport': [width * 64, height * 64, width * 64, height * 64, 64, 0, 0],
             'scroll': [width, width, height, height * 2, 0, 0],
             'font': '16px' if appearance == 'light' else '32px', 'dark': appearance != 'light', 'timeZone': True,
             **dict.fromkeys(window.MEASUREMENTS)}
    value[focus] = measurement([1800, 5000, 13000, 7000], clip)
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    return value


class PacketWindowTests(unittest.TestCase):
    def test_only_rounded_paint_can_differ_at_a_corner(self):
        for field in ('status', 'read', 'letter', 'heading'):
            data = geometry(focus=field)
            for index in range(9):
                hits = data[field]['rectangleHits']
                hits[index] = False
                expected = field in ('status', 'read') and index in (0, 2, 6, 8)
                self.assertEqual(window.valid_geometry(data, 'light'), expected)
                hits[index] = True
        self.assertFalse(window.valid_geometry(geometry(focus='status'), 'light', frame='packet'))

    def test_first_geometry_failure_names_the_actual_guard(self):
        data = geometry(focus='compare')
        clip = data['compare']['clip']
        for field in window.required_context('compare'):
            if data[field] is None:
                data[field] = measurement([1800, 1000, 13000, 2500], clip, edge=False)

        def reason():
            return window.geometry_failure('compare', data, window.layout(data, 'compare'), 'changed')
        self.assertIsNone(reason())
        data['status']['box'] = data['compare']['box']
        self.assertEqual(reason(), 'geometry-separation')
        data['compare']['focusVisible'] = False
        self.assertEqual(reason(), 'geometry-outline')
        data['compare']['paintedHits'][8] = False
        data['compare']['unobscured'] = False
        self.assertEqual(reason(), 'geometry-visibility')
        data['scroll'][1] += 1
        self.assertEqual(reason(), 'geometry-overflow')
        data['status'] = None
        self.assertEqual(reason(), 'geometry-measurement')

    def test_campaign_and_packet_refuse_capture_drift_before_paint(self):
        for frame, focus in (('campaign', 'campaign'), ('packet', 'heading')):
            ui = Mock(require=window.require, appearance='light')
            ui.frame.side_effect = lambda name, role, observe: observe()
            visit = window.journey.Journey(ui, 'changed')
            state = {'focus': focus, 'focused': 4,
                     'controls': {focus: {'id': 4, 'visible': True, 'disabled': False}}}
            visit.state = Mock(return_value={**state, 'focused': 5})
            with self.assertRaisesRegex(window.Refused, '^content-capture$'):
                visit.capture(frame, state)
            ui.paint_geometry.assert_not_called()
            self.assertIn(frame, window.REASON_PHASES['content-capture'])
        self.assertEqual(window.REASON_PHASES['content-files'], ('packet',))
        self.assertTrue(set(window.journey.CONTENT_PHASES).issubset(window.REASONS))

    def test_only_the_empty_history_input_has_no_text_rectangles(self):
        for appearance in window.SIZES:
            data = geometry(appearance, 'refresh')
            field = lookup(data['refresh']['clip'])
            data['lookup'] = field
            self.assertTrue(window.valid_geometry(data, appearance, frame='refresh'))
            self.assertFalse(window.valid_measure(field))
            self.assertFalse(window.valid_geometry(data, appearance, frame='history-back'))
            for name in ('heading', 'refresh'):
                other = {**data, name: {**data[name], 'lines': []}}
                self.assertFalse(window.valid_geometry(other, appearance, frame='refresh'))
            for change in ({'lines': [field['box']]}, {'lines': None}, {'box': [0, 1, 0, 2]},
                           {'clip': []}, {'outline': [0]}, {'focusVisible': 0}, {'scroll': [[0]]},
                           {'paintedHits': [False] * 9}, {'rectangleHits': [False] * 9}):
                other = {**data, 'lookup': {**field, **change}}
                self.assertFalse(window.valid_geometry(other, appearance, frame='refresh'))

    def test_lossless_geometry_uses_the_same_closed_measurement_fields(self):
        viewer = object.__new__(window.Window)
        viewer.appearance = 'doubled-dark'
        data = geometry(viewer.appearance, 'read')
        data['letter'] = measurement([1800, 1000, 13000, 2500], data['read']['clip'])
        packed = {**data, **{k: [data[k][field] for field in window.MEASURE_FIELDS]
                            for k in window.MEASUREMENTS if data[k] is not None}}
        viewer.read = Mock(return_value=[12, packed.copy()])
        self.assertEqual(viewer.paint_geometry(), [12, data])
        for bad in (None, {**packed, 'other': None}, {**packed, 'read': packed['read'][:-1]},
                    {**packed, 'read': packed['read'] + [False]},
                    {**packed, 'read': [False, *packed['read'][1:]]}):
            viewer.read = Mock(return_value=[12, bad])
            with self.assertRaises(window.Refused):
                viewer.paint_geometry()

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'changed', 'packet-back'
        viewer.deadline = time.monotonic() + 42; viewer.keys = 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        checkpoint, edge = Mock(), Mock()
        viewer.key('shift+Tab', checkpoint, edge)
        self.assertEqual(viewer.xdo.call_args_list, [call('keydown', 'Shift_L', reason='input'),
            call('keydown', 'Tab', reason='input'), call('keyup', 'Tab', reason='input'),
            call('keyup', 'Shift_L', reason='input')])
        self.assertEqual(edge.call_args_list, [call(1), call(2), call(3), call(4)])
        checkpoint.assert_called_once_with(); self.assertEqual(viewer.keys, 1)

    def test_original_refuses_review_reverse_and_failed_edge_never_sends_later_key(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'original', 'packet-back'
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
                    self.assertFalse(window.valid_geometry(value, 'doubled-dark' if appearance == 'light' else 'light'))
                    value[focus] = None
                    self.assertTrue(window.valid_geometry(value, appearance))

    def test_only_reading_frames_allow_a_physical_scroll(self):
        for scope, name in (('original', 'history'), ('changed', 'chosen'), ('changed', 'letter-version')):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.step, viewer.keys = scope, name, 0
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            if name in window.journey.READING:
                viewer.key('Down', Mock(), Mock())
                viewer.pump_after_input.assert_called_once_with(.35)
                self.assertEqual(viewer.keys, 1)
            else:
                with self.assertRaises(window.Refused):
                    viewer.key('Up', Mock(), Mock())
                viewer.xdo.assert_not_called()

    def test_focused_controls_are_held_to_their_actual_paint_and_viewport(self):
        data = geometry(focus='historyEntry')
        action = data['historyEntry']
        data['agent'] = measurement([1800, 1000, 13000, 2500], action['clip'], edge=False)
        def accepted():
            return window.evidence('goal', data, window.layout(data, 'historyEntry'), 'original')
        self.assertTrue(accepted())
        action['focusVisible'] = False
        self.assertFalse(accepted())
        action['focusVisible'] = True
        action['clip'] = [0, 0, 12000, 10000]
        self.assertFalse(accepted())
        action['clip'] = [0, 0, 30000, 30000]
        action['paintedHits'][1] = False
        action['unobscured'] = False
        with self.assertRaises(window.Refused):
            accepted()
        # A consistent pair can still prove that another surface covers the edge.
        action['rectangleHits'][1] = False
        self.assertFalse(accepted())

    def test_long_content_needs_real_visible_lines_without_overflow(self):
        data = geometry(focus='listBack')
        clip = data['listBack']['clip']
        for field in ('origin', 'read', 'cv', 'letter'):
            data[field] = measurement([1800, 8500, 13000, 9800], clip, edge=False)
        def accepted():
            return window.evidence('letter-version', data, window.layout(data, 'listBack'), 'changed')
        self.assertTrue(accepted())
        data['scroll'][1] += 1
        self.assertFalse(accepted())
        data['scroll'][1] -= 1
        for line in ([1800, 40000, 12000, 43000], [1800, 8500, 42000, 9800]):
            data['letter']['lines'] = [line]
            self.assertFalse(accepted())
        data['letter'] = None
        self.assertFalse(accepted())


if __name__ == '__main__':
    unittest.main()
