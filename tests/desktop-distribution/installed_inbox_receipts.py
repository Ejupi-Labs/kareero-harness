"""Private synthetic admission and cold record checks for the installed desktop.

Only the ordinary packaged pairing helper, the paired native host and read-only
copies of the specified disposable app's records are used. No browser toolbar
interaction, applicant authority or live posting is implied by these controls.
"""

from contextlib import contextmanager, closing
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import selectors
import sqlite3
import stat
import struct
import subprocess
import sys
import time
import uuid


APP_ID = 'com.ejupilabs.kareero'
ORIGIN = 'chrome-extension://abcdefghijklmnopabcdefghijklmnop/'
TITLE = 'Technicienne de laboratoire – Genève'
SEARCH = 'Technicienne'
OBSERVED_AT = '2026-04-20T08:30:45.123Z'
GOAL = 'Laboratory research'
OTHER_GOAL = 'Field studies'
CRITERION = 'internship'
MAX_FRAME = 32768
MAX_DATABASE = 8 * 1024 * 1024
HOST_TIMEOUT = 10
INBOX = 'browser-listings.sqlite3'


class VerificationError(RuntimeError):
    """Only a bounded verification reason is exposed to the caller."""


def require(condition, reason):
    if not condition:
        raise VerificationError(reason)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':'), allow_nan=False).encode('utf-8')


def canonical(value):
    return json.dumps(value, ensure_ascii=False, separators=(',', ':'), sort_keys=True, allow_nan=False).encode('utf-8')


def decode(data):
    def unique(pairs):
        value = {}
        for key, item in pairs:
            require(key not in value, 'repeated-json-field')
            value[key] = item
        return value

    def invalid(_value):
        raise VerificationError('invalid-json-number')

    try:
        return json.loads(data, object_pairs_hook=unique, parse_constant=invalid)
    except (ValueError, RecursionError, UnicodeError):
        raise VerificationError('invalid-json') from None


def decode_frame(raw):
    require(4 < len(raw) <= MAX_FRAME + 4, 'invalid-host-frame-size')
    require(struct.unpack('=I', raw[:4])[0] == len(raw) - 4, 'invalid-host-frame-length')
    try:
        answer = decode(raw[4:].decode('utf-8'))
    except UnicodeError:
        raise VerificationError('invalid-host-frame-encoding') from None
    require(type(answer) is dict, 'invalid-host-response')
    return answer


def operation_id(value):
    try:
        parsed = uuid.UUID(value)
        return parsed.version == 4 and str(parsed) == value
    except (ValueError, AttributeError, TypeError):
        return False


def instant(value):
    require(type(value) is str and 0 < len(value) <= 35 and value.endswith('Z'), 'invalid-record-time')
    try:
        parsed = datetime.fromisoformat(value[:-1] + '+00:00')
    except ValueError:
        raise VerificationError('invalid-record-time') from None
    require(parsed.utcoffset() == timezone.utc.utcoffset(parsed), 'invalid-record-time')
    return parsed


@dataclass(frozen=True)
class Posting:
    posting_id: str

    @property
    def title(self):
        return TITLE

    @property
    def observed_at(self):
        return OBSERVED_AT

    @property
    def url(self):
        return f'https://jobs.lever.co/linden-lab/{self.posting_id}'

    @property
    def payload(self):
        return {'employer': None, 'excerpt': None, 'observedAt': self.observed_at, 'schemaVersion': 2,
                'source': {'kind': 'lever-posting', 'listingId': self.posting_id,
                           'origin': 'https://jobs.lever.co', 'originalUrl': self.url}, 'title': self.title}

    @property
    def digest(self):
        return sha(canonical(self.payload))


A = Posting('46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d')
B = Posting('69e4dbac-c7b2-48c0-a225-52e09cbaf655')


@dataclass(frozen=True)
class Attempt:
    posting: Posting
    operation_id: str
    exchange_id: str

    @property
    def digest(self):
        return self.posting.digest


@dataclass(frozen=True)
class Receipt(Attempt):
    receipt_id: str

    @property
    def posting_id(self):
        return self.posting.posting_id

    @property
    def title(self):
        return self.posting.title

    @property
    def url(self):
        return self.posting.url

    @property
    def observed_at(self):
        return self.posting.observed_at

    @property
    def vacancy_id(self):
        return f'browser:{self.receipt_id}:{self.operation_id}:{self.digest}'


@dataclass(frozen=True)
class Check:
    exchange_id: str
    operation_id: str


def absent(path):
    return not os.path.lexists(path)


def no_inbox(path):
    return all(absent(path / (INBOX + suffix)) for suffix in ('', '-journal', '-wal', '-shm'))


def owned_file(path, limit, exact_mode=None):
    try:
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
            before = os.fstat(stream.fileno())
            require(stat.S_ISREG(before.st_mode) and before.st_uid == os.getuid() and before.st_nlink == 1 and
                    0 < before.st_size <= limit and before.st_mode & 0o022 == 0 and
                    (exact_mode is None or stat.S_IMODE(before.st_mode) == exact_mode), 'unexpected-verification-file')
            data = stream.read(limit + 1)
            after = os.fstat(stream.fileno())
            def identity(info):
                return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink,
                        info.st_size, info.st_mtime_ns, info.st_ctime_ns)
            require(len(data) == before.st_size and identity(before) == identity(after), 'verification-file-changed')
            # This comparison also rejects replacement while the bound handle was read.
            named = path.lstat()
            require(identity(after) == identity(named), 'verification-file-replaced')
            return data
    except OSError:
        raise VerificationError('verification-file-unavailable') from None


def private_directory(path):
    try:
        info = path.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and info.st_mode & 0o022 == 0 and
                path.resolve() == path, 'untrusted-private-directory')
    except OSError:
        raise VerificationError('private-directory-unavailable') from None


class Receiver:
    def __init__(self, binary, env):
        self.binary = Path(binary)
        self.env = dict(env)
        require(all(name in self.env for name in ('HOME', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME')), 'private-environment-required')
        self.home = Path(self.env['HOME'])
        data = Path(self.env['XDG_DATA_HOME'])
        config = Path(self.env['XDG_CONFIG_HOME'])
        require(self.home.is_absolute() and self.binary.is_absolute() and '..' not in self.home.parts and
                all(p.is_absolute() and '..' not in p.parts and p.is_relative_to(self.home) for p in (data, config)) and
                'CHROME_CONFIG_HOME' not in self.env and 'CHROME_USER_DATA_DIR' not in self.env, 'private-environment-required')
        self.data = data / APP_ID
        self.manifest = config / 'google-chrome/NativeMessagingHosts' / (APP_ID + '.listing.json')
        self.paired = self.data / 'native-messaging/kareero-listing-host'
        self._checks = []
        self._used = set()
        self._prepared = {}
        self._submitted = set()
        self._qualified = False
        self._paired_digest = None

    @property
    def checks(self):
        return tuple(self._checks)

    def fresh(self):
        value = str(uuid.uuid4())
        require(value not in self._used, 'repeated-exchange-identity')
        self._used.add(value)
        return value

    def pair(self, pair_script):
        """Run the verified package's ordinary registration for the explicit test caller."""
        pair_script = Path(pair_script)
        require(pair_script.is_absolute() and self.binary.name == 'kareero-listing-host' and
                pair_script.name == 'pair_listing_browser.py' and absent(self.manifest) and not self._qualified,
                'unexpected-pairing-target')
        private_directory(self.home)
        try:
            source = self.binary.resolve(strict=True)
            script = pair_script.resolve(strict=True)
            # Both explicit paths come from the already verified release inventory.
            require(script.parent == source.parent, 'unexpected-pairing-source')
            expected = sha(owned_file(source, 128 * 1024 * 1024))
            result = subprocess.run([sys.executable, '-B', script, 'install', '--browser', 'chrome', '--extension-origin', ORIGIN,
                                     '--host', source], env=self.env, stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL, timeout=20)
            require(result.returncode == 0, 'pairing-failed')
            manifest = decode(owned_file(self.manifest, 8192, 0o600))
            require(manifest == {'name': APP_ID + '.listing', 'description': 'Review a browser listing in Kareero',
                                 'path': str(self.paired), 'type': 'stdio', 'allowed_origins': [ORIGIN]}, 'pairing-manifest-mismatch')
            require(owned_file(self.data / 'listing-companion.origin', 100, 0o600) == (ORIGIN + '\n').encode() and
                    sha(owned_file(self.paired, 128 * 1024 * 1024, 0o700)) == expected, 'paired-host-mismatch')
            self._paired_digest = expected
        except (OSError, subprocess.SubprocessError):
            raise VerificationError('pairing-unavailable') from None

    def _exchange(self, request):
        """One actual process per frame, bounded output and wait, no logged host bytes."""
        require(self._paired_digest is not None and sha(owned_file(self.paired, 128 * 1024 * 1024, 0o700)) == self._paired_digest,
                'paired-host-unavailable')
        wire = encoded(request)
        # All closed synthetic requests fit below the minimum Linux atomic pipe size.
        require(0 < len(wire) <= 4092, 'oversized-synthetic-request')
        process = None
        deadline = time.monotonic() + HOST_TIMEOUT
        try:
            process = subprocess.Popen([self.paired, ORIGIN], env=self.env, stdin=subprocess.PIPE,
                                       stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            with closing(process.stdin), closing(process.stdout), selectors.DefaultSelector() as selector:
                process.stdin.write(struct.pack('=I', len(wire)) + wire)
                process.stdin.close()
                selector.register(process.stdout, selectors.EVENT_READ)
                out = bytearray()
                while True:
                    remaining = deadline - time.monotonic()
                    require(remaining > 0 and selector.select(remaining), 'host-response-timeout')
                    block = os.read(process.stdout.fileno(), min(4096, MAX_FRAME + 5 - len(out)))
                    if not block:
                        break
                    out.extend(block)
                    require(len(out) <= MAX_FRAME + 4, 'oversized-host-response')
                require(process.wait(timeout=max(0.01, deadline - time.monotonic())) == 0, 'host-process-refused')
                return decode_frame(bytes(out))
        except (OSError, subprocess.SubprocessError):
            raise VerificationError('host-response-unconfirmed') from None
        finally:
            if process is not None and process.poll() is None:
                process.kill()
                process.wait(timeout=3)

    def probe(self):
        require(no_inbox(self.data), 'inbox-existed-before-support')
        exchange = self.fresh()
        answer = self._exchange({'version': 1, 'kind': 'LISTING_SUPPORT', 'exchangeId': exchange})
        require(type(answer.get('version')) is int and type(answer.get('schemaVersion')) is int and
                answer == {'version': 1, 'kind': 'LISTING_SUPPORT_RESULT', 'exchangeId': exchange,
                           'schemaVersion': 2, 'sourceKind': 'lever-posting'}, 'support-mismatch')
        require(no_inbox(self.data), 'support-created-inbox')
        self._qualified = True

    def begin(self, posting):
        """Keep the attempt before dispatch so a lost reply permits exact STATUS only."""
        require(self._qualified and posting in (A, B), 'synthetic-send-not-qualified')
        attempt = Attempt(posting, self.fresh(), self.fresh())
        self._prepared[attempt.operation_id] = attempt
        return attempt

    def admit(self, posting):
        return self.submit(self.begin(posting))

    def submit(self, attempt):
        require(self._qualified and self._prepared.get(attempt.operation_id) == attempt, 'synthetic-send-not-qualified')
        require(attempt.operation_id not in self._submitted, 'original-send-already-dispatched')
        self._submitted.add(attempt.operation_id)
        request = {'version': 1, 'kind': 'SUBMIT', 'exchangeId': attempt.exchange_id,
                   'operationId': attempt.operation_id, 'payloadSha256': attempt.digest, 'payload': attempt.posting.payload}
        answer = self._exchange(request)
        expected = self._correlation(request, 'SUBMIT_RESULT', 'COMMITTED')
        return self._receipt(answer, attempt, expected)

    @staticmethod
    def _correlation(request, reply_kind, outcome):
        return {'version': 1, 'kind': reply_kind, 'exchangeId': request['exchangeId'],
                'operationId': request['operationId'], 'payloadSha256': request['payloadSha256'], 'outcome': outcome}

    @staticmethod
    def _receipt(answer, attempt, expected):
        receipt_id = answer.get('commitReceiptId')
        require(type(answer.get('version')) is int and operation_id(receipt_id) and
                receipt_id not in (attempt.operation_id, attempt.exchange_id) and
                answer == expected | {'commitReceiptId': receipt_id, 'committedExchangeId': attempt.exchange_id},
                'original-receipt-mismatch')
        return Receipt(attempt.posting, attempt.operation_id, attempt.exchange_id, receipt_id)

    def recover(self, attempt, slot):
        """Use a fresh STATUS exchange to recover the original committed receipt."""
        require(attempt.operation_id in self._submitted and self._prepared.get(attempt.operation_id) == attempt,
                'original-send-not-dispatched')
        receipt, _ = self._status(attempt, slot)
        return receipt

    def check(self, receipt, slot):
        _, checked = self._status(receipt, slot)
        return checked

    def _status(self, attempt, slot):
        require(self._qualified and attempt.posting in (A, B) and slot in ('MATCHING_CURRENT', 'EMPTY') and
                operation_id(attempt.operation_id) and operation_id(attempt.exchange_id), 'invalid-status-request')
        exchange = self.fresh()
        require(exchange not in (attempt.operation_id, attempt.exchange_id), 'repeated-status-exchange')
        request = {'version': 1, 'kind': 'STATUS', 'operationId': attempt.operation_id,
                   'exchangeId': exchange, 'payloadSha256': attempt.digest}
        answer = self._exchange(request)
        current = answer.get('currentSlot')
        require(type(current) is dict and set(current) == {'state', 'checkedAt'} and current['state'] == slot,
                'original-slot-mismatch')
        instant(current['checkedAt'])
        expected = self._correlation(request, 'STATUS_RESULT', 'RECORDED_FOR_THIS_SEND') | {'currentSlot': current}
        retained = self._receipt(answer, attempt, expected)
        if isinstance(attempt, Receipt):
            require(retained == attempt, 'original-receipt-changed')
        checked = Check(exchange, attempt.operation_id)
        self._checks.append(checked)
        return retained, checked


@dataclass(frozen=True)
class Snapshot:
    earlier_goal_id: str
    later_goal_id: str
    assessment_operation: str
    assessment_time: str
    selected_vacancy: str
    retained_digest: str


@contextmanager
def cold_db(directory, name, optional=False):
    path = directory / name
    require(all(absent(directory / (name + suffix)) for suffix in ('-wal', '-shm', '-journal')), 'store-not-cold')
    if optional and absent(path):
        yield None
        return
    raw = owned_file(path, MAX_DATABASE, 0o600)
    try:
        with closing(sqlite3.connect(':memory:')) as db:
            # Query an in-memory copy, so even SQLite initialization cannot touch the profile.
            db.deserialize(raw)
            db.execute('PRAGMA trusted_schema=OFF')
            db.execute('PRAGMA query_only=ON')
            require(db.execute('PRAGMA quick_check(1)').fetchone() == ('ok',), 'store-integrity-unconfirmed')
            yield db
    except (sqlite3.Error, AttributeError):
        raise VerificationError('store-read-unavailable') from None
    require(all(absent(directory / (name + suffix)) for suffix in ('-wal', '-shm', '-journal')) and
            raw == owned_file(path, MAX_DATABASE, 0o600), 'store-changed-during-read')


def rows(db, query, maximum=20):
    result = db.execute(query).fetchmany(maximum + 1)
    require(len(result) <= maximum, 'unexpected-store-cardinality')
    return result


def header(db, app, versions):
    found = db.execute('SELECT application_id,user_version FROM pragma_application_id,pragma_user_version').fetchone()
    require(found[0] == app and found[1] in versions, 'unexpected-store-version')
    return found[1]


def empty(db, table):
    # The table names passed here are fixed repository schemas.
    require(db.execute(f'SELECT 1 FROM "{table}" LIMIT 1').fetchone() is None, 'unexpected-application-effect')


def empty_optional_store(root, name):
    with cold_db(root, name, optional=True) as db:
        if db is not None:
            for (name,) in rows(db, "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'"):
                require(type(name) is str and name.isascii() and name.replace('_', '').isalnum(), 'unexpected-effect-table')
                empty(db, name)


def retained_goals(root, earlier_title, later_title):
    with cold_db(root, 'goals.sqlite3') as db:
        header(db, 0, (1,))
        values = rows(db, 'SELECT id,title,aim,created_at FROM goals ORDER BY created_at,id', 2)
        require(len(values) == 2 and [v[1] for v in values] == [earlier_title, later_title] and
                all(operation_id(v[0]) for v in values) and values[0][0] != values[1][0] and
                instant(values[0][3]) < instant(values[1][3]), 'wrong-saved-goals')
        return values


def retained_inbox(root, goal, first, second, checks):
    receipts = (first, second)
    require(len(checks) <= 16, 'check-ledger-invalid')
    expected_exchanges = {(r.exchange_id, ORIGIN, r.operation_id, 'SUBMIT') for r in receipts}
    expected_exchanges.update((c.exchange_id, ORIGIN, c.operation_id, 'STATUS') for c in checks)
    require(len(expected_exchanges) == 2 + len(checks) and all(operation_id(c.exchange_id) and
            c.operation_id in (first.operation_id, second.operation_id) for c in checks), 'check-ledger-invalid')
    with cold_db(root, INBOX) as db:
        header(db, 1263095384, (2,))
        operations = rows(db, 'SELECT origin,operation,digest,first_seen,retry_exchange,committed_exchange,receipt FROM operations ORDER BY operation', 2)
        listings = rows(db, 'SELECT receipt,payload,goal_id FROM listings ORDER BY receipt', 2)
        actual_exchanges = rows(db, 'SELECT exchange,origin,operation,kind FROM exchanges', len(expected_exchanges))
        require(len(actual_exchanges) == len(expected_exchanges) and set(actual_exchanges) == expected_exchanges, 'receiver-exchange-ledger-mismatch')
        require(len(operations) == len(listings) == 2, 'unexpected-inbox-cardinality')
        for receipt in receipts:
            matching = [o for o in operations if o[1] == receipt.operation_id]
            require(len(matching) == 1, 'original-operation-missing')
            origin, _, digest, first_seen, grant, exchange, saved = matching[0]
            require(origin == ORIGIN and digest == receipt.digest and type(first_seen) is int and first_seen > 0 and
                    grant is None and exchange == receipt.exchange_id and saved == receipt.receipt_id, 'original-operation-changed')
            require((receipt.receipt_id, canonical(receipt.posting.payload), goal) in listings, 'linked-observation-mismatch')
        # Return exact accepted and linked records while comparing STATUS independently.
        return operations, [(receipt, sha(payload), owner) for receipt, payload, owner in listings]


def retained_assessment(root, goal, title, second, criterion):
    with cold_db(root, 'goal-vacancies.sqlite3') as db:
        header(db, 0x4b565343, (3,))
        empty(db, 'vacancies')
        empty(db, 'vacancy_assessments')
        table = rows(db, 'SELECT operation_id,goal_id,vacancy_id,record FROM browser_assessments', 1)
        require(len(table) == 1, 'assessment-cardinality-mismatch')
    operation, owner, vacancy, raw = table[0]
    require(operation_id(operation) and owner == goal and vacancy == second.vacancy_id and type(raw) is str, 'assessment-identity-mismatch')
    record = decode(raw)
    require(type(record) is dict, 'assessment-record-invalid')
    source = {'goalId': goal, 'goalTitle': title, 'vacancyId': second.vacancy_id, 'listingId': second.posting_id,
              'listingTitle': second.title, 'provider': 'Browser', 'postingIndex': None, 'source': None,
              'observedAt': second.observed_at, 'lastCheckedAt': None, 'referenceState': 'attached',
              'advertisedType': None, 'browserObservation': {'operationId': second.operation_id,
              'payloadSha256': second.digest, 'commitReceiptId': second.receipt_id, 'payload': second.posting.payload}}
    revision = sha(encoded(source))
    draft = {'selection': {'goalId': goal, 'vacancyId': second.vacancy_id, 'postingIndex': None, 'revision': revision},
             'criteria': {'placement': {'wanted': criterion, 'evidence': {'kind': 'unknown'}}, 'pay': None, 'office': None}}
    finding = {'criterion': 'Placement type', 'expected': criterion, 'observed': None,
               'origin': 'No confirmed evidence', 'quote': None, 'outcome': 'unknown',
               'reason': 'There is no comparable confirmed evidence.', 'followUp': 'What type of placement is offered?'}
    request = record.get('request')
    require(type(request) is dict, 'assessment-record-invalid')
    interpreted = request.get('interpretedAt')
    saved_at = record.get('savedAt')
    require(instant(saved_at) >= instant(interpreted), 'assessment-time-mismatch')
    require(record == {'request': {'operationId': operation, 'draft': draft, 'interpretedAt': interpreted},
                       'preview': {'source': source, 'findings': [finding], 'interpretedAt': interpreted},
                       'savedAt': saved_at}, 'assessment-source-or-finding-mismatch')
    return operation, saved_at, revision, finding, sha(raw.encode())


def vacancy_summary(receipt):
    return {'id': receipt.vacancy_id, 'title': receipt.title, 'employer': None,
            'provider': 'Browser', 'observedAt': receipt.observed_at}


def retained_agent(root, goal, other, first, second, revision, finding):
    with cold_db(root, 'goal-agent.sqlite3') as db:
        version = header(db, 0x4b474153, (1, 2, 3))
        empty(db, 'delivery_claims')
        if version >= 2:
            for table in ('history_reviews', 'history_requests', 'history_rows', 'submission_sources'):
                empty(db, table)
        if version == 3:
            for table in ('gmail_mandates', 'gmail_mandate_requests', 'gmail_mandate_attempts'):
                empty(db, table)
        sessions = rows(db, 'SELECT goal_id,revision,state FROM sessions ORDER BY goal_id', 2)
        require(len(sessions) >= 1 and len({row[0] for row in sessions}) == len(sessions) and
                all(row[0] in (goal, other) for row in sessions), 'agent-session-cardinality-mismatch')
        require(len([row for row in sessions if row[0] == goal]) == 1, 'selected-agent-session-missing')
        for owner, number, raw in sessions:
            state = decode(raw)
            require(type(state) is dict and state.get('goalId') == owner and state.get('revision') == number and
                    type(number) is int and number > 0 and state.get('applications') == [] and state.get('packet') is None and
                    state.get('companionApplications', []) == [] and state.get('batches') == [] and state.get('turns') == [],
                    'agent-session-effect-or-identity-mismatch')
            context = state.get('context')
            require(type(context) is dict and 'selectedVacancyId' in context and 'selectedVacancy' in context,
                    'agent-selection-invalid')
            if owner == goal:
                require(context['selectedVacancyId'] == second.vacancy_id and
                        context['selectedVacancy'] == vacancy_summary(second), 'agent-selected-wrong-posting')
                vacancies = state.get('vacancies')
                require(type(vacancies) is list and len(vacancies) == 2 and vacancy_summary(first) in vacancies and
                        vacancy_summary(second) in vacancies, 'agent-search-mismatch')
                checked = state.get('assessment')
                require(checked is None or checked == {'vacancyId': second.vacancy_id, 'sourceRevision': revision,
                        'needsReview': False, 'findings': [finding]}, 'agent-assessment-mismatch')
            else:
                require(context['selectedVacancyId'] is None and context['selectedVacancy'] is None and
                        state.get('assessment') is None and state.get('vacancies') == [], 'other-goal-agent-not-empty')
        requests = rows(db, 'SELECT id,goal_id,hex(digest) FROM requests ORDER BY id')
        require(all(operation_id(item[0]) and item[1] in (goal, other) and len(item[2]) == 64 for item in requests),
                'agent-request-record-invalid')
        return [(owner, number, sha(raw.encode())) for owner, number, raw in sessions], requests


def snapshot(data, first, second, earlier_title=GOAL, later_title=OTHER_GOAL, criterion=CRITERION, *, checks=()):
    """Compare only private state after normal desktop closure, never modify it.

    Full durable STATUS exchanges must match the witnessed list. They are
    excluded from the comparable retained digest, so an explicit additional
    exact Check can be compared separately if the calling route needs one.
    """
    root = Path(data)
    private_directory(root)
    require(first.posting == A and second.posting == B and len({first.operation_id, first.exchange_id, first.receipt_id,
            second.operation_id, second.exchange_id, second.receipt_id}) == 6 and all(operation_id(value) for value in
            (first.operation_id, first.exchange_id, first.receipt_id, second.operation_id, second.exchange_id, second.receipt_id)),
            'fixture-receipts-invalid')
    goals = retained_goals(root, earlier_title, later_title)
    goal, other = goals[0][0], goals[1][0]
    operations, listings = retained_inbox(root, goal, first, second, checks)
    operation, saved_at, revision, finding, assessment_digest = retained_assessment(root, goal, earlier_title, second, criterion)
    agent = retained_agent(root, goal, other, first, second, revision, finding)
    require(absent(root / 'application-history-recovery'), 'unexpected-application-history-recovery')
    for store in ('application-packets.sqlite3', 'application-actions.sqlite3', 'application-followup.sqlite3',
                  'campaign-document-packets.sqlite3', 'campaign-reviewed-materials.sqlite3', 'campaigns.sqlite3',
                  'career-documents.sqlite3', 'prior-application-reports.sqlite3', 'manual-listings.sqlite3'):
        empty_optional_store(root, store)
    retained_digest = sha(canonical([goals, operations, listings, assessment_digest, agent]))
    return Snapshot(goal, other, operation, saved_at, second.vacancy_id, retained_digest)
