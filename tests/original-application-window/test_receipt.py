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
from test_window import sample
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
        data = sample(scope, name, appearance)
        rows.append({'name': name, 'focus': focus, 'measurements': deepcopy(data),
                     'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()})
    evidence = ledger(scope, appearance)
    keys = len(evidence['keys'])
    return {'schema': 'original-application-window-v1', 'product': scope, 'appearance': appearance, 'scope': scope,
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

    def test_continuation_does_not_override_an_earlier_return_discrepancy(self):
        case, _ = observation('changed', 'doubled-dark')
        for sample in ([13, 'ask', 0, 0, 'forward'], [13, 'ask', 3, 3, 'none']):
            changed = deepcopy(case)
            changed['ledger']['notes'][2][3] = sample
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(changed, 'changed', 'doubled-dark', 'changed')

    def test_reconstruct_applications_ring_even_with_recomputed_layout_flags(self):
        case, _ = observation('original', 'doubled-dark')
        for field in ('applications', *window.APPLICATION_ROW):
            for change in ('cover', 'shift', 'focus', 'missing'):
                altered = deepcopy(case)
                frame = altered['frames'][0]
                data = frame['measurements']
                item = data[field]
                if change == 'cover':
                    item['rectangleHits'][4] = item['paintedHits'][4] = item['unobscured'] = False
                elif change == 'shift':
                    item['box'][0] += 1
                elif change == 'focus':
                    item['focusVisible'] = not item['focusVisible']
                else:
                    data[field] = None
                if data['applications']:
                    frame['layout'] = window.layout(data, 'applications')
                with self.subTest(field=field, change=change), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(altered, 'original', 'doubled-dark', 'original')

    def test_missing_or_crossed_measurements_do_not_survive_export(self):
        normal, _ = observation('changed')
        for where, field in (('list', 'sentStatus'), ('outcome', 'delivery'), ('pending', 'feedback'),
                             ('failed', 'retry'), ('approved', 'approved'), ('message', 'message'),
                             ('passage', 'long'), ('blank', 'blank'), ('letter-end', 'letterEnd'),
                             ('retained', 'note'), ('continued', 'note'), ('later', 'unconfirmed'), ('receipt', 'receipt')):
            altered = deepcopy(normal)
            row = next(item for item in altered['frames'] if item['name'] == where)
            self.assertIsNotNone(row['measurements'][field])
            row['measurements'][field] = None
            with self.subTest(frame=where), self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(altered, 'changed', 'light', 'changed')
        late = next(item for item in normal['frames'] if item['name'] == 'late')
        stale = next(item for item in normal['frames'] if item['name'] == 'approved')
        late['measurements']['message'] = stale['measurements']['message']
        late['layout'] = window.layout(late['measurements'], late['focus'])
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(normal, 'changed', 'light', 'changed')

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

    def test_only_applicable_geometry_reasons_reach_the_job(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for scope, phase, reason, allowed in (
                ('original', 'earlier-return', 'geometry', True),
                ('original', 'earlier-return', 'geometry-outline-clip', True),
                ('changed', 'letter-summary', 'geometry-control-text', True),
                ('changed', 'draft', 'geometry-control-hit', True),
                ('original', 'draft', 'geometry-control-hit', False),
                ('changed', 'draft', 'geometry-control-text', False),
                ('changed', 'applications', 'geometry-outline-missing', False),
                ('changed', 'letter-summary', 'geometry-separation', False),
                ('changed', 'receipt', 'geometry-control-box', False),
                ('changed', 'draft', 'geometry-feedback-clip', False),
                ('original', 'today', 'geometry-focus-evidence', False),
                ('original', 'startup', 'geometry-measurement', False),
                ('original', 'list', 'geometry-unlisted', False),
                ('changed', 'continued', 'note-return-range-end', True),
                ('changed', 'retained', 'note-return-range-unverified', True),
                ('changed', 'retained', 'note-return-direction-end', False),
                ('changed', 'continued', 'note-insertion-end', False),
                ('original', 'continued', 'note-return-range-end', False),
            ):
                (root / 'status').write_bytes(window.json_line({'phase': phase, 'reason': reason}))
                with self.subTest(scope=scope, phase=phase, reason=reason):
                    self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL, scope),
                                     phase + '-' + reason if allowed else 'unconfirmed')


if __name__ == '__main__':
    unittest.main()
