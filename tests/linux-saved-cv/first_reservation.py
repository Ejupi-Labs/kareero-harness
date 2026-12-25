"""Observe the current native review writer and the original first reservation.

Only actual processes of the selected disposable test image may supply actor
observations. The ledger, original file, kernel locks and retained review rows
are checked independently of their reported boundary names.
"""

from contextlib import ExitStack
import ctypes
import fcntl
import os
from pathlib import Path
import uuid

import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records


COUNTS = {
    "reservationCases": 4, "reservationActors": 14, "reservationWriterActors": 6,
    "reservationWriterBaselines": 2, "reservationWriterFirstRefusals": 2,
    "reservationWriterGuardFirstBlocks": 2, "reservationWriterAfterRelease": 2,
    "reservationPeerRefusals": 2, "reservationConfirmed": 2, "reservationColdReads": 4,
    "reservationEmptyReads": 4,
    "reservationOriginalLockChecks": 4, "reservationUnpublishedRows": 2,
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
        require(mode in ('refuse', 'reserve', 'reserve-withheld', 'race-lose', 'cold', 'empty',
                         'lock-without-proof', 'unresolved', 'force-loss'), "RESERVATION_SEQUENCE")
        super().__init__(run, case, mode, ())
        self.mode = mode
        self.point = None
        self.command = ('--ignored', '--exact', RESERVATION_SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty')
        self.test_prefix = f'test {RESERVATION_SELECTOR} ... '
        self.activity = self
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_TEST']
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_PAUSE']
        self.environment['KAREERO_INSPECTION_RESERVATION_CASE'] = mode

    def accept(self, token):
        require(token == 'INSPECTION ready -', 'RESERVATION_SEQUENCE')

    def marker(self, expected):
        require(self.nonempty() == expected, 'RESERVATION_SEQUENCE')

    def paused(self, point, digest=None):
        self.marker(f'INSPECTION {point} {digest or "-"}')
        self.attest()
        self.point = point

    def materials(self, outcome):
        require(outcome in ('HELD', 'REFUSED'), 'RESERVATION_SEQUENCE')
        self.marker('RESERVATION MATERIALS BEGIN')
        self.marker('RESERVATION MATERIALS ' + outcome)

    def payload(self, point, binding_digest, expected=None):
        fields = self.nonempty().split(' ')
        require(len(fields) == 4 and fields[:3] == ['RESERVATION', 'PAYLOAD', point]
                and observe.DIGEST.fullmatch(fields[3]) and (expected is None or fields[3] == expected),
                'RESERVATION_SEQUENCE')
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
        self.command = ('--ignored', '--exact', WRITER_SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty')
        self.test_prefix = f'test {WRITER_SELECTOR} ... '
        self.activity = self
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_TEST']
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_PAUSE']
        self.environment['KAREERO_INSPECTION_WRITER_CASE'] = 'review'
        self.environment['KAREERO_INSPECTION_WRITER_ORDER'] = order

    def accept(self, token):
        require(token == 'WRITER READY', 'RESERVATION_SEQUENCE')

    def marker(self, expected):
        require(self.nonempty() == expected, 'RESERVATION_SEQUENCE')

    def prepared(self):
        self.reply()
        self.marker('WRITER PREPARED')
        self.attest()

    def begin(self, outcome):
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


def ledger(case, inventory, generation, binding=None, proof=None):
    publication.verify_inspection_provision(case, inventory, generation)
    path = case.root / LEDGER
    require(0 < path.stat().st_size <= publication.INSPECTION_LEDGER_LIMIT)
    with observe.reader(path, 0x4b434943) as db:
        publication.verify_inspection_schema(db)
        publication.verify_empty_inspection_passages(db, generation)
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


def guard_first(run, case, route, journey):
    report = run.report
    confirmed_baseline, confirmed_rows, chosen, generation = prepared_original(run, case, route, journey)
    digest = observe.digest(records.canonical(chosen))

    with publication.Movement(case.root / publication.DATA) as movement, WriterActor(run, case, 'guard-first') as writer:
        movement.watch_passive(case.root, confirmed_baseline)
        writer.prepared()
        case.unchanged(confirmed_baseline)
        movement.quiet()
        with ExitStack() as actors:
            # Both process creation orders are exercised. Each actor stays at
            # its authenticated ready pause until the same winning proposal is held.
            if route == 'campaign':
                winner = actors.enter_context(ReservationActor(run, case, 'reserve'))
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
            else:
                loser = actors.enter_context(ReservationActor(run, case, 'race-lose'))
                winner = actors.enter_context(ReservationActor(run, case, 'reserve'))
            winner.reply()
            winner.materials('HELD')
            proof = winner.payload('reservation-before-commit', digest)
            held = case.snapshot()
            unchanged_files(confirmed_baseline, held, added=(LOCK, JOURNAL))
            require(ledger(case, held, generation) is None and materials_rows(case) == confirmed_rows)
            require_actor_inode(winner, case, ORIGINAL, held[ORIGINAL])
            require_actor_inode(winner, case, LOCK, held[LOCK], flock=True)
            require_actor_inode(winner, case, LEDGER, held[LEDGER])
            report['reservationOriginalLockChecks'] += 1
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: CLOSE, JOURNAL: SIDECAR, LOCK: LOCK_CREATION})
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
            require(ledger(case, held, generation) is None and materials_rows(case) == confirmed_rows)
            observe_events(movement, case, {ORIGINAL: CLOSE, **writer_source_closes(route, 'whole')})
            report['reservationWriterGuardFirstBlocks'] += 1
            winner.reply()
            winner.payload('reservation-after-commit', digest, proof)
            committed = case.snapshot()
            unchanged_files(confirmed_baseline, committed, changed=(LEDGER,), added=(LOCK,))
            require(committed[LOCK] == held[LOCK])
            require(committed[LEDGER] != confirmed_baseline[LEDGER])
            require_actor_inode(winner, case, ORIGINAL, committed[ORIGINAL])
            require_actor_inode(winner, case, LOCK, committed[LOCK], flock=True)
            require(reserved_owner(case.root / LEDGER, committed[LEDGER]) is None, 'RESERVATION_LOCK')
            report['reservationOriginalLockChecks'] += 1
            reservation = ledger(case, committed, generation, chosen, proof)
            require(materials_rows(case) == confirmed_rows)
            observe_events(movement, case, {LEDGER: WRITES, JOURNAL: SIDECAR})
            winner.reply()
            winner.materials('HELD')  # the proposed second operation cannot allocate another row
            winner.paused('reservation-confirmed', digest)
            require(reserved_owner(case.root / ORIGINAL, committed[ORIGINAL]) is None, 'RESERVATION_LOCK')
            case.unchanged(committed)
            require(ledger(case, committed, generation, chosen, proof) == reservation)
            winner.finish()
            case.unchanged(committed)
            observe_events(movement, case, {ORIGINAL: CLOSE, LEDGER: CLOSE, LOCK: CLOSE, JOURNAL: SIDECAR})
            report['reservationConfirmed'] += 1
            report['reservationUnpublishedRows'] += 1
        writer.begin('WRITER HELD store-begin')
        writer.finish()
        final, final_rows = verify_writer_result(case, committed, confirmed_rows)
        observe_events(movement, case, {ORIGINAL: WRITES, ORIGINAL + '-journal': SIDECAR,
                                        **writer_source_closes(route, 'whole')})
    run.no_actors()
    report['reservationWriterAfterRelease'] += 1
    require(ledger(case, final, generation, chosen, proof) == reservation)
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement, ReservationActor(run, case, 'cold') as reader:
            movement.watch_passive(case.root, final)
            reader.reply()
            reader.payload('reservation-cold', digest, proof)
            case.unchanged(final)
            movement.quiet()
            reader.finish()
            movement.quiet()
        run.no_actors()
        case.unchanged(final)
        require(ledger(case, final, generation, chosen, proof) == reservation and materials_rows(case) == final_rows)
        report['reservationColdReads'] += 1
    settle_case(run, case, final)
