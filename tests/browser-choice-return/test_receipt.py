"""Offline tests for validating the complete retired viewer output."""
import io
import json
from pathlib import Path
import tempfile
import unittest

from PIL import Image, PngImagePlugin

import frames
from receipt import ReceiptError, read_case, stop_label
import visit
from window import json_line


def image(width, height, *, metadata=False):
    png = Image.new('RGB', (width, height), 'white')
    png.putpixel((width // 2, height // 2), (0, 0, 0))
    buffer = io.BytesIO()
    if metadata:
        info = PngImagePlugin.PngInfo()
        info.add_text('untrusted', 'metadata')
        png.save(buffer, 'PNG', pnginfo=info)
        return buffer.getvalue()
    png.save(buffer, 'PNG')
    return frames.clean(buffer.getvalue(), width, height)


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name).resolve()
        self.arguments = ('changed', 'compact', 'keyboard', 'changed')
        self.result = {
            'schema': 'browser-choice-return-v1', 'product': 'changed', 'size': 'compact', 'method': 'keyboard',
            'reply': 'changed', 'outcome': 'changed-refused', 'viewport': {'width': 600, 'height': 480},
            'dark': True, 'zoomPercent': 125, 'versions': {'gtk': '3.24.41', 'webkit': '2.48.1'},
            'keyCount': 64, 'pointerCount': 0, 'pointerPaths': [],
            'frames': [{'name': name, 'focus': focus, 'focusWithin': True, 'focusUnobscured': True,
                        'scrollX': 0, 'scrollY': index * 36} for index, (name, focus) in enumerate(zip(
                            visit.FRAMES, ('resume-packet', 'saved-version-one', 'cv-heading', 'cover-letter-heading',
                                           'saved-version-two', 'cv-heading', 'cover-letter-heading',
                                           'workspace-settings', 'check-session', 'workspace-settings'), strict=True))],
        }
        self.image = image(600, 480)
        for name in visit.FRAMES:
            (self.directory / (name + '.png')).write_bytes(self.image)
        self.record()
        self.status('finished', 'success')

    def status(self, phase, reason):
        (self.directory / 'status').write_bytes(json_line({'phase': phase, 'reason': reason}))

    def record(self):
        (self.directory / 'result.json').write_bytes(json_line(self.result))

    def refuse(self):
        with self.assertRaisesRegex(ReceiptError, '^unconfirmed$'):
            read_case(self.directory, *self.arguments)

    def test_exact_case_returns_canonical_pngs_in_order(self):
        result, images = read_case(self.directory, *self.arguments)
        self.assertEqual(result, self.result)
        self.assertEqual(list(images), [name + '.png' for name in visit.FRAMES])
        self.assertTrue(all(data == self.image for data in images.values()))
        self.assertEqual(stop_label(self.directory), 'finished-success')

    def test_pointer_paths_are_two_ordered_closed_observations(self):
        from receipt import checked_report
        self.result['method'] = 'pointer'
        self.result['pointerCount'] = 2
        for paths in (['no-focus', 'opener-transfer'], ['opener-transfer', 'no-focus'],
                      ['no-focus', 'no-focus'], ['opener-transfer', 'opener-transfer']):
            self.result['pointerPaths'] = paths
            checked_report(self.result, 'changed', 'compact', 'pointer', 'changed')
        for paths in ([], ['no-focus'], ['no-focus', 'no-focus', 'no-focus'],
                      ['no-focus', 'complete'], ['no-focus', None], 'no-focus', [True, 'no-focus']):
            self.result['pointerPaths'] = paths
            with self.subTest(paths=paths), self.assertRaises(ReceiptError):
                checked_report(self.result, 'changed', 'compact', 'pointer', 'changed')
        self.result['method'] = 'keyboard'
        self.result['pointerCount'] = 0
        self.result['pointerPaths'] = ['no-focus']
        with self.assertRaises(ReceiptError):
            checked_report(self.result, 'changed', 'compact', 'keyboard', 'changed')

    def test_crossed_case_and_outcome_refuse(self):
        for changed in (
            ('original', 'compact', 'keyboard', 'changed'), ('changed', 'regular', 'keyboard', 'changed'),
            ('changed', 'compact', 'pointer', 'changed'), ('changed', 'compact', 'keyboard', 'same'),
        ):
            with self.subTest(case=changed), self.assertRaises(ReceiptError):
                read_case(self.directory, *changed)
        self.result['outcome'] = 'unchanged-selected'
        self.record()
        self.refuse()

    def test_no_extra_or_linked_files(self):
        extra = self.directory / 'unexpected'
        extra.write_bytes(b'ignored data')
        self.refuse()
        extra.unlink()
        filename = self.directory / 'version-one.png'
        filename.unlink()
        filename.symlink_to(self.directory / 'version-two.png')
        self.refuse()

    def test_noncanonical_invalid_and_wrong_size_pngs_refuse(self):
        filename = self.directory / 'version-two.png'
        for data in (image(600, 480, metadata=True), image(960, 700), self.image[:120], b''):
            with self.subTest(length=len(data)):
                filename.write_bytes(data)
                self.refuse()

    def test_report_rejects_duplicate_keys_and_invalid_values(self):
        pathname = self.directory / 'result.json'
        valid = pathname.read_bytes()
        pathname.write_bytes(b'{"schema":"browser-choice-return-v1",' + valid[1:])
        self.refuse()
        for key, invalid in (('keyCount', True), ('pointerCount', False), ('other', None), ('zoomPercent', 125.0)):
            with self.subTest(key=key):
                self.result[key] = invalid
                self.record()
                self.refuse()
                self.result = json.loads(valid)

    def test_status_accepts_only_closed_pair_and_never_credits_failure(self):
        self.status('current-reply', 'current-reply-result')
        self.assertEqual(stop_label(self.directory), 'current-reply-current-reply-result')
        self.refuse()
        for phase, reason in (('finished', 'input'), ('startup', 'success'), ('private-value', 'input'),
                              ('current-reply', 'private-value')):
            self.status(phase, reason)
            self.assertEqual(stop_label(self.directory), 'unconfirmed')
        status = self.directory / 'status'
        for data in (b'', b'\n', b'{missing', b'{"phase":"startup","reason":"pending","reason":"success"}\n'):
            status.write_bytes(data)
            self.assertEqual(stop_label(self.directory), 'unconfirmed')

    def test_new_refusal_categories_are_bound_to_actual_visit_phases(self):
        for phase, reason in (
            ('version-one-choose', 'settle-bottom-edge'),
            ('version-one-choose', 'snapshot-viewport-changed'),
            ('version-one-read-cv', 'snapshot-viewport-changed'),
            ('version-two-read-cv', 'snapshot-viewport-changed'),
            ('version-two-choose', 'settle-bottom-edge'),
            ('version-two-choose', 'snapshot-viewport-changed'),
            ('version-one-read-letter', 'settle-page-overflow'),
            ('settings-first', 'pointer-focus'),
            ('settings-first', 'pointer-selection'),
            ('earlier-reply', 'settle-scroll-distance'),
            ('earlier-reply', 'settle-arrow-stopped'),
            ('earlier-reply', 'snapshot-viewport-changed'),
        ):
            with self.subTest(phase=phase, reason=reason):
                self.status(phase, reason)
                self.assertEqual(stop_label(self.directory), f'{phase}-{reason}')
                self.refuse()
                self.status('today', reason)
                self.assertEqual(stop_label(self.directory), 'unconfirmed')
        self.status('version-two', 'settle-hidden-edge')
        self.assertEqual(stop_label(self.directory), 'version-two-settle-hidden-edge')

    def test_focused_first_version_cannot_be_omitted_reordered_or_substituted(self):
        self.assertEqual(self.result['frames'][1]['name'], 'focused-version-one')
        original = json.loads(json.dumps(self.result))
        for change in ('omit', 'swap', 'wrong-focus'):
            self.result = json.loads(json.dumps(original))
            if change == 'omit':
                del self.result['frames'][1]
            elif change == 'swap':
                self.result['frames'][1], self.result['frames'][2] = self.result['frames'][2], self.result['frames'][1]
            else:
                self.result['frames'][1]['focus'] = 'saved-version-two'
            self.record()
            with self.subTest(change=change), self.assertRaises(ReceiptError):
                read_case(self.directory, *self.arguments)

    def test_both_cv_captures_are_required_before_their_own_letters(self):
        rows = self.result['frames']
        for index, name in ((2, 'cv-version-one'), (5, 'cv-version-two')):
            self.assertEqual(rows[index]['name'], name)
            for substitute in ('omit', 'letter', 'swap', 'hidden'):
                with self.subTest(name=name, substitute=substitute):
                    changed = json.loads(json.dumps(rows))
                    if substitute == 'omit':
                        del changed[index]
                    elif substitute == 'letter':
                        changed[index]['focus'] = 'cover-letter-heading'
                    elif substitute == 'swap':
                        changed[2], changed[5] = changed[5], changed[2]
                    else:
                        changed[index]['focusUnobscured'] = False
                    self.result['frames'] = changed
                    self.record()
                    self.refuse()

    def test_original_keeps_eight_frames_and_cannot_take_extra_cv_images(self):
        self.arguments = ('original', 'compact', 'keyboard', 'changed')
        self.result.update(product='original', outcome='original-changed-selected')
        rows = [row for row in self.result['frames'] if not row['name'].startswith('cv-')]
        self.result['frames'] = rows
        rows[-3]['focus'] = rows[-1]['focus'] = 'open-connections'
        rows[-2]['focus'] = 'resume-packet'
        self.record()
        self.refuse()
        for name in ('cv-version-one.png', 'cv-version-two.png'):
            (self.directory / name).unlink()
        _, images = read_case(self.directory, *self.arguments)
        self.assertEqual(len(images), 8)

    def test_focused_second_version_is_required_in_its_exact_frame_position(self):
        self.assertEqual(self.result['frames'][4]['name'], 'focused-version-two')
        self.result['frames'][4]['focus'] = 'cover-letter-heading'
        self.record()
        with self.assertRaises(ReceiptError):
            read_case(self.directory, *self.arguments)


class ViewerStopTests(unittest.TestCase):
    def test_closed_viewer_status_and_exit_pair(self):
        from receipt import viewer_stop
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary).resolve()
            self.assertIsNone(viewer_stop(directory, 37))
            self.assertIsNone(viewer_stop(directory, True))
            self.assertEqual(viewer_stop(directory, 41), 'unconfirmed')
            self.assertEqual(viewer_stop(directory, 51), 'unconfirmed-viewer-abort')
            status = directory / 'status'
            status.write_bytes(json_line({'phase': 'load-entered', 'reason': 'pending'}))
            self.assertEqual(viewer_stop(directory, 41), 'unconfirmed')
            self.assertEqual(viewer_stop(directory, 51), 'load-entered-viewer-abort')
            status.write_bytes(json_line({'phase': 'load-first-asset', 'reason': 'web-process-terminated'}))
            self.assertEqual(viewer_stop(directory, 41), 'load-first-asset-web-process-terminated')
            self.assertEqual(viewer_stop(directory, 56), 'load-first-asset-viewer-other-signal')
            status.write_bytes(json_line({'phase': 'finished', 'reason': 'success'}))
            self.assertEqual(viewer_stop(directory, 41), 'unconfirmed')
            self.assertEqual(viewer_stop(directory, 54), 'finished-viewer-killed')
            status.write_bytes(json_line({'phase': 'private-label', 'reason': 'pending'}))
            self.assertEqual(viewer_stop(directory, 55), 'unconfirmed-viewer-terminated')
