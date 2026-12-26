"""Read closed installed Browser application records and verify the restarted Word pair."""

from dataclasses import dataclass
from itertools import islice
from pathlib import Path
import os
import re
import sqlite3
import stat
import xml.etree.ElementTree as ET
import zipfile

from installed_first_fact import NAME, CONTACT, expected_documents
from installed_inbox_receipts import (A, B, CRITERION, GOAL, OTHER_GOAL, SEARCH, VerificationError,
                                      absent, canonical, cold_db, decode, empty, empty_optional_store, encoded,
                                      header, instant, operation_id, private_directory, require, retained_assessment,
                                      retained_goals, retained_inbox, rows, sha, vacancy_summary)
from installed_packet_records import (CheckFailure, EFFECT_STORES, MAX_STORE, MAX_WORD, _read_file,
                                      _verify_exports, _word_paragraphs)


CONTRIBUTION = 'I catalogued four sample trays.'
SOURCE = 'Training register'
MOTIVATION = 'I want to bring my careful sample handling to this role.'
RECORD_STORES = ('goals.sqlite3', 'career-profile.sqlite3', 'goal-vacancies.sqlite3', 'application-packets.sqlite3')
LATER_SEARCH = 'laboratoire'
_REVIEWED_FOLDER_ABSENT = object()
WORD_FILES = ('CV.docx', 'Cover letter.docx')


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
    agent: tuple | None = None


@dataclass(frozen=True, repr=False)
class ExportIdentity:
    session: str
    directories: tuple
    files: tuple


@dataclass(frozen=True, repr=False)
class SelectedCaptureWitness:
    requests: tuple
    state: str
    agent_file: tuple
    export_identity: ExportIdentity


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


def _packet(root, goal, second, revision, source, fact, *, first_fact=False):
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
    if first_fact:
        cv, letter = expected_documents(second.title, CONTRIBUTION, MOTIVATION)
    documents = {kind: [{'style': style, 'text': text} for style, text in paragraphs]
                 for kind, paragraphs in (('cv', cv), ('letter', letter))}
    selection = {'goalId': goal, 'vacancyId': vacancy, 'postingIndex': None, 'revision': revision}
    draft = {'selection': selection, 'baseVersion': 0, 'name': NAME if first_fact else '',
             'contact': CONTACT if first_fact else '', 'narrative': MOTIVATION,
             'narrativeApproved': True, 'facts': [{'id': fact['id'], 'revision': fact['revision'], 'cv': CONTRIBUTION,
                                                    'letter': CONTRIBUTION, 'wordingApproved': True}]}
    reviewed_at, saved_at = packet['reviewed']['reviewedAt'], packet['savedAt']
    require(instant(saved_at) >= instant(reviewed_at) >= instant(fact['confirmedAt']), 'packet-time-mismatch')
    reviewed = {'draft': draft, 'source': source, 'facts': [fact], 'reviewedAt': reviewed_at, 'documents': documents}
    digest = sha(encoded(reviewed))
    require(packet == {'operation': {'goalId': goal, 'vacancyId': vacancy, 'operationId': operation, 'digest': digest},
                       'version': 1, 'savedAt': saved_at, 'reviewed': reviewed}, 'packet-source-or-wording-mismatch')
    return operation, version, saved_at, cv, letter, sha(raw.encode())


def _agent(root, goal, first, second, reopened, selected_packet=None, packet_time=None, *, first_fact=False,
           fact_time=None, after_search=False):
    require(not after_search or (first_fact and selected_packet is not None), 'agent-search-mismatch')
    agent_file = root / 'goal-agent.sqlite3'
    evidence = _read_file(agent_file, MAX_STORE, 'native-state')[1] if first_fact else None
    count = (3 if selected_packet is not None else 2) + int(after_search)
    with cold_db(root, 'goal-agent.sqlite3', optional=not reopened) as db:
        if db is None:
            return None, None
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
            return None, None
        sessions = rows(db, 'SELECT goal_id,revision,state FROM sessions', 1)
        requests = rows(db, 'SELECT id,goal_id,digest FROM requests', count)
    require(len(sessions) == 1 and len(requests) == count, 'agent-invocation-cardinality-mismatch')
    owner, number, raw = sessions[0]
    require(owner == goal and number == count, 'agent-session-mismatch')
    state = decode(raw)
    events = state['events']
    require(type(events) is list and len(events) == count, 'agent-event-mismatch')
    details = (('vacancies_searched', 'The search covered saved vacancies for this goal.'),
               ('vacancy_selected', 'Kareero joined a saved vacancy and its source to this goal.'))
    if selected_packet is not None:
        details += (('packet_selected', 'Kareero bound the exact saved packet version.'),)
    if after_search:
        details += (('vacancies_searched', 'The search covered saved vacancies for this goal.'),)
    require(len({event['id'] for event in events}) == count, 'agent-event-mismatch')
    for event, (kind, detail) in zip(events, details):
        require(operation_id(event['id']) and event == {'id': event['id'], 'kind': kind, 'detail': detail,
                                                       'createdAt': event['createdAt']}, 'agent-event-mismatch')
        instant(event['createdAt'])
    require(all(instant(before['createdAt']) <= instant(after['createdAt'])
                for before, after in zip(events, events[1:])), 'agent-event-time-mismatch')
    if selected_packet is not None:
        require(instant(events[2]['createdAt']) >= instant(packet_time), 'agent-event-time-mismatch')
    if first_fact:
        require(instant(events[1]['createdAt']) <= instant(fact_time), 'agent-event-time-mismatch')
    vacancies = state['vacancies']
    require(type(vacancies) is list and len(vacancies) == 2 and vacancy_summary(first) in vacancies and
            vacancy_summary(second) in vacancies, 'agent-search-mismatch')
    expected = {'goalId': goal, 'revision': number,
                'context': {'note': '', 'selectedVacancyId': second.vacancy_id, 'selectedVacancy': vacancy_summary(second)},
                'plan': [], 'events': events, 'vacancies': vacancies, 'assessment': None, 'packet': selected_packet,
                'applications': [], 'batches': [], 'turns': []}
    if 'companionApplications' in state:
        expected['companionApplications'] = []
    require(state == expected, 'agent-selection-or-effect-mismatch')
    if selected_packet is not None:
        require(type(state['packet']['version']) is int, 'agent-selection-or-effect-mismatch')
    actions = ({'kind': 'search_saved_vacancies', 'terms': SEARCH},
               {'kind': 'record_vacancy_search', 'vacancyId': second.vacancy_id})
    if selected_packet is not None:
        actions += ({'kind': 'use_reviewed_packet', 'vacancyId': second.vacancy_id,
                     'packetOperationId': selected_packet['operationId']},)
    if after_search:
        actions += ({'kind': 'search_saved_vacancies', 'terms': LATER_SEARCH},)
    matched = {}
    for request, request_goal, digest in requests:
        require(operation_id(request) and request_goal == goal, 'agent-request-record-invalid')
        for revision, action in enumerate(actions):
            value = {'goalId': goal, 'requestId': request, 'expectedRevision': revision, 'action': action}
            if digest == bytes.fromhex(sha(encoded(['update', value]))):
                require(revision not in matched, 'agent-request-digest-mismatch')
                matched[revision] = (request, request_goal, digest.hex())
    require(set(matched) == set(range(count)) and len({request[0] for request in requests}) == count,
            'agent-request-digest-mismatch')
    if first_fact:
        require(evidence == _read_file(agent_file, MAX_STORE, 'native-state')[1], 'store-changed-during-read')
        original_state = {**state, 'revision': 2, 'events': events[:2], 'packet': None}
        baseline = ((tuple(matched[index] for index in range(2)), encoded(original_state).decode()), evidence)
        selection = (tuple(matched[index] for index in range(count)), encoded(state).decode(), evidence)
        return baseline, selection if selected_packet is not None else None
    return None, None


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


def _read(root, first, second, checks, assessment_saved_at, packet_saved_at, reopened, *, selected=False,
          first_fact=False, original_agent=None, after_search=False):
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
    packet_operation, version, packet_time, cv, letter, packet_digest = _packet(
        root, goal, second, revision, source, fact, first_fact=first_fact)
    if first_fact:
        require(instant(assessment_time) <= instant(fact['confirmedAt']), 'document-before-assessment')
    require(instant(packet_time) >= instant(assessment_time), 'document-before-assessment')
    require((assessment_saved_at is None or instant(assessment_saved_at) == instant(assessment_time)) and
            (packet_saved_at is None or instant(packet_saved_at) == instant(packet_time)), 'visible-saved-time-mismatch')
    selected_packet = None
    if selected:
        selected_packet = {'vacancyId': second.vacancy_id, 'operationId': packet_operation, 'version': version,
                           'facts': [{'id': fact['id'], 'revision': fact['revision']}], 'draft': None}
    agent, selection = _agent(root, goal, first, second, reopened, selected_packet, packet_time,
                              first_fact=first_fact, fact_time=fact['confirmedAt'], after_search=after_search)
    if first_fact and selected:
        require(original_agent is not None and agent[0] == original_agent[0] and agent[1][:4] == original_agent[1][:4],
                'agent-selection-or-effect-mismatch')
        agent = original_agent
    _effects(root)
    require(files == _record_files(root), 'store-changed-during-read')
    bound = [files, goals, operations, listings, assessment_digest, fact, packet_digest]
    if first_fact:
        bound.append(agent)
    digest = sha(canonical(bound))
    return (CapturePacketSnapshot(goal, other, assessment_operation, assessment_time, second.vacancy_id,
                                  packet_operation, version, packet_time, digest, cv, letter, agent), selection)


def snapshot(data, first, second, *, checks=(), assessment_saved_at=None, packet_saved_at=None, first_fact=False):
    """Require one untouched, locally saved version on the second capture before Agent use."""
    try:
        root = Path(data)
        result, _ = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, first_fact, first_fact=first_fact)
        require(absent(root / 'application-exports'), 'unexpected-prior-export')
        return result
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError, OverflowError):
        raise VerificationError('capture-native-state-unconfirmed') from None


def confirm_export(data, first, second, original, *, checks=(), assessment_saved_at=None, packet_saved_at=None,
                   first_fact=False):
    """Require the original cold state, the deliberate Agent selection and exactly two matching Word files."""
    try:
        root = Path(data)
        current, _ = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, True, first_fact=first_fact)
        require(isinstance(original, CapturePacketSnapshot) and current == original, 'capture-record-drift')
        _verify_exports(root, original)
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError,
            OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None


def export_receipts(data, original):
    """Return only the ordered sizes and fingerprints needed by the view."""
    return verified_exports(data, original)[0]


def _children(path, maximum):
    with os.scandir(path) as entries:
        return tuple(path / entry.name for entry in islice(entries, maximum + 1))


def _export_sessions(root, count):
    private_directory(root)
    parent = root / 'application-exports'
    private_directory(parent)
    sessions = tuple(sorted(_children(parent, count)))
    require(len(sessions) == count and all(re.fullmatch(r'packet-[A-Za-z0-9_-]+', session.name)
                                          for session in sessions), 'export-state')
    return sessions


def _directory_identity(path, strict):
    private_directory(path)
    info = path.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
            and info.st_mode & (0o077 if strict else 0o022) == 0, 'export-state')
    return info.st_dev, info.st_ino, info.st_mode, info.st_uid


def _export_directories(session, strict):
    version = session / 'Version 1'
    directories = tuple(_directory_identity(path, strict) for path in (session.parent, session, version))
    require(_children(session, 1) == (version,)
            and {item.name for item in _children(version, len(WORD_FILES))} == set(WORD_FILES), 'export-state')
    return directories


def _word_file_stamp(path):
    info = path.lstat()
    return info.st_dev, info.st_ino, info.st_mtime_ns, info.st_ctime_ns


def _read_export(session, original, *, strict=False):
    directories = _export_directories(session, strict)
    version = session / 'Version 1'
    files = tuple(version / name for name in WORD_FILES)
    observed = tuple(_word_file_stamp(path) for path in files)
    records = []
    receipts = []
    for path, paragraphs in zip(files, (original.cv, original.letter), strict=True):
        raw, record = _read_file(path, MAX_WORD, 'export-state')
        require(_word_paragraphs(path) == paragraphs, 'export-content')
        receipts.append((path.name, len(raw), record[-1]))
        records.append(record)
    identity = ExportIdentity(session.name, directories, tuple(records))
    _recheck_export(session, identity, strict)
    require(tuple(_word_file_stamp(path) for path in files) == observed, 'export-state')
    return tuple(receipts), identity


def _recheck_export(session, identity, strict):
    version = session / 'Version 1'
    require(_export_directories(session, strict) == identity.directories
            and tuple(_read_file(version / name, MAX_WORD, 'export-state')[1] for name in WORD_FILES) == identity.files,
            'export-state')


def verified_exports(data, original):
    """Keep local directory and file identities private across the third launch."""
    try:
        root = Path(data)
        require(isinstance(original, CapturePacketSnapshot), 'capture-record-drift')
        session, = _export_sessions(root, 1)
        return _read_export(session, original)
    except (CheckFailure, OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, OverflowError,
            zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None


def _verify_reviewed_export(root, original, earlier, reviewed_folder):
    try:
        require(type(reviewed_folder) is str and reviewed_folder and isinstance(earlier, ExportIdentity), 'export-state')
        sessions = _export_sessions(root, 2)
        first = next((session for session in sessions if session.name == earlier.session), None)
        require(first is not None, 'export-state')
        second, = (session for session in sessions if session != first)
        # The observed path is disclosure only. Both directories came from the workspace inventory.
        require(re.fullmatch(r'packet-[A-Za-z0-9]+', second.name)
                and reviewed_folder == str(second / 'Version 1'), 'export-state')
        receipts, original_identity = _read_export(first, original, strict=True)
        require(original_identity == earlier, 'export-state')
        copied, copy_identity = _read_export(second, original, strict=True)
        directories = original_identity.directories[1:] + copy_identity.directories[1:]
        require(copied == receipts
                and len({directory[:2] for directory in directories}) == 4
                and len({record[1:3] for record in original_identity.files + copy_identity.files}) == 4,
                'export-receipts-changed')
        _recheck_export(first, original_identity, True)
        _recheck_export(second, copy_identity, True)
        require(_export_sessions(root, 2) == sessions, 'export-state')
        return receipts, original_identity
    except (VerificationError, CheckFailure, OSError, ValueError, TypeError, KeyError, IndexError, AttributeError,
            OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None


def confirm_selection(data, first, second, original, expected_files, *, checks=(), assessment_saved_at=None,
                      packet_saved_at=None, export_identity=None, first_fact=False):
    """Verify one explicit choice of the saved packet and the unchanged original exports after exit."""
    try:
        root = Path(data)
        current, selection = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, True, selected=True,
                                   first_fact=first_fact, original_agent=original.agent if first_fact else None)
        require(isinstance(original, CapturePacketSnapshot) and current == original, 'capture-record-drift')
        actual_files, identity = verified_exports(root, original)
        if export_identity is not None:
            require(identity == export_identity, 'export-state')
        require(type(expected_files) is tuple and actual_files == expected_files and
                all(type(file) is tuple and type(file[1]) is int for file in expected_files), 'export-receipts-changed')
        if first_fact:
            return SelectedCaptureWitness(*selection, identity)
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError,
            OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None


def confirm_after_search(data, first, second, original, expected_files, *, checks=(), assessment_saved_at=None,
                         packet_saved_at=None, export_identity=None, first_fact=True, before_search=None,
                         reviewed_folder=_REVIEWED_FOLDER_ABSENT):
    """Verify the fourth launch's one search and, when requested, its separate reviewed copy."""
    try:
        require(first_fact is True and isinstance(before_search, SelectedCaptureWitness)
                and isinstance(original, CapturePacketSnapshot), 'agent-search-mismatch')
        root = Path(data)
        current, selection = _read(root, first, second, checks, assessment_saved_at, packet_saved_at, True,
                                   selected=True, first_fact=True, original_agent=original.agent, after_search=True)
        require(current == original, 'capture-record-drift')
        requests, state, agent_file = selection
        current_state = decode(state)
        prior_state = {**current_state, 'revision': 3, 'events': current_state['events'][:3]}
        require(len(before_search.requests) == 3 and before_search.requests == requests[:3]
                and before_search.state == encoded(prior_state).decode()
                and before_search.agent_file[:4] == agent_file[:4], 'agent-search-mismatch')
        if reviewed_folder is _REVIEWED_FOLDER_ABSENT:
            actual_files, identity = verified_exports(root, original)
        else:
            actual_files, identity = _verify_reviewed_export(root, original, before_search.export_identity,
                                                             reviewed_folder)
        require(identity == before_search.export_identity and (export_identity is None or identity == export_identity),
                'export-state')
        require(type(expected_files) is tuple and actual_files == expected_files and
                all(type(file) is tuple and type(file[1]) is int for file in expected_files), 'export-receipts-changed')
    except (CheckFailure, OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, AttributeError,
            OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise VerificationError('capture-or-word-pair-unconfirmed') from None
