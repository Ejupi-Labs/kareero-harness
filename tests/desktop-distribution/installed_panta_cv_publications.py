"""Independent decoding of the two retained native Lever Panta publications."""

from datetime import datetime, timezone

import installed_sourced_cv_records as shared
from installed_sourced_cv_records import (cold_db, compact, decode, digest_json, empty, exactly_one, fields,
                                          header, instant, native_record, ordered_observation, ordered_selection,
                                          require, rows, sha, tables, valid_hash, valid_id)


PENDING = 'pending-panta-sources-v2.sqlite3'
POSTINGS = {'chosen': '280cdf28-5512-45da-94fa-bada56fdd88f',
            'namesake': '3e4be417-5d1b-4797-a7fe-48ef6c20f5aa'}
PUBLICATION = 'panta-cv-publication'
PENDING_FAILURE = 'panta-cv-pending-source'
GRANTS = 'panta-cv-grants'
REQUESTS = 'panta-cv-publication-requests'
PUBLICATION_KEYS = ('pantaContextId', 'contextReviewId', 'contextAuthorizationId', 'contextExpiresAt',
                    'intakeId', 'intakeReviewId', 'intakeExpiresAt', 'verificationId', 'assessmentId',
                    'assessmentReviewId', 'adoptionReviewId', 'adoptionId', 'assessmentExpiresAt',
                    'adoptionExpiresAt', 'selection', 'observation', 'anchor')
REQUEST_IDS = ('contextReviewId', 'contextAuthorizationId', 'intakeReviewId', 'intakeId', 'verificationId',
               'assessmentReviewId', 'assessmentId', 'adoptionReviewId', 'adoptionId')
EXPIRIES = ('contextExpiresAt', 'intakeExpiresAt', 'assessmentExpiresAt', 'adoptionExpiresAt')
CONTENT = '<h2>Requirements</h2><p>No requirements.</p>'
TEXT = 'Requirements\nNo requirements.'


def same_record(actual, expected, reason):
    """Strictly compare JSON structure, including value types, by the expected field order."""
    if type(expected) is dict:
        require(type(actual) is dict and actual.keys() == expected.keys(), reason)
        for key in expected:
            same_record(actual[key], expected[key], reason)
    elif type(expected) is list:
        require(type(actual) is list and len(actual) == len(expected), reason)
        for child, wanted in zip(actual, expected):
            same_record(child, wanted, reason)
    else:
        require(type(actual) is type(expected) and actual == expected, reason)
    return expected


def framed_hash(*values):
    framed = b''
    for value in values:
        encoded = value.encode('utf-8')
        framed += len(encoded).to_bytes(8, 'big') + encoded
    return sha(framed)


def occurrence_url(posting, occurrence):
    return f'https://jobs.lever.co/fixture/{posting}?ref={occurrence}'


def anchor_record(item, goal, posting, now):
    """Typed PantaSource Anchor, independently tied to the pending occurrence identity."""
    value = item['anchor']
    require(valid_id(value['sourceReadId']), PENDING_FAILURE)
    occurrence = value['sourceReadId']
    source_url = occurrence_url(posting, occurrence)
    pending_id = framed_hash(goal, occurrence, 'synthetic', occurrence)
    source_key = framed_hash('posting', 'p1', 's1', source_url)
    expected = {'version': 1, 'sourceKind': 'panta',
                'reference': {'goalId': goal, 'pendingId': pending_id, 'sourceKey': source_key},
                'sourceReadId': occurrence, 'listingId': 'synthetic', 'retainedOperationId': occurrence,
                'sourceId': 's1', 'postingId': 'p1', 'sourceUrl': source_url, 'title': shared.TITLE,
                'observedAt': value['observedAt'], 'lastCheckedAt': None, 'savedState': None,
                'reasons': ['workplace'], 'snapshotDigest': value['snapshotDigest']}
    require(valid_hash(value['snapshotDigest']) and now - 600 < instant(value['observedAt']).timestamp() < now + 1,
            PENDING_FAILURE)
    return same_record(value, expected, PENDING_FAILURE)


def check_publication(item, goal, posting, now):
    fields(item, PUBLICATION_KEYS, PUBLICATION)
    identities = [item[key] for key in REQUEST_IDS] + [item['pantaContextId']]
    require(all(valid_id(value) for value in identities) and len(set(identities)) == len(identities), PUBLICATION)
    require(all(type(item[key]) is int and now < item[key] <= now + 600 for key in EXPIRIES), GRANTS)
    require(item['contextExpiresAt'] == item['assessmentExpiresAt'] == item['adoptionExpiresAt']
            and item['intakeExpiresAt'] >= item['contextExpiresAt'], GRANTS)
    anchor = anchor_record(item, goal, posting, now)
    require(anchor['sourceReadId'] not in identities, PENDING_FAILURE)
    observation = ordered_observation(item['observation'])
    observed = observation['observedAt']
    require(int(instant(anchor['observedAt']).timestamp()) <= observed <= now
            and now - 600 < observed and observed < min(item[key] for key in EXPIRIES), PUBLICATION)
    expected = {'identity': {'authority': 'lever', 'tenant': 'fixture', 'postingId': posting},
                'verificationId': item['verificationId'], 'sourceUrl': anchor['sourceUrl'],
                'apiUrl': f'https://api.lever.co/v0/postings/fixture/{posting}', 'observedAt': observed,
                'responseSha256': 'a' * 64, 'contentSha256': sha(CONTENT.encode()), 'textSha256': sha(TEXT.encode()),
                'title': shared.TITLE, 'organization': None, 'location': None}
    same_record(observation, expected, PUBLICATION)
    selection = ordered_selection(item['selection'])
    listing = digest_json(['lever', 'fixture', posting])
    require(selection['vacancyId'] == framed_hash(goal, 'official_campaign', listing)
            and selection['goalId'] == goal, PUBLICATION)
    return identities + [anchor['sourceReadId']]


def lead_record(source):
    return {'listingId': 'synthetic', 'title': shared.TITLE, 'employer': None, 'locationClass': 'unknown',
            'locationText': None, 'employmentType': None, 'jobUrl': None, 'jobOpenKey': None,
            'activeInIndex': None, 'sources': [source], 'matchedLocation': None, 'countries': []}


def pending_record(anchor, goal):
    source = {'postingId': 'p1', 'sourceId': 's1', 'sourceName': 'Synthetic source', 'sourceKind': None,
              'sourceUrl': anchor['sourceUrl'], 'openKey': anchor['reference']['sourceKey'], 'linkStatus': 'https',
              'availability': 'unknown', 'freshness': None, 'observedOpenAt': None, 'verifiedOpenAt': None,
              'lastSeenAt': None, 'publishedAt': None, 'active': None, 'sourceEnabled': True}
    return {'id': anchor['reference']['pendingId'], 'goalId': goal, 'readId': anchor['sourceReadId'],
            'operationId': anchor['retainedOperationId'], 'lead': lead_record(source), 'reasons': ['workplace'],
            'observedAt': anchor['observedAt']}


def check_pending_record(row, item, goal, now):
    posting = item['observation']['identity']['postingId']
    require(posting in POSTINGS.values(), PENDING_FAILURE)
    anchor = anchor_record(item, goal, posting, now)
    expected = pending_record(anchor, goal)
    raw_digest = digest_json(expected)
    require(anchor['snapshotDigest'] == raw_digest, PENDING_FAILURE)
    expected_hash = framed_hash(goal, anchor['sourceReadId'], 'synthetic')
    require(row == (expected['id'], goal, expected['operationId'], expected_hash, 0, compact(expected), raw_digest),
            PENDING_FAILURE)
    return anchor


def check_pending_store(files, seed, now):
    with cold_db(files[PENDING]) as db:
        header(db, 0x4b505352, (2,))
        schema = ('CREATE TABLE pending_sources(id TEXT PRIMARY KEY NOT NULL, goal_id TEXT NOT NULL, '
                  'operation_id TEXT UNIQUE NOT NULL, tuple_hash TEXT NOT NULL, state INTEGER NOT NULL '
                  'CHECK(state IN (0,1,2)), record TEXT, digest TEXT, CHECK((state=0 AND record IS NOT NULL '
                  'AND digest IS NOT NULL) OR (state IN (1,2) AND record IS NULL AND digest IS NULL))) STRICT')
        require(exactly_one(db, 'SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL') ==
                ('pending_sources', schema), PENDING_FAILURE)
        actual = rows(db, 'SELECT id,goal_id,operation_id,tuple_hash,state,record,digest FROM pending_sources', 2)
        require(len(actual) == 2, PENDING_FAILURE)
        indexed = {row[0]: row for row in actual}
        require(len(indexed) == 2, PENDING_FAILURE)
        return {name: check_pending_record(indexed[seed[name]['anchor']['reference']['pendingId']],
                                           seed[name], seed['goalId'], now) for name in POSTINGS}


def matching_plan():
    title = shared.TITLE
    return {'criteria': [{'key': 'title', 'label': 'Position', 'mode': 'required',
                          'rule': {'kind': 'metadata', 'field': 'title', 'accepted': title,
                                   'values': {'kind': 'choice', 'terms': [title], 'alternativeSeparator': None}}}],
            'selectedFacts': [], 'unknownEvidence': 'ask',
            'coverage': {'headings': ['Requirements'], 'obligationMarkers': ['required'],
                         'contextSentences': [], 'noRequirementsSentences': ['No requirements.']}}


class PublicationRequests:
    """Rebuild each native typed input and verify its complete stored outcome."""

    def __init__(self, requests, item, goal):
        self.requests = requests
        self.item = item
        self.goal = goal

    def input(self, key):
        return {'version': 1, 'requestId': self.item[key], 'goalId': self.goal}

    def check(self, key, kind, value, expected):
        identifier = self.item[key]
        require(identifier in self.requests, REQUESTS)
        stored_digest, receipt = self.requests[identifier]
        require(stored_digest == digest_json([kind, value]), REQUESTS)
        return same_record(receipt, expected, REQUESTS)

    def review(self, key, kind, value, digest_values=(), **extra):
        review_id = self.item[key]
        result = {'version': 1, 'kind': kind, 'status': 'review', 'reviewId': review_id,
                  'reviewDigest': digest_json([kind, review_id, value, *digest_values]), 'input': value, **extra}
        return self.check(key, kind, value, result)

    def approve(self, key, reviewed):
        return self.input(key) | {'reviewId': reviewed['reviewId'], 'reviewDigest': reviewed['reviewDigest']}

    def admitted_at(self, key, earliest, latest):
        require(self.item[key] in self.requests, REQUESTS)
        at = self.requests[self.item[key]][1]['authorizedAt']
        require(type(at) is int and earliest <= at <= latest, GRANTS)
        return at


def check_publication_requests(requests, item, goal, anchor, now):
    reader = PublicationRequests(requests, item, goal)
    context_id = item['pantaContextId']
    matching = matching_plan()
    plan_input = reader.input('contextReviewId') | {'contextId': context_id, 'expectedRevision': 0,
                 'expiresAt': item['contextExpiresAt'], 'matching': matching}
    context_review = reader.review('contextReviewId', 'local_evaluation_review', plan_input)
    context_input = reader.input('contextAuthorizationId') | {'contextId': context_id, 'expectedRevision': 0,
                    'reviewId': context_review['reviewId'], 'reviewDigest': context_review['reviewDigest']}
    context_at = reader.admitted_at('contextAuthorizationId', item['contextExpiresAt'] - 600, now)
    reader.check('contextAuthorizationId', 'local_evaluation_context', context_input,
                 {'version': 1, 'kind': 'local_evaluation_context', 'status': 'authorized', 'goalId': goal,
                  'contextId': context_id, 'revision': 1, 'matching': matching,
                  'authorizationId': item['contextAuthorizationId'], 'authorizedAt': context_at,
                  'reviewId': context_review['reviewId'], 'reviewDigest': context_review['reviewDigest']})

    scope = {'kind': 'local', 'contextId': context_id, 'expectedRevision': 1}
    intake_input = reader.input('intakeReviewId') | {'scope': scope, 'source': anchor['reference'],
                   'expiresAt': item['intakeExpiresAt']}
    intake_review = reader.review('intakeReviewId', 'panta_intake_review', intake_input, (anchor,), anchor=anchor)
    source_at = int(instant(anchor['observedAt']).timestamp())
    require(context_at <= source_at, GRANTS)
    intake_at = reader.admitted_at('intakeId', max(source_at, item['intakeExpiresAt'] - 600), now)
    occurrence = reader.check('intakeId', 'panta_source_occurrence', reader.approve('intakeId', intake_review),
                              {'version': 1, 'kind': 'panta_source_occurrence', 'status': 'unverified', 'sourceKind': 'panta',
                               'goalId': goal, 'operationId': item['intakeId'], 'scope': scope, 'anchor': anchor,
                               'reviewId': intake_review['reviewId'], 'reviewDigest': intake_review['reviewDigest'],
                               'authorizedAt': intake_at})

    observation = ordered_observation(item['observation'])
    identity = observation['identity']
    target = [observation['sourceUrl'], observation['apiUrl'], identity['authority'], identity['tenant'], identity['postingId']]
    require(intake_at <= observation['observedAt'] <= now, GRANTS)
    review_digest = digest_json(['panta-official-read-v1', occurrence, *target])
    official_input = reader.input('verificationId') | {'operationId': item['intakeId'], 'reviewDigest': review_digest}
    official_observation = {'version': 1, 'verificationId': observation['verificationId'], 'identity': identity,
                            'sourceUrl': target[0], 'apiUrl': target[1], 'observedAt': observation['observedAt'],
                            'responseSha256': observation['responseSha256'], 'contentSha256': observation['contentSha256'],
                            'textSha256': observation['textSha256'], 'textComplete': True, 'title': shared.TITLE,
                            'organization': None, 'location': None, 'text': TEXT,
                            'headingSpans': [{'start': 0, 'end': len('Requirements')}]}
    reader.check('verificationId', 'panta_official_read', official_input,
                 {'version': 1, 'kind': 'panta_official_read', 'status': 'verified', 'goalId': goal,
                  'operationId': item['intakeId'], 'verificationId': item['verificationId'], 'reviewDigest': review_digest,
                  'sourceUrl': target[0], 'apiUrl': target[1], 'authority': target[2], 'tenant': target[3], 'postingId': target[4],
                  'observation': official_observation, 'applicationUrl': None, 'genericSummary': None, 'genericChannels': None})

    binding = {'goalId': goal, 'contextId': context_id, 'contextRevision': 1, 'operationId': item['intakeId'],
               'verificationId': item['verificationId']}
    assessment_input = reader.input('assessmentReviewId') | {'operationId': item['intakeId'],
                       'verificationId': item['verificationId'], 'expiresAt': item['assessmentExpiresAt']}
    assessment_review = reader.review('assessmentReviewId', 'panta_local_assessment_review', assessment_input,
                                      (binding, matching, observation), binding=binding, observation=observation, matching=matching)
    finding = {'criterion': 'Position', 'expected': shared.TITLE, 'observed': shared.TITLE,
               'origin': 'Verified official observation', 'quote': shared.TITLE, 'outcome': 'match',
               'reason': 'The confirmed evidence satisfies the criterion.', 'followUp': None}
    citation = {'kind': 'source_field', 'verificationId': observation['verificationId'], 'textSha256': observation['textSha256'],
                'field': 'title', 'quote': shared.TITLE}
    decision = {'assessmentId': item['assessmentId'], 'binding': binding, 'observation': observation, 'plan': matching,
                'status': 'eligible', 'rank': 0, 'findings': [{'key': 'title', 'mode': 'required', 'reason': 'match',
                'finding': finding, 'citations': [citation]}], 'holds': [], 'unresolvedCitations': []}
    assessed = reader.check('assessmentId', 'panta_local_assessment', reader.approve('assessmentId', assessment_review),
                            {'version': 1, 'kind': 'panta_local_assessment', 'status': 'assessed',
                             'reviewId': assessment_review['reviewId'], 'reviewDigest': assessment_review['reviewDigest'],
                             'assessment': decision})
    assessment_digest = digest_json(assessed)
    adoption_input = reader.input('adoptionReviewId') | {'assessmentId': item['assessmentId'], 'expiresAt': item['adoptionExpiresAt']}
    adoption_review = reader.review('adoptionReviewId', 'panta_local_adoption_review', adoption_input,
                                    (assessment_digest,), assessmentDigest=assessment_digest)
    eligibility = {'goalId': goal, 'assessmentId': item['assessmentId'], 'vacancySourceIdentity': identity,
                   'observationRevision': observation, 'selectedFacts': []}
    reader.check('adoptionId', 'panta_local_adoption', reader.approve('adoptionId', adoption_review),
                 {'version': 1, 'kind': 'panta_local_adoption', 'status': 'adopted', 'adoptionId': item['adoptionId'],
                  'goalId': goal, 'assessmentId': item['assessmentId'], 'expiresAt': item['adoptionExpiresAt'],
                  'reviewId': adoption_review['reviewId'], 'reviewDigest': adoption_review['reviewDigest'],
                  'vacancyId': item['selection']['vacancyId'], 'selection': ordered_selection(item['selection']),
                  'eligibility': eligibility})
    return eligibility


def schema_objects(db, expected):
    actual = set(rows(db, "SELECT type,name FROM sqlite_schema WHERE sql IS NOT NULL AND substr(name,1,7) != 'sqlite_'"))
    require(actual == expected, 'sourced-cv-schema')


def check_adopted_vacancies(files, seed):
    with cold_db(files['goal-vacancies.sqlite3']) as db:
        # The native Panta adoption writes only the core official-vacancy store.
        header(db, 0x4b565343, (1,))
        tables(db, ('vacancies',))
        schema_objects(db, {('table', 'vacancies'), ('index', 'goal_vacancies_by_check')})
        actual = rows(db, 'SELECT goal_id,provider,listing_id,vacancy_id,checked_ns,record FROM vacancies', 2)
        require(len(actual) == 2, PUBLICATION)
        evidence = {}
        for name, posting in POSTINGS.items():
            item = seed[name]
            observation = ordered_observation(item['observation'])
            identity = observation['identity']
            listing = digest_json(['lever', 'fixture', posting])
            vacancy = framed_hash(seed['goalId'], 'official_campaign', listing)
            checked = observation['observedAt'] * 1_000_000_000
            matches = [row for row in actual if row[:5] == (seed['goalId'], 'official_campaign', listing, vacancy, checked)]
            require(len(matches) == 1, PUBLICATION)
            raw = matches[0][5]
            saved = decode(raw)
            source = shared.check_saved_publication(saved, item, seed['goalId'], listing, vacancy)
            at = datetime.fromtimestamp(observation['observedAt'], timezone.utc).isoformat(timespec='seconds').replace('+00:00', 'Z')
            lead = {'listingId': listing, 'title': shared.TITLE, 'employer': None, 'locationClass': 'unknown',
                    'locationText': None, 'employmentType': None, 'jobUrl': observation['sourceUrl'], 'jobOpenKey': None,
                    'activeInIndex': None, 'sources': [source['source']], 'matchedLocation': None, 'countries': []}
            official = identity | {key: observation[key] for key in ('verificationId', 'responseSha256', 'contentSha256', 'textSha256')}
            expected = {'goalId': seed['goalId'], 'vacancyId': vacancy, 'provider': 'official_campaign', 'lead': lead,
                        'observedAt': at, 'lastCheckedAt': at, 'state': 'observed', 'lastCheckErrorCode': None,
                        'previousObservation': None, 'officialSource': official}
            native_record(raw, expected)
            evidence[name] = source
        return evidence['chosen']


def check_publications(files, seed, now):
    anchors = check_pending_store(files, seed, now)
    with cold_db(files['campaigns.sqlite3']) as db:
        header(db, 1263752014, (1,))
        names = {'campaigns', 'reviews', 'requests', 'attempts'}
        tables(db, names)
        schema_objects(db, {('table', name) for name in names} | {('index', 'open_attempts')})
        for table in ('campaigns', 'reviews', 'attempts'):
            empty(db, table)
        all_requests = rows(db, 'SELECT id,digest,receipt FROM requests', 18)
        expected_ids = {seed[name][key] for name in POSTINGS for key in REQUEST_IDS}
        require(len(all_requests) == 18 and {row[0] for row in all_requests} == expected_ids, REQUESTS)
        requests = {key: (digest, decode(raw)) for key, digest, raw in all_requests}
        checked = {name: check_publication_requests(requests, seed[name], seed['goalId'], anchors[name], now)
                   for name in POSTINGS}
    return checked['chosen'], check_adopted_vacancies(files, seed)
