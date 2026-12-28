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
            'rectangleHits': [True] * 9, 'paintedHits': [True] * 9, 'packetControl': None}


def geometry(appearance='light', focus='heading'):
    width, height = window.SIZES[appearance]
    clip = [0, 0, width * 64, height * 64]
    value = {'viewport': [width * 64, height * 64, width * 64, height * 64, 64, 0, 0],
             'proof': [None, None, None, 0],
             'scroll': [width, width, height, height * 2, 0, 0],
             'font': '16px' if appearance == 'light' else '32px', 'dark': appearance != 'light', 'timeZone': True,
             **dict.fromkeys(window.MEASUREMENTS)}
    value[focus] = measurement([1800, 5000, 13000, 7000], clip)
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    if focus in window.FIELDS:
        value[focus]['lines'] = []
    return value


def case_geometry(name, scope='changed', appearance='light'):
    focus = window.journey.FOCUS[scope][name]
    value = geometry(appearance, focus)
    value['proof'] = window.expected_proof(window.journey.STATE[name])
    for key in window.required_context(name, scope):
        if value[key] is None:
            value[key] = measurement([1800, 1000, 13000, 2500], value[focus]['clip'], edge=False)
            if key in window.FIELDS:
                value[key]['lines'] = []
        if key in window.PACKET_FIELDS:
            value[key]['packetControl'] = key
    return value


class PacketWindowTests(unittest.TestCase):
    def test_only_rounded_paint_can_differ_at_a_corner(self):
        for field in ('locate', 'open', 'version', 'heading', 'browser'):
            data = geometry(focus=field)
            for index in range(9):
                hits = data[field]['rectangleHits']
                hits[index] = False
                expected = field in ('locate', 'open') and index in (0, 2, 6, 8)
                self.assertEqual(window.valid_geometry(data, 'light'), expected)
                hits[index] = True
        self.assertFalse(window.valid_geometry(geometry(focus='locate'), 'light', frame='packet'))

    def test_packet_paint_requires_a_matching_control_and_a_packet(self):
        for frame in ('packet', 'assigned', 'returned'):
            data = case_geometry(frame)
            for key in window.PACKET_FIELDS:
                item = data[key]
                if not item:
                    continue
                item['rectangleHits'][0] = False
                self.assertTrue(window.valid_geometry(data, 'light', frame=frame))
                for wrong in (None, '', 'kind', 'copy' if key != 'copy' else 'cv', [key]):
                    item['packetControl'] = wrong
                    self.assertFalse(window.valid_geometry(data, 'light', frame=frame))
                item['packetControl'] = key
            data['proof'] = [None, None, None, 2]
            self.assertFalse(window.valid_geometry(data, 'light'))

    def test_clipped_and_obstructed_fields_fail_for_separate_reasons(self):
        for index in range(9):
            data = case_geometry('packet')
            item = data['copy']
            item['paintedHits'][index] = item['rectangleHits'][index] = False
            item['unobscured'] = False
            flags = window.layout(data, 'copy')
            reason = 'geometry-corner-hit' if index in (0, 2, 6, 8) else 'geometry-straight-hit'
            self.assertEqual(window.geometry_failure('packet', data, flags, 'changed'), reason)
            item['clip'][0] = item['box'][0] + 1
            flags = window.layout(data, 'copy')
            self.assertEqual(window.geometry_failure('packet', data, flags, 'changed'), 'geometry-clip')

    def test_first_geometry_failure_names_the_actual_guard(self):
        data = case_geometry('locate')

        def reason():
            return window.geometry_failure('locate', data, window.layout(data, 'locate'), 'changed')
        self.assertIsNone(reason())
        data['hint']['box'] = data['locate']['box']
        self.assertEqual(reason(), 'geometry-separation')
        data['locate']['focusVisible'] = False
        self.assertEqual(reason(), 'geometry-outline')
        data['locate']['paintedHits'][8] = False
        data['locate']['unobscured'] = False
        self.assertEqual(reason(), 'geometry-corner-hit')
        data['scroll'][1] += 1
        self.assertEqual(reason(), 'geometry-overflow')
        data['hint'] = None
        self.assertEqual(reason(), 'geometry-measurement')

    def test_campaign_and_packet_refuse_capture_drift_before_paint(self):
        for frame, focus in (('picker', 'adopt'), ('packet', 'copy')):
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
        self.assertIn('packet', window.REASON_PHASES['content-files'])
        self.assertTrue(set(window.journey.CONTENT_PHASES).issubset(window.REASONS))

    def test_native_fields_do_not_supply_text_rectangles(self):
        for appearance in window.SIZES:
            data = case_geometry('returned', appearance=appearance)
            field = data['original']
            self.assertTrue(window.valid_geometry(data, appearance, frame='returned'))
            self.assertFalse(window.valid_measure(field))
            self.assertFalse(window.valid_geometry(data, appearance, frame='assigned'))
            for name in ('heading', 'originalLabel', 'go'):
                other = {**data, name: {**data[name], 'lines': []}}
                self.assertFalse(window.valid_geometry(other, appearance, frame='returned'))
            for change in ({'lines': [field['box']]}, {'lines': None}, {'box': [0, 1, 0, 2]},
                           {'clip': []}, {'outline': [0]}, {'focusVisible': 0}, {'scroll': [[0]]},
                           {'paintedHits': [False] * 9}, {'rectangleHits': [False] * 9}):
                other = {**data, 'original': {**field, **change}}
                self.assertFalse(window.valid_geometry(other, appearance, frame='returned'))

    def test_lossless_geometry_uses_the_same_closed_measurement_fields(self):
        viewer = object.__new__(window.Window)
        viewer.appearance = 'doubled-dark'
        data = geometry(viewer.appearance, 'locate')
        data['version'] = measurement([1800, 1000, 13000, 2500], data['locate']['clip'])
        packed = {**data, **{k: [data[k][field] for field in window.MEASURE_FIELDS]
                            for k in window.MEASUREMENTS if data[k] is not None}}
        viewer.read = Mock(return_value=[12, packed.copy()])
        self.assertEqual(viewer.paint_geometry(), [12, data])
        for bad in (None, {**packed, 'extra': None}, {**packed, 'locate': packed['locate'][:-1]},
                    {**packed, 'locate': packed['locate'] + [False]},
                    {**packed, 'locate': [False, *packed['locate'][1:]]}):
            viewer.read = Mock(return_value=[12, bad])
            with self.assertRaises(window.Refused):
                viewer.paint_geometry()

    def test_selection_keys_do_not_escape_their_frames(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.keys = 'changed', 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        for key, phase in (('space', 'packet'), ('space', 'assigned'), ('Down', 'chosen'), ('Up', 'assigned')):
            viewer.step = phase
            with self.assertRaises(window.Refused):
                viewer.key(key, Mock(), None)
        viewer.owner.assert_not_called()
        for key, phase in (('space', 'chosen'), ('Down', 'letter-role'), ('Down', 'assigned')):
            viewer.step = phase
            viewer.key(key, Mock(), None)
        self.assertEqual(viewer.keys, 3)

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'changed', 'guidance'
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
        viewer.scope, viewer.step = 'original', 'guidance'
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
                    if focus in window.PACKET_FIELDS:
                        self.assertFalse(window.valid_geometry(value, appearance))
                        value['proof'] = window.expected_proof('assigned')
                        value[focus]['packetControl'] = focus
                    self.assertTrue(window.valid_geometry(value, appearance))
                    result = window.layout(value, focus)
                    self.assertTrue(result['actionWhole'] and result['focusOutline'] and result['noHorizontalOverflow'])
                    self.assertFalse(window.valid_geometry(value, 'doubled-dark' if appearance == 'light' else 'light'))
                    value[focus] = None
                    self.assertTrue(window.valid_geometry(value, appearance))

    def test_only_reading_frames_allow_a_physical_scroll(self):
        for scope, name in (('original', 'earlier'), ('changed', 'chosen'), ('changed', 'version')):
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
        data = case_geometry('goal', 'original')
        action = data['prepare']
        def accepted():
            return window.evidence('goal', data, window.layout(data, 'prepare'), 'original')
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
        data = case_geometry('hint')
        def accepted():
            return window.evidence('hint', data, window.layout(data, 'edit'), 'changed')
        self.assertTrue(accepted())
        data['scroll'][1] += 1
        self.assertFalse(accepted())
        data['scroll'][1] -= 1
        for line in ([1800, 50000, 12000, 53000], [1800, 8500, 70000, 9800]):
            data['hint']['lines'] = [line]
            self.assertFalse(accepted())
        data['hint'] = None
        self.assertFalse(accepted())


if __name__ == '__main__':
    unittest.main()
