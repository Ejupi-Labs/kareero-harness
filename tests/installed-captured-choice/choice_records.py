"""Read the closed stores for the installed captured application comparison."""

from contextlib import contextmanager
from dataclasses import dataclass
from itertools import islice
from pathlib import Path

from installed_capture_records import CONTRIBUTION, MOTIVATION, _effects, _profile
from installed_inbox_receipts import (
    CRITERION, GOAL, INBOX, MAX_DATABASE, ORIGIN, OTHER_GOAL, SEARCH, TITLE, Receipt, VerificationError,
    absent, canonical, cold_db, decode, empty, encoded, header, instant, operation_id, owned_file,
    private_directory, require, retained_assessment, retained_goals, rows, sha, vacancy_summary,
)
from installed_packet_records import CheckFailure, EFFECT_STORES


CURRENT_MOTIVATION = 'I want to bring my sample tracking experience to this role.'
POSTING_ORIGIN = 'http://127.0.0.1:18669'
POSTING_URL = POSTING_ORIGIN + '/jobs/kareero-fixture-synthetic-research-associate-1'
CAPTURE_TIMES = ('2026-04-20T08:30:45.123Z', '2026-04-20T08:31:45.123Z')
PACKETS = 'application-packets.sqlite3'
AGENT = 'goal-agent.sqlite3'
ORIGINAL_STORES = ('goals.sqlite3', 'career-profile.sqlite3', INBOX, 'goal-vacancies.sqlite3')
OPTIONAL_STORES = tuple(sorted(set(EFFECT_STORES) - {INBOX} | {'manual-listings.sqlite3'}))
STORE_NAMES = (*ORIGINAL_STORES, PACKETS, AGENT, *OPTIONAL_STORES)
FAILURES = frozenset({
    'choice-record-inventory', 'choice-record-receipts', 'choice-record-goals', 'choice-record-assessment',
    'choice-record-fact', 'choice-record-packets', 'choice-record-agent', 'choice-record-effects',
    'choice-record-drift',
})


@dataclass(frozen=True, repr=False)
class ChoiceSnapshot:
    digest: str
    root_identity: tuple
    files: tuple
    earlier_goal_id: str
    later_goal_id: str
    assessment_operation: str
    assessment_time: str
    selected_vacancy: str
    packet_operations: tuple
    packet_times: tuple
    packet_rows: tuple


@contextmanager
def record_boundary(reason):
    try:
        yield
    except (VerificationError, CheckFailure, AttributeError, IndexError, KeyError, OSError,
            OverflowError, TypeError, ValueError, RecursionError):
        raise VerificationError(reason) from None


def witnesses(root):
    private_directory(root)
    info = root.lstat()
    identity = (info.st_dev, info.st_ino, info.st_mode, info.st_uid)
    children = list(islice(root.iterdir(), 65))
    require(len(children) <= 64 and not any(
        path.name.endswith(('-wal', '-journal', '-shm', '.docx')) or
        (path.name.endswith('.sqlite3') and path.name not in STORE_NAMES) for path in children
    ), 'choice-record-inventory')
    files = []
    for name in STORE_NAMES:
        path = root / name
        if name in (AGENT, *OPTIONAL_STORES) and absent(path):
            files.append((name, None))
            continue
        def file_id():
            info = path.lstat()
            return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
                    info.st_mtime_ns, info.st_ctime_ns)
        before = file_id()
        digest = sha(owned_file(path, MAX_DATABASE, 0o600))
        require(file_id() == before, 'choice-record-inventory')
        files.append((name, before + (digest,)))
    return identity, tuple(files)


def schema(db, tables, indexes=()):
    found = rows(db, "SELECT type,name FROM sqlite_schema WHERE sql IS NOT NULL")
    require(set(found) == {('table', name) for name in tables} | {('index', name) for name in indexes},
            'choice-record-inventory')


def check_receipts(root, goal, first, second, checks):
    identities = []
    for receipt, observed_at in zip((first, second), CAPTURE_TIMES):
        require(type(receipt) is Receipt, 'choice-record-receipts')
        payload = {'employer': None, 'excerpt': None, 'observedAt': observed_at, 'schemaVersion': 1,
                   'source': {'kind': 'odoo-recruitment', 'listingId': '1', 'origin': POSTING_ORIGIN,
                              'originalUrl': POSTING_URL}, 'title': TITLE}
        require((receipt.posting_id, receipt.url, receipt.title, receipt.observed_at) ==
                ('1', POSTING_URL, TITLE, observed_at) and canonical(receipt.posting.payload) == canonical(payload)
                and receipt.digest == sha(canonical(payload)), 'choice-record-receipts')
        identities.extend((receipt.exchange_id, receipt.operation_id, receipt.receipt_id))
    require(first.digest != second.digest and [check.operation_id for check in checks] ==
            [first.operation_id, first.operation_id, second.operation_id, second.operation_id],
            'choice-record-receipts')
    identities.extend(check.exchange_id for check in checks)
    require(len(set(identities)) == len(identities) == 10 and all(map(operation_id, identities)),
            'choice-record-receipts')
    expected_exchanges = {(item.exchange_id, ORIGIN, item.operation_id, 'SUBMIT') for item in (first, second)}
    expected_exchanges.update((item.exchange_id, ORIGIN, item.operation_id, 'STATUS') for item in checks)
    with cold_db(root, INBOX) as db:
        header(db, 1263095384, (1,))
        schema(db, ('operations', 'listings', 'exchanges'), ('one_pending',))
        operations = rows(db, 'SELECT origin,operation,digest,first_seen,retry_exchange,committed_exchange,receipt '
                              'FROM operations', 2)
        listings = rows(db, 'SELECT receipt,payload,goal_id FROM listings', 2)
        exchanges = rows(db, 'SELECT exchange,origin,operation,kind FROM exchanges', len(expected_exchanges))
        require(len(exchanges) == len(expected_exchanges) and set(exchanges) == expected_exchanges
                and len(operations) == len(listings) == 2, 'choice-record-receipts')
        for item in (first, second):
            matches = [row for row in operations if row[1] == item.operation_id]
            require(len(matches) == 1, 'choice-record-receipts')
            origin, _, digest, first_seen, retry, exchange, receipt = matches[0]
            require((origin, digest, retry, exchange, receipt) ==
                    (ORIGIN, item.digest, None, item.exchange_id, item.receipt_id)
                    and type(first_seen) is int and first_seen > 0
                    and (receipt, canonical(item.posting.payload), goal) in listings,
                    'choice-record-receipts')


def check_packets(root, goal, second, revision, source, fact, assessment_time, expected_times):
    with cold_db(root, PACKETS) as db:
        header(db, 0x4b504b54, (1,))
        schema(db, ('packet_versions',))
        versions = rows(db, 'SELECT operation,goal,vacancy,version,record FROM packet_versions ORDER BY version',
                        len(expected_times))
    require(len(versions) == len(expected_times), 'choice-record-packets')
    previous = instant(assessment_time)
    reviewed_times = []
    for ordinal, (row, observed) in enumerate(zip(versions, expected_times), 1):
        operation, owner, vacancy, version, raw = row
        require(operation_id(operation) and (owner, vacancy, version) == (goal, second.vacancy_id, ordinal)
                and type(version) is int, 'choice-record-packets')
        payload = decode(raw)
        reviewed_at = payload['reviewed']['reviewedAt']
        saved_at = payload['savedAt']
        require(saved_at == observed and instant(saved_at) >= instant(reviewed_at) >= previous,
                'choice-record-packets')
        previous = instant(saved_at)
        reviewed_times.append(reviewed_at)
        motivation = MOTIVATION if ordinal == 1 else CURRENT_MOTIVATION
        cv = (('title', 'Curriculum vitae'), ('heading', second.title), ('heading', 'Project'), ('body', CONTRIBUTION))
        letter = (('title', 'Application for ' + second.title), ('body', 'Dear hiring team,'), ('body', motivation),
                  ('body', CONTRIBUTION), ('body', 'Thank you for considering my application.'))
        documents = {kind: [{'style': style, 'text': text} for style, text in paragraphs]
                     for kind, paragraphs in (('cv', cv), ('letter', letter))}
        draft = {'selection': {'goalId': goal, 'vacancyId': vacancy, 'postingIndex': None, 'revision': revision},
                 'baseVersion': ordinal - 1, 'name': '', 'contact': '', 'narrative': motivation,
                 'narrativeApproved': True, 'facts': [{'id': fact['id'], 'revision': fact['revision'],
                     'cv': CONTRIBUTION, 'letter': CONTRIBUTION, 'wordingApproved': True}]}
        reviewed = {'draft': draft, 'source': source, 'facts': [fact], 'reviewedAt': reviewed_at, 'documents': documents}
        expected = {'operation': {'goalId': goal, 'vacancyId': vacancy, 'operationId': operation,
                                  'digest': sha(encoded(reviewed))},
                    'version': ordinal, 'savedAt': saved_at, 'reviewed': reviewed}
        require(raw == encoded(expected).decode(), 'choice-record-packets')
    require(len({row[0] for row in versions}) == len(versions), 'choice-record-packets')
    return tuple(versions), tuple(reviewed_times)


def check_agent(root, goal, first, second, fact, packet_times, packet_rows, reviewed_times):
    selected = len(packet_rows) == 2
    count = 3 if selected else 0
    with cold_db(root, AGENT, optional=not selected) as db:
        if db is None:
            return
        header(db, 0x4b474153, (1,))
        schema(db, ('sessions', 'requests', 'delivery_claims'))
        empty(db, 'delivery_claims')
        sessions = rows(db, 'SELECT goal_id,revision,state FROM sessions', 1)
        requests = rows(db, 'SELECT id,goal_id,digest FROM requests', count)
    if not selected:
        require(not sessions and not requests, 'choice-record-agent')
        return
    require(len(sessions) == 1 and len(requests) == count, 'choice-record-agent')
    owner, number, raw = sessions[0]
    require(owner == goal and number == count, 'choice-record-agent')
    state = decode(raw)
    events = state['events']
    details = (('vacancies_searched', 'The search covered saved vacancies for this goal.'),
               ('vacancy_selected', 'Kareero joined a saved vacancy and its source to this goal.'),
               ('packet_selected', 'Kareero bound the exact saved packet version.'))
    require(type(events) is list and len(events) == count and len({event['id'] for event in events}) == count,
            'choice-record-agent')
    for event, (kind, detail) in zip(events, details):
        require(operation_id(event['id']) and event == {'id': event['id'], 'kind': kind, 'detail': detail,
                                                       'createdAt': event['createdAt']}, 'choice-record-agent')
    search_at, listed_at, chosen_at = (instant(event['createdAt']) for event in events)
    require(instant(packet_times[0]) <= search_at <= listed_at <= instant(reviewed_times[1]) <=
            instant(packet_times[1]) <= chosen_at, 'choice-record-agent')
    vacancy = vacancy_summary(second)
    operation = packet_rows[1][0]
    expected_packet = {'vacancyId': second.vacancy_id, 'operationId': operation, 'version': 2,
                       'facts': [{'id': fact['id'], 'revision': fact['revision']}], 'draft': None}
    expected = {'goalId': goal, 'revision': count,
                'context': {'note': '', 'selectedVacancyId': second.vacancy_id, 'selectedVacancy': vacancy},
                'plan': [], 'events': events, 'vacancies': [vacancy, vacancy_summary(first)],
                'assessment': None, 'packet': expected_packet, 'applications': [], 'batches': [], 'turns': []}
    require(type(state['packet']['version']) is int and state == expected, 'choice-record-agent')
    actions = ({'kind': 'search_saved_vacancies', 'terms': SEARCH},
               {'kind': 'record_vacancy_search', 'vacancyId': second.vacancy_id},
               {'kind': 'use_reviewed_packet', 'vacancyId': second.vacancy_id, 'packetOperationId': operation})
    matched = set()
    for request, request_goal, digest in requests:
        require(operation_id(request) and request_goal == goal, 'choice-record-agent')
        for revision, action in enumerate(actions):
            value = {'goalId': goal, 'requestId': request, 'expectedRevision': revision, 'action': action}
            if digest == bytes.fromhex(sha(encoded(['update', value]))):
                require(revision not in matched, 'choice-record-agent')
                matched.add(revision)
    require(matched == set(range(count)) and len({row[0] for row in requests}) == count, 'choice-record-agent')


def read_choice(root, first, second, checks, assessment_at, packet_times):
    with record_boundary('choice-record-inventory'):
        root_id, files = witnesses(root)
    with record_boundary('choice-record-goals'):
        goals = retained_goals(root, GOAL, OTHER_GOAL)
        require(all(goal[2] is None for goal in goals), 'choice-record-goals')
        goal, other = (row[0] for row in goals)
        with cold_db(root, 'goals.sqlite3') as db:
            schema(db, ('goals',))
    with record_boundary('choice-record-receipts'):
        check_receipts(root, goal, first, second, checks)
    with record_boundary('choice-record-assessment'):
        operation, saved_at, revision, _, digest = retained_assessment(root, goal, GOAL, second, CRITERION)
        require(saved_at == assessment_at, 'choice-record-assessment')
        with cold_db(root, 'goal-vacancies.sqlite3') as db:
            schema(db, ('vacancies', 'vacancy_assessments', 'browser_assessments'), ('goal_vacancies_by_check',))
            raw, = rows(db, 'SELECT record FROM browser_assessments', 1)
            require(sha(raw[0].encode()) == digest, 'choice-record-assessment')
            source = decode(raw[0])['preview']['source']
    with record_boundary('choice-record-fact'):
        fact = _profile(root)
        require(instant(fact['confirmedAt']) <= instant(saved_at), 'choice-record-fact')
        with cold_db(root, 'career-profile.sqlite3') as db:
            schema(db, ('profile_facts', 'profile_receipts'))
    with record_boundary('choice-record-packets'):
        packets, reviewed_times = check_packets(root, goal, second, revision, source, fact, saved_at, packet_times)
    with record_boundary('choice-record-agent'):
        check_agent(root, goal, first, second, fact, packet_times, packets, reviewed_times)
    with record_boundary('choice-record-effects'):
        _effects(root)
        require(absent(root / 'application-exports'), 'choice-record-effects')
    with record_boundary('choice-record-drift'):
        require(witnesses(root) == (root_id, files), 'choice-record-drift')
    return ChoiceSnapshot(sha(canonical((root_id, files))), root_id, files, goal, other, operation, saved_at,
                          second.vacancy_id, tuple(row[0] for row in packets),
                          tuple(decode(row[4])['savedAt'] for row in packets), packets)


def read_original(root: Path, first, second, checks, assessment_at, first_at) -> ChoiceSnapshot:
    return read_choice(root, first, second, checks, assessment_at, (first_at,))


def read_selection(root: Path, first, second, checks, original: ChoiceSnapshot, second_at) -> ChoiceSnapshot:
    require(len(original.packet_rows) == 1, 'choice-record-drift')
    selected = read_choice(root, first, second, checks, original.assessment_time, (*original.packet_times, second_at))
    prior, current = dict(original.files), dict(selected.files)
    require(selected.root_identity == original.root_identity and selected.packet_rows[:1] == original.packet_rows
            and all(current[name] == prior[name] for name in STORE_NAMES if name not in (PACKETS, AGENT))
            and current[PACKETS][:5] == prior[PACKETS][:5]
            and (prior[AGENT] is None or current[AGENT][:5] == prior[AGENT][:5])
            and selected.digest != original.digest, 'choice-record-drift')
    return selected


def read_final(root: Path, first, second, checks, selected: ChoiceSnapshot) -> ChoiceSnapshot:
    require(len(selected.packet_rows) == 2, 'choice-record-drift')
    final = read_choice(root, first, second, checks, selected.assessment_time, selected.packet_times)
    require(final == selected, 'choice-record-drift')
    return final
