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
             'font': '16px' if appearance == 'light' else '32px', 'dark': appearance != 'light', 'timeZone': True, 'delivery': None,
             **dict.fromkeys(window.MEASUREMENTS)}
    value[focus] = measurement([1800, 5000, 13000, 7000], clip)
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    return value


def sample(scope, name, appearance='light'):
    focus = window.journey.FOCUS[scope][name]
    value = geometry(appearance, focus)
    value['delivery'] = window.delivery_evidence(scope, window.journey.PHASE[scope][name])
    for label in window.required_context(scope, name):
        if value[label] is None:
            value[label] = measurement([1800, 1000, 13000, 2500], value[focus]['clip'], edge=False)
    return value


class ApplicationWindowTests(unittest.TestCase):
    def test_require_complete_text_and_painted_hits(self):
        for label in window.MEASUREMENTS:
            with self.subTest(field=label):
                rect = measurement([30, 30, 60, 60], [0, 0, 100, 100])
                self.assertTrue(window.valid_item(label, rect))
                for bad in ({'box': []}, {'outline': [0]}, {'focusVisible': 0}, {'scroll': [[0]]},
                            {'paintedHits': [False] * 9}, {'lines': None}, {'lines': []}):
                    self.assertFalse(window.valid_item(label, {**rect, **bad}))

    def test_lossless_geometry_uses_the_same_closed_measurement_fields(self):
        viewer = object.__new__(window.Window)
        viewer.appearance = 'doubled-dark'
        data = geometry(viewer.appearance, 'back')
        data['check'] = measurement([1800, 1000, 13000, 2500], data['back']['clip'])
        packed = {**data, **{k: [data[k][field] for field in window.MEASURE_FIELDS]
                            for k in window.MEASUREMENTS if data[k] is not None}}
        viewer.read = Mock(return_value=[12, packed.copy()])
        self.assertEqual(viewer.paint_geometry(), [12, data])
        for bad in (None, {**packed, 'other': None}, {**packed, 'back': packed['back'][:-1]},
                    {**packed, 'back': packed['back'] + [False]},
                    {**packed, 'back': [False, *packed['back'][1:]]}):
            viewer.read = Mock(return_value=[12, bad])
            with self.assertRaisesRegex(window.Refused, '^geometry-measurement$'):
                viewer.paint_geometry()

    def test_missing_focus_is_distinct_from_malformed_measurements(self):
        viewer = object.__new__(window.Window)
        viewer.appearance, viewer.frames, viewer.frame_names = 'light', [], ['retry']
        viewer.owner, viewer.settings = Mock(), Mock()
        viewer.until = lambda stable, *_: stable()
        data = sample('changed', 'retry')
        for value, reason in ((None, 'geometry-focus-evidence'), ({}, 'geometry-measurement')):
            data['check'] = value
            with self.assertRaisesRegex(window.Refused, '^' + reason + '$'):
                viewer.frame('retry', 'check', lambda **_: [1, data])

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'changed', 'retry'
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
        viewer.scope, viewer.step = 'original', 'retry'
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

    def test_only_reading_frames_allow_a_physical_scroll(self):
        for scope, name in (('original', 'pending'), ('changed', 'retry'), ('changed', 'selected'),
                            ('original', 'original-selected')):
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

    def test_reconstruct_each_frame_and_each_context(self):
        for scope, frames in window.journey.SCOPES.items():
            for name in frames:
                for appearance in window.SIZES:
                    focus = window.journey.FOCUS[scope][name]
                    value = sample(scope, name, appearance)
                    self.assertTrue(window.valid_geometry(value, appearance, frame=name))
                    self.assertTrue(window.evidence(name, value, window.layout(value, focus), scope))
                    value['scroll'][1] += 1
                    self.assertFalse(window.evidence(name, value, window.layout(value, focus), scope))

    def test_first_refusal_distinguishes_feedback_control_and_reading_clips(self):
        for name, key, reason in (
                ('pending', 'status', 'feedback'), ('failed', 'check', 'control'),
                ('failure-message', 'status', 'reading'), ('selected', 'selected', 'reading'),
                ('receipt', 'receipt', 'reading')):
            focus = window.journey.FOCUS['changed'][name]
            for failure in ('hit', 'clip'):
                data = sample('changed', name)
                target = data[key]
                if failure == 'hit':
                    target['unobscured'] = target['rectangleHits'][4] = target['paintedHits'][4] = False
                else:
                    target['clip'] = [0, 0, 12999, 30000]
                flags = window.layout(data, focus)
                suffix = 'box' if reason == 'control' and failure == 'clip' else failure
                self.assertEqual(window.geometry_failure(name, data, flags, 'changed'), 'geometry-' + reason + '-' + suffix)

    def test_focus_outline_and_status_must_be_separate(self):
        for target, reason in (([0, 0], 'outline-missing'), ([6000, 0], 'outline-clip'), ([192, 192], 'separation')):
            data = sample('changed', 'failed')
            data['check']['outline'] = target
            data['status']['box'][3] = 4900
            flags = window.layout(data, 'check')
            self.assertEqual(window.geometry_failure('failed', data, flags, 'changed'), 'geometry-' + reason)


if __name__ == '__main__':
    unittest.main()
