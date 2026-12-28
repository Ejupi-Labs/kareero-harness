"""Synthetic refusal controls for cold sourced-CV records and native receipts."""

from contextlib import closing
import copy
import sqlite3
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
    facts = [fact(index, source) for index, source in enumerate(records.SOURCES, 1)]
    selection = {'goalId': uid(30), 'vacancyId': 'a' * 64, 'postingIndex': 0, 'revision': 'b' * 64}
    publication = {'identity': {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'},
                   'verificationId': uid(31), 'sourceUrl': 'https://boards.greenhouse.io/synthetic/jobs/42',
                   'apiUrl': 'https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42',
                   'observedAt': 1776673800, 'responseSha256': 'c' * 64, 'contentSha256': 'd' * 64,
                   'textSha256': 'e' * 64, 'title': 'Synthetic warehouse role', 'organization': None,
                   'location': None}
    binding = {'scope': {'context': {'campaignId': uid(32), 'assessmentId': uid(33), 'selection': selection},
                         'publication': publication}, 'draftId': uid(34)}
    return {'goalId': uid(30), 'binding': binding, 'root': operation(40), 'facts': facts,
            'letter': {'operation': operation(41), 'file': {}}}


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


def revision(number, parent, ordinal, order):
    return {'operation': operation(number), 'parent': parent, 'ordinal': ordinal, 'author': 'Local editor',
            'savedAt': f'2026-04-20T08:30:0{ordinal}Z', 'order': order}


def complete_seed():
    s = seed()
    for i, key in enumerate(('chosen', 'namesake')):
        item = official_publication(str(42+i))[1]
        item.update(campaignId=uid(32+i*100), assessmentId=uid(33+i*100),
                    assessmentReviewId=uid(50+i), adoptionReviewId=uid(52+i), adoptionId=uid(54+i),
                    assessmentExpiresAt=1776674100, adoptionExpiresAt=1776674100)
        s[key] = item
    s['binding']['scope']['context']['selection'] = s['chosen']['selection']
    s.update(goalTitle=records.GOAL, schema='installed-sourced-cv-seed-v1', rootContentDigest='f'*64,
             validUntil=1776674100)
    return s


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
        a, b = seed()['facts'][:2]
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

    def test_only_the_four_confirmations_in_initial_order_are_eligible(self):
        s = complete_seed()
        records.checked_seed_receipt(s)
        a, b, c, d = s['facts']
        for facts in ([a, b], [a, b, c], [a, b, c, d, d], [a, b, c, c], [b, a, c, d],
                      [a, b, c, d | {'id': a['id'], 'revision': a['revision']}],
                      [a, b, c, d | {'contribution': records.SENTENCE}]):
            with self.failure():
                records.checked_seed_receipt(s | {'facts': facts})

    def test_repeated_words_cannot_cover_changed_paragraph_provenance(self):
        s, item, _, evidence, _, _ = official_publication('42')
        s['chosen'] = item
        request = {'operationId': uid(40), 'campaignId': item['campaignId'], 'assessmentId': item['assessmentId'],
                   'selection': item['selection'], 'kind': 'cv', 'language': 'en',
                   'facts': records.expected_choices(s['facts']), 'narrative': None}
        paragraphs = records.expected_paragraphs(s['facts'])
        self.assertEqual(len(paragraphs), 9)
        self.assertEqual([p['provenance']['id'] for p in paragraphs[1:]], [uid(n) for n in (1,1,2,2,3,3,4,4)])
        self.assertEqual([p['text'] for p in paragraphs[1:]], [records.SENTENCE]*8)
        for changed in (paragraphs[:-1], paragraphs[:7]+paragraphs[5:7],
                        records.expected_paragraphs(records.moved(s['facts']))):
            draft = {'request': request, 'eligibility': {}, 'source': evidence, 'facts': s['facts'],
                     'paragraphs': changed}
            row = (uid(40), s['goalId'], operation(40)['reviewDigest'], None, None, records.compact(draft))
            with self.failure():
                records.baseline_material(row, s, {}, 'cv', s['root'])

    def test_one_exact_move_has_only_the_first_revision_as_parent(self):
        s = seed()
        order = records.fact_order(s['facts'])
        moved = [order[1], order[0], order[2], order[3]]
        first = revision(40, None, 1, order)
        second = revision(42, first['operation'], 2, moved)
        request = {'binding': s['binding'], 'requestId': uid(80), 'parent': first['operation'],
                   'order': moved, 'intent': {'kind': 'reorder'}}
        raw = records.compact(request)
        outcome = records.compact({'state': 'committed', 'revision': second})
        records.check_order_receipt(raw, records.digest_json(request), outcome, s, first, second, uid(80))
        for altered in (request | {'order': order}, request | {'order': order[::-1]},
                        request | {'parent': second['operation']}, request | {'intent': {'kind': 'restore'}},
                        request | {'requestId': uid(41)}, request | {'requestId': uid(42)}):
            with self.failure():
                records.check_order_receipt(records.compact(altered), records.digest_json(altered), outcome,
                                            s, first, second, altered['requestId'])
        for bad in ({'state': 'pending'}, {'state': 'committed', 'revision': first},
                    {'state': 'committed', 'revision': second | {'authoredWordingDigest': 'a'*64}}):
            with self.failure():
                records.check_order_receipt(raw, records.digest_json(request), records.compact(bad),
                                            s, first, second, uid(80))
        with self.failure():
            records.check_order_receipt(json.dumps(request, sort_keys=True, separators=(',', ':')),
                                        records.digest_json(request), outcome, s, first, second, uid(80))
        with self.failure():
            records.check_order_receipt(raw, 'a'*64, outcome, s, first, second, uid(80))

    def test_only_two_unedited_revisions_and_the_exact_successor_can_survive(self):
        s = seed()
        scope, draft = s['binding']['scope'], s['binding']['draftId']
        order = records.fact_order(s['facts'])
        first = revision(40, None, 1, order)
        second = revision(42, first['operation'], 2, [order[1], order[0], order[2], order[3]])
        with closing(sqlite3.connect(':memory:')) as db:
            db.execute('CREATE TABLE cv_drafts(id,context_key,scope_key,scope,root,head)')
            db.execute('CREATE TABLE cv_draft_revisions(operation,draft,ordinal,record)')
            db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)',
                       (draft, records.digest_json(scope['context']), records.digest_json(scope),
                        records.compact(scope), uid(40), uid(42)))
            for entry in first, second:
                db.execute('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)',
                           (entry['operation']['operationId'], draft, entry['ordinal'], records.compact(entry)))
            self.assertEqual(records.check_draft(db, s, 2, uid(42)), [first, second])
            for edit in ({'authoredWordingDigest': 'a'*64}, {'sectionMembershipDigest': 'a'*64},
                         {'parent': operation(38)}, {'ordinal': 3}, {'order': order},
                         {'order': order[::-1]}, {'savedAt': first['savedAt']}):
                db.execute('UPDATE cv_draft_revisions SET record=? WHERE ordinal=2', (records.compact(second | edit),))
                with self.failure():
                    records.check_draft(db, s, 2, uid(42))
            db.execute('UPDATE cv_draft_revisions SET record=? WHERE ordinal=2', (records.compact(second),))
            db.execute('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)', (uid(43), draft, 3, records.compact(second)))
            with self.failure():
                records.check_draft(db, s, 2, uid(42))

    def test_direct_snapshot_requires_the_single_order_and_no_new_claim(self):
        s = complete_seed()
        binding = s['binding']
        draft, scope = binding['draftId'], binding['scope']

        def material(number, facts, claimed):
            request = {'operationId': uid(number), 'kind': 'letter' if claimed else 'cv',
                       'selection': scope['context']['selection'], 'facts': records.expected_choices(facts)}
            value = {'request': request, 'facts': facts, 'paragraphs': records.expected_paragraphs(facts)}
            stream = io.BytesIO()
            body = ''.join('<w:p><w:r><w:t>'+p['text']+'</w:t></w:r></w:p>' for p in value['paragraphs'])
            with zipfile.ZipFile(stream, 'w') as archive:
                archive.writestr('word/document.xml',
                    '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                    '<w:body>'+body+'</w:body></w:document>')
            docx = stream.getvalue()
            content = records.sha(docx)
            return (uid(number), s['goalId'], records.digest_json([value, content]), records.digest_json(value),
                    uid(number+100), records.compact(value), docx, content, claimed)

        original = material(40, s['facts'], 0)
        letter = material(41, s['facts'], 1)
        changed = material(42, records.moved(s['facts']), 0)
        s['root']['reviewDigest'] = original[2]
        s['letter']['operation']['reviewDigest'] = letter[2]
        first = revision(40, None, 1, records.fact_order(s['facts']))
        first['operation'] = s['root']
        second = revision(42, s['root'], 2, records.fact_order(records.moved(s['facts'])))
        second['operation']['reviewDigest'] = changed[2]
        request = {'binding': binding, 'requestId': uid(80), 'parent': s['root'],
                   'order': second['order'], 'intent': {'kind': 'reorder'}}
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            for leaf in records.STORES:
                path = root / leaf
                path.write_bytes(b'original')
                path.chmod(0o600)
            files = records.collect_snapshot(root, seed=True)
            initial = records.SeedSnapshot(s, files, {uid(40): original, uid(41): letter}, first,
                                           records.decode(original[5]), records.snapshot_digest(files),
                                           records.root_identity(root))
            with closing(sqlite3.connect(':memory:')) as db:
                db.executescript("""
                    PRAGMA application_id=0x4b434d54;
                    PRAGMA user_version=2;
                    CREATE TABLE material_reviews(operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted);
                    CREATE TABLE cv_drafts(id,context_key,scope_key,scope,root,head);
                    CREATE INDEX cv_drafts_by_context ON cv_drafts(context_key);
                    CREATE TABLE cv_draft_revisions(operation,draft,ordinal,record);
                    CREATE TABLE cv_order_saves(admission,request,draft,payload_digest,record,outcome);
                    CREATE INDEX cv_order_saves_by_draft ON cv_order_saves(draft,admission);
                    CREATE TABLE cv_draft_file_claims(operation);
                """)
                db.executemany('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', (original, letter, changed))
                db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)',
                           (draft, records.digest_json(scope['context']), records.digest_json(scope),
                            records.compact(scope), uid(40), uid(42)))
                db.executemany('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)',
                               [(uid(40), draft, 1, records.compact(first)), (uid(42), draft, 2, records.compact(second))])
                db.execute('INSERT INTO cv_order_saves VALUES(?,?,?,?,?,?)',
                           (1, uid(80), draft, records.digest_json(request), records.compact(request),
                            records.compact({'state': 'committed', 'revision': second})))
                db.commit()
                path = root / records.MATERIALS
                path.write_bytes(db.serialize())
                direct = records.read_direct(root, initial)
                self.assertEqual(direct.current_operation, uid(42))
                self.assertEqual(records.read_cold(root, direct), direct.digest)
                for sql in ('INSERT INTO cv_draft_file_claims VALUES(1)',
                            'INSERT INTO cv_order_saves SELECT * FROM cv_order_saves',
                            'UPDATE cv_order_saves SET admission=2',
                            'UPDATE material_reviews SET save_attempted=1 WHERE save_attempted=0',
                            'UPDATE material_reviews SET save_attempted=0 WHERE save_attempted=1'):
                    db.execute(sql)
                    path.write_bytes(db.serialize())
                    db.rollback()
                    with self.subTest(sql=sql), self.failure():
                        records.read_direct(root, initial)

    def test_reopen_requires_both_bytes_and_original_file_identity(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            for leaf in records.STORES:
                path = root / leaf
                path.write_bytes(leaf.encode())
                path.chmod(0o600)
            files = records.collect_snapshot(root)
            digest = records.snapshot_digest(files)
            direct = records.DirectSnapshot(files, uid(42), digest, records.root_identity(root))
            self.assertEqual(records.read_cold(root, direct), digest)
            for leaf in ('career-documents.sqlite3', records.MATERIALS):
                path = root / leaf
                path.write_bytes(b'changed')
                with self.failure():
                    records.read_cold(root, direct)
                path.write_bytes(files[leaf].data)
                replacement = root / 'replacement'
                replacement.write_bytes(files[leaf].data)
                replacement.chmod(0o600)
                replacement.replace(path)
                with self.failure():
                    records.read_cold(root, direct)
                files[leaf] = records.read_file(path)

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
