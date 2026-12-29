"""Refusal controls for the separate retained Panta and earlier Word CV path."""

import copy
from contextlib import closing
import io
from pathlib import Path
import sqlite3
import tempfile
import unittest
import zipfile

import installed_sourced_cv_records as shared
import installed_panta_cv_records as records
import installed_panta_cv_publications as publications
from test_installed_sourced_cv_records import fact, operation, revision, uid


NOW = 1776673800
NAMESAKE = '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa'
CHOSEN = '280cdf28-5512-45da-94fa-bada56fdd88f'


def framed(*fields):
    return shared.sha(b''.join(len(value.encode()).to_bytes(8, 'big') + value.encode() for value in fields))


def publication(posting, offset):
    goal, occurrence = uid(30), uid(offset)
    source_url = f'https://jobs.lever.co/fixture/{posting}?ref={occurrence}'
    source_key = framed('posting', 'p1', 's1', source_url)
    pending_id = framed(goal, occurrence, 'synthetic', occurrence)
    anchor = {'version': 1, 'sourceKind': 'panta',
              'reference': {'goalId': goal, 'pendingId': pending_id, 'sourceKey': source_key},
              'sourceReadId': occurrence, 'listingId': 'synthetic', 'retainedOperationId': occurrence,
              'sourceId': 's1', 'postingId': 'p1', 'sourceUrl': source_url, 'title': shared.TITLE,
              'observedAt': '2026-04-20T08:30:00Z', 'lastCheckedAt': None, 'savedState': None,
              'reasons': ['workplace'], 'snapshotDigest': '9' * 64}
    observation = {'identity': {'authority': 'lever', 'tenant': 'fixture', 'postingId': posting},
                   'verificationId': uid(offset + 1), 'sourceUrl': source_url,
                   'apiUrl': f'https://api.lever.co/v0/postings/fixture/{posting}', 'observedAt': NOW,
                   'responseSha256': 'a' * 64,
                   'contentSha256': shared.sha(b'<h2>Requirements</h2><p>No requirements.</p>'),
                   'textSha256': shared.sha(b'Requirements\nNo requirements.'),
                   'title': shared.TITLE, 'organization': None, 'location': None}
    listing = shared.digest_json(['lever', 'fixture', posting])
    selection = {'goalId': goal, 'vacancyId': framed(goal, 'official_campaign', listing),
                 'postingIndex': 0, 'revision': f'{offset:064x}'}
    return {'pantaContextId': uid(offset + 2), 'contextReviewId': uid(offset + 3),
            'contextAuthorizationId': uid(offset + 4), 'contextExpiresAt': NOW + 590,
            'intakeId': uid(offset + 5), 'intakeReviewId': uid(offset + 6), 'intakeExpiresAt': NOW + 590,
            'verificationId': observation['verificationId'], 'assessmentId': uid(offset + 7),
            'assessmentReviewId': uid(offset + 8), 'adoptionReviewId': uid(offset + 9),
            'adoptionId': uid(offset + 10), 'assessmentExpiresAt': NOW + 590, 'adoptionExpiresAt': NOW + 590,
            'selection': selection, 'observation': observation, 'anchor': anchor}


def seed():
    chosen, namesake = publication(CHOSEN, 100), publication(NAMESAKE, 200)
    return {'schema': 'installed-panta-sourced-cv-seed-v1', 'goalId': uid(30), 'goalTitle': shared.GOAL,
            'chosen': chosen, 'namesake': namesake, 'validUntil': NOW + 590,
            'binding': {'scope': {'context': {'pantaContextId': chosen['pantaContextId'],
                                              'assessmentId': chosen['assessmentId'], 'selection': chosen['selection']},
                                  'publication': chosen['observation']}, 'draftId': uid(40)},
            'root': operation(41), 'rootContentDigest': 'f' * 64,
            'facts': [fact(1, shared.SOURCES[0]), fact(2, shared.SOURCES[1])],
            'letter': {'operation': operation(42), 'file': {'fileVersionId': uid(43), 'filename': 'Cover letter.docx',
                       'format': 'docx', 'interpretation': 'document', 'contentDigest': 'e' * 64,
                       'byteLength': 42, 'duplicateOf': None, 'parentVersionId': None}}}


def pending_record(item, goal):
    anchor = item['anchor']
    occurrence, url = anchor['sourceReadId'], anchor['sourceUrl']
    source = {'postingId': 'p1', 'sourceId': 's1', 'sourceName': 'Synthetic source', 'sourceKind': None,
              'sourceUrl': url, 'openKey': anchor['reference']['sourceKey'], 'linkStatus': 'https',
              'availability': 'unknown', 'freshness': None, 'observedOpenAt': None, 'verifiedOpenAt': None,
              'lastSeenAt': None, 'publishedAt': None, 'active': None, 'sourceEnabled': True}
    lead = {'listingId': 'synthetic', 'title': shared.TITLE, 'employer': None, 'locationClass': 'unknown',
            'locationText': None, 'employmentType': None, 'jobUrl': None, 'jobOpenKey': None,
            'activeInIndex': None, 'sources': [source], 'matchedLocation': None, 'countries': []}
    value = {'id': anchor['reference']['pendingId'], 'goalId': goal, 'readId': occurrence, 'operationId': occurrence,
             'lead': lead, 'reasons': ['workplace'], 'observedAt': anchor['observedAt']}
    anchor['snapshotDigest'] = shared.digest_json(value)
    return value


def pending_row(value, state=0):
    return (value['id'], value['goalId'], value['operationId'],
            framed(value['goalId'], value['readId'], value['lead']['listingId']),
            state, shared.compact(value), shared.digest_json(value))


def publication_requests(s, item):
    goal, context = s['goalId'], item['pantaContextId']
    anchor, observation = item['anchor'], item['observation']
    result = {}
    def request(key, kind, value, receipt):
        identifier = item[key]
        result[identifier] = (shared.digest_json([kind, value]), receipt)
        return receipt
    def review(key, kind, value, extra=None, digest_input=None):
        digest = shared.digest_json([kind, value['requestId'], value, *(digest_input or [])])
        return request(key, kind, value, {'version': 1, 'kind': kind, 'status': 'review',
                       'reviewId': value['requestId'], 'reviewDigest': digest, 'input': value, **(extra or {})})
    def base(key):
        return {'version': 1, 'requestId': item[key], 'goalId': goal}
    def authorize(key, reviewed):
        return base(key) | {'reviewId': reviewed['reviewId'], 'reviewDigest': reviewed['reviewDigest']}
    matching = {'criteria': [{'key': 'title', 'label': 'Position', 'mode': 'required',
                               'rule': {'kind': 'metadata', 'field': 'title', 'accepted': shared.TITLE,
                                        'values': {'kind': 'choice', 'terms': [shared.TITLE], 'alternativeSeparator': None}}}],
                'selectedFacts': [], 'unknownEvidence': 'ask', 'coverage': {'headings': ['Requirements'],
                'obligationMarkers': ['required'], 'contextSentences': [], 'noRequirementsSentences': ['No requirements.']}}
    cr = review('contextReviewId', 'local_evaluation_review', base('contextReviewId') | {
        'contextId': context, 'expectedRevision': 0, 'expiresAt': item['contextExpiresAt'], 'matching': matching})
    authorization = base('contextAuthorizationId') | {'contextId': context, 'expectedRevision': 0,
                                                         'reviewId': cr['reviewId'], 'reviewDigest': cr['reviewDigest']}
    request('contextAuthorizationId', 'local_evaluation_context', authorization,
            {'version': 1, 'kind': 'local_evaluation_context', 'status': 'authorized', 'goalId': goal,
             'contextId': context, 'revision': 1, 'matching': matching, 'authorizationId': authorization['requestId'],
             'authorizedAt': NOW, 'reviewId': cr['reviewId'], 'reviewDigest': cr['reviewDigest']})
    scope = {'kind': 'local', 'contextId': context, 'expectedRevision': 1}
    ir = review('intakeReviewId', 'panta_intake_review', base('intakeReviewId') | {
        'scope': scope, 'source': anchor['reference'], 'expiresAt': item['intakeExpiresAt']}, {'anchor': anchor}, [anchor])
    occurrence = request('intakeId', 'panta_source_occurrence', authorize('intakeId', ir),
                         {'version': 1, 'kind': 'panta_source_occurrence', 'status': 'unverified', 'sourceKind': 'panta',
                          'goalId': goal, 'operationId': item['intakeId'], 'scope': scope, 'anchor': anchor,
                          'reviewId': ir['reviewId'], 'reviewDigest': ir['reviewDigest'], 'authorizedAt': NOW})
    target = [observation['sourceUrl'], observation['apiUrl'], 'lever', 'fixture', observation['identity']['postingId']]
    official_digest = shared.digest_json(['panta-official-read-v1', occurrence, *target])
    official_observation = {'version': 1, 'verificationId': observation['verificationId'], 'identity': observation['identity'],
                            'sourceUrl': target[0], 'apiUrl': target[1], 'observedAt': NOW,
                            'responseSha256': observation['responseSha256'], 'contentSha256': observation['contentSha256'],
                            'textSha256': observation['textSha256'], 'textComplete': True, 'title': shared.TITLE,
                            'organization': None, 'location': None, 'text': 'Requirements\nNo requirements.',
                            'headingSpans': [{'start': 0, 'end': 12}]}
    request('verificationId', 'panta_official_read', base('verificationId') | {'operationId': item['intakeId'],
            'reviewDigest': official_digest}, {'version': 1, 'kind': 'panta_official_read', 'status': 'verified',
            'goalId': goal, 'operationId': item['intakeId'], 'verificationId': item['verificationId'],
            'reviewDigest': official_digest, 'sourceUrl': target[0], 'apiUrl': target[1], 'authority': 'lever',
            'tenant': 'fixture', 'postingId': target[4], 'observation': official_observation,
            'applicationUrl': None, 'genericSummary': None, 'genericChannels': None})
    binding = {'goalId': goal, 'contextId': context, 'contextRevision': 1, 'operationId': item['intakeId'],
               'verificationId': item['verificationId']}
    ar = review('assessmentReviewId', 'panta_local_assessment_review', base('assessmentReviewId') | {
        'operationId': item['intakeId'], 'verificationId': item['verificationId'], 'expiresAt': item['assessmentExpiresAt']},
        {'binding': binding, 'observation': observation, 'matching': matching}, [binding, matching, observation])
    finding = {'criterion': 'Position', 'expected': shared.TITLE, 'observed': shared.TITLE,
               'origin': 'Verified official observation', 'quote': shared.TITLE, 'outcome': 'match',
               'reason': 'The confirmed evidence satisfies the criterion.', 'followUp': None}
    decision = {'assessmentId': item['assessmentId'], 'binding': binding, 'observation': observation, 'plan': matching,
                'status': 'eligible', 'rank': 0, 'findings': [{'key': 'title', 'mode': 'required', 'reason': 'match',
                'finding': finding, 'citations': [{'kind': 'source_field', 'verificationId': item['verificationId'],
                'textSha256': observation['textSha256'], 'field': 'title', 'quote': shared.TITLE}]}],
                'holds': [], 'unresolvedCitations': []}
    assessed = request('assessmentId', 'panta_local_assessment', authorize('assessmentId', ar), {
        'version': 1, 'kind': 'panta_local_assessment', 'status': 'assessed', 'reviewId': ar['reviewId'],
        'reviewDigest': ar['reviewDigest'], 'assessment': decision})
    assessment_digest = shared.digest_json(assessed)
    dr = review('adoptionReviewId', 'panta_local_adoption_review', base('adoptionReviewId') | {
        'assessmentId': item['assessmentId'], 'expiresAt': item['adoptionExpiresAt']},
        {'assessmentDigest': assessment_digest}, [assessment_digest])
    eligibility = {'goalId': goal, 'assessmentId': item['assessmentId'], 'vacancySourceIdentity': observation['identity'],
                   'observationRevision': observation, 'selectedFacts': []}
    request('adoptionId', 'panta_local_adoption', authorize('adoptionId', dr), {
        'version': 1, 'kind': 'panta_local_adoption', 'status': 'adopted', 'adoptionId': item['adoptionId'],
        'goalId': goal, 'assessmentId': item['assessmentId'], 'expiresAt': item['adoptionExpiresAt'],
        'reviewId': dr['reviewId'], 'reviewDigest': dr['reviewDigest'], 'vacancyId': item['selection']['vacancyId'],
        'selection': item['selection'], 'eligibility': eligibility})
    return result, eligibility


def chain(s):
    order = shared.fact_order(s['facts'])
    overlay = shared.expected_overlay(s)
    first = revision(s, 41, None, 1, order)
    second = revision(s, 55, first['operation'], 2, order[::-1])
    third = revision(s, 56, second['operation'], 3, order[::-1], overlay)
    fourth = revision(s, 57, third['operation'], 4, order, overlay)
    return first, second, third, fourth


def renewal_request(s, request_id, parent, child):
    return {'binding': s['binding'], 'requestId': request_id, 'parent': parent['operation'],
            'order': child['order'], 'intent': {'kind': 'reorder'}}


class PantaCvRecordsControls(unittest.TestCase):
    def failure(self):
        return self.assertRaises(shared.RecordsFailure)

    def test_seed_binds_named_distinct_anchors_to_the_exact_target_with_live_grants(self):
        original = seed()
        records.checked_seed_receipt(original, NOW)
        for mutation in ('swap', 'duplicate', 'scope', 'grant', 'new field', 'same assessment', 'source', 'letter', 'schema'):
            with self.subTest(mutation=mutation), self.failure():
                value = copy.deepcopy(original)
                if mutation == 'swap':
                    value['chosen'], value['namesake'] = value['namesake'], value['chosen']
                elif mutation == 'duplicate':
                    value['namesake'] = value['chosen']
                elif mutation == 'scope':
                    value['binding']['scope']['context']['pantaContextId'] = value['namesake']['pantaContextId']
                elif mutation == 'grant':
                    value['namesake']['assessmentExpiresAt'] = NOW - 1
                elif mutation == 'new field':
                    value['chosen']['extra'] = None
                elif mutation == 'same assessment':
                    value['namesake']['assessmentId'] = value['chosen']['assessmentId']
                elif mutation == 'source':
                    value['chosen']['observation']['sourceUrl'] = value['namesake']['observation']['sourceUrl']
                elif mutation == 'letter':
                    value['letter']['file']['fileVersionId'] = None
                else:
                    value['schema'] = 'installed-sourced-cv-seed-v1'
                records.checked_seed_receipt(value, NOW)
        with self.failure():
            records.checked_seed_receipt(original, NOW + 591)

    def test_retained_pending_record_rejoins_all_anchor_fields_and_native_hashes(self):
        s = seed()
        item = s['chosen']
        value = pending_record(item, s['goalId'])
        row = pending_row(value)
        self.assertEqual(publications.check_pending_record(row, item, s['goalId'], NOW), item['anchor'])
        for mutation in ('tombstone', 'hash', 'same-title substitute', 'changed source key', 'extra lead field', 'receipt order'):
            with self.subTest(mutation=mutation), self.failure():
                wrong = copy.deepcopy(value)
                if mutation == 'tombstone':
                    altered = pending_row(wrong, 1)
                elif mutation == 'hash':
                    altered = row[:-1] + ('0' * 64,)
                elif mutation == 'same-title substitute':
                    altered = pending_row(pending_record(s['namesake'], s['goalId']))
                elif mutation == 'changed source key':
                    wrong['lead']['sources'][0]['openKey'] = '0' * 64
                    altered = pending_row(wrong)
                elif mutation == 'extra lead field':
                    wrong['lead']['extra'] = 1
                    altered = pending_row(wrong)
                else:
                    wrong = dict(reversed(list(wrong.items())))
                    altered = pending_row(wrong)
                publications.check_pending_record(altered, item, s['goalId'], NOW)

    def test_native_publication_requests_rejoin_the_exact_context_intake_observation_and_adoption(self):
        s = seed()
        item = s['chosen']
        requests, eligibility = publication_requests(s, item)
        self.assertEqual(publications.check_publication_requests(requests, item, s['goalId'], item['anchor'], NOW), eligibility)
        for key, path in (('contextReviewId', ('input', 'expiresAt')), ('intakeId', ('scope', 'expectedRevision')),
                          ('verificationId', ('observation', 'text')), ('assessmentId', ('assessment', 'status')),
                          ('adoptionId', ('selection', 'vacancyId')), ('adoptionReviewId', ('assessmentDigest',))):
            with self.subTest(key=key), self.failure():
                changed = copy.deepcopy(requests)
                target = changed[item[key]][1]
                for name in path[:-1]:
                    target = target[name]
                target[path[-1]] = 'wrong'
                publications.check_publication_requests(changed, item, s['goalId'], item['anchor'], NOW)
        wrong = copy.deepcopy(requests)
        wrong[item['verificationId']] = ('0' * 64, wrong[item['verificationId']][1])
        with self.failure():
            publications.check_publication_requests(wrong, item, s['goalId'], item['anchor'], NOW)
        with self.failure():
            publications.check_publication_requests(requests, s['namesake'], s['goalId'], item['anchor'], NOW)

    def test_four_revisions_preserve_the_single_a2_edit_before_and_after_final_order_save(self):
        s = seed()
        revisions = chain(s)
        binding = s['binding']
        scope = binding['scope']
        with closing(sqlite3.connect(':memory:')) as db:
            db.execute('CREATE TABLE cv_drafts(id,context_key,scope_key,scope,root,head)')
            db.execute('CREATE TABLE cv_draft_revisions(operation,draft,ordinal,record)')
            db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)', (binding['draftId'], shared.digest_json(scope['context']),
                       shared.digest_json(scope), shared.compact(scope), s['root']['operationId'], revisions[-1]['operation']['operationId']))
            for version in revisions:
                db.execute('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)', (version['operation']['operationId'],
                           binding['draftId'], version['ordinal'], shared.compact(version)))
            self.assertEqual(records.check_draft(db, s, 4, revisions[-1]['operation']['operationId']), list(revisions))
            for ordinal, mutation in ((2, {'order': revisions[0]['order']}), (2, {'authoredWordingDigest': '0' * 64}),
                                      (3, {'parent': revisions[0]['operation']}), (4, {'order': revisions[2]['order']}),
                                      (4, {'authoredWordingDigest': '9' * 64})):
                with self.subTest(ordinal=ordinal, mutation=mutation):
                    good = revisions[ordinal - 1]
                    db.execute('UPDATE cv_draft_revisions SET record=? WHERE ordinal=?',
                               (shared.compact(good | mutation), ordinal))
                    with self.failure():
                        records.check_draft(db, s, 4, revisions[-1]['operation']['operationId'])
                    db.execute('UPDATE cv_draft_revisions SET record=? WHERE ordinal=?', (shared.compact(good), ordinal))
            with self.failure():
                records.check_draft(db, s, 4, revisions[2]['operation']['operationId'])

    def test_two_reorder_receipts_each_bind_the_immediate_parent_and_exact_child(self):
        s = seed()
        first, second, third, fourth = chain(s)
        for parent, child, request_id in ((first, second, uid(80)), (third, fourth, uid(81))):
            request = renewal_request(s, request_id, parent, child)
            outcome = {'state': 'committed', 'revision': child}
            records.check_order_receipt(shared.compact(request), shared.digest_json(request), shared.compact(outcome),
                                        s, parent, child, request_id)
            for change in ({'parent': fourth['operation']}, {'order': parent['order']}, {'requestId': child['operation']['operationId']}):
                altered = request | change
                with self.failure():
                    records.check_order_receipt(shared.compact(altered), shared.digest_json(altered), shared.compact(outcome),
                                                s, parent, child, request_id)
            with self.failure():
                records.check_order_receipt(shared.compact(request), shared.digest_json(request), shared.compact({'state': 'pending'}),
                                            s, parent, child, request_id)

    def test_wording_receipt_binds_a2_and_original_line_three_to_revision_three(self):
        s = seed()
        _, second, third, fourth = chain(s)
        content = 'f' * 64
        expected = {'request': {'binding': s['binding'], 'requestId': third['operation']['operationId'],
                                'parent': second['operation'], 'target': shared.wording_anchor(s), 'proposed': shared.PROPOSAL},
                    'root': s['root'], 'source': {'fact': s['facts'][0], 'originalSourceLine': 3,
                                                'originalText': shared.SENTENCE, 'effectiveText': shared.SENTENCE},
                    'actor': 'Local editor', 'candidate': third['operation'], 'contentDigest': content}
        outcome = shared.compact({'state': 'committed', 'revision': third['operation']})
        records.check_wording_receipt(shared.compact(expected), shared.digest_json(expected), outcome, s, second, third, content)
        for path, replacement in ((('request', 'parent'), fourth['operation']), (('request', 'target', 'emittedOrdinal'), 1),
                                  (('source', 'fact'), s['facts'][1]), (('source', 'originalSourceLine'), 1),
                                  (('candidate',), fourth['operation'])):
            with self.subTest(path=path), self.failure():
                changed = copy.deepcopy(expected)
                node = changed
                for key in path[:-1]:
                    node = node[key]
                node[path[-1]] = replacement
                records.check_wording_receipt(shared.compact(changed), shared.digest_json(changed), outcome, s, second, third, content)

    def test_material_eligibility_accepts_only_the_native_value_map_representations(self):
        import json
        s = seed()
        _, eligibility = publication_requests(s, s['chosen'])
        chosen = s['chosen']
        source = {'synthetic': True}
        op = s['root']
        request = {'operationId': op['operationId'], 'pantaContextId': chosen['pantaContextId'],
                   'assessmentId': chosen['assessmentId'], 'selection': chosen['selection'], 'kind': 'cv',
                   'language': 'en', 'facts': shared.expected_choices(s['facts']), 'narrative': None}
        base = {'request': request, 'eligibility': eligibility, 'source': source, 'facts': s['facts'],
                'paragraphs': shared.expected_paragraphs(s['facts'])}
        for variant in (eligibility, json.loads(json.dumps(eligibility, sort_keys=True))):
            value = base | {'eligibility': variant}
            row = (op['operationId'], s['goalId'], op['reviewDigest'], None, None, shared.compact(value))
            self.assertEqual(records.baseline_material(row, s, eligibility, source, 'cv', op), value)
        for variant in (dict(reversed(list(eligibility.items()))), eligibility | {'extra': None},
                        eligibility | {'selectedFacts': [s['facts'][0]]}):
            row = (op['operationId'], s['goalId'], op['reviewDigest'], None, None, shared.compact(base | {'eligibility': variant}))
            with self.failure():
                records.baseline_material(row, s, eligibility, source, 'cv', op)

    def test_exact_native_word_body_rejects_an_extra_paragraph_or_hidden_content(self):
        texts = [shared.TITLE, shared.SENTENCE, shared.SENTENCE, shared.SENTENCE, shared.PROPOSAL]
        start = '<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>'
        end = '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>'
        paragraphs = ''.join(f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:t xml:space="preserve">{value}</w:t></w:r></w:p>'
                             for style, value in zip(['Title', 'Normal', 'Normal', 'Normal', 'Normal'], texts))
        document = (start + paragraphs + end).encode()
        def archive(raw, extra=False):
            target = io.BytesIO()
            with zipfile.ZipFile(target, 'w') as package:
                package.writestr('[Content_Types].xml', '<types/>')
                package.writestr('_rels/.rels', '<relationships/>')
                package.writestr('word/styles.xml', '<styles/>')
                package.writestr('word/_rels/document.xml.rels', '<relationships/>')
                package.writestr('word/document.xml', raw)
                if extra:
                    package.writestr('word/header.xml', '<header/>')
            return target.getvalue()
        records.check_native_docx(archive(document), texts)
        for raw, extra in ((document.replace(b'</w:body>', b'<w:tbl><w:p><w:r><w:t>Extra</w:t></w:r></w:p></w:tbl></w:body>'), False),
                           (document.replace(b'<w:r>', b'<w:r><w:rPr><w:vanish/></w:rPr>', 1), False),
                           (document.replace(shared.PROPOSAL.encode(), shared.SENTENCE.encode()), False), (document, True)):
            with self.failure():
                records.check_native_docx(archive(raw, extra), texts)

    def test_earlier_file_claim_is_bound_to_ui_version_not_equal_bytes_under_another_identity(self):
        s = seed()
        _, _, third, fourth = chain(s)
        op, digest = third['operation'].values()
        material = (op, s['goalId'], digest, 'draft-digest', uid(90), '{}', b'docx bytes', 'b' * 64, 1)
        cv = (op, uid(90), uid(91), 'CV variant.docx', 'docx', 'document', 'b' * 64, len(b'docx bytes'), b'docx bytes', None, None)
        origin = (uid(91), 'generated', op, digest)
        claim = (op, s['binding']['draftId'], digest)
        records.check_claimed_document(claim, cv, origin, material, s, third, uid(91), len(b'docx bytes'))
        for wrong_claim, wrong_cv, wrong_origin, observed, length in (
                (claim, cv[:2] + (uid(92),) + cv[3:], origin, uid(91), len(b'docx bytes')),
                (claim, cv, origin, uid(92), len(b'docx bytes')),
                (claim, cv, origin, uid(91), len(b'docx bytes') + 1),
                ((fourth['operation']['operationId'], claim[1], claim[2]), cv, origin, uid(91), len(b'docx bytes')),
                (claim, cv, (uid(91), 'provided', None, None), uid(91), len(b'docx bytes')),
                (claim, cv[:8] + (b'evil bytes',) + cv[9:], origin, uid(91), len(b'docx bytes'))):
            with self.failure():
                records.check_claimed_document(wrong_claim, wrong_cv, wrong_origin, material, s, third, observed, length)

    def test_later_cold_snapshot_rejects_any_protected_native_store_or_file_identity_change(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name).resolve()
            for index, leaf in enumerate(records.STORES):
                path = root / leaf
                path.write_bytes(bytes([index + 1]))
                path.chmod(0o600)
            files = records.collect_snapshot(root, seed=True)
            snapshot = records.ConfirmedSnapshot(files, uid(1), uid(2), uid(3), uid(4), 12, 'a' * 64,
                                                 shared.snapshot_digest(files), shared.root_identity(root))
            self.assertEqual(records.read_history(root, snapshot), snapshot.digest)
            for leaf in ('pending-panta-sources-v2.sqlite3', 'career-documents.sqlite3'):
                path = root / leaf
                raw = path.read_bytes()
                path.write_bytes(b'changed')
                with self.failure():
                    records.read_history(root, snapshot)
                path.write_bytes(raw)
            extra = root / 'unexpected.sqlite3'
            extra.touch()
            with self.failure():
                records.collect_snapshot(root)
            extra.unlink()
            sidecar = root / 'pending-panta-sources-v2.sqlite3-wal'
            sidecar.touch()
            with self.failure():
                records.collect_snapshot(root)


if __name__ == '__main__':
    unittest.main()
