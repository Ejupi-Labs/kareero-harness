"""Inert checks for asset binding and adverse layout evidence."""
from hashlib import sha256
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, call

import window


def measurement(box, *, edge=True):
    return {'box': box, 'lines': [box], 'clip': [0, 0, 38400, 30720], 'scroll': [],
            'outline': [192, 192] if edge else [0, 0], 'focusVisible': edge, 'unobscured': True,
            'rectangleHits': [True] * 9, 'paintedHits': [True] * 9}


def geometry(appearance='light'):
    return {'viewport': [38400, 30720, 38400, 30720, 64, 0, 0],
            'scroll': [600, 600, 480, 960, 0, 0],
            'font': '16px' if appearance == 'light' else '32px', 'dark': appearance != 'light', 'timeZone': True,
            'title': measurement([1000, 4500, 16000, 7500], edge=False),
            'caption': measurement([1000, 8000, 16000, 9500], edge=False),
            'group': measurement([1000, 1000, 16000, 4000]),
            'assess': measurement([1000, 11000, 16000, 13500]),
            'prepare': measurement([1000, 15000, 16000, 17500])}


class ListingWindowTests(unittest.TestCase):
    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope = 'complete'
        viewer.deadline = time.monotonic() + 42
        viewer.keys = 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        checkpoint, edge_owner = Mock(), Mock()
        viewer.key('shift+Tab', checkpoint, edge_owner)
        self.assertEqual(viewer.xdo.call_args_list, [
            call('keydown', 'Shift_L', reason='input'), call('keydown', 'Tab', reason='input'),
            call('keyup', 'Tab', reason='input'), call('keyup', 'Shift_L', reason='input')])
        self.assertEqual(edge_owner.call_args_list, [call('prepare', 1), call('assess', 2),
                                                     call('assess', 3), call('assess', 4)])
        checkpoint.assert_called_once_with()
        self.assertEqual(viewer.keys, 1)

    def test_reverse_stops_before_tab_if_shift_moves_focus(self):
        viewer = object.__new__(window.Window)
        viewer.scope = 'complete'
        viewer.deadline = time.monotonic() + 42
        viewer.keys = 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        interrupted = Mock(side_effect=window.Refused('target'))
        with self.assertRaises(window.Refused):
            viewer.key('shift+Tab', Mock(), interrupted)
        viewer.xdo.assert_called_once_with('keydown', 'Shift_L', reason='input')
        interrupted.assert_called_once_with('prepare', 1)

    def test_forward_viewer_refuses_to_dispatch_reverse_input(self):
        viewer = object.__new__(window.Window)
        viewer.scope = 'forward'
        viewer.keys = 0
        viewer.owner, viewer.xdo = Mock(), Mock()
        with self.assertRaisesRegex(window.Refused, '^input$'):
            viewer.key('shift+Tab', Mock(), Mock())
        viewer.owner.assert_not_called()
        viewer.xdo.assert_not_called()

    def test_asset_inventory_rejects_wrong_bytes_extra_members_and_links(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'assets').mkdir()
            paths = ['index.html', *['assets/' + name for name in ('app.js', 'app.css', 'a.png', 'b.png', 'c.png')]]
            for path in paths:
                (root / path).write_bytes(path.encode('ascii'))
            expected = {path: sha256(path.encode('ascii')).hexdigest() for path in paths}
            fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
            try:
                self.assertEqual(window.verify_inventory(fd, expected), expected)
                leaf = root / 'assets/app.js'
                leaf.write_bytes(b'changed')
                with self.assertRaises(window.Refused):
                    window.verify_inventory(fd, expected)
                leaf.unlink()
                with self.assertRaises(window.Refused):
                    window.verify_inventory(fd, expected)
                leaf.symlink_to(root / 'index.html')
                with self.assertRaises(OSError):
                    window.verify_inventory(fd, expected)
                leaf.unlink()
                leaf.write_bytes(b'assets/app.js')
                (root / 'assets/surprise.js').write_bytes(b'extra')
                with self.assertRaises(window.Refused):
                    window.verify_inventory(fd, expected)
            finally:
                os.close(fd)

    def test_rounded_corners_and_occlusions_have_independent_results(self):
        for appearance in ('light', 'doubled-dark'):
            for focus in ('assess', 'prepare'):
                with self.subTest(appearance=appearance, focus=focus):
                    value = geometry(appearance)
                    action = value[focus]
                    action['rectangleHits'][0] = False
                    self.assertTrue(window.valid_geometry(value, appearance))
                    self.assertTrue(window.layout(value, focus)['actionWhole'])
                    action['paintedHits'][4] = False
                    self.assertFalse(window.valid_geometry(value, appearance))
                    action['unobscured'] = False
                    self.assertTrue(window.valid_geometry(value, appearance))
                    result = window.layout(value, focus)
                    self.assertTrue(result['actionBoxInside'] and result['actionLinesInside'])
                    self.assertFalse(result['actionHitsInside'])
                    self.assertFalse(result['actionWhole'])

    def test_action_clip_is_checked_for_text_and_border_independently(self):
        for part in ('box', 'lines'):
            value = geometry()
            target = value['prepare']
            box = list(target['box'])
            box[2] = target['clip'][2] + 1
            target[part] = box if part == 'box' else [box]
            self.assertTrue(window.valid_geometry(value, 'light'))
            result = window.layout(value, 'prepare')
            self.assertIs(result['actionLinesInside'], part == 'box')
            self.assertIs(result['actionBoxInside'], part == 'lines')
            self.assertFalse(result['actionWhole'])

    def test_refuse_non_boolean_truncated_or_reassigned_measurements(self):
        for key in ('rectangleHits', 'paintedHits'):
            for invalid in ([True] * 8, [True] * 10, [True] * 8 + [1], None, 'visible'):
                value = geometry()
                value['assess'][key] = invalid
                self.assertFalse(window.valid_geometry(value, 'light'))
        value = geometry()
        value['caption']['rectangleHits'][0] = False
        self.assertFalse(window.valid_geometry(value, 'light'))

    def test_adverse_layout_remains_a_valid_measurement(self):
        value = geometry('doubled-dark')
        self.assertTrue(window.valid_geometry(value, 'doubled-dark'))
        self.assertTrue(all(window.layout(value, 'prepare').values()))
        value['title']['lines'][0] = [1000, -1500, 16000, 1500]
        value['prepare']['outline'] = [0, 0]
        value['assess']['scroll'] = [[100, 120, 100, 100, 0, 0]]
        self.assertTrue(window.valid_geometry(value, 'doubled-dark'))
        layout = window.layout(value, 'prepare')
        self.assertFalse(layout['titleWhole'])
        self.assertFalse(layout['focusOutline'])
        self.assertFalse(layout['noHorizontalOverflow'])
        self.assertFalse(window.valid_geometry(value, 'light'))
