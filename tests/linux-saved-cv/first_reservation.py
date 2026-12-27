"""Observe the current native review writer and the original first reservation.

Only actual processes of the selected disposable test image may supply actor
observations. The ledger, original file, kernel locks and retained review rows
are checked independently of their reported boundary names.
"""

from contextlib import ExitStack, contextmanager
from contextvars import ContextVar
import ctypes
import fcntl
import os
import stat
from pathlib import Path
import uuid

import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records
from visit_progress import (
    CHOICE_CHECKPOINT_DEADLINE, CHOICE_DEADLINE_REFUSALS,
    GUARD_FIRST_SEQUENCE_CASES, GUARD_FIRST_SEQUENCE_REFUSALS, STEPS, VisitTimeout,
)


COUNTS = {
    "reservationCases": 4, "reservationActors": 16, "reservationWriterActors": 6,
    "reservationWriterBaselines": 2, "reservationWriterFirstRefusals": 2,
    "reservationWriterGuardFirstBlocks": 2, "reservationWriterAfterRelease": 2,
    "reservationPeerRefusals": 2, "reservationConfirmed": 2, "reservationColdReads": 4,
    "reservationEmptyReads": 4,
    "reservationOriginalLockChecks": 4, "reservationUnpublishedRows": 2,
    "reservationPassageConfirmations": 4, "reservationPassageReopens": 2,
    "reservationPassageColdReads": 4,
}
RESERVATION_SELECTOR = publication.INSPECTION_SELECTOR.replace("::inspection_actor", "::first_reservation_actor")
WRITER_SELECTOR = publication.PUBLISHED_SELECTOR.replace("::published_save_actor", "::published_reservation_writer_actor")
LOCK = publication.INSPECTION_CHILD + "/saved-cv-inspection.lock"
LEDGER = publication.INSPECTION_LEDGER
JOURNAL = LEDGER + "-journal"
ORIGINAL = observe.MATERIALS
OPERATION = "original-first-reservation"
ATTEMPT = "original-first-attempt"
CONFIGURATION = observe.digest(b"disposable reservation configuration")
RESERVED_BYTE = 0x40000001


def require(condition, category="RESERVATION_RECORDS"):
    observe.require(condition, category)


_sequence_failures = ContextVar("guard_first_sequence_failures", default=None)
_guard_case = ContextVar("guard_first_case", default=None)


@contextmanager
def guard_sequence(report, route, ordinal):
    if ((report.get("schema"), report.get("case")) != ("linux-saved-cv-v9", "FIRST_RESERVATION")
            or (route, ordinal) not in GUARD_FIRST_SEQUENCE_CASES):
        yield
        return
    failures = []
    reset = _sequence_failures.set(failures)
    reset_case = _guard_case.set((route, ordinal))
    try:
        yield
    except VisitTimeout:
        raise
    except Exception as error:
        # Actor teardown can replace the original exception while unwinding.
        if failures and failures[0] is not error:
            raise failures[0] from None
        raise
    finally:
        _guard_case.reset(reset_case)
        _sequence_failures.reset(reset)


def sequence_require(condition, boundary):
    if condition:
        return
    failures = _sequence_failures.get()
    label = f"RESERVATION_SEQUENCE_{boundary}"
    if failures is None or label not in GUARD_FIRST_SEQUENCE_REFUSALS:
        raise observe.Refusal("RESERVATION_SEQUENCE")
    failure = observe.Refusal(label)
    if not failures:
        failures.append(failure)
    raise failure


def require_kernel_lock(raw, pid, device, inode, kind, start, end, access='WRITE'):
    owner = []
    for line in raw.splitlines():
        parts = line.split()
        if len(parts) != 8 or not parts[0].removesuffix(':').isdigit() or parts[1] != kind:
            continue
        try:
            major, minor, number = parts[5].split(':')
            same = (int(major, 16), int(minor, 16), int(number)) == (*device, inode)
        except ValueError:
            continue
        if same and parts[6:] == [start, end]:
            owner.append(parts[2:5])
    require(access in ('READ', 'WRITE') and owner == [["ADVISORY", access, str(pid)]], "RESERVATION_LOCK")


class Flock(ctypes.Structure):
    _fields_ = [("kind", ctypes.c_short), ("whence", ctypes.c_short),
                ("start", ctypes.c_longlong), ("length", ctypes.c_longlong),
                ("pid", ctypes.c_int)]


def reserved_owner(path, entry):
    """Ask the kernel about the named original itself, including on subvolumes."""
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        require(observe.native_handle(fd) == (entry.device, entry.inode, *entry.handle), "RESERVATION_LOCK")
        query = Flock(fcntl.F_WRLCK, os.SEEK_SET, RESERVED_BYTE, 1, 0)
        answer = Flock.from_buffer_copy(fcntl.fcntl(fd, fcntl.F_GETLK, bytes(query)))
        if answer.kind == fcntl.F_UNLCK:
            return None
        require((answer.kind, answer.whence, answer.start, answer.length) ==
                (fcntl.F_WRLCK, os.SEEK_SET, RESERVED_BYTE, 1) and answer.pid > 0, "RESERVATION_LOCK")
        return answer.pid
    finally:
        os.close(fd)


def require_actor_inode(actor, case, leaf, entry, flock=False, access='WRITE'):
    """Correlate the paused process's open descriptor with the physical original."""
    actor.attest()
    require(publication.native_identity(case.root / leaf) == (entry.device, entry.inode, *entry.handle),
            "RESERVATION_LOCK")
    proc = Path('/proc') / str(actor.process.pid)
    descriptors = []
    for fd in (proc / 'fd').iterdir():
        meta = fd.stat()
        if (meta.st_dev, meta.st_ino) == (entry.device, entry.inode):
            require(os.readlink(fd) == str(case.root / leaf), "RESERVATION_LOCK")
            descriptors.append(fd.name)
    require(descriptors, "RESERVATION_LOCK")
    if flock:
        locks = [line.removeprefix('lock:').strip() for fd in descriptors
                 for line in (proc / 'fdinfo' / fd).read_text().splitlines() if line.startswith('lock:')]
        # fdinfo identifies the lock on this exact open description. A subvolume
        # may expose a different superblock device in locks; use its own line's
        # device only after the open descriptor and kernel inode have matched.
        require(len(locks) == 1, "RESERVATION_LOCK")
        device = locks[0].split()[5].split(':')[:2]
        require_kernel_lock(locks[0], actor.process.pid, tuple(int(part, 16) for part in device),
                            entry.inode, 'FLOCK', '0', 'EOF', access)
    else:
        require(reserved_owner(case.root / leaf, entry) == actor.process.pid, "RESERVATION_LOCK")


class ReservationActor(publication.Actor):
    actor_counter = "reservationActors"

    def __init__(self, run, case, mode):
        require(mode in ('refuse', 'reserve', 'reserve-withheld', 'reserve-recorded', 'choose-passages', 'race-lose', 'cold', 'empty',
                         'lock-without-proof', 'unresolved', 'force-loss'), "RESERVATION_SEQUENCE")
        super().__init__(run, case, mode, ())
        self.mode = mode
        self._reservation_process_role = {
            "choose-passages": "CHOICE",
            "reserve-recorded": "WINNER",
            "refuse": "COMPETITOR", "race-lose": "COMPETITOR",
            "cold": "COLD", "empty": "COLD", "lock-without-proof": "COLD",
        }.get(mode)
        self.point = None
        self._verified_first_choice = False
        self._verified_correction = False
        self._choice_scope = None
        self._first_proof_complete = False
        self._correction_granted = False
        self.command = ('--ignored', '--exact', RESERVATION_SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty')
        self.test_prefix = f'test {RESERVATION_SELECTOR} ... '
        self.activity = self
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_TEST']
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_PAUSE']
        self.environment['KAREERO_INSPECTION_RESERVATION_CASE'] = mode

    def _v9_choice(self):
        if not hasattr(self, "launched_at") or self.mode != "choose-passages":
            return False
        report = getattr(self.run, "report", {})
        return report.get("schema") == "linux-saved-cv-v9" and report.get("case") == "FIRST_RESERVATION"

    def bind_choice_progress(self, route):
        case = _guard_case.get()
        failures = _sequence_failures.get()
        if (self._v9_choice() and self._choice_scope is None and case is not None
                and case[0] == route and failures is not None):
            self._choice_scope = case, failures

    def _raise_choice_deadline(self, error):
        # Called only from an actual time check or from the original raised
        # stream failure. Formatting an unused refusal cannot record a fault.
        if (error.args != (CHOICE_CHECKPOINT_DEADLINE,) or not self._v9_choice()
                or self._reservation_process_role != "CHOICE" or self._choice_scope is None):
            raise error
        case, failures = self._choice_scope
        position = getattr(getattr(self.run, "progress", None), "position", None)
        if (_sequence_failures.get() is not failures or _guard_case.get() != case
                or type(position) is not int or not 1 <= position <= len(STEPS)
                or STEPS[position - 1] != ("first-reservation", case[1])
                or not self._first_proof_complete or not self._verified_first_choice):
            raise error
        detail = None
        if self._correction_granted and self.deadline == self.launched_at + 180:
            if self.point == "passages-confirmed" and not self._verified_correction:
                detail = "CORRECTION"
            elif self.point == "passages-corrected" and self._verified_correction:
                detail = "CORRECTED"
        elif not self._correction_granted and self.deadline == self.launched_at + 120:
            if self.point == "passages-confirmed" and not self._verified_correction:
                detail = "FIRST_PROOF"
        reason = f"{CHOICE_CHECKPOINT_DEADLINE}_{detail}"
        if reason not in CHOICE_DEADLINE_REFUSALS:
            raise error
        failure = observe.Refusal(reason)
        if not failures:
            failures.append(failure)
        raise failure from None

    def _choice_time_left(self):
        if not self._v9_choice():
            return None
        progress = getattr(self.run, "progress", None)
        if progress is not None:
            progress._time()
        remaining = self.deadline - publication.time.monotonic()
        if remaining <= 0:
            self._raise_choice_deadline(observe.Refusal(self._process_refusal("DEADLINE")))
        return remaining

    def grant_choice_correction(self, route):
        sequence_require(route in ("campaign", "panta") and self._v9_choice()
                and getattr(self.run, "progress", None) is not None
                and self.point == "passages-confirmed" and self._verified_first_choice
                and not self._correction_granted and self.deadline == self.launched_at + 120,
                "CHOICE_CORRECTION")
        self._first_proof_complete = True
        self._choice_time_left()
        self.deadline = self.launched_at + 180
        self._correction_granted = True

    def read_more(self):
        try:
            return super().read_more()
        except observe.Refusal as error:
            self._raise_choice_deadline(error)

    def line(self):
        self._choice_time_left()
        line = super().line()
        self._choice_time_left()
        return line

    def reply(self, answer="continue"):
        self._choice_time_left()
        super().reply(answer)

    def _retirement_timeout(self):
        remaining = self._choice_time_left()
        ordinary = super()._retirement_timeout()
        return ordinary if remaining is None else min(ordinary, remaining)

    def completed_process(self):
        try:
            retired = super().completed_process()
        except publication.subprocess.TimeoutExpired:
            self._choice_time_left()
            raise
        self._choice_time_left()
        return retired

    def accept(self, token):
        require(token == 'INSPECTION ready -', 'RESERVATION_SEQUENCE')

    def sequence_boundary(self, expected):
        mode = getattr(self, "mode", None)
        if expected == "FIRST RESERVATION COMPLETE":
            return {
                "choose-passages": "CHOICE_COMPLETION", "reserve-recorded": "WINNER_COMPLETION",
                "race-lose": "COMPETITOR_COMPLETION",
                "cold": self.cold_boundary("COMPLETION"),
            }.get(mode)
        if expected.startswith("RESERVATION MATERIALS "):
            if mode == "choose-passages":
                return "CHOICE_CORRECTION" if getattr(self, "point", None) == "passages-confirmed" else "CHOICE_CONFIRMATION"
            if mode == "reserve-recorded":
                return "WINNER_PROPOSAL"
        if expected.startswith("INSPECTION "):
            return self.checkpoint_boundary(expected.split(" ", 2)[1])
        return None

    def cold_boundary(self, edge):
        ordinal = getattr(self, "_guard_sequence_read", None)
        if ordinal == 1:
            return f"COLD_FIRST_{edge}"
        if ordinal == 2:
            return f"COLD_SECOND_{edge}"
        return None

    def checkpoint_boundary(self, point):
        mode = getattr(self, "mode", None)
        if mode == "choose-passages":
            return {"passages-confirmed": "CHOICE_CONFIRMATION", "passages-corrected": "CHOICE_CORRECTION"}.get(point)
        if mode == "reserve-recorded":
            return {
                "passages-reopened": "WINNER_REOPEN", "reservation-before-commit": "WINNER_PROPOSAL",
                "reservation-after-commit": "WINNER_COMMITMENT", "reservation-confirmed": "WINNER_REPLY",
            }.get(point)
        if mode == "race-lose" and point == "reservation-refused":
            return "COMPETITOR_REFUSAL"
        if mode == "cold" and point == "reservation-cold":
            return self.cold_boundary("READ")
        return None

    def marker(self, expected):
        sequence_require(self.nonempty() == expected, self.sequence_boundary(expected))

    def paused(self, point, digest=None):
        self.marker(f'INSPECTION {point} {digest or "-"}')
        self.attest()
        self._choice_time_left()
        self.point = point
        self._process_boundary = "CHECKPOINT"
        if isinstance(digest, str) and observe.DIGEST.fullmatch(digest):
            if point == "passages-confirmed":
                self._verified_first_choice = True
            elif point == "passages-corrected":
                self._verified_correction = True

    def materials(self, outcome):
        require(outcome in ('HELD', 'REFUSED'), 'RESERVATION_SEQUENCE')
        self.marker('RESERVATION MATERIALS BEGIN')
        self.marker('RESERVATION MATERIALS ' + outcome)

    def payload(self, point, binding_digest, expected=None):
        fields = self.nonempty().split(' ')
        sequence_require(len(fields) == 4 and fields[:3] == ['RESERVATION', 'PAYLOAD', point]
                         and observe.DIGEST.fullmatch(fields[3]) and (expected is None or fields[3] == expected),
                         self.checkpoint_boundary(point))
        self.paused(point, binding_digest)
        return fields[3]

    def finish(self):
        self.reply()
        self.marker('FIRST RESERVATION COMPLETE')
        require(self.completed_process(), 'RESERVATION_ACTOR')

    def finish_interrupted(self, retired):
        require(retired, 'ORDINARY_RETIREMENT')
        require(self.mode == 'reserve-withheld' and self.point in (
            'reservation-before-commit', 'reservation-after-commit', 'reservation-before-reply'),
            'RESERVATION_SEQUENCE')
        self.point = None


class WriterActor(publication.Actor):
    actor_counter = "reservationWriterActors"

    def __init__(self, run, case, order):
        require(order in ('baseline', 'writer-first', 'guard-first'), 'RESERVATION_SEQUENCE')
        super().__init__(run, case, order, ())
        self._reservation_process_role = "WRITER"
        self.command = ('--ignored', '--exact', WRITER_SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty')
        self.test_prefix = f'test {WRITER_SELECTOR} ... '
        self.activity = self
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_TEST']
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_PAUSE']
        self.environment['KAREERO_INSPECTION_WRITER_CASE'] = 'review'
        self.environment['KAREERO_INSPECTION_WRITER_ORDER'] = order

    def accept(self, token):
        sequence_require(token == 'WRITER READY', 'WRITER_READY')

    def marker(self, expected):
        resumed = getattr(self, "_sequence_resumed", False)
        boundary = {
            "WRITER PREPARED": "WRITER_READY",
            "WRITER BEFORE store-open": "WRITER_RESUME_STORE_OPEN" if resumed else "WRITER_STORE_OPEN",
            "WRITER BEFORE store-begin": "WRITER_RESUME_STORE_BEGIN" if resumed else "WRITER_STORE_BEGIN",
            "WRITER BLOCKED": "WRITER_BLOCKED",
            # After release only the final completion has a dedicated result label.
            "RESERVATION WRITER COMPLETE": "WRITER_COMPLETION",
        }.get(expected)
        sequence_require(self.nonempty() == expected, boundary)

    def prepared(self):
        self.reply()
        self.marker('WRITER PREPARED')
        self.attest()
        self._process_boundary = "CHECKPOINT"

    def begin(self, outcome):
        self._sequence_resumed = outcome == 'WRITER HELD store-begin'
        self.reply()
        self.marker('WRITER BEFORE store-open')
        self.marker('WRITER BEFORE store-begin')
        self.marker(outcome)
        if outcome == 'WRITER BLOCKED':
            self.attest()

    def finish(self):
        self.marker('RESERVATION WRITER COMPLETE')
        require(self.completed_process(), 'RESERVATION_ACTOR')


def verify_row(row, generation, binding, lock, nonce, proof):
    require(len(row) == 7 and row[:4] == (1, OPERATION, binding['fileVersionId'], ATTEMPT)
            and type(row[6]) is int and row[6] == 0 and observe.digest(row[4].encode()) == row[5])
    raw = row[4]
    payload = observe.closed_json(raw)
    require(set(payload) == {'generation', 'reservation', 'legacy'} and payload['generation'] == generation
            and payload['legacy'] is None and records.canonical(payload) == raw.encode())
    reservation = payload['reservation']
    require(set(reservation) == {'request', 'attempt_id', 'requested_configuration', 'store_witness',
                                 'first_snapshot', 'lock'})
    require(reservation['request'] == {'operationId': OPERATION, 'binding': binding, 'intent': {'action': 'start'}}
            and reservation['attempt_id'] == ATTEMPT and reservation['requested_configuration'] == CONFIGURATION
            and observe.canonical_uuid(reservation['store_witness']) and reservation['first_snapshot'] is True
            and reservation['lock'] == {'file': lock, 'nonce': nonce}
            and observe.digest(records.canonical(reservation)) == proof)
    return reservation


def materials_rows(case):
    with observe.reader(case.root / ORIGINAL, 0x4b434d54) as db:
        published_save_records.exact_schema(db, 2, published_save_records.MATERIALS_SCHEMA)
        return {name: observe.rows(db, 'SELECT * FROM ' + name + ' ORDER BY 1', 16)
                for name in ('material_reviews', 'cv_drafts', 'cv_draft_revisions', 'cv_order_saves', 'cv_draft_file_claims')}


def unchanged_files(before, current, *, changed=(), added=()):
    require(set(current) == set(before) | set(added))
    for leaf, entry in before.items():
        actual = current[leaf]
        require(publication.identity(actual) == publication.identity(entry))
        if leaf not in changed:
            require(actual == entry)


def verify_review_append(before, after):
    require(set(before) == set(after))
    earlier = before['material_reviews']
    history = after['material_reviews']
    require(len(history) == len(earlier) + 1 and set(earlier) <= set(history))
    require(all(after[table] == old for table, old in before.items() if table != 'material_reviews'))
    [new] = set(history) - set(earlier)
    require(len(new) == 9)
    operation, goal, review, draft, token, raw, content, digest, attempted = new
    require(observe.canonical_uuid(operation) and observe.canonical_uuid(goal) and observe.canonical_uuid(token)
            and type(raw) is str and type(content) is bytes and 0 < len(content) <= 512 * 1024
            and type(attempted) is int and attempted == 0
            and not any(existing[0] == operation or existing[4] == token for existing in earlier)
            and all(type(value) is str and observe.DIGEST.fullmatch(value) for value in (review, draft, digest)))
    value = observe.closed_json(raw)
    require(observe.digest(content) == digest and observe.digest(raw.encode()) == draft
            and observe.digest(records.canonical([value, digest])) == review)

    require(len(before['cv_drafts']) == 1 and len(before['cv_drafts'][0]) == 6)
    _, _, _, scope_raw, _, head_operation = before['cv_drafts'][0]
    scope = observe.closed_json(scope_raw)
    context = scope['context']
    routes = {'campaignId', 'pantaContextId'} & set(context)
    require(len(routes) == 1)
    [route] = routes
    require(set(context) == {route, 'assessmentId', 'selection'}
            and observe.canonical_uuid(context[route]) and observe.canonical_uuid(context['assessmentId']))
    head = [row for row in earlier if row[0] == head_operation]
    require(len(head) == 1 and head[0][1] == goal)
    original_request = observe.closed_json(head[0][5])['request']
    request = value['request']
    other = 'pantaContextId' if route == 'campaignId' else 'campaignId'
    require(request == {**original_request, 'operationId': operation}
            and request['kind'] == 'cv' and request['selection'] == context['selection']
            and request['selection']['goalId'] == goal and request[route] == context[route]
            and request['assessmentId'] == context['assessmentId'] and other not in request)
    return new


def verify_writer_result(case, before, earlier_rows):
    current = case.snapshot()
    unchanged_files(before, current, changed=(ORIGINAL,))
    require(current[ORIGINAL] != before[ORIGINAL])
    observed = materials_rows(case)
    verify_review_append(earlier_rows, observed)
    return current, observed


def verify_passage_chain(head, rows, generation, claim, lock, positions, *, prior=()):
    require(1 <= len(rows) == len(positions) <= 2 and len(prior) <= len(rows)
            and tuple(rows[:len(prior)]) == tuple(prior))
    require(len(head) == 1 and len(head[0]) == 4 and type(head[0][0]) is int and type(head[0][2]) is int)
    require(head == [(1, generation, len(rows), rows[-1][-1])])
    previous_digest = predecessor = None
    for ordinal, (row, selected) in enumerate(zip(rows, positions), 1):
        require(len(row) == 5)
        index, operation, version, raw, digest = row
        require(type(index) is int and index == ordinal and observe.canonical_uuid(operation)
                and operation != predecessor and version == claim['fileVersionId'])
        require(type(raw) is str and 0 < len(raw.encode()) <= 4096 and observe.digest(raw.encode()) == digest)
        try:
            value = observe.closed_json(raw)
        except (ValueError, UnicodeError):
            require(False)
        require(type(value) is dict and type(value.get('confirmation')) is dict)
        confirmation = value['confirmation']
        time_ms = confirmation.get('confirmedAtMs')
        require(type(time_ms) is int and 0 < time_ms <= 2**53 - 1)
        expected = {'generation': generation, 'ordinal': ordinal, 'previousDigest': previous_digest,
                    'lock': lock, 'claim': claim, 'confirmation': {'operation': operation, 'predecessor': predecessor,
                        'revision': ordinal, 'positions': selected, 'confirmedAtMs': time_ms}}
        require(records.canonical(expected) == raw.encode())
        previous_digest, predecessor = digest, operation
    return tuple(rows)


def expected_passages(case, inventory, chosen, generation, material):
    review = chosen['review']
    matches = [row for row in material['material_reviews'] if row[0] == review['operationId']]
    require(len(matches) == 1)
    original = matches[0]
    require(original[2] == review['reviewDigest'] and observe.digest(original[5].encode()) == original[3]
            and observe.digest(original[6]) == original[7] == chosen['contentDigest'])
    draft = observe.closed_json(original[5])
    paragraphs = draft['paragraphs']
    require(2 < len(paragraphs) <= 64)
    grouped, compared, eligible = [], [], []
    for index, row in enumerate(paragraphs, 1):
        require(set(row) == {'provenance', 'text'} and type(row['text']) is str and bool(row['text'].strip()))
        source = row['provenance']
        kind = source.get('kind')
        fields = {'opportunity': ('kind',), 'fact': ('kind', 'id', 'revision'),
                  'narrative': ('kind', 'fileVersionId', 'contentDigest')}
        require(kind in fields and set(source) == set(fields[kind]) and (kind == 'opportunity') == (index == 1))
        source = {key: source[key] for key in fields[kind]}
        style = 'title' if kind == 'opportunity' else 'body'
        if style == 'body':
            eligible.append(index)
        if not grouped or grouped[-1][0] != source:
            grouped.append([source, []])
        grouped[-1][1].append([style, row['text']])
        compared.append({'style': style, 'text': row['text'], 'source': source, 'equivalent': False})
    require(len(eligible) >= 2)
    documents, _ = observe.documents_on_disk(case.root, inventory)
    matches = [doc for doc in documents if doc.version == chosen['fileVersionId']]
    require(len(matches) == 1 and matches[0].digest == chosen['contentDigest']
            and matches[0].content == original[6])
    published_save_records.docx_words(matches[0].content, [row['text'] for row in compared])
    origin = observe.closed_json(case.read(publication.ORIGIN, records.MAX_PAYLOAD))
    require(origin['operationId'] == case.operation and observe.canonical_uuid(case.operation)
            and origin['accountUid'] == case.args.uid and observe.DIGEST.fullmatch(origin['birthDigest']))
    owner = ['required-passages-workspace-owner-v1', case.args.uid, case.operation, case.operation,
             origin['birthDigest'], generation]
    claim = {'fileVersionId': chosen['fileVersionId'],
             'bindingDigest': observe.digest(records.canonical(['required-passages-binding-v1', chosen])),
             'comparisonDigest': observe.digest(records.canonical(['required-passages-content-v1', review, grouped, compared])),
             'ownerDigest': observe.digest(records.canonical(owner))}
    first, last = eligible[0], eligible[-1]
    return claim, ({'name': first, 'contact': [first], 'essential': [first]},
                   {'name': first, 'contact': [last], 'essential': [first, last]})


def lock_identity(case, inventory):
    child, lock = inventory[publication.INSPECTION_CHILD], inventory[LOCK]
    return {'file': [[child.device, child.inode], [lock.device, lock.inode]], 'nonce': require_valid_nonce(case)}


def passage_rows(db, case, inventory, generation, claim, positions, prior=()):
    head = observe.rows(db, 'SELECT * FROM inspection_passage_head', 1)
    rows = observe.rows(db, 'SELECT * FROM inspection_passages ORDER BY ordinal', 2)
    return verify_passage_chain(head, rows, generation, claim, lock_identity(case, inventory), positions, prior=prior)


def read_unreserved_passages(case, inventory, generation, claim, positions, prior=()):
    publication.verify_inspection_provision(case, inventory, generation)
    path = case.root / LEDGER
    require(0 < path.stat().st_size <= publication.INSPECTION_LEDGER_LIMIT)
    with observe.reader(path, 0x4b434943) as db:
        publication.verify_inspection_schema(db)
        require(observe.rows(db, 'SELECT * FROM inspection_profile', 1) == [(1, generation, 0, None)]
                and not observe.rows(db, 'SELECT ordinal FROM inspection_reservations', 1))
        return passage_rows(db, case, inventory, generation, claim, positions, prior)


def ledger(case, inventory, generation, binding=None, proof=None, *, passages=None):
    publication.verify_inspection_provision(case, inventory, generation)
    path = case.root / LEDGER
    require(0 < path.stat().st_size <= publication.INSPECTION_LEDGER_LIMIT)
    with observe.reader(path, 0x4b434943) as db:
        publication.verify_inspection_schema(db)
        if passages is None:
            publication.verify_empty_inspection_passages(db, generation)
        else:
            claim, positions, rows = passages
            require(passage_rows(db, case, inventory, generation, claim, positions, rows) == rows)
        singleton = observe.rows(db, 'SELECT singleton,generation,reservations,first_operation FROM inspection_profile', 1)
        rows = observe.rows(db, 'SELECT * FROM inspection_reservations ORDER BY ordinal', 1)
        if binding is None:
            require(singleton == [(1, generation, 0, None)] and not rows)
            if LOCK in inventory:
                require_valid_nonce(case)
            return None
        require(singleton == [(1, generation, 1, OPERATION)] and len(rows) == 1)
        child = inventory[publication.INSPECTION_CHILD]
        lock = inventory[LOCK]
        lock_witness = [[child.device, child.inode], [lock.device, lock.inode]]
        return verify_row(rows[0], generation, binding, lock_witness, require_valid_nonce(case), proof)


def require_valid_nonce(case):
    raw = case.read(LOCK, 16)
    require(len(raw) == 16)
    nonce = str(uuid.UUID(bytes=raw))
    require(observe.canonical_uuid(nonce))
    return nonce


def observe_events(movement, case, allowed):
    """Accept only known SQLite transaction leaves; reject transient other writes."""
    watch_by_leaf = {}
    for leaf in allowed:
        parent, name = leaf.rsplit('/', 1)
        watch_by_leaf[(movement.add(case.root / parent, publication.WATCH_MASK | publication.IN_MODIFY |
                                     publication.IN_CLOSE_WRITE), os.fsencode(name))] = allowed[leaf]
    for watch, mask, cookie, leaf in movement.drain():
        require(cookie == 0 and mask in watch_by_leaf.get((watch, leaf), ()), 'RESERVATION_RECORDS')


CLOSE = {publication.IN_CLOSE_WRITE}
WRITES = CLOSE | {publication.IN_MODIFY}
SIDECAR = WRITES | {publication.IN_CREATE, publication.IN_ATTRIB, publication.IN_DELETE}
LOCK_CREATION = WRITES | {publication.IN_CREATE, publication.IN_ATTRIB}


def writer_source_closes(route, phase):
    """The review path has write-capable readers of specific source stores."""
    require(route in ('campaign', 'panta') and phase in ('before-held', 'after-held', 'whole'))
    if route == 'campaign':
        before = ('career-profile.sqlite3', 'goal-vacancies.sqlite3')
        after = ('campaigns.sqlite3',)
    else:
        before = ()
        after = ('career-profile.sqlite3',)
    leaves = before if phase == 'before-held' else after if phase == 'after-held' else before + after
    return {observe.WORKSPACE + '/' + name: CLOSE for name in leaves}


def prepared_original(run, case, route, journey):
    initial = case.last
    bindings = publication.inspection_bindings(case, initial, journey, route)
    chosen, peer = bindings[0], bindings[2]
    require(chosen['contentDigest'] == peer['contentDigest'] and chosen['fileVersionId'] != peer['fileVersionId'])
    provision = observe.closed_json(case.read(publication.INSPECTION_PROVISION, 8192))
    generation = provision['generation']
    require(generation in run.inspection_generations)
    require(ledger(case, initial, generation) is None)
    return initial, materials_rows(case), chosen, generation


def empty_reader_mode(inventory):
    """Distinguish a pristine store from an empty ledger with a retained lock."""
    require(JOURNAL not in inventory)
    return 'lock-without-proof' if LOCK in inventory else 'empty'


def settle_case(run, case, final):
    run.report['reservationCases'] += 1
    case.last = final
    run.retained[case.root.name] = final


def writer_first(run, case, route, journey):
    report = run.report
    initial, before_rows, _, generation = prepared_original(run, case, route, journey)

    with publication.Movement(case.root / publication.DATA) as movement, WriterActor(run, case, 'baseline') as writer:
        movement.watch_passive(case.root, initial)
        writer.prepared()
        case.unchanged(initial)
        movement.quiet()
        writer.begin('WRITER HELD store-begin')
        writer.finish()
        baseline, baseline_rows = verify_writer_result(case, initial, before_rows)
        observe_events(movement, case, {ORIGINAL: WRITES, ORIGINAL + '-journal': SIDECAR,
                                        **writer_source_closes(route, 'whole')})
    run.no_actors()
    report['reservationWriterBaselines'] += 1

    with publication.Movement(case.root / publication.DATA) as movement, WriterActor(run, case, 'writer-first') as writer:
        movement.watch_passive(case.root, baseline)
        writer.prepared()
        case.unchanged(baseline)
        movement.quiet()
        writer.begin('WRITER HELD store-begin')
        writer.attest()
        require_actor_inode(writer, case, ORIGINAL, baseline[ORIGINAL])
        case.unchanged(baseline)
        observe_events(movement, case, writer_source_closes(route, 'before-held'))
        with ReservationActor(run, case, 'refuse') as contender:
            contender.reply()
            contender.materials('REFUSED')
            contender.paused('reservation-refused')
            require_actor_inode(writer, case, ORIGINAL, baseline[ORIGINAL])
            first = case.snapshot()
            unchanged_files(baseline, first, added=(LOCK,))
            require(ledger(case, first, generation) is None and materials_rows(case) == baseline_rows)
            contender.finish()
            case.unchanged(first)
        observe_events(movement, case, {ORIGINAL: CLOSE, LOCK: LOCK_CREATION})
        report['reservationWriterFirstRefusals'] += 1
        writer.reply()
        writer.finish()
        confirmed_baseline, confirmed_rows = verify_writer_result(case, first, baseline_rows)
        observe_events(movement, case, {ORIGINAL: WRITES, ORIGINAL + '-journal': SIDECAR,
                                        **writer_source_closes(route, 'after-held')})
    run.no_actors()
    require(ledger(case, confirmed_baseline, generation) is None)
    mode = empty_reader_mode(confirmed_baseline)
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement, ReservationActor(run, case, mode) as reader:
            movement.watch_passive(case.root, confirmed_baseline)
            reader.reply()
            reader.paused('reservation-' + mode)
            case.unchanged(confirmed_baseline)
            movement.quiet()
            reader.finish()
            movement.quiet()
        run.no_actors()
        case.unchanged(confirmed_baseline)
        require(ledger(case, confirmed_baseline, generation) is None and materials_rows(case) == confirmed_rows)
        report['reservationEmptyReads'] += 1
    settle_case(run, case, confirmed_baseline)


def choose_passages(run, case, initial, material, chosen, generation, *, route):
    claim, positions = expected_passages(case, initial, chosen, generation, material)
    digest = observe.digest(records.canonical(chosen))
    with publication.Movement(case.root / publication.DATA) as movement:
        movement.watch_passive(case.root, initial)
        with ReservationActor(run, case, 'choose-passages') as actor:
            actor.bind_choice_progress(route)
            case.unchanged(initial)
            movement.quiet()
            actor.reply()
            actor.materials('HELD')
            actor.paused('passages-confirmed', digest)
            first = case.snapshot()
            unchanged_files(initial, first, changed=(LEDGER,), added=(LOCK,))
            require(first[LEDGER] != initial[LEDGER] and materials_rows(case) == material)
            original_lock = lock_identity(case, first)
            first_row = read_unreserved_passages(case, first, generation, claim, positions[:1])
            require(reserved_owner(case.root / ORIGINAL, first[ORIGINAL]) is None, 'RESERVATION_LOCK')
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: WRITES, JOURNAL: SIDECAR, LOCK: LOCK_CREATION})
            actor.grant_choice_correction(route)
            run.report['reservationPassageConfirmations'] += 1
            actor.reply()
            actor.materials('HELD')
            actor.paused('passages-corrected', digest)
            corrected = case.snapshot()
            unchanged_files(first, corrected, changed=(LEDGER,))
            require(corrected[LEDGER] != first[LEDGER] and lock_identity(case, corrected) == original_lock
                    and materials_rows(case) == material)
            rows = read_unreserved_passages(case, corrected, generation, claim, positions, first_row)
            require(reserved_owner(case.root / ORIGINAL, corrected[ORIGINAL]) is None, 'RESERVATION_LOCK')
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: WRITES, JOURNAL: SIDECAR, LOCK: CLOSE})
            run.report['reservationPassageConfirmations'] += 1
            actor.finish()
            case.unchanged(corrected)
            movement.quiet()
    run.no_actors()
    return corrected, (claim, positions, rows)


def require_guard_processes(*actors):
    for actor in actors:
        actor.attest()
    expected = {os.getpid(), *(actor.process.pid for actor in actors)}
    require(len(expected) == len(actors) + 1 and
            {int(entry.name) for entry in Path("/proc").iterdir() if entry.name.isdecimal()} == expected,
            "RESERVATION_ACTOR")


IN_CLOSE_NOWRITE = 0x10


@contextmanager
def watch_reopened_lock(case, previous):
    """Observe the original nonce close before any observer read of that file."""
    path = case.root / LOCK
    flags = os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC
    try:
        descriptor = os.open(path, flags)
    except OSError:
        raise observe.Refusal("RESERVATION_RECORDS") from None

    def verify(info):
        require(stat.S_ISREG(info.st_mode) and
                (info.st_dev, info.st_ino, stat.S_IMODE(info.st_mode), info.st_nlink, info.st_size) ==
                (previous.device, previous.inode, previous.mode, previous.links, previous.size))

    try:
        verify(os.fstat(descriptor))
        with publication.Movement(case.root / publication.DATA) as closes:
            watch = closes.add(Path("/proc/self/fd") / str(descriptor), IN_CLOSE_NOWRITE)

            def confirm():
                try:
                    current = path.lstat()
                except OSError:
                    raise observe.Refusal("RESERVATION_RECORDS") from None
                verify(current)
                events = closes.drain()
                require(events and all(event == (watch, IN_CLOSE_NOWRITE, 0, b"") for event in events))

            yield confirm
    finally:
        os.close(descriptor)


def guard_first(run, case, route, journey):
    report = run.report
    confirmed_baseline, confirmed_rows, chosen, generation = prepared_original(run, case, route, journey)
    digest = observe.digest(records.canonical(chosen))
    confirmed_baseline, passages = choose_passages(
        run, case, confirmed_baseline, confirmed_rows, chosen, generation, route=route,
    )

    with publication.Movement(case.root / publication.DATA) as movement, ExitStack() as writers:
        movement.watch_passive(case.root, confirmed_baseline)
        with ExitStack() as actors:
            # Both process creation orders are exercised. Each actor stays at
            # its authenticated ready pause until the same winning proposal is held.
            if route == 'campaign':
                winner = actors.enter_context(ReservationActor(run, case, 'reserve-recorded'))
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
            else:
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
                winner = actors.enter_context(ReservationActor(run, case, 'reserve-recorded'))
            require(winner.run is run and winner.case is case and winner.mode == 'reserve-recorded'
                    and loser.run is run and loser.case is case and loser.mode == 'race-lose',
                    'RESERVATION_ACTOR')
            require_guard_processes(winner, loser)
            # The competitor is still at its initial ready pause. Only the
            # authenticated winner is released during this close observation.
            with watch_reopened_lock(case, confirmed_baseline[LOCK]) as closed:
                winner.reply()
                winner.paused('passages-reopened', digest)
                require_guard_processes(winner, loser)
                closed()
            case.unchanged(confirmed_baseline)
            require(ledger(case, confirmed_baseline, generation, passages=passages) is None)
            observe_events(movement, case, {LOCK: CLOSE})
            report['reservationPassageReopens'] += 1
            writer = writers.enter_context(WriterActor(run, case, 'guard-first'))
            require(writer.run is run and writer.case is case, 'RESERVATION_ACTOR')
            writer.prepared()
            case.unchanged(confirmed_baseline)
            movement.quiet()
            winner.reply()
            winner.materials('HELD')
            proof = winner.payload('reservation-before-commit', digest)
            held = case.snapshot()
            unchanged_files(confirmed_baseline, held, added=(JOURNAL,))
            require(ledger(case, held, generation, passages=passages) is None and materials_rows(case) == confirmed_rows)
            require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            require_actor_inode(winner, case, LOCK, held[LOCK], flock=True)
            require_actor_inode(winner, case, LEDGER, held[LEDGER])
            report['reservationOriginalLockChecks'] += 1
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: CLOSE, JOURNAL: SIDECAR, LOCK: CLOSE})
            loser.reply()
            loser.paused('reservation-refused')
            require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            require_actor_inode(winner, case, LOCK, held[LOCK], flock=True)
            case.unchanged(held)
            loser.finish()
            case.unchanged(held)
            movement.quiet()
            report['reservationPeerRefusals'] += 1
            writer.begin('WRITER BLOCKED')
            case.unchanged(held)
            require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            require_actor_inode(winner, case, LEDGER, held[LEDGER])
            require(ledger(case, held, generation, passages=passages) is None and materials_rows(case) == confirmed_rows)
            observe_events(movement, case, {ORIGINAL: CLOSE, **writer_source_closes(route, 'whole')})
            report['reservationWriterGuardFirstBlocks'] += 1
            winner.reply()
            winner.payload('reservation-after-commit', digest, proof)
            committed = case.snapshot()
            unchanged_files(confirmed_baseline, committed, changed=(LEDGER,))
            require(committed[LOCK] == held[LOCK])
            require(committed[LEDGER] != confirmed_baseline[LEDGER])
            require_actor_inode(winner, case, ORIGINAL, committed[ORIGINAL])
            require_actor_inode(winner, case, LOCK, committed[LOCK], flock=True)
            require(reserved_owner(case.root / LEDGER, committed[LEDGER]) is None, 'RESERVATION_LOCK')
            report['reservationOriginalLockChecks'] += 1
            reservation = ledger(case, committed, generation, chosen, proof, passages=passages)
            require(materials_rows(case) == confirmed_rows)
            observe_events(movement, case, {LEDGER: WRITES, JOURNAL: SIDECAR})
            winner.reply()
            winner.paused('reservation-confirmed', digest)
            require(reserved_owner(case.root / ORIGINAL, committed[ORIGINAL]) is None, 'RESERVATION_LOCK')
            case.unchanged(committed)
            require(ledger(case, committed, generation, chosen, proof, passages=passages) == reservation)
            winner.finish()
            case.unchanged(committed)
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: CLOSE, LOCK: CLOSE, JOURNAL: SIDECAR})
            report['reservationConfirmed'] += 1
            report['reservationUnpublishedRows'] += 1
        require_guard_processes(writer)
        writer.begin('WRITER HELD store-begin')
        writer.finish()
        final, final_rows = verify_writer_result(case, committed, confirmed_rows)
        observe_events(movement, case, {ORIGINAL: WRITES, ORIGINAL + '-journal': SIDECAR,
                                        **writer_source_closes(route, 'whole')})
    run.no_actors()
    report['reservationWriterAfterRelease'] += 1
    require(ledger(case, final, generation, chosen, proof, passages=passages) == reservation)
    for ordinal in (1, 2):
        with publication.Movement(case.root / publication.DATA) as movement, ReservationActor(run, case, 'cold') as reader:
            reader._guard_sequence_read = ordinal
            movement.watch_passive(case.root, final)
            reader.reply()
            reader.payload('reservation-cold', digest, proof)
            case.unchanged(final)
            movement.quiet()
            reader.finish()
            movement.quiet()
        run.no_actors()
        case.unchanged(final)
        require(ledger(case, final, generation, chosen, proof, passages=passages) == reservation and materials_rows(case) == final_rows)
        report['reservationColdReads'] += 1
        report['reservationPassageColdReads'] += 1
    settle_case(run, case, final)
