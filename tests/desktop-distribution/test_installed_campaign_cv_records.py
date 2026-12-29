"""Independent input and custody refusals for the installed Campaign journey."""

import sys
import unittest
import json
import hashlib
import sqlite3
from contextlib import closing

if sys.platform == "linux":
    import installed_campaign_cv_records as cv


GOAL = "84f51923-b705-4b1f-adc2-a608d8746509"
CAMPAIGN = "9140e722-d78f-4f20-bc61-7fb30d882f39"
ASSESSMENT = "260e7144-fd16-4f72-9d26-e90865ad5c55"
VERIFICATION = "b10b4c85-1442-4c75-b93f-11fcb867492b"
OPERATION = '9ea619f9-c056-43b0-b252-659e449aca59'
REVIEW = '1c2b5389-dd41-4f3d-af00-299507eeb533'
AUTHORIZATION = '779df30d-7fec-4089-ad66-cd90b8ba8daa'


def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':'))


def digest(value):
    return hashlib.sha256(encoded(value).encode()).hexdigest()


def source_requests():
    receipt = source()
    matching = {'criteria': [{'key': 'title', 'label': 'Position', 'mode': 'required',
                              'rule': {'kind': 'metadata', 'field': 'title', 'accepted': 'Synthetic warehouse role',
                                       'values': {'kind': 'choice', 'terms': ['Synthetic warehouse role'], 'alternativeSeparator': None}}}],
                'selectedFacts': [], 'unknownEvidence': 'ask', 'coverage': {'headings': ['Requirements'],
                 'obligationMarkers': ['required'], 'contextSentences': [], 'noRequirementsSentences': ['No requirements.']}}
    plan = {'goalId': GOAL, 'connectionId': 'a57f1bdd-4963-4ad9-883b-a396d42a0af6',
            'connectionGeneration': 'f8a7f953-fe79-4dde-9c52-76c94c192d9d', 'query': 'warehouse',
            'allowedDomains': ['boards.greenhouse.io'], 'maxCandidates': 2, 'intervalMinutes': 15,
            'maxRuns': 1, 'expiresAt': 1200, 'matching': matching}
    review_digest = digest(['review', CAMPAIGN, 0, plan])
    approval = digest([cv.SOURCE_URL, ['boards.greenhouse.io', 'boards-api.greenhouse.io']])
    admission = digest(['campaign-publication-producer-v1', CAMPAIGN, OPERATION, VERIFICATION, cv.SOURCE_URL, approval, 'greenhouse'])
    assessment_input = {'version': 1, 'requestId': ASSESSMENT, 'campaignId': CAMPAIGN, 'expectedRevision': 1,
                        'operationId': OPERATION, 'verificationId': VERIFICATION, 'proposedQuotes': []}
    finding = {'criterion': 'Position', 'expected': cv.ROLE, 'observed': cv.ROLE, 'origin': 'Verified official observation',
               'quote': cv.ROLE, 'outcome': 'match', 'reason': 'The confirmed evidence satisfies the criterion.', 'followUp': None}
    citation = {'kind': 'source_field', 'verificationId': VERIFICATION, 'textSha256': '4' * 64, 'field': 'title', 'quote': cv.ROLE}
    decision = {'assessmentId': ASSESSMENT, 'binding': {'campaignId': CAMPAIGN, 'revision': 1, 'goalId': GOAL,
                 'operationId': OPERATION, 'verificationId': VERIFICATION}, 'observation': receipt['observation'],
                'plan': matching, 'status': 'eligible', 'rank': 0, 'findings': [{'key': 'title', 'mode': 'required',
                 'reason': 'match', 'finding': finding, 'citations': [citation]}], 'holds': [], 'unresolvedCitations': []}
    rows = [(REVIEW, review_digest, {'version': 1, 'status': 'review', 'campaignId': CAMPAIGN, 'revision': 0,
             'reviewDigest': review_digest, 'plan': plan, 'effectiveSearchBudget': {'maxWebCalls': 1, 'maxOutputTokens': 2048}}),
            (AUTHORIZATION, digest(['authorize', CAMPAIGN, 0, review_digest]), {'version': 1, 'status': 'authorized',
             'campaignId': CAMPAIGN, 'revision': 1, 'nextDue': 540}),
            (ASSESSMENT, digest(['assess_vacancy', assessment_input]), {'version': 1, 'kind': 'vacancy_assessment', 'assessment': decision}),
            (f'campaign-publication-producer:{OPERATION}:0', admission, {'verificationId': VERIFICATION, 'sourceUrl': cv.SOURCE_URL,
             'approval': approval, 'route': 'greenhouse', 'admissionDigest': admission})]
    return receipt, plan, rows


def source():
    return {"schema": "installed-campaign-source-input-v1", "goalId": GOAL,
            "campaignId": CAMPAIGN, "assessmentId": ASSESSMENT, "validUntil": 1200,
            "selection": {"goalId": GOAL, "vacancyId": "1" * 64, "postingIndex": 0, "revision": "2" * 64},
            "observation": {"identity": {"authority": "greenhouse", "tenant": "synthetic", "postingId": "42"},
                            "verificationId": VERIFICATION, "sourceUrl": "https://boards.greenhouse.io/synthetic/jobs/42",
                            "apiUrl": "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/42", "observedAt": 541,
                            "responseSha256": "d" * 64, "contentSha256": "3" * 64, "textSha256": "4" * 64,
                            "title": "Synthetic warehouse role", "organization": None, "location": None}}


@unittest.skipUnless(sys.platform == "linux", "The installed observer uses native Linux witnesses.")
class SourceInputs(unittest.TestCase):
    def test_validate_the_closed_source_receipt(self):
        value = source()
        scope = cv.source_scope(value, GOAL, 600)
        self.assertEqual(scope, {"context": {"campaignId": CAMPAIGN, "assessmentId": ASSESSMENT,
                                              "selection": value["selection"]}, "publication": value["observation"]})

    def test_refuse_substituted_or_extended_source_receipts(self):
        cases = []
        for field in source():
            candidate = source()
            del candidate[field]
            cases.append(candidate)
        for path, replacement in ((('goalId',), CAMPAIGN), (('campaignId',), GOAL),
                                  (('selection', 'goalId'), CAMPAIGN), (('selection', 'postingIndex'), False),
                                  (('observation', 'identity', 'postingId'), '43'),
                                  (('observation', 'sourceUrl'), 'https://boards.greenhouse.io/synthetic/jobs/43'),
                                  (('observation', 'responseSha256'), 'x' * 64), (('validUntil',), 600)):
            candidate = source()
            parent = candidate
            for name in path[:-1]:
                parent = parent[name]
            parent[path[-1]] = replacement
            cases.append(candidate)
        for path in ((), ('selection',), ('observation',), ('observation', 'identity')):
            candidate = source()
            parent = candidate
            for name in path:
                parent = parent[name]
            parent['unexpected'] = True
            cases.append(candidate)
        for candidate in cases:
            with self.subTest(candidate=candidate), self.assertRaises(cv.observe.Refusal):
                cv.source_scope(candidate, GOAL, 600)

    def test_only_the_two_native_source_leaves_may_appear(self):
        root = cv.observe.Entry(True, 1, 1, 0o700, 2, 0, '', (1, b'root'))
        material = cv.observe.Entry(False, 1, 2, 0o600, 1, 1, 'a' * 64, (1, b'materials'))
        campaign = material._replace(inode=3, handle=(1, b'campaign'))
        vacancy = material._replace(inode=4, handle=(1, b'vacancy'))
        before = {cv.observe.WORKSPACE: root, cv.observe.MATERIALS: material}
        after = dict(before, **{cv.observe.WORKSPACE + '/campaigns.sqlite3': campaign,
                                cv.observe.WORKSPACE + '/goal-vacancies.sqlite3': vacancy})
        cv.source_effects(before, after)
        for changed in (dict(after, **{cv.observe.MATERIALS: material._replace(sha256='b' * 64)}),
                        dict(after, **{cv.observe.WORKSPACE + '/injected': vacancy}),
                        dict(after, **{cv.observe.WORKSPACE: root._replace(inode=20)})):
            with self.assertRaises(cv.observe.Refusal):
                cv.source_effects(before, changed)
        missing = dict(after)
        del missing[cv.observe.WORKSPACE + '/goal-vacancies.sqlite3']
        with self.assertRaises(cv.observe.Refusal):
            cv.source_effects(before, missing)

    def test_exact_saved_document_relationship(self):
        payload = b'synthetic Word fixture'
        document = cv.observe.Document(CAMPAIGN, ASSESSMENT, VERIFICATION, 'CV variant.docx', 'docx', 'document',
                                       cv.observe.digest(payload), len(payload), payload, None, None)
        cv.single_document(document, VERIFICATION, len(payload))
        for changed in (document._replace(version=GOAL), document._replace(content=b'forged'),
                        document._replace(duplicate_of=GOAL), document._replace(filename='Cover letter.docx')):
            with self.assertRaises(cv.observe.Refusal):
                cv.single_document(changed, VERIFICATION, len(payload))

    def test_require_the_four_original_campaign_requests_and_their_exact_hashes(self):
        receipt, plan, rows = source_requests()
        def verify(records):
            cv.verify_requests([(key, value, encoded(record)) for key, value, record in records], receipt, plan, OPERATION, 540)
        verify(rows)
        with self.assertRaises(cv.observe.Refusal):
            verify(rows + [('unrelated', 'a' * 64, {'kind': 'unrelated'})])
        for index in range(len(rows)):
            changed = list(rows)
            key, _, record = changed[index]
            changed[index] = (key, 'a' * 64, record)
            with self.assertRaises(cv.observe.Refusal):
                verify(changed)
            changed = list(rows)
            changed[index] = (key, rows[index][1], dict(record, unrelated=True))
            with self.assertRaises(cv.observe.Refusal):
                verify(changed)
        changed = list(rows)
        key, value, record = changed[-1]
        changed[-1] = (key.replace(OPERATION, GOAL), value, record)
        with self.assertRaises(cv.observe.Refusal):
            verify(changed)

    def test_closed_campaign_fixture_schema_refuses_a_second_table(self):
        with closing(sqlite3.connect(':memory:')) as db:
            db.executescript('''
                CREATE TABLE campaigns(id TEXT PRIMARY KEY, revision INTEGER NOT NULL, plan TEXT NOT NULL, next_due INTEGER NOT NULL, used INTEGER NOT NULL CHECK(used >= 0)) STRICT;
                CREATE TABLE reviews(digest TEXT PRIMARY KEY, campaign TEXT NOT NULL, revision INTEGER NOT NULL, plan TEXT NOT NULL) STRICT;
                CREATE TABLE requests(id TEXT PRIMARY KEY, digest TEXT NOT NULL, receipt TEXT NOT NULL) STRICT;
                CREATE TABLE attempts(id TEXT PRIMARY KEY, campaign TEXT NOT NULL REFERENCES campaigns(id), revision INTEGER NOT NULL, due INTEGER NOT NULL, started INTEGER NOT NULL, status TEXT NOT NULL CHECK(status IN ('claimed', 'completed', 'unavailable', 'invalid_response', 'uncertain')), evidence TEXT NOT NULL, UNIQUE(campaign, revision, due)) STRICT;
                CREATE INDEX open_attempts ON attempts(campaign) WHERE status IN ('claimed', 'uncertain');
                PRAGMA application_id=1263752014; PRAGMA user_version=1;
            ''')
            cv.verify_campaign_schema(db)
            db.execute('CREATE TABLE unrelated (id TEXT)')
            with self.assertRaises(cv.observe.Refusal):
                cv.verify_campaign_schema(db)


if __name__ == '__main__':
    unittest.main()
