"""Controls for the private verifier; these stores are synthetic unit fixtures only."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import struct
import tempfile
import unittest
from unittest.mock import patch

from installed_inbox_receipts import (
    A, B, CRITERION, GOAL, OTHER_GOAL, ORIGIN, Check, Receipt, Receiver,
    VerificationError, canonical, decode_frame, snapshot,
)


GOAL_ID = 'a54ec522-e583-4ea6-8811-c3358874556b'
OTHER_ID = 'dde651a3-f646-4102-9fb5-543c32e4c444'
ASSESSMENT_ID = 'bb2ac43a-aad8-453b-832e-bcda6b14d3bc'
TIME = '2026-04-20T08:31:45Z'
FIRST = Receipt(A, 'b5296a35-ec6f-4bb0-901c-b85d4d7bacc1',
                '2207eb00-9e93-434e-875e-6da4d47355d9', '7219f77e-bf4b-418e-88fc-2065ecd76861')
SECOND = Receipt(B, '89ea3549-da82-4fa8-83af-58111d5b61a0',
                 '7167692a-0e91-421b-a012-37afba7d471f', '857a047b-2b55-4855-8324-5c0fa33d5429')
CHECK = Check('f1172b17-0991-401b-aff3-b478c48ac09f', SECOND.operation_id)


def frame(value):
    body = value if isinstance(value, bytes) else canonical(value)
    return struct.pack('=I', len(body)) + body


def assessment():
    source = {'goalId': GOAL_ID, 'goalTitle': GOAL, 'vacancyId': SECOND.vacancy_id,
              'listingId': B.posting_id, 'listingTitle': B.title, 'provider': 'Browser',
              'postingIndex': None, 'source': None, 'observedAt': B.observed_at,
              'lastCheckedAt': None, 'referenceState': 'attached', 'advertisedType': None,
              'browserObservation': {'operationId': SECOND.operation_id, 'payloadSha256': SECOND.digest,
                                     'commitReceiptId': SECOND.receipt_id, 'payload': B.payload}}
    import hashlib
    revision = hashlib.sha256(json.dumps(source, ensure_ascii=False,
                                        separators=(',', ':')).encode()).hexdigest()
    return {'request': {'operationId': ASSESSMENT_ID, 'draft': {'selection': {
        'goalId': GOAL_ID, 'vacancyId': SECOND.vacancy_id, 'postingIndex': None, 'revision': revision},
        'criteria': {'placement': {'wanted': CRITERION, 'evidence': {'kind': 'unknown'}},
                     'pay': None, 'office': None}}, 'interpretedAt': TIME},
        'preview': {'source': source, 'findings': [{'criterion': 'Placement type', 'expected': CRITERION,
                                                  'observed': None, 'origin': 'No confirmed evidence',
                                                  'quote': None, 'outcome': 'unknown',
                                                  'reason': 'There is no comparable confirmed evidence.',
                                                  'followUp': 'What type of placement is offered?'}],
                    'interpretedAt': TIME}, 'savedAt': TIME}


def vacancy(receipt):
    return {'id': receipt.vacancy_id, 'title': receipt.title, 'employer': None,
            'provider': 'Browser', 'observedAt': receipt.observed_at}


class ProtocolControls(unittest.TestCase):
    def test_strict_frame_and_canonical_digest(self):
        self.assertEqual(A.digest, 'a3c5a45b90dd31379afe92b2d99553819cb9e5965fcef23638c7f30b6d6708a0')
        self.assertNotEqual(A.digest, B.digest)
        self.assertEqual(A.title, B.title)
        self.assertEqual(decode_frame(frame({'a': 1})), {'a': 1})
        for malformed in (b'', frame({'a': 1}) + b'!', frame(b'{"a":1,"a":1}'),
                          frame(b'{"a":NaN}'), struct.pack('=I', 32769) + b'x'):
            with self.subTest(malformed=malformed[:12]), self.assertRaises(VerificationError):
                decode_frame(malformed)

    def test_support_is_only_the_closed_fresh_capability_and_check_matches_original(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            env = {'HOME': str(home), 'XDG_DATA_HOME': str(home / 'data'),
                   'XDG_CONFIG_HOME': str(home / 'config')}
            receiver = Receiver(home / 'kareero-listing-host', env)
            def answer(request):
                return {'version': 1, 'kind': 'LISTING_SUPPORT_RESULT', 'exchangeId': request['exchangeId'],
                        'schemaVersion': 2, 'sourceKind': 'lever-posting'}
            with patch.object(receiver, '_exchange', side_effect=answer) as wire:
                receiver.probe()
                first_request = wire.call_args.args[0]
                receiver.probe()
                self.assertNotEqual(first_request['exchangeId'], wire.call_args.args[0]['exchangeId'])
                self.assertEqual(set(first_request), {'version', 'kind', 'exchangeId'})
            for change in ({'schemaVersion': 1}, {'sourceKind': 'odoo-recruitment'},
                           {'operationId': FIRST.operation_id}, {'exchangeId': FIRST.exchange_id}, {'version': True}):
                with patch.object(receiver, '_exchange', side_effect=lambda r: answer(r) | change):
                    with self.assertRaises(VerificationError):
                        receiver.probe()
            def status(request):
                return {'version': 1, 'kind': 'STATUS_RESULT', 'exchangeId': request['exchangeId'],
                        'operationId': FIRST.operation_id, 'payloadSha256': FIRST.digest,
                        'outcome': 'RECORDED_FOR_THIS_SEND', 'commitReceiptId': FIRST.receipt_id,
                        'committedExchangeId': FIRST.exchange_id,
                        'currentSlot': {'state': 'EMPTY', 'checkedAt': TIME}}
            with patch.object(receiver, '_exchange', side_effect=status):
                checked = receiver.check(FIRST, 'EMPTY')
                self.assertEqual(checked.operation_id, FIRST.operation_id)
                self.assertNotEqual(checked.exchange_id, FIRST.exchange_id)
            for change in ({'commitReceiptId': SECOND.receipt_id}, {'committedExchangeId': SECOND.exchange_id},
                           {'payloadSha256': SECOND.digest}, {'retryExchangeId': CHECK.exchange_id},
                           {'currentSlot': {'state': 'OTHER', 'checkedAt': TIME}}):
                with patch.object(receiver, '_exchange', side_effect=lambda r: status(r) | change):
                    with self.assertRaises(VerificationError):
                        receiver.check(FIRST, 'EMPTY')


    def test_lost_submit_reply_can_only_recover_the_admitted_operation(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            env = {'HOME': str(home), 'XDG_DATA_HOME': str(home / 'data'),
                   'XDG_CONFIG_HOME': str(home / 'config')}
            receiver = Receiver(home / 'kareero-listing-host', env)
            def capability(request):
                return {'version': 1, 'kind': 'LISTING_SUPPORT_RESULT', 'exchangeId': request['exchangeId'],
                        'schemaVersion': 2, 'sourceKind': 'lever-posting'}
            with patch.object(receiver, '_exchange', side_effect=capability):
                receiver.probe()
            attempt = receiver.begin(B)
            with patch.object(receiver, '_exchange', side_effect=VerificationError('host-response-unconfirmed')) as wire:
                with self.assertRaises(VerificationError):
                    receiver.submit(attempt)
                original = wire.call_args.args[0]
                self.assertEqual(original['payload'], B.payload)
                with self.assertRaises(VerificationError):
                    receiver.submit(attempt)
                self.assertEqual(wire.call_count, 1)
            def recorded(request):
                self.assertEqual(set(request), {'version', 'kind', 'operationId', 'exchangeId', 'payloadSha256'})
                self.assertEqual(request['operationId'], original['operationId'])
                self.assertEqual(request['payloadSha256'], original['payloadSha256'])
                self.assertNotEqual(request['exchangeId'], original['exchangeId'])
                return {'version': 1, 'kind': 'STATUS_RESULT', 'exchangeId': request['exchangeId'],
                        'operationId': request['operationId'], 'payloadSha256': request['payloadSha256'],
                        'outcome': 'RECORDED_FOR_THIS_SEND', 'commitReceiptId': SECOND.receipt_id,
                        'committedExchangeId': original['exchangeId'],
                        'currentSlot': {'state': 'MATCHING_CURRENT', 'checkedAt': TIME}}
            with patch.object(receiver, '_exchange', side_effect=recorded):
                recovered = receiver.recover(attempt, 'MATCHING_CURRENT')
            self.assertEqual(recovered.operation_id, original['operationId'])
            self.assertEqual(recovered.exchange_id, original['exchangeId'])
            self.assertEqual(recovered.receipt_id, SECOND.receipt_id)
            self.assertEqual(len(receiver.checks), 1)


class ColdStoreControls(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.write('goals.sqlite3', '''CREATE TABLE goals(id TEXT, title TEXT, aim TEXT, created_at TEXT);
            PRAGMA user_version=1;''', 'INSERT INTO goals VALUES(?,?,?,?)', [
            (GOAL_ID, GOAL, None, '2026-04-20T08:00:00Z'),
            (OTHER_ID, OTHER_GOAL, None, '2026-04-20T08:01:00Z')])
        self.write('browser-listings.sqlite3', '''CREATE TABLE operations(origin TEXT, operation TEXT, digest TEXT,
            first_seen INTEGER, retry_exchange TEXT, committed_exchange TEXT, receipt TEXT);
            CREATE TABLE listings(receipt TEXT, payload BLOB, goal_id TEXT);
            CREATE TABLE exchanges(exchange TEXT, origin TEXT, operation TEXT, kind TEXT);
            PRAGMA application_id=1263095384; PRAGMA user_version=2;''', 'INSERT INTO operations VALUES(?,?,?,?,?,?,?)', [
            (ORIGIN, r.operation_id, r.digest, 1776673000, None, r.exchange_id, r.receipt_id) for r in (FIRST, SECOND)])
        self.change('browser-listings.sqlite3', 'INSERT INTO listings VALUES(?,?,?)',
                    [(r.receipt_id, canonical(r.posting.payload), GOAL_ID) for r in (FIRST, SECOND)])
        self.change('browser-listings.sqlite3', 'INSERT INTO exchanges VALUES(?,?,?,?)', [
            (r.exchange_id, ORIGIN, r.operation_id, 'SUBMIT') for r in (FIRST, SECOND)] +
            [(CHECK.exchange_id, ORIGIN, CHECK.operation_id, 'STATUS')])
        self.write('goal-vacancies.sqlite3', '''CREATE TABLE vacancies(goal_id TEXT, provider TEXT, listing_id TEXT,
            vacancy_id TEXT, checked_ns INTEGER, record TEXT);
            CREATE TABLE vacancy_assessments(operation_id TEXT, goal_id TEXT, vacancy_id TEXT, record TEXT);
            CREATE TABLE browser_assessments(operation_id TEXT, goal_id TEXT, vacancy_id TEXT, record TEXT);
            PRAGMA user_version=3; PRAGMA application_id=1263948611;''',
            'INSERT INTO browser_assessments VALUES(?,?,?,?)',
            [(ASSESSMENT_ID, GOAL_ID, SECOND.vacancy_id, json.dumps(assessment(), ensure_ascii=False, separators=(',', ':')))])
        state = {'goalId': GOAL_ID, 'revision': 2, 'context': {'note': '', 'selectedVacancyId': SECOND.vacancy_id,
                 'selectedVacancy': vacancy(SECOND)}, 'plan': [], 'events': [],
                 'vacancies': [vacancy(FIRST), vacancy(SECOND)], 'assessment': None, 'packet': None,
                 'applications': [], 'batches': [], 'turns': []}
        self.write('goal-agent.sqlite3', '''CREATE TABLE sessions(goal_id TEXT, revision INTEGER, state TEXT);
            CREATE TABLE requests(id TEXT, goal_id TEXT, digest BLOB);
            CREATE TABLE delivery_claims(delivery_key TEXT, attempt_id TEXT, goal_id TEXT);
            PRAGMA user_version=1; PRAGMA application_id=0x4b474153;''',
            'INSERT INTO sessions VALUES(?,?,?)', [(GOAL_ID, 2, json.dumps(state))])

    def write(self, name, schema, query, rows):
        with closing(sqlite3.connect(self.root / name)) as db, db:
            db.executescript(schema)
            db.executemany(query, rows)
        (self.root / name).chmod(0o600)

    def change(self, name, query, rows):
        with closing(sqlite3.connect(self.root / name)) as db, db:
            db.executemany(query, rows)

    def inspect(self):
        return snapshot(self.root, FIRST, SECOND, GOAL, OTHER_GOAL, CRITERION, checks=(CHECK,))

    def test_exact_cold_snapshot_is_independently_comparable_and_preserves_bytes(self):
        before = {p.name: p.read_bytes() for p in self.root.iterdir()}
        evidence = self.inspect()
        self.assertEqual(evidence.earlier_goal_id, GOAL_ID)
        self.assertEqual(evidence.later_goal_id, OTHER_ID)
        self.assertEqual(evidence.assessment_operation, ASSESSMENT_ID)
        self.assertEqual(evidence.assessment_time, TIME)
        self.assertEqual(evidence.selected_vacancy, SECOND.vacancy_id)
        self.assertEqual(evidence, self.inspect())
        self.assertEqual(before, {p.name: p.read_bytes() for p in self.root.iterdir()})

    def test_other_goal_or_duplicate_status_cannot_pass(self):
        self.change('browser-listings.sqlite3', 'UPDATE listings SET goal_id=? WHERE receipt=?', [(OTHER_ID, SECOND.receipt_id)])
        with self.assertRaises(VerificationError):
            self.inspect()
        self.change('browser-listings.sqlite3', 'UPDATE listings SET goal_id=? WHERE receipt=?', [(GOAL_ID, SECOND.receipt_id)])
        self.change('browser-listings.sqlite3', 'INSERT INTO exchanges VALUES(?,?,?,?)',
                    [(FIRST.receipt_id, ORIGIN, FIRST.operation_id, 'STATUS')])
        with self.assertRaises(VerificationError):
            self.inspect()

    def test_crossed_assessment_source_or_agent_selection_cannot_pass(self):
        crossed = assessment()
        crossed['preview']['source']['browserObservation']['commitReceiptId'] = FIRST.receipt_id
        self.change('goal-vacancies.sqlite3', 'UPDATE browser_assessments SET record=?', [(json.dumps(crossed),)])
        with self.assertRaises(VerificationError):
            self.inspect()
        self.change('goal-vacancies.sqlite3', 'UPDATE browser_assessments SET record=?', [(json.dumps(assessment()),)])
        with closing(sqlite3.connect(self.root / 'goal-agent.sqlite3')) as db, db:
            state = json.loads(db.execute('SELECT state FROM sessions').fetchone()[0])
        state['context']['selectedVacancyId'] = FIRST.vacancy_id
        self.change('goal-agent.sqlite3', 'UPDATE sessions SET state=?', [(json.dumps(state),)])
        with self.assertRaises(VerificationError):
            self.inspect()

    def test_application_effect_or_non_cold_store_cannot_pass(self):
        self.change('goal-agent.sqlite3', 'INSERT INTO delivery_claims VALUES(?,?,?)', [('claim', 'attempt', GOAL_ID)])
        with self.assertRaises(VerificationError):
            self.inspect()
        self.change('goal-agent.sqlite3', 'DELETE FROM delivery_claims', [()])
        (self.root / 'browser-listings.sqlite3-journal').write_bytes(b'uncertain journal')
        with self.assertRaises(VerificationError):
            self.inspect()


if __name__ == '__main__':
    unittest.main()
