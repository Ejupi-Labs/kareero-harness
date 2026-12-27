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


def observation(scope='complete'):
    inventory = window.SUBJECTS['original'][2]
    raw = io.BytesIO()
    source = Image.new('RGB', (600, 480), (42, 84, 126))
    source.putpixel((10, 10), (0, 0, 0))
    source.save(raw, 'PNG')
    image = frames.clean(raw.getvalue(), 600, 480)
    data = geometry()
    data['title']['lines'][0] = [500, -30, 3000, 450]
    names = visit.SCOPES[scope]
    sequence = gestures()[:len(names) + 4]
    rows = [{'name': name, 'focus': focus, 'measurements': deepcopy(data),
             'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()}
            for name, focus in zip(names, ('group', 'assess', 'prepare', 'assess')[:len(names)], strict=True)]
    return {'schema': 'saved-listing-window-v3', 'product': 'original', 'appearance': 'light', 'scope': scope,
            'outcome': 'observed', 'viewport': {'width': 600, 'height': 480}, 'dark': False,
            'defaultFont': 16, 'versions': {'gtk': '3.24.0', 'webkit': '2.48.0'}, 'inventory': inventory,
            'served': inventory, 'frames': rows, 'keyCount': len(sequence),
            'ledger': {'calls': calls(), 'keys': sequence, 'focusIds': [30, 31, 32],
                       'shiftRelease': 'not-requested' if scope == 'forward' else 'reported-up'}}, image


class ReceiptTests(unittest.TestCase):
    def test_only_the_complete_visit_can_record_a_qualified_shift_release(self):
        for scope in ('complete', 'forward'):
            original, _ = observation(scope)
            for convention in ('reported-up', 'reported-shift', 'not-requested', 'missing', True, {}):
                with self.subTest(scope=scope, convention=convention):
                    current = deepcopy(original)
                    if convention == 'missing':
                        del current['ledger']['shiftRelease']
                    else:
                        current['ledger']['shiftRelease'] = convention
                    valid = ('not-requested',) if scope == 'forward' else ('reported-up', 'reported-shift')
                    if convention in valid:
                        receipt.checked_report(current, 'original', 'light', scope)
                    else:
                        with self.assertRaises(receipt.ReceiptError):
                            receipt.checked_report(current, 'original', 'light', scope)

    def test_layout_flags_are_recomputed_for_the_same_painted_action(self):
        current, _ = observation('complete')
        action = current['frames'][2]['measurements']['prepare']
        action['paintedHits'][0] = action['unobscured'] = False
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(current, 'original', 'light', 'complete')

    def test_canonical_case_keeps_the_clipped_title_and_rejects_swapped_png(self):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            report, image = observation()
            (folder / 'status').write_bytes(window.json_line({'phase': 'finished', 'reason': 'success'}))
            (folder / 'result.json').write_bytes(window.json_line(report))
            for name in visit.FRAMES:
                (folder / (name + '.png')).write_bytes(image)
            verified, images = receipt.read_case(folder, 'original', 'light', 'complete')
            self.assertFalse(verified['frames'][2]['layout']['titleWhole'])
            self.assertEqual(len(images), 4)
            for product, appearance in (('changed', 'light'), ('original', 'doubled-dark')):
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, product, appearance, 'complete')
            alternate = io.BytesIO()
            other = Image.new('RGB', (600, 480), (0, 0, 0))
            other.putpixel((10, 10), (42, 84, 126))
            other.save(alternate, 'PNG')
            (folder / 'prepare.png').write_bytes(frames.clean(alternate.getvalue(), 600, 480))
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'original', 'light', 'complete')

    def test_forward_receipt_refuses_a_mixed_scope_an_extra_key_and_an_extra_frame(self):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            report, image = observation('forward')
            (folder / 'status').write_bytes(window.json_line({'phase': 'finished', 'reason': 'success'}))
            summary = folder / 'result.json'
            summary.write_bytes(window.json_line(report))
            for name in visit.SCOPES['forward']:
                (folder / (name + '.png')).write_bytes(image)
            verified, images = receipt.read_case(folder, 'original', 'light', 'forward')
            self.assertEqual(verified['scope'], 'forward')
            self.assertEqual(len(images), 3)
            self.assertEqual(set(images) | {'status', 'result.json'}, receipt.files_for('forward'))
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'original', 'light', 'complete')
            for change in ('schema', 'scope', 'missing-scope', 'key'):
                modified = deepcopy(report)
                if change == 'schema':
                    modified['schema'] = 'saved-listing-window-v2'
                elif change == 'scope':
                    modified['scope'] = 'complete'
                elif change == 'missing-scope':
                    del modified['scope']
                else:
                    modified['ledger']['keys'].append(gestures()[-1])
                    modified['keyCount'] += 1
                summary.write_bytes(window.json_line(modified))
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, 'original', 'light', 'forward')
            summary.write_bytes(window.json_line(report))
            (folder / 'reverse-assess.png').write_bytes(image)
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'original', 'light', 'forward')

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

    def test_all_reverse_refusals_are_closed_to_the_reverse_phase(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for reason in visit.REVERSE_REASONS:
                for phase in ('prepare', 'reverse-assess'):
                    (root / 'status').write_bytes(window.json_line({'phase': phase, 'reason': reason}))
                    self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL),
                                     'reverse-assess-' + reason if phase == 'reverse-assess' else 'unconfirmed')
            for forged in ('reverse-time-0', 'reverse-key-code-5', 'reverse-key-name', 'reverse-activation-2'):
                (root / 'status').write_bytes(window.json_line({'phase': 'reverse-assess', 'reason': forged}))
                self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL), 'unconfirmed')
