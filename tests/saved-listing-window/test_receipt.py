"""Reject forged, mixed or incomplete evidence without a renderer."""
from copy import deepcopy
from hashlib import sha256
import io
from pathlib import Path
import tempfile
import unittest

from PIL import Image

import frames
import receipt
from test_visit import calls, gestures
from test_window import geometry
import visit
import window


def observation():
    inventory = window.SUBJECTS['original'][2]
    raw = io.BytesIO()
    source = Image.new('RGB', (600, 480), (42, 84, 126))
    source.putpixel((10, 10), (0, 0, 0))
    source.save(raw, 'PNG')
    image = frames.clean(raw.getvalue(), 600, 480)
    data = geometry()
    data['title']['lines'][0] = [500, -30, 3000, 450]
    rows = [{'name': name, 'focus': focus, 'measurements': deepcopy(data),
             'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()}
            for name, focus in zip(visit.FRAMES, ('group', 'assess', 'prepare', 'assess'), strict=True)]
    return {'schema': 'saved-listing-window-v1', 'product': 'original', 'appearance': 'light',
            'outcome': 'observed', 'viewport': {'width': 600, 'height': 480}, 'dark': False,
            'defaultFont': 16, 'versions': {'gtk': '3.24.0', 'webkit': '2.48.0'}, 'inventory': inventory,
            'served': inventory, 'frames': rows, 'keyCount': len(gestures()),
            'ledger': {'calls': calls(), 'keys': gestures(), 'focusIds': [30, 31, 32]}}, image


class ReceiptTests(unittest.TestCase):
    def test_canonical_case_keeps_the_clipped_title_and_rejects_swapped_png(self):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            report, image = observation()
            (folder / 'status').write_bytes(window.json_line({'phase': 'finished', 'reason': 'success'}))
            (folder / 'result.json').write_bytes(window.json_line(report))
            for name in visit.FRAMES:
                (folder / (name + '.png')).write_bytes(image)
            verified, images = receipt.read_case(folder, 'original', 'light')
            self.assertFalse(verified['frames'][2]['layout']['titleWhole'])
            self.assertEqual(len(images), 4)
            for product, appearance in (('changed', 'light'), ('original', 'doubled-dark')):
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, product, appearance)
            alternate = io.BytesIO()
            other = Image.new('RGB', (600, 480), (0, 0, 0))
            other.putpixel((10, 10), (42, 84, 126))
            other.save(alternate, 'PNG')
            (folder / 'prepare.png').write_bytes(frames.clean(alternate.getvalue(), 600, 480))
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'original', 'light')

    def test_closed_refusal_requires_the_correct_phase(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for phase, reason, expected in (('load-first-asset', 'pending', 'unconfirmed'),
                                             ('group', 'snapshot-image', 'group-snapshot-image'),
                                             ('today', 'snapshot-image', 'unconfirmed'),
                                             ('group', 'private', 'unconfirmed')):
                (root / 'status').write_bytes(window.json_line({'phase': phase, 'reason': reason}))
                self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL), expected)
            (root / 'status').write_bytes(window.json_line({'phase': 'load-first-asset', 'reason': 'pending'}))
            self.assertEqual(receipt.viewer_stop(root, 53), 'load-first-asset-viewer-segmentation')
