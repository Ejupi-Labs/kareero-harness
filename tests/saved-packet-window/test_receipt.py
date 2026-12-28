"""Reject forged, mixed or incomplete evidence without a renderer."""
from copy import deepcopy
from hashlib import sha256
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import frames
import receipt
from test_visit import ledger
from test_window import geometry, lookup, measurement
import visit
import window


def observation(scope='original', appearance='light'):
    inventory = window.SUBJECTS[scope][2]
    width, height = window.SIZES[appearance]
    raw = io.BytesIO()
    source = Image.new('RGB', (width, height), (42, 84, 126))
    source.putpixel((10, 10), (0, 0, 0))
    source.save(raw, 'PNG')
    image = frames.clean(raw.getvalue(), width, height)
    rows = []
    for name in visit.SCOPES[scope]:
        focus = visit.FOCUS[scope][name]
        data = geometry(appearance=appearance, focus=focus)
        required = window.required_context(name)
        for label in (*required, *(('packets',) if scope == 'changed' and 'refresh' in required else ())):
            if label == 'lookup':
                data[label] = lookup(data[focus]['clip'])
            elif data[label] is None:
                data[label] = measurement([1800, 1000, 13000, 2500], data[focus]['clip'], edge=False)
        rows.append({'name': name, 'focus': focus, 'measurements': deepcopy(data),
                     'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()})
    evidence = ledger(scope, appearance)
    keys = len(evidence['keys'])
    return {'schema': 'saved-packet-window-v1', 'product': scope, 'appearance': appearance, 'scope': scope,
            'outcome': 'observed', 'viewport': {'width': width, 'height': height},
            'dark': appearance == 'doubled-dark', 'defaultFont': visit.FONTS[appearance],
            'versions': {'gtk': '3.24.0', 'webkit': '2.48.0'}, 'inventory': inventory,
            'served': inventory, 'frames': rows, 'keyCount': keys, 'ledger': evidence}, image


def write_case(folder, report, image):
    (folder / 'status').write_bytes(window.json_line({'phase': 'finished', 'reason': 'success'}))
    (folder / 'result.json').write_bytes(window.json_line(report))
    for name in visit.SCOPES[report['scope']]:
        (folder / (name + '.png')).write_bytes(image)


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        # The inventory-only pass has no renderer pins yet.
        for scope in ('original', 'changed'):
            revision, tree, pins = window.SUBJECTS[scope]
            if pins:
                continue
            synthetic = {name: sha256((scope + name).encode()).hexdigest() for name in
                         ('index.html', 'assets/test.js', 'assets/test.css', 'assets/one.png',
                          'assets/two.png', 'assets/three.png')}
            identity = patch.dict(window.SUBJECTS, {scope: (revision, tree, synthetic)})
            identity.start()
            self.addCleanup(identity.stop)

    def test_exact_owners_command_and_frame_order_in_both_appearances(self):
        for scope in ('original', 'changed'):
            for appearance in window.SIZES:
                case, _ = observation(scope, appearance)
                def accepted(value):
                    return receipt.checked_report(value, scope, appearance, scope)
                self.assertEqual(accepted(case), (600, 480))
                for key in ('inventory', 'product', 'scope', 'appearance', 'frames', 'schema', 'keyCount'):
                    with self.subTest(field=key), self.assertRaises(receipt.ReceiptError):
                        accepted({**case, key: False})
                for field in ('calls', 'keys', 'positions', 'focusIds', 'offsets'):
                    altered = deepcopy(case)
                    altered['ledger'][field].pop()
                    with self.subTest(ledger=field), self.assertRaises(receipt.ReceiptError):
                        accepted(altered)
                reversed_frames = list(reversed(case['frames']))
                with self.assertRaises(receipt.ReceiptError):
                    accepted({**case, 'frames': reversed_frames})

    def test_retained_feedback_and_button_hits_keep_every_straight_edge_and_center(self):
        for appearance in window.SIZES:
            normal, _ = observation('changed', appearance)
            for name, field in (('confirmed', 'status'), ('comparison', 'status'), ('compare', 'compare')):
                case = deepcopy(normal)
                frame = next(row for row in case['frames'] if row['name'] == name)
                item = frame['measurements'][field]
                for index in (0, 2, 6, 8):
                    item['rectangleHits'][index] = False
                self.assertEqual(receipt.checked_report(case, 'changed', appearance, 'changed'), (600, 480))
                for index in (1, 3, 4, 5, 7):
                    item['rectangleHits'][index] = False
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(case, 'changed', appearance, 'changed')
                    item['rectangleHits'][index] = True
                item['paintedHits'][0] = False
                item['unobscured'] = False
                frame['layout'] = window.layout(frame['measurements'], field)
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(case, 'changed', appearance, 'changed')
            frame = next(row for row in normal['frames'] if row['name'] == 'confirmed')
            frame['measurements']['original']['rectangleHits'][0] = False
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(normal, 'changed', appearance, 'changed')

    def test_real_lookup_required_only_in_review_history(self):
        for scope in ('original', 'changed'):
            for appearance in window.SIZES:
                report, _ = observation(scope, appearance)
                for row in report['frames']:
                    data = row['measurements']
                    field = data['lookup']
                    expected = row['name'] in ('history', 'refresh', 'entry', 'restored-history',
                                               'restored-refresh', 'goal-back')
                    self.assertEqual(field is not None, expected)
                    if expected:
                        self.assertEqual(field['lines'], [])
                        changes = (None, {**field, 'lines': [field['box']]},
                                   {**field, 'box': []}, {**field, 'rectangleHits': [False] * 9})
                    else:
                        changes = (lookup(data[row['focus']]['clip']),)
                    for replacement in changes:
                        data['lookup'] = replacement
                        with self.subTest(scope=scope, name=row['name']), self.assertRaises(receipt.ReceiptError):
                            receipt.checked_report(report, scope, appearance, scope)
                        data['lookup'] = field

    def test_wrong_version_hidden_controls_or_a_different_return_position_cannot_pass(self):
        normal, _ = observation('changed')
        for where, field in (('entry', 'packets'), ('original', 'cv'), ('compare', 'original'),
                             ('comparison', 'words'), ('restored-packet', 'campaignIdentity')):
            altered = deepcopy(normal)
            row = next(item for item in altered['frames'] if item['name'] == where)
            row['measurements'][field] = None
            with self.subTest(name=where), self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(altered, 'changed', 'light', 'changed')
        for where in ('restored-packet', 'restored-history'):
            altered = deepcopy(normal)
            row = next(item for item in altered['frames'] if item['name'] == where)
            row['measurements']['scroll'][5] += 64
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(altered, 'changed', 'light', 'changed')


    def test_exact_files_and_image_hashes_are_required(self):
        for scope in ('original', 'changed'):
            with self.subTest(scope=scope), tempfile.TemporaryDirectory() as path:
                folder = Path(path)
                report, image = observation(scope)
                write_case(folder, report, image)
                verified, images = receipt.read_case(folder, scope, 'light', scope)
                self.assertEqual(verified, report)
                self.assertEqual(set(images) | {'status', 'result.json'}, receipt.files_for(scope))
                name = visit.SCOPES[scope][0] + '.png'
                (folder / name).write_bytes(image + b'altered')
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, scope, 'light', scope)
                (folder / name).write_bytes(image)
                (folder / name).unlink()
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, scope, 'light', scope)
                (folder / name).write_bytes(image)
                (folder / 'extra.png').write_bytes(image)
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, scope, 'light', scope)

    def test_closed_refusal_requires_the_correct_phase(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for phase, reason, expected in (('load-first-asset', 'pending', 'unconfirmed'),
                                             ('load-first-asset', 'private', 'unconfirmed')):
                (root / 'status').write_bytes(window.json_line({'phase': phase, 'reason': reason}))
                self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL), expected)
            (root / 'status').write_bytes(window.json_line({'phase': 'load-first-asset', 'reason': 'pending'}))
            self.assertEqual(receipt.viewer_stop(root, 53), 'load-first-asset-viewer-segmentation')


if __name__ == '__main__':
    unittest.main()
