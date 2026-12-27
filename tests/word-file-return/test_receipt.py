"""Inert checks for independently reading each Campaign Word-file visit."""
from copy import deepcopy
import io
from pathlib import Path
import tempfile
import unittest

from PIL import Image, PngImagePlugin

import frames
import receipt
from receipt import ReceiptError, checked_report, files_for, read_case, stop_label
import visit
from window import json_line


def image(width, height, *, metadata=False):
    png = Image.new('RGB', (width, height), 'white')
    png.putpixel((width // 2, height // 2), (0, 0, 0))
    buffer = io.BytesIO()
    if metadata:
        info = PngImagePlugin.PngInfo(); info.add_text('untrusted', 'metadata')
        png.save(buffer, 'PNG', pnginfo=info)
        return buffer.getvalue()
    png.save(buffer, 'PNG')
    return frames.clean(buffer.getvalue(), width, height)


def bridge(reply):
    calls = ['get_today', 'open_saved_goal_entry', 'list_goal_campaign_shortlist',
             'get_goal_browser_listings', 'list_goal_manual_listings', 'list_goal_vacancies',
             'plugin:event|listen', 'get_goal_search', 'return_to_goal_search']
    if reply == 'agent':
        calls += ['get_goal_agent_session', 'get_goal_agent_choices', 'plugin:event|unlisten']
    calls += ['manage_goal_packet_candidate', 'manage_goal_packet_candidate', 'list_career_documents',
              'list_campaign_document_packets', 'list_profile_facts', 'list_career_documents',
              'list_campaign_materials', 'read_campaign_cv_draft', 'read_campaign_cv_draft']
    calls += (['present_campaign_cv_draft_export', 'save_campaign_cv_draft_export'] if reply == 'direct'
              else ['check_campaign_cv_draft_export'])
    return {'phase': reply, 'failed': False, 'firstRefusal': None, 'calls': calls, 'draftReads': 2,
            'reviews': int(reply == 'direct'), 'saves': int(reply == 'direct'), 'checks': int(reply == 'agent'),
            'outcome': visit.OUTCOMES[reply], 'identity': deepcopy(receipt.IDENTITY)}


def result(reply='direct', method='keyboard'):
    pointers = visit.POINTERS[reply] if method == 'pointer' else 0
    return {'schema': 'word-file-return-v1', 'product': 'campaign', 'size': 'compact', 'method': method,
            'reply': reply, 'outcome': visit.OUTCOMES[reply], 'viewport': {'width': 600, 'height': 480},
            'dark': True, 'zoomPercent': 200, 'versions': {'gtk': '3.24.41', 'webkit': '2.48.1'},
            'keyCount': 64, 'pointerCount': pointers, 'pointerPaths': ['no-focus'] * pointers,
            'frames': [{'name': name, 'focus': focus, 'focusWithin': True, 'focusUnobscured': True,
                        'scrollX': 0, 'scrollY': index * 36} for index, (name, focus) in
                       enumerate(zip(visit.FRAMES[reply], receipt.FOCUS[reply], strict=True))],
            'bridge': bridge(reply)}


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(); self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name).resolve()
        self.arguments = ('campaign', 'compact', 'keyboard', 'direct')
        self.result = result()
        self.image = image(600, 480)
        self.stage('direct')

    def stage(self, reply):
        for path in self.directory.iterdir(): path.unlink()
        for name in visit.FRAMES[reply]: (self.directory / (name + '.png')).write_bytes(self.image)
        self.record(); self.status('finished', 'success')

    def status(self, phase, reason):
        (self.directory / 'status').write_bytes(json_line({'phase': phase, 'reason': reason}))

    def record(self):
        (self.directory / 'result.json').write_bytes(json_line(self.result))

    def refuse(self):
        with self.assertRaisesRegex(ReceiptError, '^unconfirmed$'):
            read_case(self.directory, *self.arguments)

    def test_both_phase_inventories_bind_complete_correct_results(self):
        for reply in ('direct', 'agent'):
            for method in ('keyboard', 'pointer'):
                with self.subTest(reply=reply, method=method):
                    self.result = result(reply, method); self.stage(reply)
                    self.arguments = ('campaign', 'compact', method, reply)
                    value, images = read_case(self.directory, *self.arguments)
                    self.assertEqual(value, self.result)
                    self.assertEqual(list(images), [name + '.png' for name in visit.FRAMES[reply]])
                    self.assertEqual(files_for(reply), frozenset({'status', 'result.json', *images}))
                    self.assertEqual(stop_label(self.directory), 'finished-success')

    def test_wrong_phase_source_outcome_and_pointer_or_frame_refuse(self):
        for change in ('wrong-product', 'wrong-reply', 'wrong-outcome', 'wrong-pointer', 'extra-pointer',
                       'omitted-frame', 'reordered-frame', 'wrong-focus', 'hidden', 'obscured', 'overflow'):
            self.result = result()
            if change == 'wrong-product': self.result['product'] = 'other'
            elif change == 'wrong-reply': self.result['reply'] = 'agent'
            elif change == 'wrong-outcome': self.result['outcome'] = 'check-confirmed'
            elif change == 'wrong-pointer': self.result['pointerCount'] = 1
            elif change == 'extra-pointer': self.result['pointerPaths'] = ['no-focus']
            elif change == 'omitted-frame': self.result['frames'].pop()
            elif change == 'reordered-frame': self.result['frames'][-2:] = reversed(self.result['frames'][-2:])
            elif change == 'wrong-focus': self.result['frames'][-1]['focus'] = 'file-saved'
            elif change == 'hidden': self.result['frames'][-1]['focusWithin'] = False
            elif change == 'obscured': self.result['frames'][-1]['focusUnobscured'] = False
            else: self.result['frames'][-1]['scrollX'] = 1
            self.record()
            with self.subTest(change=change): self.refuse()

    def test_bridge_identity_sequence_counters_and_first_refusal_are_independent(self):
        for reply in ('direct', 'agent'):
            original = result(reply)
            for change in ('phase', 'failed', 'firstRefusal', 'identity', 'counter', 'outcome', 'remove',
                           'extra', 'reorder', 'repeated', 'crossed', 'missing-key', 'extra-key'):
                self.result = deepcopy(original); witness = self.result['bridge']
                if change == 'phase': witness['phase'] = 'agent' if reply == 'direct' else 'direct'
                elif change == 'failed': witness['failed'] = True
                elif change == 'firstRefusal': witness['firstRefusal'] = 'sequence'
                elif change == 'identity': witness['identity']['draftId'] = 'foreign'
                elif change == 'counter': witness['draftReads'] = True
                elif change == 'outcome': witness['outcome'] = 'none'
                elif change == 'remove': witness['calls'].pop()
                elif change == 'extra': witness['calls'].append('unknown')
                elif change == 'reorder': witness['calls'][-2:] = reversed(witness['calls'][-2:])
                elif change == 'repeated': witness['calls'][-1] = witness['calls'][-2]
                elif change == 'crossed': witness['calls'][-1] = 'check_campaign_cv_draft_export' if reply == 'direct' else 'save_campaign_cv_draft_export'
                elif change == 'missing-key': del witness['checks']
                else: witness['extra'] = None
                with self.subTest(reply=reply, change=change), self.assertRaises(ReceiptError):
                    checked_report(self.result, 'campaign', 'compact', 'keyboard', reply)

    def test_agent_listener_retires_once_before_manage_in_any_valid_position(self):
        value = result('agent')
        before = value['bridge']['calls'][:9]
        after = value['bridge']['calls'][12:]
        session, choices, unlisten = 'get_goal_agent_session', 'get_goal_agent_choices', 'plugin:event|unlisten'
        for entry in ([unlisten, session, choices], [session, unlisten, choices], [session, choices, unlisten]):
            value['bridge']['calls'] = before + entry + after
            with self.subTest(entry=entry):
                checked_report(value, 'campaign', 'compact', 'keyboard', 'agent')
        for entry in ([choices, session, unlisten], [session, choices, choices],
                      [session, choices], [session, choices, unlisten, unlisten]):
            value['bridge']['calls'] = before + entry + after
            with self.subTest(entry=entry), self.assertRaises(ReceiptError):
                checked_report(value, 'campaign', 'compact', 'keyboard', 'agent')
        value['bridge']['calls'] = before + [session, choices] + after[:1] + [unlisten] + after[1:]
        with self.assertRaises(ReceiptError):
            checked_report(value, 'campaign', 'compact', 'keyboard', 'agent')

    def test_no_extra_or_linked_files_and_invalid_pngs(self):
        extra = self.directory / 'unexpected'; extra.write_bytes(b'extra'); self.refuse(); extra.unlink()
        name = visit.FRAMES['direct'][0] + '.png'; target = self.directory / name
        target.unlink(); target.symlink_to(self.directory / (visit.FRAMES['direct'][1] + '.png')); self.refuse(); target.unlink()
        for data in (image(600, 480, metadata=True), image(960, 700), self.image[:120], b''):
            target.write_bytes(data); self.refuse()

    def test_noncanonical_record_wrong_types_and_status_are_refused(self):
        path = self.directory / 'result.json'; valid = path.read_bytes()
        path.write_bytes(b'{"schema":"word-file-return-v1",' + valid[1:]); self.refuse()
        for key, value in (('keyCount', True), ('pointerCount', False), ('zoomPercent', 200.0), ('other', None)):
            self.result = result(); self.result[key] = value; self.record(); self.refuse()
        self.result = result(); self.record()
        for phase, reason in (('finished', 'input'), ('startup', 'success'), ('private', 'input')):
            self.status(phase, reason); self.assertEqual(stop_label(self.directory), 'unconfirmed'); self.refuse()
        self.status('startup', 'pending'); self.assertEqual(stop_label(self.directory), 'startup-pending'); self.refuse()

    def test_pointer_paths_must_be_exact_count_and_closed_values(self):
        for reply in ('direct', 'agent'):
            value = result(reply, 'pointer')
            count = visit.POINTERS[reply]
            for path in ('no-focus', 'opener-transfer'):
                value['pointerPaths'] = [path] * count
                checked_report(value, 'campaign', 'compact', 'pointer', reply)
            for invalid in ([], ['unknown'] * count, ['no-focus'] * (count + 1), [True] * count):
                value['pointerPaths'] = invalid
                with self.subTest(reply=reply, invalid=invalid), self.assertRaises(ReceiptError):
                    checked_report(value, 'campaign', 'compact', 'pointer', reply)

    def test_compact_is_doubled_and_regular_is_unscaled(self):
        value = result()
        checked_report(value, 'campaign', 'compact', 'keyboard', 'direct')
        value['zoomPercent'] = 125
        with self.assertRaises(ReceiptError):
            checked_report(value, 'campaign', 'compact', 'keyboard', 'direct')
        value.update(size='regular', dark=False, zoomPercent=100, viewport={'width': 960, 'height': 700})
        checked_report(value, 'campaign', 'regular', 'keyboard', 'direct')
        value['zoomPercent'] = 200
        with self.assertRaises(ReceiptError):
            checked_report(value, 'campaign', 'regular', 'keyboard', 'direct')


if __name__ == '__main__':
    unittest.main()
