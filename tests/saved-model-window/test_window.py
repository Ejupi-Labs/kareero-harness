"""Inert checks for asset binding, physical keys and adverse layout evidence."""
from hashlib import sha256
import os
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, call, patch

import window


def measurement(box, clip, *, edge=True):
    return {'box': box, 'lines': [box.copy()], 'lineHits':[True], 'clip': clip, 'scroll': [],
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
    if focus == 'check':
        value['description'] = measurement([1800, 8000, 13000, 9500], clip, edge=False)
    if focus != 'heading':
        value['heading'] = measurement([1800, 1000, 13000, 2500], clip, edge=False)
    return value


class ModelWindowTests(unittest.TestCase):
    def test_completion_yields_briefly_and_never_extends_either_deadline(self):
        for deadline, delay, passed in ((10, .002, True), (10, 4, False), (.0015, .0015, False)):
            viewer = object.__new__(window.Window)
            viewer.deadline, viewer.gio = deadline, Mock()
            clock = [0]
            callback = []

            def pump():
                if clock[0] >= delay:
                    callback[0](None, 'reply', None)

            def sleep(seconds):
                self.assertTrue(0 < seconds <= .001)
                self.assertLessEqual(clock[0] + seconds, min(deadline, 4))
                clock[0] += seconds
                if delay == 4:
                    clock[0] = 4

            viewer.pump = pump
            start = lambda _, done: callback.append(done)
            with patch.object(time, 'monotonic', side_effect=lambda: clock[0]), patch.object(time, 'sleep', sleep):
                if passed:
                    self.assertEqual(viewer.async_result(start, lambda _, reply: reply, 'javascript'), 'reply')
                    viewer.gio.Cancellable.return_value.cancel.assert_not_called()
                else:
                    with self.assertRaisesRegex(window.Refused, 'javascript'):
                        viewer.async_result(start, Mock(), 'javascript')
                    viewer.gio.Cancellable.return_value.cancel.assert_called_once_with()

    def test_pair_keeps_the_existing_javascript_bound_and_native_owner(self):
        viewer = object.__new__(window.Window)
        viewer.owner = Mock()
        for reply in ('[', '[' + ' ' * 8191 + ']'):
            viewer.async_result = Mock(return_value=reply)
            with self.assertRaisesRegex(window.Refused, 'javascript'):
                viewer.read('[window.modelVisit?.inspect(), window.modelVisit.trace(0)]')
        self.assertEqual(viewer.owner.call_count, 2)

    def test_lossless_geometry_transport_requires_every_field_and_row(self):
        sample = geometry(focus='start')
        sample['trialNotice'] = measurement([1800,100,13000,4000],sample['start']['clip'])
        def compact():
            return {**sample,**{key: [sample[key][field] for field in window.MEASURE_FIELDS]
                                if sample[key] else None for key in window.MEASUREMENTS}}
        self.assertEqual(window.expand_geometry(compact(),False),sample)
        self.assertEqual(window.expand_geometry([2,compact()],True),[2,sample])
        for fault in ('missing','short','long'):
            data = compact()
            if fault=='missing': del data['stop']
            if fault=='short': data['trialNotice'].pop()
            if fault=='long': data['start'].append(True)
            with self.assertRaises(window.Refused):
                window.expand_geometry(data,False)

    def test_owned_reverse_uses_physical_shift_and_tab_release_order(self):
        viewer = object.__new__(window.Window)
        viewer.product, viewer.step = 'current', 'choose'
        viewer.deadline = time.monotonic() + 42; viewer.keys = 0
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        checkpoint, edge = Mock(), Mock()
        viewer.key('shift+Tab', checkpoint, edge)
        self.assertEqual(viewer.xdo.call_args_list, [call('keydown', 'Shift_L', reason='input'),
            call('keydown', 'Tab', reason='input'), call('keyup', 'Tab', reason='input'),
            call('keyup', 'Shift_L', reason='input')])
        self.assertEqual(edge.call_args_list, [call(1), call(2), call(3), call(4)])
        checkpoint.assert_called_once_with(); self.assertEqual(viewer.keys, 1)

    def test_bad_reverse_prefix_never_sends_later_edges(self):
        viewer = object.__new__(window.Window)
        viewer.step, viewer.keys, viewer.deadline = 'back', 0, time.monotonic() + 42
        viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
        edge = Mock(side_effect=window.Refused('target'))
        with self.assertRaises(window.Refused):
            viewer.key('shift+Tab', Mock(), edge)
        viewer.xdo.assert_called_once_with('keydown', 'Shift_L', reason='input')
        edge.assert_called_once_with(1)

    def test_primary_check_uses_one_owned_visible_center_and_one_preflight(self):
        viewer = object.__new__(window.Window)
        viewer.product, viewer.source, viewer.appearance, viewer.step = 'current', 'matched', 'doubled-dark', 'action'
        viewer.width, viewer.height = window.SIZES[viewer.appearance]
        viewer.keys, viewer.primary_used, viewer.xid = 12, 0, 77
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
                viewer.product, viewer.appearance = ('before' if fault == 'scope' else 'current'), ('light' if fault == 'appearance' else 'doubled-dark')
                viewer.source, viewer.step = 'matched', 'action'
                viewer.width, viewer.height = window.SIZES[viewer.appearance]
                viewer.keys, viewer.primary_used, viewer.xid = 0, 0, 77
                viewer.owner, viewer.xdo, viewer.pump_after_input = Mock(), Mock(), Mock()
                first = geometry(viewer.appearance, 'check')
                if fault == 'occluded':
                    first['check']['paintedHits'][4] = False; first['check']['unobscured'] = False
                if fault == 'clipped': first['description']['clip'][3] = 100
                second = geometry(viewer.appearance, 'check')
                if fault == 'moved': second['check']['box'][0] += 1
                viewer.read = Mock(side_effect=[first, second])
                with self.assertRaises(window.Refused): viewer.primary_check(Mock(return_value=fault != 'preflight'))
                self.assertFalse(any(c.args[:2] == ('click', '1') for c in viewer.xdo.call_args_list))
                self.assertEqual(viewer.keys, 0)

    def test_resource_observer_only_records_pinned_renderer_members(self):
        view = object.__new__(window.Window)
        view.failure, view.requests = None, []
        view.expected = {'index.html':'0'*64}
        request = Mock()
        request.get_uri.return_value = window.START
        view.resource_started(None, None, request)
        self.assertEqual(view.requests, ['index.html'])
        self.assertIsNone(view.failure)
        for uri in ('https://example.invalid/', window.START + '?other', window.ORIGIN + '/assets/other.js'):
            view.failure = None
            request.get_uri.return_value = uri
            view.resource_started(None, None, request)
            self.assertEqual(view.requests, ['index.html'])
            self.assertEqual(view.failure, 'assets')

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

    def test_description_clipping_is_separate_from_focused_action(self):
        data = geometry('doubled-dark', focus='check')
        data['description'] = measurement([2000, -2000, 10000, 300], data['check']['clip'], edge=False)
        self.assertTrue(window.valid_geometry(data, 'doubled-dark'))
        flags = window.layout(data, 'check')
        self.assertTrue(flags['actionWhole'])
        self.assertFalse(flags['descriptionWhole'])
        self.assertTrue(flags['clearSeparation'])
        data['description'] = measurement([1800, 5000, 9000, 7000], data['check']['clip'], edge=False)
        self.assertFalse(window.layout(data, 'check')['clearSeparation'])

    def test_painted_and_rectangle_hits_and_clipping_remain_independent(self):
        value = geometry(focus='check'); action = value['check']
        action['rectangleHits'][0] = False
        self.assertTrue(window.valid_geometry(value, 'light'))
        self.assertTrue(window.layout(value, 'check')['actionWhole'])
        action['paintedHits'][4] = False; action['unobscured'] = False
        self.assertTrue(window.valid_geometry(value, 'light'))
        self.assertFalse(window.layout(value, 'check')['actionWhole'])
        action['unobscured'] = True
        self.assertFalse(window.valid_geometry(value, 'light'))
        value = geometry(focus='check'); action = value['check']
        action['lines'][0][2] = action['clip'][2] + 1
        self.assertFalse(window.layout(value, 'check')['actionLinesInside'])
        self.assertTrue(window.layout(value, 'check')['actionBoxInside'])

    def test_non_button_probes_must_not_be_reassigned(self):
        value = geometry(focus='heading')
        value['heading']['rectangleHits'][0] = False
        self.assertFalse(window.valid_geometry(value, 'light'))
        value = geometry(focus='check'); value['check']['paintedHits'] = [True] * 8
        self.assertFalse(window.valid_geometry(value, 'light'))


class PaintTests(unittest.TestCase):
    def observe(self, serials, *, initial=True, last=0, first=None):
        data = geometry()
        samples = iter([[serial, first if i == 0 and first is not None else data]
                        for i,serial in enumerate(serials)])

        def until(test, reason, seconds):
            self.assertEqual((reason,seconds),('snapshot-viewport-changed',2))
            for _ in serials:
                result = test()
                if result:
                    return result
            raise window.Refused(reason)

        return window.stable_paint(lambda:next(samples),until,'light','heading',initial,last)

    def test_initial_zero_checks_geometry_but_never_proves_stability(self):
        self.assertEqual(self.observe([0,0,1,1,2])[0],2)
        with self.assertRaisesRegex(window.Refused,'geometry'):
            self.observe([0,1,2], first={})
        for serials in ([0,1],[0,2,2],[0,0],[1,1]):
            with self.subTest(serials=serials), self.assertRaisesRegex(window.Refused,'snapshot-viewport-changed'):
                self.observe(serials)
        changed = geometry()
        changed['scroll'][5] += 64
        self.assertEqual(self.observe([1,2,3],first=changed)[0],3)

    def test_zero_after_arrival_or_regression_stops_the_visit(self):
        for serials,initial,last in (([0,1,2],False,0),([2,0,3],True,0),([2,1,3],True,0),
                                     ([1,2,3],False,2),([False,1,2],True,0)):
            with self.subTest(serials=serials), self.assertRaisesRegex(window.Refused,'paint'):
                self.observe(serials,initial=initial,last=last)


if __name__ == '__main__':
    unittest.main()
