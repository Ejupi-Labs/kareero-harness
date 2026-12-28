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
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    if focus in window.EMPTY or focus == 'kind':
        value[focus]['lines'] = []
    if focus == 'applications':
        value[focus]['outline'] = [0, 192]
        value['applicationHelp'] = measurement([1800, 7000, 13000, 8500], clip, edge=False)
        value['applicationRow'] = measurement([1800, 5000, 13000, 9564], clip, edge=False)
        value['applicationRow']['lines'] = value[focus]['lines'] + value['applicationHelp']['lines']
        value['applicationRing'] = measurement([1800, 5000, 13000, 9500], clip)
        value['applicationRing']['lines'] = []
    return value


def sample(scope, name, appearance='light'):
    focus = window.journey.FOCUS[scope][name]
    value = geometry(appearance, focus)
    for label in window.required_context(scope, name):
        if value[label] is None:
            value[label] = measurement([1800, 1000, 13000, 2500], value[focus]['clip'], edge=False)
        if label in window.EMPTY or label == 'kind':
            value[label]['lines'] = []
    return value


class ApplicationWindowTests(unittest.TestCase):
    def test_zero_text_rectangles_only_for_native_values_blank_paragraph_and_empty_ring(self):
        for label in window.MEASUREMENTS:
            with self.subTest(field=label):
                rect = measurement([30, 30, 60, 60], [0, 0, 100, 100])
                self.assertEqual(window.valid_item(label, rect), label not in window.EMPTY)
                rect['lines'] = []
                self.assertEqual(window.valid_item(label, rect), label in window.EMPTY or label == 'kind')
                for bad in ({'box': []}, {'outline': [0]}, {'focusVisible': 0}, {'scroll': [[0]]},
                            {'paintedHits': [False] * 9}, {'lines': None}):
                    self.assertFalse(window.valid_item(label, {**rect, **bad}))

    def test_lossless_geometry_uses_the_same_closed_measurement_fields(self):
        viewer = object.__new__(window.Window)
        viewer.appearance = 'doubled-dark'
        data = geometry(viewer.appearance, 'close')
        data['letter'] = measurement([1800, 1000, 13000, 2500], data['close']['clip'])
        packed = {**data, **{k: [data[k][field] for field in window.MEASURE_FIELDS]
                            for k in window.MEASUREMENTS if data[k] is not None}}
        viewer.read = Mock(return_value=[12, packed.copy()])
        self.assertEqual(viewer.paint_geometry(), [12, data])
        for bad in (None, {**packed, 'other': None}, {**packed, 'close': packed['close'][:-1]},
                    {**packed, 'close': packed['close'] + [False]},
                    {**packed, 'close': [False, *packed['close'][1:]]}):
            viewer.read = Mock(return_value=[12, bad])
            with self.assertRaisesRegex(window.Refused, '^geometry-measurement$'):
                viewer.paint_geometry()

    def test_missing_focus_is_distinct_from_malformed_measurements(self):
        viewer = object.__new__(window.Window)
        viewer.appearance, viewer.frames, viewer.frame_names = 'light', [], ['letter-summary']
        viewer.owner, viewer.settings = Mock(), Mock()
        viewer.until = lambda stable, *_: stable()
        data = sample('changed', 'letter-summary')
        for value, reason in ((None, 'geometry-focus-evidence'), ({}, 'geometry-measurement')):
            data['letter'] = value
            with self.assertRaisesRegex(window.Refused, '^' + reason + '$'):
                viewer.frame('letter-summary', 'letter', lambda **_: [1, data])

    def test_first_geometry_failure_uses_only_the_required_frame_predicates(self):
        def verify(name, data, reason, scope='changed'):
            focus = window.journey.FOCUS[scope][name]
            flags = window.layout(data, focus)
            self.assertTrue(window.valid_geometry(data, 'light', frame=name))
            self.assertEqual(window.geometry_failure(name, data, flags, scope), reason)
            self.assertEqual(window.evidence(name, data, flags, scope), reason is None)
            if reason:
                self.assertIn(name, window.GEOMETRY_PHASES[reason])

        def cover(item):
            item['rectangleHits'][4] = item['paintedHits'][4] = item['unobscured'] = False

        for scope in ('original', 'changed'):
            data = sample(scope, 'earlier-return')
            control = data['unconfirmed']
            control['clip'] = [0, 0, 13383, 24000]
            verify('earlier-return', data, 'geometry-outline-clip', scope)
            control['outline'] = [0, 192]
            verify('earlier-return', data, 'geometry-outline-missing', scope)
            control['focusVisible'] = False
            verify('earlier-return', data, 'geometry-focus-visible', scope)
            cover(control)
            verify('earlier-return', data, 'geometry-control-hit', scope)
            control['lines'][0][2] = 13400
            verify('earlier-return', data, 'geometry-control-text', scope)
            control['box'][2] = 13400
            verify('earlier-return', data, 'geometry-control-box', scope)
            data['scroll'][1] += 1
            verify('earlier-return', data, 'geometry-overflow', scope)
            data['sentStatus'] = None
            verify('earlier-return', data, 'geometry-context', scope)
        for frame, field, kind in (('pending', 'feedback', 'feedback'), ('passage', 'long', 'reading')):
            data = sample('changed', frame)
            cover(data[window.journey.FOCUS['changed'][frame]])
            verify(frame, data, None if kind == 'reading' else 'geometry-control-hit')
            cover(data[field])
            verify(frame, data, 'geometry-' + kind + '-hit')
            data[field]['clip'] = [0, 0, 100, 100]
            verify(frame, data, 'geometry-' + kind + '-clip')
        data = sample('changed', 'applications')
        data['applicationRing']['box'][3] += 64
        verify('applications', data, 'geometry-application-row')
        data = sample('changed', 'letter-open')
        data['letterStart']['box'] = data['letter']['box']
        verify('letter-open', data, 'geometry-separation')
        for name, field in (('draft', 'note'), ('letter-summary', 'letter')):
            data = sample('changed', name)
            cover(data[field])
            data[field]['clip'] = [0, 0, 100, 100]
            verify(name, data, 'geometry-control-box')

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'changed', 'opener'
        viewer.deadline = time.monotonic() + 42; viewer.appearance, viewer.keys = 'light', []
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        checkpoint, edge = Mock(), Mock()
        viewer.key('shift+Tab', checkpoint, edge)
        self.assertEqual(viewer.xdo.call_args_list, [call('keydown', 'Shift_L', reason='input'),
            call('keydown', 'Tab', reason='input'), call('keyup', 'Tab', reason='input'),
            call('keyup', 'Shift_L', reason='input')])
        self.assertEqual(edge.call_args_list, [call(1), call(2), call(3), call(4)])
        checkpoint.assert_called_once_with(); self.assertEqual(len(viewer.keys), 1)

    def test_original_refuses_review_reverse_and_failed_edge_never_sends_later_key(self):
        viewer = object.__new__(window.Window)
        viewer.scope, viewer.step = 'original', 'opener'
        viewer.appearance, viewer.keys = 'light', []; viewer.owner, viewer.xdo = Mock(), Mock()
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

    def test_only_the_applications_frame_can_use_the_row_padding_box(self):
        data = sample('original', 'applications')
        self.assertFalse(window.valid_geometry(data, 'light', frame='list'))
        ring = data['applicationRing']
        clip = ring['clip']
        def accepted():
            return window.evidence('applications', data, window.layout(data, 'applications'), 'original')
        clip[:] = [1416, 4616, 13384, 9884]
        self.assertTrue(accepted())
        for side, delta in enumerate((1, 1, -1, -1)):
            clip[side] += delta
            self.assertFalse(accepted())
            clip[side] -= delta
        ring['box'][3] += 64
        self.assertFalse(accepted())
        ring['box'][3] -= 64
        ring['outline'] = [128, 256]
        self.assertFalse(accepted())
        ring['outline'] = [192, 192]
        data['applicationRow']['lines'].reverse()
        self.assertFalse(accepted())
        data['applicationRow']['lines'].reverse()
        self.assertTrue(accepted())
        data['applicationRing'] = None
        data['applications']['outline'] = [192, 192]
        self.assertFalse(accepted())

    def test_native_input_stops_at_the_same_limit_before_the_next_edge(self):
        for scope, appearance, limit in (('changed','doubled-dark',111), ('changed','light',100),
                                         ('original','doubled-dark',100), ('original','light',100)):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.appearance, viewer.step = scope, appearance, 'receipt'
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            viewer.keys = ['Down'] * (limit-1)
            viewer.key('Down', Mock(), Mock())
            with self.assertRaisesRegex(window.Refused, '^gesture-limit$'):
                viewer.key('Down', Mock(), Mock())
            viewer.xdo.assert_called_once()

    def test_only_reading_frames_allow_a_physical_scroll(self):
        for scope, name in (('original', 'list'), ('changed', 'retry'), ('changed', 'letter-start'),
                            ('original', 'receipt')):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.step, viewer.appearance, viewer.keys = scope, name, 'light', []
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            if name in window.journey.READING:
                viewer.key('Down', Mock(), Mock())
                viewer.pump_after_input.assert_called_once_with(.35)
                self.assertEqual(len(viewer.keys), 1)
            else:
                with self.assertRaises(window.Refused):
                    viewer.key('Up', Mock(), Mock())
                viewer.xdo.assert_not_called()

    def test_only_the_painted_note_corners_can_differ_from_the_rectangular_samples(self):
        for index in range(9):
            data = sample('changed', 'draft')
            data['note']['rectangleHits'][index] = False
            self.assertEqual(window.valid_geometry(data, 'light'), index in (0, 2, 6, 8))
            data['date']['rectangleHits'][index] = False
            self.assertFalse(window.valid_geometry(data, 'light'))
        data = sample('changed', 'draft')
        data['note']['paintedHits'][0] = False
        data['note']['unobscured'] = False
        self.assertTrue(window.valid_geometry(data, 'light'))
        self.assertFalse(window.evidence('draft', data, window.layout(data, 'note'), 'changed'))

    def test_continue_once_only_after_the_original_three_characters(self):
        for previous,key in (([], 'a'), (list('ask'), 's'), (list('ask'), 'a'), (list('aska'), 'a')):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.step, viewer.appearance, viewer.keys = 'changed','continued','light',previous
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(),Mock(),Mock()
            if previous == list('ask') and key == 'a':
                viewer.key(key,Mock(),Mock())
                viewer.xdo.assert_called_once()
            else:
                with self.assertRaises(window.Refused):
                    viewer.key(key,Mock(),Mock())
                viewer.xdo.assert_not_called()

    def test_typed_input_is_limited_to_the_unsaved_draft(self):
        for scope, name in (('original', 'draft'), ('changed', 'message'), ('changed', 'draft')):
            viewer = object.__new__(window.Window)
            viewer.scope, viewer.step, viewer.appearance, viewer.keys = scope, name, 'light', []
            viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
            if scope == 'changed' and name == 'draft':
                for letter in 'ask':
                    viewer.key(letter, Mock(), Mock())
                self.assertEqual(len(viewer.keys), 3)
            else:
                with self.assertRaises(window.Refused):
                    viewer.key('a', Mock(), Mock())
                viewer.xdo.assert_not_called()

    def test_complete_ordered_measurements_and_feedback(self):
        for scope, frames in window.journey.SCOPES.items():
            for name in frames:
                data = sample(scope, name)
                focus = window.journey.FOCUS[scope][name]

                def accepted():
                    return window.evidence(name, data, window.layout(data, focus), scope)

                with self.subTest(scope=scope, name=name):
                    self.assertTrue(window.valid_geometry(data, 'light', frame=name))
                    self.assertTrue(accepted())
                    data['scroll'][1] += 1
                    self.assertFalse(accepted())
                    data['scroll'][1] -= 1
                    if name in window.journey.READING:
                        label = window.journey.READING[name]
                        data[label]['clip'] = [0, 0, 9000, 24000]
                        self.assertFalse(accepted())
                    else:
                        data[focus]['focusVisible'] = False
                        self.assertFalse(accepted())
                        data[focus]['focusVisible'] = True
                        data[focus]['clip'] = [0, 0, 13100, 24000]
                        self.assertFalse(accepted())

    def test_hidden_feedback_and_overlapping_close_control_do_not_pass(self):
        for label in ('feedback', 'close'):
            data = sample('changed', 'failed')
            if label == 'feedback':
                data[label]['clip'] = [0, 0, 400, 400]
            else:
                data[label]['box'] = data['review']['box']
            self.assertFalse(window.evidence('failed', data, window.layout(data, 'review'), 'changed'))


if __name__ == '__main__':
    unittest.main()
