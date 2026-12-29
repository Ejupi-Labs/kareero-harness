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
            'source': source, 'revision': uid(number), 'confirmedAt': '2026-04-20T08:30:00Z'}


def seed():
    facts = [fact(1, records.SOURCES[0]), fact(2, records.SOURCES[1])]
    selection = {'goalId': uid(30), 'vacancyId': 'a' * 64, 'postingIndex': 0, 'revision': 'b' * 64}
    publication = {'identity': {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'},
                   'verificationId': uid(31), 'sourceUrl': 'https://boards.greenhouse.io/synthetic/jobs/42',
                   'apiUrl': 'https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42',
                   'observedAt': 1776673800, 'responseSha256': 'c' * 64, 'contentSha256': 'd' * 64,
                   'textSha256': 'e' * 64, 'title': 'Synthetic warehouse role', 'organization': None,
                   'location': None}
    binding = {'scope': {'context': {'campaignId': uid(32), 'assessmentId': uid(33), 'selection': selection},
                         'publication': publication}, 'draftId': uid(34)}
    return {'goalId': uid(30), 'binding': binding, 'root': operation(40), 'facts': facts}


def official_publication(posting):
    s = seed()
    item = {'selection': copy.deepcopy(s['binding']['scope']['context']['selection']),
            'observation': copy.deepcopy(s['binding']['scope']['publication']),
            'campaignId': uid(32), 'assessmentId': uid(33)}
    item['observation']['identity']['postingId'] = posting
    item['observation']['sourceUrl'] = f'https://boards.greenhouse.io/synthetic/jobs/{posting}'
    item['observation']['apiUrl'] = f'https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/{posting}'
    observation = item['observation']
    at = '2026-04-20T08:30:00Z'
    observation['observedAt'] = 1776673800
    listing = records.digest_json(['greenhouse', 'synthetic', posting])
    vacancy = records.sha(b''.join(len(field.encode()).to_bytes(8, 'big') + field.encode()
                                   for field in (s['goalId'], 'official_campaign', listing)))
    item['selection']['vacancyId'] = vacancy
    reference = {'postingId': posting, 'sourceId': 'synthetic', 'sourceName': 'greenhouse', 'sourceKind': 'official',
                 'sourceUrl': observation['sourceUrl'], 'openKey': None, 'linkStatus': 'verified', 'availability': 'open',
                 'freshness': None, 'observedOpenAt': at, 'verifiedOpenAt': at, 'lastSeenAt': at, 'publishedAt': None,
                 'active': None, 'sourceEnabled': None}
    official = {**observation['identity'], **{key: observation[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}
    saved = {'goalId': s['goalId'], 'vacancyId': vacancy, 'provider': 'official_campaign',
             'lead': {'listingId': listing, 'title': records.TITLE, 'employer': None, 'locationText': None,
                      'employmentType': None, 'jobUrl': observation['sourceUrl'], 'sources': [reference]},
             'observedAt': at, 'lastCheckedAt': at, 'state': 'observed', 'lastCheckErrorCode': None,
             'previousObservation': None, 'officialSource': official}
    evidence = {'goalId': s['goalId'], 'goalTitle': records.GOAL, 'vacancyId': vacancy, 'listingId': listing,
                'listingTitle': records.TITLE, 'provider': 'official_campaign', 'postingIndex': 0, 'source': reference,
                'observedAt': at, 'lastCheckedAt': at, 'referenceState': 'observed', 'advertisedType': None,
                'officialSource': official}
    item['selection']['revision'] = records.digest_json(evidence)
    return s, item, saved, evidence, listing, vacancy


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

    def test_only_the_integer_zero_selects_the_sole_official_source(self):
        value = seed()['binding']['scope']['context']['selection']
        self.assertEqual(records.ordered_selection(value), value)
        for invalid in (None, False, True, 1, -1, '0', 0.0):
            with self.subTest(index=invalid), self.failure():
                records.ordered_selection(value | {'postingIndex': invalid})
            s = seed()
            s['binding']['scope']['context']['selection']['postingIndex'] = invalid
            with self.failure():
                records.ordered_binding(s['binding'])

    def test_each_official_publication_rejoins_its_native_saved_source_and_selection_digest(self):
        for posting in ('42', '43'):
            s, item, saved, evidence, listing, vacancy = official_publication(posting)
            self.assertEqual(records.check_saved_publication(saved, item, s['goalId'], listing, vacancy), evidence)
            for change in ('provider', 'listingId', 'jobUrl', 'postingId', 'sourceUrl', 'sourceKind', 'extra source'):
                wrong = copy.deepcopy(saved)
                if change == 'provider': wrong['provider'] = 'Panta'
                elif change == 'listingId': wrong['lead']['listingId'] = '0' * 64
                elif change == 'jobUrl': wrong['lead']['jobUrl'] += '?other=1'
                elif change == 'extra source': wrong['lead']['sources'].append(copy.deepcopy(wrong['lead']['sources'][0]))
                else: wrong['lead']['sources'][0][change] = 'other'
                with self.subTest(posting=posting, change=change), self.failure():
                    records.check_saved_publication(wrong, item, s['goalId'], listing, vacancy)
            wrong_item = copy.deepcopy(item)
            wrong_item['selection']['revision'] = '0' * 64
            with self.failure():
                records.check_saved_publication(saved, wrong_item, s['goalId'], listing, vacancy)

    def test_both_baseline_materials_bind_the_raw_typed_source_digest(self):
        s, item, _, evidence, _, _ = official_publication('42')
        s['chosen'] = item
        for kind, number in (('cv', 40), ('letter', 41)):
            op = operation(number)
            eligible = {'synthetic': True}
            request = {'operationId': op['operationId'], 'campaignId': item['campaignId'], 'assessmentId': item['assessmentId'],
                       'selection': item['selection'], 'kind': kind, 'language': 'en',
                       'facts': records.expected_choices(s['facts']), 'narrative': None}
            material = {'request': request, 'eligibility': eligible, 'source': evidence, 'facts': s['facts'],
                        'paragraphs': records.expected_paragraphs(s['facts'])}

            def row(value):
                return (op['operationId'], s['goalId'], op['reviewDigest'], None, None, records.compact(value))

            self.assertEqual(records.baseline_material(row(material), s, eligible, kind, op), material)
            for changed in (dict(reversed(list(evidence.items()))), evidence | {'postingIndex': False},
                            evidence | {'source': evidence['source'] | {'sourceUrl': evidence['source']['sourceUrl'] + '?other=1'}}):
                with self.subTest(kind=kind), self.failure():
                    records.baseline_material(row(material | {'source': changed}), s, eligible, kind, op)

    def test_first_confirmation_has_one_native_identity_per_distinct_fact(self):
        a, b = seed()['facts']
        self.assertEqual(records.ordered_fact(a), a)
        self.assertEqual(records.ordered_fact(b), b)
        self.assertNotEqual(a['id'], b['id'])
        with self.failure():
            records.ordered_fact(a | {'revision': b['id']})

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
