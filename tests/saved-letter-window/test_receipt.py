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
from test_window import case_geometry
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
        data = case_geometry(name, scope, appearance)
        # The two arrow keys for the role group each leave the library forty CSS pixels down.
        if name in ('letter-role', 'assigned'):
            data['scroll'][5] = 40 * 64
        rows.append({'name': name, 'focus': focus, 'measurements': deepcopy(data),
                     'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()})
    evidence = ledger(scope, appearance)
    keys = len(evidence['keys'])
    return {'schema': 'saved-letter-window-v1', 'product': scope, 'appearance': appearance, 'scope': scope,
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
                self.assertEqual(accepted(case), window.SIZES[appearance])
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

    def test_role_geometry_must_agree_with_the_last_physical_key(self):
        for scope in visit.SCOPES:
            for name in ('letter-role', 'assigned'):
                case, _ = observation(scope)
                row = next(item for item in case['frames'] if item['name'] == name)
                row['measurements']['scroll'][5] = 0
                with self.subTest(scope=scope, frame=name), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(case, scope, 'light', scope)

    def test_action_button_hits_keep_every_straight_edge_and_center(self):
        for appearance in window.SIZES:
            normal, _ = observation('changed', appearance)
            for name, field in (('locate', 'locate'), ('earlier', 'open'), ('prepare', 'prepareMaterial')):
                case = deepcopy(normal)
                frame = next(row for row in case['frames'] if row['name'] == name)
                item = frame['measurements'][field]
                for index in (0, 2, 6, 8):
                    item['rectangleHits'][index] = False
                self.assertEqual(receipt.checked_report(case, 'changed', appearance, 'changed'), window.SIZES[appearance])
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
            frame = next(row for row in normal['frames'] if row['name'] == 'returned')
            original = frame['measurements']['original']
            original['rectangleHits'][0] = False
            self.assertEqual(receipt.checked_report(normal, 'changed', appearance, 'changed'), window.SIZES[appearance])
            for substitute in ('copy', None):
                original['packetControl'] = substitute
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(normal, 'changed', appearance, 'changed')
            original['packetControl'] = 'original'
            frame['measurements']['originalLabel']['rectangleHits'][0] = False
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(normal, 'changed', appearance, 'changed')

    def test_same_choice_and_original_must_survive_fresh_reads(self):
        for scope in visit.SCOPES:
            report, _ = observation(scope)
            for row in report['frames']:
                name = row['name']
                data = row['measurements']
                current = data['proof']
                alternatives = [None, [], current + [0], [*current[:3], current[3] + 1]]
                if name in ('baseline', 'returned', 'identity', 'guidance', 'same-file'):
                    self.assertEqual(current, [1, 2, 0, 4])
                    alternatives.extend(([0, 2, 1, 4], [1, 2, 1, 4], [1, 1, 0, 4], [True, 2, 0, 4]))
                for replacement in alternatives:
                    data['proof'] = replacement
                    with self.subTest(scope=scope, name=name), self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(report, scope, 'light', scope)
                data['proof'] = current

    def test_labels_and_guidance_require_exact_route_and_actual_paint(self):
        for name, field in (('goal', 'listingTitle'), ('vacancy', 'caption'), ('packet', 'copyLabel'),
                            ('assigned', 'otherLabel'), ('review', 'sourceRow'), ('version', 'version'),
                            ('hint', 'hint'), ('returned', 'original'), ('guidance', 'guidance'),
                            ('identity', 'locationIdentity'), ('same-file', 'originalLabel')):
            case, _ = observation('changed', 'doubled-dark')
            row = next(item for item in case['frames'] if item['name'] == name)
            data = row['measurements']
            if name in visit.READING:
                data[field]['rectangleHits'][4] = data[field]['paintedHits'][4] = False
                data[field]['unobscured'] = False
            else:
                data[field] = None
            if field != row['focus']:
                row['layout'] = window.layout(data, row['focus'])
            with self.subTest(name=name), self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(case, 'changed', 'doubled-dark', 'changed')

    def test_no_locate_on_original_or_later_owner_substitution(self):
        case, _ = observation()
        data = next(row for row in case['frames'] if row['name'] == 'review')['measurements']
        data['locate'] = data['edit']
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(case, 'original', 'light', 'original')
        case, _ = observation('changed')
        proof = case['ledger']
        proof['keys'][-1][4] = proof['focusIds'][-1] = 123
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(case, 'changed', 'light', 'changed')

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
                self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL, 'original'), expected)
            (root / 'status').write_bytes(window.json_line({'phase': 'returned', 'reason': 'geometry-outline'}))
            self.assertEqual(receipt.viewer_stop(root, 41, 'changed'), 'returned-geometry-outline')
            self.assertEqual(receipt.viewer_stop(root, 41, 'original'), 'unconfirmed')
            self.assertEqual(receipt.viewer_stop(root, 53, 'other'), 'unconfirmed')
            (root / 'status').write_bytes(window.json_line({'phase': 'load-first-asset', 'reason': 'pending'}))
            self.assertEqual(receipt.viewer_stop(root, 53, 'original'), 'load-first-asset-viewer-segmentation')


if __name__ == '__main__':
    unittest.main()
