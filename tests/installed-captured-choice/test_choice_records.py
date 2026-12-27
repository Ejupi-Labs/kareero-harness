"""Offline cold SQLite controls for the installed captured application choice."""

from contextlib import closing, contextmanager
import copy
from dataclasses import dataclass
from pathlib import Path
import sqlite3
import tempfile
import unittest

import choice_records as records
import installed_inbox_receipts as inbox
from installed_capture_records import CONTRIBUTION, MOTIVATION, SOURCE


def uid(number):
    return f'00000000-0000-4000-8000-{number:012x}'


def at(minutes, seconds=0):
    return f'2026-04-20T08:{minutes:02}:{seconds:02}.123Z'


@dataclass(frozen=True)
class Posting:
    observed_at: str
    title = inbox.TITLE
    posting_id = '1'
    url = 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1'

    @property
    def payload(self):
        return {'employer': None, 'excerpt': None, 'observedAt': self.observed_at, 'schemaVersion': 1,
                'source': {'kind': 'odoo-recruitment', 'listingId': '1', 'origin': 'http://127.0.0.1:18669',
                           'originalUrl': self.url}, 'title': self.title}

    @property
    def digest(self):
        return inbox.sha(inbox.canonical(self.payload))


class Profile:
    def __init__(self, root):
        self.root = root
        self.first = inbox.Receipt(Posting('2026-04-20T08:30:45.123Z'), uid(1), uid(2), uid(3))
        self.second = inbox.Receipt(Posting('2026-04-20T08:31:45.123Z'), uid(4), uid(5), uid(6))
        self.checks = tuple(inbox.Check(uid(offset), target.operation_id) for offset, target in
                            enumerate((self.first, self.first, self.second, self.second), 7))
        self.goal, self.other = uid(20), uid(21)
        self.fact_id = uid(22)
        self.assessment_at = at(39)
        self.first_at = at(40)
        self.second_at = at(44)
        self.fact = {'id': self.fact_id, 'kind': 'project', 'contribution': CONTRIBUTION, 'source': SOURCE,
                     'revision': self.fact_id, 'confirmedAt': at(33)}
        self.source = {
            'goalId': self.goal, 'goalTitle': inbox.GOAL, 'vacancyId': self.second.vacancy_id, 'listingId': '1',
            'listingTitle': inbox.TITLE, 'provider': 'Browser', 'postingIndex': None, 'source': None,
            'observedAt': self.second.observed_at, 'lastCheckedAt': None, 'referenceState': 'attached',
            'advertisedType': None, 'browserObservation': {'operationId': self.second.operation_id,
                'payloadSha256': self.second.digest, 'commitReceiptId': self.second.receipt_id,
                'payload': self.second.posting.payload},
        }
        self.selection = {'goalId': self.goal, 'vacancyId': self.second.vacancy_id, 'postingIndex': None,
                          'revision': inbox.sha(inbox.encoded(self.source))}
        self.create_original()

    @contextmanager
    def db(self, leaf):
        path = self.root / leaf
        with closing(sqlite3.connect(path)) as db, db:
            path.chmod(0o600)
            yield db

    def execute(self, leaf, sql, args=()):
        with self.db(leaf) as db:
            db.execute(sql, args)

    def packet(self, ordinal):
        draft = {'selection': self.selection, 'baseVersion': ordinal - 1, 'name': '', 'contact': '',
                 'narrative': (MOTIVATION, 'I want to bring my sample tracking experience to this role.')[ordinal - 1],
                 'narrativeApproved': True, 'facts': [{'id': self.fact_id, 'revision': self.fact_id,
                     'cv': CONTRIBUTION, 'letter': CONTRIBUTION, 'wordingApproved': True}]}
        documents = {'cv': [{'style': 'title', 'text': 'Curriculum vitae'},
                            {'style': 'heading', 'text': inbox.TITLE},
                            {'style': 'heading', 'text': 'Project'}, {'style': 'body', 'text': CONTRIBUTION}],
                     'letter': [{'style': 'title', 'text': 'Application for ' + inbox.TITLE},
                                {'style': 'body', 'text': 'Dear hiring team,'},
                                {'style': 'body', 'text': draft['narrative']},
                                {'style': 'body', 'text': CONTRIBUTION},
                                {'style': 'body', 'text': 'Thank you for considering my application.'}]}
        reviewed = {'draft': draft, 'source': self.source, 'facts': [self.fact],
                    'reviewedAt': (at(39, 30), at(43))[ordinal - 1], 'documents': documents}
        return {'operation': {'goalId': self.goal, 'vacancyId': self.second.vacancy_id,
                              'operationId': uid(30 + ordinal), 'digest': inbox.sha(inbox.encoded(reviewed))},
                'version': ordinal, 'savedAt': (self.first_at, self.second_at)[ordinal - 1], 'reviewed': reviewed}

    def write_packet(self, value):
        operation = value['operation']
        self.execute(records.PACKETS, 'INSERT INTO packet_versions VALUES(?,?,?,?,?)',
                     (operation['operationId'], operation['goalId'], operation['vacancyId'], value['version'],
                      inbox.encoded(value).decode()))

    def create_original(self):
        with self.db('goals.sqlite3') as db:
            db.executescript('PRAGMA user_version=1; CREATE TABLE goals(id TEXT PRIMARY KEY NOT NULL,title TEXT NOT NULL,'
                             'aim TEXT,created_at TEXT NOT NULL);')
            db.executemany('INSERT INTO goals VALUES(?,?,?,?)', ((self.goal, inbox.GOAL, None, at(34)),
                                                                (self.other, inbox.OTHER_GOAL, None, at(35))))
        with self.db('career-profile.sqlite3') as db:
            db.executescript('PRAGMA user_version=1; CREATE TABLE profile_facts(id TEXT PRIMARY KEY NOT NULL,kind TEXT '
                             'NOT NULL,contribution TEXT NOT NULL,source TEXT NOT NULL,revision TEXT NOT NULL,confirmed_at '
                             'TEXT NOT NULL); CREATE TABLE profile_receipts(request_id TEXT PRIMARY KEY NOT NULL,'
                             'fact_id TEXT NOT NULL,base_revision TEXT,result_revision TEXT NOT NULL,confirmed_at TEXT '
                             'NOT NULL,payload_digest BLOB NOT NULL);')
            db.execute('INSERT INTO profile_facts VALUES(?,?,?,?,?,?)', tuple(self.fact.values()))
            material = b'kareero-profile-fact-v1\0'
            for value in ('project', CONTRIBUTION, SOURCE):
                piece = value.encode()
                material += len(piece).to_bytes(8, 'big') + piece
            db.execute('INSERT INTO profile_receipts VALUES(?,?,?,?,?,?)',
                       (self.fact_id, self.fact_id, None, self.fact_id, self.fact['confirmedAt'],
                        bytes.fromhex(inbox.sha(material))))
        with self.db(inbox.INBOX) as db:
            db.executescript("""
                PRAGMA application_id=1263095384;
                PRAGMA user_version=1;
                CREATE TABLE operations(origin TEXT NOT NULL,operation TEXT NOT NULL,digest TEXT NOT NULL,
                    first_seen INTEGER NOT NULL,retry_exchange TEXT,committed_exchange TEXT,receipt TEXT UNIQUE,
                    CHECK ((committed_exchange IS NULL) = (receipt IS NULL)),
                    CHECK (receipt IS NULL OR retry_exchange IS NULL),PRIMARY KEY(origin,operation)) STRICT;
                CREATE TABLE listings(receipt TEXT PRIMARY KEY NOT NULL REFERENCES operations(receipt),
                    payload BLOB NOT NULL,goal_id TEXT) STRICT;
                CREATE UNIQUE INDEX one_pending ON listings((1)) WHERE goal_id IS NULL;
                CREATE TABLE exchanges(exchange TEXT PRIMARY KEY NOT NULL,origin TEXT NOT NULL,operation TEXT NOT NULL,
                    kind TEXT NOT NULL CHECK(kind IN ('SUBMIT','STATUS','GRANT'))) STRICT;
            """)
            for item in (self.first, self.second):
                db.execute('INSERT INTO operations VALUES(?,?,?,?,?,?,?)',
                           (inbox.ORIGIN, item.operation_id, item.digest, 1776675000, None, item.exchange_id, item.receipt_id))
                db.execute('INSERT INTO listings VALUES(?,?,?)',
                           (item.receipt_id, inbox.canonical(item.posting.payload), self.goal))
                db.execute('INSERT INTO exchanges VALUES(?,?,?,?)',
                           (item.exchange_id, inbox.ORIGIN, item.operation_id, 'SUBMIT'))
            db.executemany('INSERT INTO exchanges VALUES(?,?,?,?)',
                           ((item.exchange_id, inbox.ORIGIN, item.operation_id, 'STATUS') for item in self.checks))
        with self.db('goal-vacancies.sqlite3') as db:
            db.executescript("""
                PRAGMA application_id=0x4b565343;
                PRAGMA user_version=3;
                CREATE TABLE vacancies(goal_id TEXT NOT NULL,provider TEXT NOT NULL,listing_id TEXT NOT NULL,
                    vacancy_id TEXT NOT NULL UNIQUE,checked_ns INTEGER NOT NULL,record TEXT NOT NULL,
                    PRIMARY KEY(goal_id,provider,listing_id)) STRICT;
                CREATE INDEX goal_vacancies_by_check ON vacancies(goal_id, checked_ns DESC, vacancy_id);
                CREATE TABLE vacancy_assessments(operation_id TEXT PRIMARY KEY NOT NULL,goal_id TEXT NOT NULL,
                    vacancy_id TEXT NOT NULL REFERENCES vacancies(vacancy_id),record TEXT NOT NULL) STRICT;
                CREATE TABLE browser_assessments(operation_id TEXT PRIMARY KEY NOT NULL,goal_id TEXT NOT NULL,
                    vacancy_id TEXT NOT NULL,record TEXT NOT NULL) STRICT;
            """)
            finding = {'criterion': 'Placement type', 'expected': inbox.CRITERION, 'observed': None,
                       'origin': 'No confirmed evidence', 'quote': None, 'outcome': 'unknown',
                       'reason': 'There is no comparable confirmed evidence.',
                       'followUp': 'What type of placement is offered?'}
            draft = {'selection': self.selection, 'criteria': {
                'placement': {'wanted': inbox.CRITERION, 'evidence': {'kind': 'unknown'}}, 'pay': None, 'office': None}}
            value = {'request': {'operationId': uid(23), 'draft': draft, 'interpretedAt': at(38)},
                     'preview': {'source': self.source, 'findings': [finding], 'interpretedAt': at(38)},
                     'savedAt': self.assessment_at}
            db.execute('INSERT INTO browser_assessments VALUES(?,?,?,?)',
                       (uid(23), self.goal, self.second.vacancy_id, inbox.encoded(value).decode()))
        with self.db(records.PACKETS) as db:
            db.executescript("""
                PRAGMA application_id=0x4b504b54;
                PRAGMA user_version=1;
                CREATE TABLE packet_versions(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,
                    vacancy TEXT NOT NULL,version INTEGER NOT NULL CHECK(version>0),record TEXT NOT NULL,
                    UNIQUE(goal,vacancy,version)) STRICT;
            """)
        self.write_packet(self.packet(1))

    def select_v2(self, modify=None, *, omit_request=False):
        self.write_packet(self.packet(2))
        with self.db(records.AGENT) as db:
            db.executescript("""
                PRAGMA application_id=0x4b474153;
                PRAGMA user_version=1;
                CREATE TABLE sessions(goal_id TEXT PRIMARY KEY NOT NULL,revision INTEGER NOT NULL CHECK(revision>0),
                    state TEXT NOT NULL) STRICT;
                CREATE TABLE requests(id TEXT PRIMARY KEY NOT NULL,goal_id TEXT NOT NULL REFERENCES sessions(goal_id),
                    digest BLOB NOT NULL CHECK(length(digest)=32)) STRICT;
                CREATE TABLE delivery_claims(delivery_key TEXT PRIMARY KEY NOT NULL,attempt_id TEXT NOT NULL UNIQUE,
                    goal_id TEXT NOT NULL REFERENCES sessions(goal_id)) STRICT;
            """)
            vacancy = inbox.vacancy_summary(self.second)
            events = (
                ('vacancies_searched', 'The search covered saved vacancies for this goal.', at(41)),
                ('vacancy_selected', 'Kareero joined a saved vacancy and its source to this goal.', at(42)),
                ('packet_selected', 'Kareero bound the exact saved packet version.', at(45)),
            )
            state = {'goalId': self.goal, 'revision': 3,
                     'context': {'note': '', 'selectedVacancyId': vacancy['id'], 'selectedVacancy': vacancy},
                     'plan': [], 'events': [{'id': uid(50 + i), 'kind': kind, 'detail': detail, 'createdAt': time}
                                            for i, (kind, detail, time) in enumerate(events)],
                     'vacancies': [vacancy, inbox.vacancy_summary(self.first)], 'assessment': None,
                     'packet': {'vacancyId': vacancy['id'], 'operationId': uid(32), 'version': 2,
                                'facts': [{'id': self.fact_id, 'revision': self.fact_id}], 'draft': None},
                     'applications': [], 'batches': [], 'turns': []}
            if modify:
                modify(state)
            db.execute('INSERT INTO sessions VALUES(?,?,?)', (self.goal, 3, inbox.encoded(state).decode()))
            actions = ({'kind': 'search_saved_vacancies', 'terms': inbox.SEARCH},
                       {'kind': 'record_vacancy_search', 'vacancyId': vacancy['id']},
                       {'kind': 'use_reviewed_packet', 'vacancyId': vacancy['id'], 'packetOperationId': uid(32)})
            for index, action in enumerate(actions[:2] if omit_request else actions):
                request = uid(60 + index)
                value = {'goalId': self.goal, 'requestId': request, 'expectedRevision': index, 'action': action}
                db.execute('INSERT INTO requests VALUES(?,?,?)',
                           (request, self.goal, bytes.fromhex(inbox.sha(inbox.encoded(['update', value])))))

    def read_original(self):
        return records.read_original(self.root, self.first, self.second, self.checks,
                                     self.assessment_at, self.first_at)

    def read_selection(self, original):
        return records.read_selection(self.root, self.first, self.second, self.checks, original, self.second_at)

    def read_final(self, selected):
        return records.read_final(self.root, self.first, self.second, self.checks, selected)


class ChoiceRecordsControls(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.profile = Profile(Path(directory.name).resolve())

    def refuses(self, reason):
        self.assertIn(reason, records.FAILURES)
        return self.assertRaisesRegex(inbox.VerificationError, '^' + reason + '$')

    def test_exact_v2_choice_and_final_cold_read_keep_both_original_rows(self):
        original = self.profile.read_original()
        self.profile.select_v2()
        selected = self.profile.read_selection(original)
        self.assertNotEqual(selected.digest, original.digest)
        self.assertEqual(selected.packet_rows[:1], original.packet_rows)
        self.assertEqual(selected.packet_operations, (uid(31), uid(32)))
        self.assertEqual(self.profile.read_final(selected), selected)

    def test_crossed_same_title_receipts_and_unexpected_status_are_refused(self):
        p = self.profile
        with self.refuses('choice-record-receipts'):
            records.read_original(p.root, p.second, p.first, p.checks, p.assessment_at, p.first_at)
        p.execute(inbox.INBOX, 'UPDATE exchanges SET operation=? WHERE exchange=?',
                  (p.second.operation_id, p.checks[0].exchange_id))
        with self.refuses('choice-record-receipts'):
            p.read_original()

    def test_a_rehashed_unexpected_second_edit_and_wrong_version_are_refused(self):
        p = self.profile
        original = p.read_original()
        p.select_v2()
        altered = copy.deepcopy(p.packet(2))
        altered['reviewed']['draft']['facts'][0]['cv'] = 'Different verified words'
        altered['operation']['digest'] = inbox.sha(inbox.encoded(altered['reviewed']))
        p.execute(records.PACKETS, 'UPDATE packet_versions SET record=? WHERE version=2',
                  (inbox.encoded(altered).decode(),))
        with self.refuses('choice-record-packets'):
            p.read_selection(original)
        p.execute(records.PACKETS, 'UPDATE packet_versions SET version=3 WHERE version=2')
        with self.refuses('choice-record-packets'):
            p.read_selection(original)

    def test_a_namesake_selection_cannot_pass_even_with_the_original_request(self):
        p = self.profile
        original = p.read_original()
        p.select_v2(lambda state: state['packet'].update(vacancyId=p.first.vacancy_id))
        with self.refuses('choice-record-agent'):
            p.read_selection(original)

    def test_a_duplicate_selection_event_cannot_pass_even_with_three_events(self):
        p = self.profile
        original = p.read_original()
        def duplicate(state):
            state['events'][1] = {**state['events'][2], 'id': uid(99)}
        p.select_v2(duplicate)
        with self.refuses('choice-record-agent'):
            p.read_selection(original)

    def test_observed_times_must_match_exactly_even_beyond_microseconds(self):
        p = self.profile
        with self.refuses('choice-record-packets'):
            records.read_original(p.root, p.first, p.second, p.checks, p.assessment_at, p.first_at[:-1] + '000001Z')

    def test_a_competing_request_and_an_extra_effect_are_refused(self):
        p = self.profile
        original = p.read_original()
        p.select_v2()
        p.execute(records.AGENT, 'INSERT INTO requests VALUES(?,?,?)', (uid(99), p.goal, bytes(32)))
        with self.refuses('choice-record-agent'):
            p.read_selection(original)
        p.execute(records.AGENT, 'DELETE FROM requests WHERE id=?', (uid(99),))
        (p.root / 'application-exports').mkdir()
        with self.refuses('choice-record-effects'):
            p.read_selection(original)

    def test_missing_choice_request_is_independently_refused(self):
        p = self.profile
        original = p.read_original()
        p.select_v2(omit_request=True)
        with self.refuses('choice-record-agent'):
            p.read_selection(original)

    def test_cold_sidecar_and_equal_bytes_replacement_are_refused(self):
        p = self.profile
        original = p.read_original()
        p.select_v2()
        selected = p.read_selection(original)
        sidecar = p.root / (records.PACKETS + '-journal')
        sidecar.touch()
        with self.refuses('choice-record-inventory'):
            p.read_final(selected)
        sidecar.unlink()
        agent = p.root / records.AGENT
        replacement = p.root / 'replacement'
        replacement.write_bytes(agent.read_bytes())
        replacement.chmod(0o600)
        replacement.replace(agent)
        with self.refuses('choice-record-drift'):
            p.read_final(selected)

    def test_original_row_cannot_be_substituted_by_a_second_valid_v1(self):
        p = self.profile
        original = p.read_original()
        p.select_v2()
        changed = p.packet(1)
        changed['operation']['operationId'] = uid(98)
        p.execute(records.PACKETS, 'UPDATE packet_versions SET operation=?,record=? WHERE version=1',
                  (uid(98), inbox.encoded(changed).decode()))
        with self.refuses('choice-record-drift'):
            p.read_selection(original)


if __name__ == '__main__':
    unittest.main()
