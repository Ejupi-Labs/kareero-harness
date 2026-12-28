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
from test_window import geometry, measurement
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
        for label in receipt.required_context(name):
            if data[label] is None:
                data[label] = measurement([1800, 1000, 13000, 2500], data[focus]['clip'], edge=False)
        rows.append({'name': name, 'focus': focus, 'measurements': deepcopy(data),
                     'layout': window.layout(data, focus), 'sha256': sha256(image).hexdigest()})
    evidence = ledger(scope, appearance)
    keys = sum(action[0] != 'primary' for action in evidence['keys'])
    return {'schema': 'due-search-window-v1', 'product': scope, 'appearance': appearance, 'scope': scope,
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
        revision, tree, pins = window.SUBJECTS['changed']
        if not pins:
            synthetic = {name: sha256(('inert-' + name).encode()).hexdigest() for name in
                         ('index.html', 'assets/test.js', 'assets/test.css', 'assets/one.png',
                          'assets/two.png', 'assets/three.png')}
            identity = patch.dict(window.SUBJECTS, {'changed': (revision, tree, synthetic)})
            identity.start()
            self.addCleanup(identity.stop)

    def test_candidate_frames_do_not_accept_replaced_measurements_or_clipped_actions(self):
        for appearance in window.SIZES:
            original, _ = observation('changed', appearance)
            for name, key, defect in (
                ('candidate-entry', 'entryScope', 'covered'), ('candidate-return', 'entryScope', 'clipped'),
                ('candidate-pending', 'prepare', 'early'), ('candidate-selected', 'candidateCoverage', 'drift'),
                ('candidate-selected', 'heading', 'scroll'), ('candidate-prepare', 'prepare', 'outline'),
                ('candidate-prepare', 'candidateReason', 'covered'), ('candidate-prepare', 'candidateRank', 'clipped'),
                ('candidate-reverse-check', 'candidateCheck', 'clipped'), ('candidate-back', 'candidateBack', 'covered'),
                ('candidate-reverse-back', 'candidateSource', 'absent'), ('listing-return', 'savedListing', 'clipped'),
                ('candidate-selected', 'candidateMatching', 'absent'), ('candidate-check', 'candidateApi', 'absent'),
            ):
                with self.subTest(appearance=appearance, name=name, key=key, defect=defect):
                    report = deepcopy(original)
                    frame = report['frames'][visit.SCOPES['changed'].index(name)]
                    data = frame['measurements']
                    if defect == 'covered':
                        data[key]['paintedHits'][1] = data[key]['rectangleHits'][1] = data[key]['unobscured'] = False
                    elif defect == 'early':
                        data[key] = deepcopy(data['candidateCheck'])
                    elif defect == 'absent':
                        data[key] = None
                    elif defect == 'drift':
                        data[key]['box'][0] += 1
                    elif defect == 'scroll':
                        data['scroll'][-1] += 1
                    elif defect == 'outline':
                        data[key]['focusVisible'] = False
                    else:
                        data[key]['clip'][3] = data[key]['box'][3] - 1
                    self.assertTrue(window.valid_geometry(data, appearance))
                    frame['layout'] = window.layout(data, frame['focus'])
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(report, 'changed', appearance, 'changed')

    def test_context_must_exist_even_if_the_remaining_layout_matches(self):
        for scope in ('original', 'changed'):
            report, _ = observation(scope)
            for name, context in [('history-run', 'runOutcome'), ('decision', 'disclosure'),
                                  ('pending', 'status'), ('settled', 'reviewQuery'),
                                  ('checking', 'status'), ('checked', 'savedListing'), ('listing', 'localNote'),
                                  ('request-limits', 'destination'), ('destination', 'limits')]:
                if scope == 'original' and name != 'history-run':
                    continue
                invalid = deepcopy(report)
                target, = (row for row in invalid['frames'] if row['name'] == name)
                self.assertIsNotNone(target['measurements'][context])
                target['measurements'][context] = None
                target['layout'] = window.layout(target['measurements'], target['focus'])
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(invalid, scope, 'light', scope)

    def test_a_real_count_must_stay_visible_at_the_same_action(self):
        for appearance in ('light', 'doubled-dark'):
            report, _ = observation('changed', appearance)
            for name in ('checking', 'checked'):
                for defect in ('button', 'page', 'scroll', 'clipped', 'covered', 'overlap'):
                    with self.subTest(appearance=appearance, name=name, defect=defect):
                        changed = deepcopy(report)
                        frame = next(row for row in changed['frames'] if row['name'] == name)
                        data = frame['measurements']
                        target, status = data['check'], data['status']
                        if defect == 'button':
                            target['box'][0] += 64
                        elif defect == 'page':
                            data['scroll'][-1] += 64
                        elif defect == 'scroll':
                            target['scroll'].append([400, 400, 50, 80, 0, 64])
                        elif defect == 'clipped':
                            status['clip'][3] = status['lines'][0][3] - 1
                        elif defect == 'covered':
                            status['paintedHits'][1] = status['unobscured'] = False
                        else:
                            data['status'] = deepcopy(target)
                        frame['layout'] = window.layout(data, 'check')
                        with self.assertRaises(receipt.ReceiptError):
                            receipt.checked_report(changed, 'changed', appearance, 'changed')

    def test_pointer_input_cannot_replace_keyboard_evidence_or_add_a_key(self):
        report, _ = observation('changed', 'doubled-dark')
        report['keyCount'] += 1
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(report, 'changed', 'doubled-dark', 'changed')
        report['ledger'] = ledger('changed', 'light')
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(report, 'changed', 'doubled-dark', 'changed')

    def test_exact_product_scope_frame_order_and_layout(self):
        for scope in ('original', 'changed'):
            for appearance in ('light', 'doubled-dark'):
                with self.subTest(scope=scope, appearance=appearance):
                    current, _ = observation(scope, appearance)
                    receipt.checked_report(current, scope, appearance, scope)
                    changed = deepcopy(current)
                    changed['frames'][0]['layout']['forged'] = True
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(changed, scope, appearance, scope)
                    changed = deepcopy(current)
                    changed['frames'][0]['focus'] = 'foreign'
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(changed, scope, appearance, scope)
                    changed = deepcopy(current)
                    changed['frames'].reverse()
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(changed, scope, appearance, scope)
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(current, scope, appearance, 'changed' if scope == 'original' else 'original')

    def test_adverse_layout_is_preserved_and_not_promoted_to_success(self):
        current, _ = observation()
        adverse = {'actionWhole': False, 'focusOutline': True}
        with patch.object(window, 'layout', return_value=adverse):
            for frame in current['frames']:
                frame['layout'] = adverse.copy()
            receipt.checked_report(current, 'original', 'light', 'original')
            self.assertFalse(current['frames'][0]['layout']['actionWhole'])
            current['frames'][0]['layout']['actionWhole'] = True
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(current, 'original', 'light', 'original')

    def test_ledger_rejects_extra_keys_calls_and_crossed_focus_ids(self):
        for scope in ('original', 'changed'):
            original, _ = observation(scope)
            for field in ('calls', 'keys', 'focusIds'):
                with self.subTest(scope=scope, field=field):
                    current = deepcopy(original)
                    current['ledger'][field].append('forged')
                    if field == 'keys':
                        current['keyCount'] += 1
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(current, scope, 'light', scope)
            current = deepcopy(original)
            current['keyCount'] += 1
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(current, scope, 'light', scope)
            current = deepcopy(original)
            current['ledger']['focusIds'][0] = -1
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(current, scope, 'light', scope)
            current = deepcopy(original)
            current['ledger'] = ledger('changed' if scope == 'original' else 'original')
            current['keyCount'] = len(current['ledger']['keys'])
            with self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(current, scope, 'light', scope)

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
