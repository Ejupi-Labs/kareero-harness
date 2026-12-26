"""Read closed installed Browser application records and verify the restarted Word pair."""

from dataclasses import dataclass
from pathlib import Path
import sqlite3
import xml.etree.ElementTree as ET
import zipfile

from installed_inbox_receipts import (A, B, CRITERION, GOAL, OTHER_GOAL, SEARCH, VerificationError,
                                      absent, canonical, cold_db, decode, empty, empty_optional_store, encoded,
                                      header, instant, operation_id, private_directory, require, retained_assessment,
                                      retained_goals, retained_inbox, rows, sha, vacancy_summary)
from installed_packet_records import (CheckFailure, EFFECT_STORES, MAX_STORE, _read_file, _verify_exports)


CONTRIBUTION = 'I catalogued four sample trays.'
SOURCE = 'Training register'
MOTIVATION = 'I want to bring my careful sample handling to this role.'
RECORD_STORES = ('goals.sqlite3', 'career-profile.sqlite3', 'goal-vacancies.sqlite3', 'application-packets.sqlite3')


@dataclass(frozen=True, repr=False)
class CapturePacketSnapshot:
    earlier_goal_id: str
    later_goal_id: str
    assessment_operation: str
    assessment_time: str
    selected_vacancy: str
    packet_operation: str
    packet_version: int
    packet_time: str
    retained_digest: str
    cv: tuple
    letter: tuple


def _profile(root):
    with cold_db(root, 'career-profile.sqlite3') as db:
        header(db, 0, (1,))
        facts = rows(db, 'SELECT id,kind,contribution,source,revision,confirmed_at FROM profile_facts', 1)
        receipts = rows(db, 'SELECT request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest FROM profile_receipts', 1)
        require(len(facts) == len(receipts) == 1, 'profile-cardinality-mismatch')
    fact_id, kind, contribution, source, revision, confirmed = facts[0]
    require(operation_id(fact_id) and (kind, contribution, source) == ('project', CONTRIBUTION, SOURCE),
            'profile-fact-mismatch')
    instant(confirmed)
    payload = b'kareero-profile-fact-v1\0' + b''.join(len(field.encode()).to_bytes(8, 'big') + field.encode()
                                                      for field in (kind, contribution, source))
    require(revision == fact_id and receipts[0] == (fact_id, fact_id, None, revision, confirmed, bytes.fromhex(sha(payload))),
            'profile-receipt-mismatch')
    return {'id': fact_id, 'kind': kind, 'contribution': contribution, 'source': source,
            'revision': revision, 'confirmedAt': confirmed}


def _packet(root, goal, second, revision, source, fact):
    with cold_db(root, 'application-packets.sqlite3') as db:
        header(db, 0x4B504B54, (1,))
        versions = rows(db, 'SELECT operation,goal,vacancy,version,record FROM packet_versions', 1)
        require(len(versions) == 1, 'packet-cardinality-mismatch')
    operation, owner, vacancy, version, raw = versions[0]
    require(operation_id(operation) and owner == goal and vacancy == second.vacancy_id and version == 1,
            'packet-version-or-identity-mismatch')
    packet = decode(raw)
    cv = (('title', 'Curriculum vitae'), ('heading', second.title), ('heading', 'Project'), ('body', CONTRIBUTION))
    letter = (('title', 'Application for ' + second.title), ('body', 'Dear hiring team,'), ('body', MOTIVATION),
              ('body', CONTRIBUTION), ('body', 'Thank you for considering my application.'))
    documents = {kind: [{'style': style, 'text': text} for style, text in paragraphs]
                 for kind, paragraphs in (('cv', cv), ('letter', letter))}
    selection = {'goalId': goal, 'vacancyId': vacancy, 'postingIndex': None, 'revision': revision}
    draft = {'selection': selection, 'baseVersion': 0, 'name': '', 'contact': '', 'narrative': MOTIVATION,
             'narrativeApproved': True, 'facts': [{'id': fact['id'], 'revision': fact['revision'], 'cv': CONTRIBUTION,
                                                    'letter': CONTRIBUTION, 'wordingApproved': True}]}
    reviewed_at, saved_at = packet['reviewed']['reviewedAt'], packet['savedAt']
    require(instant(saved_at) >= instant(reviewed_at) >= instant(fact['confirmedAt']), 'packet-time-mismatch')
    reviewed = {'draft': draft, 'source': source, 'facts': [fact], 'reviewedAt': reviewed_at, 'documents': documents}
    digest = sha(encoded(reviewed))
    require(packet == {'operation': {'goalId': goal, 'vacancyId': vacancy, 'operationId': operation, 'digest': digest},
                       'version': 1, 'savedAt': saved_at, 'reviewed': reviewed}, 'packet-source-or-wording-mismatch')
    return operation, version, saved_at, cv, letter, sha(raw.encode())


def _agent(root, goal, first, second, reopened):
    with cold_db(root, 'goal-agent.sqlite3', optional=not reopened) as db:
        if db is None:
            return
        version = header(db, 0x4B474153, (1, 2, 3))
        tables = {name for (name,) in rows(db, "SELECT name FROM sqlite_schema WHERE type='table'")}
        allowed = {'sessions', 'requests', 'delivery_claims'}
        if version >= 2:
            allowed.update(('submission_sources', 'history_reviews', 'history_requests', 'history_rows'))
        if version >= 3:
            allowed.update(('gmail_mandates', 'gmail_mandate_requests', 'gmail_mandate_attempts'))
        require(tables == allowed, 'unexpected-agent-store-schema')
        for table in sorted(tables - {'sessions', 'requests'}):
            empty(db, table)
        if not reopened:
            empty(db, 'sessions')
            empty(db, 'requests')
            return
        sessions = rows(db, 'SELECT goal_id,revision,state FROM sessions', 1)
        requests = rows(db, 'SELECT id,goal_id,digest FROM requests', 2)
    require(len(sessions) == 1 and len(requests) == 2, 'agent-invocation-cardinality-mismatch')
    owner, number, raw = sessions[0]
    require(owner == goal and number == 2, 'agent-session-mismatch')
    state = decode(raw)
    events = state['events']
    require(type(events) is list and len(events) == 2, 'agent-event-mismatch')
    details = (('vacancies_searched', 'The search covered saved vacancies for this goal.'),
               ('vacancy_selected', 'Kareero joined a saved vacancy and its source to this goal.'))
    require(len({event['id'] for event in events}) == 2, 'agent-event-mismatch')
    for event, (kind, detail) in zip(events, details):
        require(operation_id(event['id']) and event == {'id': event['id'], 'kind': kind, 'detail': detail,
                                                       'createdAt': event['createdAt']}, 'agent-event-mismatch')
        instant(event['createdAt'])
    require(instant(events[0]['createdAt']) <= instant(events[1]['createdAt']), 'agent-event-time-mismatch')
    vacancies = state['vacancies']
    require(type(vacancies) is list and len(vacancies) == 2 and vacancy_summary(first) in vacancies and
            vacancy_summary(second) in vacancies, 'agent-search-mismatch')
    expected = {'goalId': goal, 'revision': number,
                'context': {'note': '', 'selectedVacancyId': second.vacancy_id, 'selectedVacancy': vacancy_summary(second)},
                'plan': [], 'events': events, 'vacancies': vacancies, 'assessment': None, 'packet': None,
                'applications': [], 'batches': [], 'turns': []}
    if 'companionApplications' in state:
        expected['companionApplications'] = []
    require(state == expected, 'agent-selection-or-effect-mismatch')
    actions = ({'kind': 'search_saved_vacancies', 'terms': SEARCH},
               {'kind': 'record_vacancy_search', 'vacancyId': second.vacancy_id})
    matched = set()
    for request, request_goal, digest in requests:
        require(operation_id(request) and request_goal == goal, 'agent-request-record-invalid')
        for revision, action in enumerate(actions):
            value = {'goalId': goal, 'requestId': request, 'expectedRevision': revision, 'action': action}
            if digest == bytes.fromhex(sha(encoded(['update', value]))):
                matched.add(revision)
    require(matched == {0, 1} and len({request[0] for request in requests}) == 2, 'agent-request-digest-mismatch')


def _effects(root):
    # The Browser inbox is expected. Other native effect stores must be empty or absent.
    for store in EFFECT_STORES:
        if store != 'browser-listings.sqlite3':
            empty_optional_store(root, store)
    empty_optional_store(root, 'manual-listings.sqlite3')
    require(all(absent(root / name) for name in ('swiss-listing-access', 'application-history-recovery')) and
            not any(path.name.startswith('goal-agent-turn-') for path in root.iterdir()), 'unexpected-delegated-effect')


def _record_files(root):
    return tuple(_read_file(root / name, MAX_STORE, 'native-state')[1] for name in RECORD_STORES)


def _read(root, first, second, checks, assessment_saved_at, packet_saved_at, reopened):
    private_directory(root)
    identities = (first.operation_id, first.exchange_id, first.receipt_id,
                  second.operation_id, second.exchange_id, second.receipt_id)
    require(first.posting == A and second.posting == B and len(set(identities)) == 6 and all(map(operation_id, identities)),
            'fixture-receipts-invalid')
    files = _record_files(root)
    goals = retained_goals(root, GOAL, OTHER_GOAL)
    require(all(goal[2] is None for goal in goals), 'unexpected-goal-aim')
    goal, other = goals[0][0], goals[1][0]
    operations, listings = retained_inbox(root, goal, first, second, checks)
    assessment_operation, assessment_time, revision, _, assessment_digest = retained_assessment(root, goal, GOAL, second, CRITERION)
    with cold_db(root, 'goal-vacancies.sqlite3') as db:
        records = rows(db, 'SELECT record FROM browser_assessments', 1)
        require(len(records) == 1 and sha(records[0][0].encode()) == assessment_digest, 'assessment-record-changed')
        source = decode(records[0][0])['preview']['source']
    fact = _profile(root)
    packet_operation, version, packet_time, cv, letter, packet_digest = _packet(root, goal, second, revision, source, fact)
    require(instant(packet_time) >= instant(assessment_time), 'document-before-assessment')
    require((assessment_saved_at is None or instant(assessment_saved_at) == instant(assessment_time)) and
            (packet_saved_at is None or instant(packet_saved_at) == instant(packet_time)), 'visible-saved-time-mismatch')
    _agent(root, goal, first, second, reopened)
    _effects(root)
    require(files == _record_files(root), 'store-changed-during-read')
    digest = sha(canonical([files, goals, operations, listings, assessment_digest, fact, packet_digest]))
    return CapturePacketSnapshot(goal, other, assessment_operation, assessment_time, second.vacancy_id,
                                 packet_operation, version, packet_time, digest, cv, letter)


def snapshot(data, first, second, *, checks=(), assessment_saved_at=None, packet_saved_at=None):
    """Require one untouched, locally saved version on the second capture before Agent use."""
    try:
        root = Path(data)
        result = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, False)
        require(absent(root / 'application-exports'), 'unexpected-prior-export')
        return result
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError, OverflowError):
        raise VerificationError('capture-native-state-unconfirmed') from None


def confirm_export(data, first, second, original, *, checks=(), assessment_saved_at=None, packet_saved_at=None):
    """Require the original cold state, the deliberate Agent selection and exactly two matching Word files."""
    try:
        root = Path(data)
        current = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, True)
        require(isinstance(original, CapturePacketSnapshot) and current == original, 'capture-record-drift')
        _verify_exports(root, original)
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError,
            OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None
