"""Synthetic refusal controls for cold sourced-CV records and native receipts."""

import copy
import io
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import installed_sourced_cv_records as records


def uid(number):
    return f'00000000-0000-4000-8000-{number:012x}'


def operation(number):
    return {'operationId': uid(number), 'reviewDigest': ('%064x' % number)}


def fact(number, source):
    return {'id': uid(number), 'kind': 'employment', 'contribution': records.CONTRIBUTION,
            'source': source, 'revision': uid(number + 10), 'confirmedAt': '2026-04-20T08:30:00Z'}


def seed():
    facts = [fact(1, records.SOURCES[0]), fact(2, records.SOURCES[1])]
    selection = {'goalId': uid(30), 'vacancyId': 'a' * 64, 'postingIndex': None, 'revision': 'b' * 64}
    publication = {'identity': {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'},
                   'verificationId': uid(31), 'sourceUrl': 'https://boards.greenhouse.io/synthetic/jobs/42',
                   'apiUrl': 'https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42',
                   'observedAt': 1776673800, 'responseSha256': 'c' * 64, 'contentSha256': 'd' * 64,
                   'textSha256': 'e' * 64, 'title': 'Synthetic warehouse role', 'organization': None,
                   'location': None}
    binding = {'scope': {'context': {'campaignId': uid(32), 'assessmentId': uid(33), 'selection': selection},
                         'publication': publication}, 'draftId': uid(34)}
    return {'goalId': uid(30), 'binding': binding, 'root': operation(40), 'facts': facts}


def revision(s, number, parent, ordinal, order, overlay=None):
    value = {'operation': operation(number), 'parent': parent, 'ordinal': ordinal, 'author': 'Local editor',
             'savedAt': f'2026-04-20T08:30:0{ordinal}Z', 'order': order}
    if overlay is not None:
        value['authoredWordingDigest'] = records.digest_json(overlay)
    return value


def word_receipt(s, parent, child, content):
    return {'request': {'binding': s['binding'], 'requestId': child['operation']['operationId'],
                        'parent': parent['operation'], 'target': records.wording_anchor(s),
                        'proposed': records.PROPOSAL},
            'root': s['root'], 'source': {'fact': records.ordered_fact(s['facts'][0]), 'originalSourceLine': 3,
                                        'originalText': records.SENTENCE, 'effectiveText': records.SENTENCE},
            'actor': 'Local editor', 'candidate': child['operation'], 'contentDigest': content}


class SourcedCvRecordsControls(unittest.TestCase):
    def failure(self):
        return self.assertRaises(records.RecordsFailure)

    def test_native_records_require_compact_typed_field_order_and_no_duplicate_keys(self):
        expected = {'request': {'target': 'A2', 'proposed': 'A reviewed paragraph'}, 'outcome': 'committed'}
        raw = records.compact(expected)
        self.assertEqual(records.native_record(raw, expected), expected)
        for changed in (json.dumps(expected, sort_keys=True, separators=(',', ':')),
                        json.dumps(expected), raw[:-1] + ',"outcome":"committed"}',
                        raw.replace('A2', 'B2'), raw + '\n'):
            with self.subTest(changed=changed), self.failure():
                records.native_record(changed, expected)

    def test_wording_overlay_has_the_second_occurrence_and_typed_source_digest(self):
        s = seed()
        fact_a = s['facts'][0]
        anchor = records.wording_anchor(s)
        self.assertEqual(anchor, {'factId': fact_a['id'], 'factRevision': fact_a['revision'], 'emittedOrdinal': 2})
        overlay = records.expected_overlay(s)
        self.assertEqual(overlay['draftId'], s['binding']['draftId'])
        self.assertEqual(overlay['root'], s['root'])
        self.assertEqual(overlay['edits'], [{'anchor': anchor,
            'confirmedSourceDigest': records.digest_json(fact_a),
            'originalTextSha256': records.sha(records.SENTENCE.encode()), 'text': records.PROPOSAL}])
        self.assertNotEqual(records.digest_json(overlay), records.digest_json(dict(reversed(list(overlay.items())))))

    def test_actual_wording_receipt_binds_root_parent_candidate_source_and_outcome(self):
        s = seed()
        order = records.fact_order(s['facts'])
        overlay = records.expected_overlay(s)
        first = revision(s, 40, None, 1, order)
        second = revision(s, 41, first['operation'], 2, order, overlay)
        content = 'f' * 64
        expected = word_receipt(s, first, second, content)
        raw, outcome = records.compact(expected), records.compact({'state': 'committed', 'revision': second['operation']})
        records.check_wording_receipt(raw, records.digest_json(expected), outcome, s, first, second, content)
        for mutate in ('parent', 'target', 'source', 'candidate', 'contentDigest'):
            wrong = copy.deepcopy(expected)
            if mutate == 'parent': wrong['request']['parent'] = operation(99)
            elif mutate == 'target': wrong['request']['target']['emittedOrdinal'] = 1
            elif mutate == 'source': wrong['source']['originalSourceLine'] = 1
            elif mutate == 'candidate': wrong['candidate'] = operation(99)
            else: wrong['contentDigest'] = 'a' * 64
            with self.subTest(mutate=mutate), self.failure():
                records.check_wording_receipt(records.compact(wrong), records.digest_json(wrong), outcome,
                                              s, first, second, content)
        with self.failure():
            records.check_wording_receipt(raw, 'a' * 64, outcome, s, first, second, content)
        with self.failure():
            records.check_wording_receipt(raw, records.digest_json(expected), '{"state":"pending"}', s, first, second, content)

    def test_order_receipt_uses_its_native_field_order_and_the_actual_later_revision(self):
        s = seed()
        order = records.fact_order(s['facts'])
        overlay = records.expected_overlay(s)
        first = revision(s, 40, None, 1, order)
        second = revision(s, 41, first['operation'], 2, order, overlay)
        third = revision(s, 42, second['operation'], 3, list(reversed(order)), overlay)
        request = {'binding': s['binding'], 'requestId': uid(80), 'parent': second['operation'],
                   'order': list(reversed(order)), 'intent': {'kind': 'reorder'}}
        raw = records.compact(request)
        outcome = records.compact({'state': 'committed', 'revision': third})
        records.check_order_receipt(raw, records.digest_json(request), outcome, s, second, third, uid(80))
        for altered in (request | {'order': order}, request | {'parent': first['operation']},
                        request | {'requestId': second['operation']['operationId']}):
            with self.failure():
                records.check_order_receipt(records.compact(altered), records.digest_json(altered), outcome,
                                            s, second, third, uid(80))
        with self.failure():
            records.check_order_receipt(json.dumps(request, sort_keys=True, separators=(',', ':')),
                                        records.digest_json(request), outcome, s, second, third, uid(80))
        with self.failure():
            records.check_order_receipt(raw, records.digest_json(request), records.compact({'state': 'committed', 'revision': second}),
                                        s, second, third, uid(80))

    def test_closed_inventory_rejects_extra_native_paths_aliases_and_sidecars(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            for i, leaf in enumerate(records.STORES):
                path = root / leaf
                path.write_bytes(bytes([i + 1]))
                path.chmod(0o600)
            first = records.collect_snapshot(root, seed=True)
            self.assertEqual(set(first), set(records.STORES))
            for leaf in ('unexpected.sqlite3', records.MATERIALS + '-journal'):
                path = root / leaf
                path.touch()
                with self.failure():
                    records.collect_snapshot(root)
                path.unlink()
            cache = root / 'WebKitCache'
            cache.mkdir(mode=0o700)
            self.assertEqual(records.collect_snapshot(root), first)
            with self.failure():
                records.collect_snapshot(root, seed=True)
            link = cache / 'alias'
            link.symlink_to(root / records.MATERIALS)
            with self.failure():
                records.collect_snapshot(root)
            link.unlink()

    def test_docx_text_is_read_from_actual_paragraphs_and_retains_order(self):
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, 'w') as archive:
            archive.writestr('word/document.xml', '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>'
                             '<w:p><w:r><w:t>First</w:t></w:r></w:p><w:p><w:r><w:t>Sec</w:t></w:r><w:r><w:t>ond</w:t></w:r></w:p>'
                             '</w:body></w:document>')
        self.assertEqual(records.docx_text(stream.getvalue()), ['First', 'Second'])
        with self.failure():
            records.docx_text(b'not a document')


if __name__ == '__main__':
    unittest.main()
