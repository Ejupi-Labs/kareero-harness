"""Observe an earlier or current native reorder against the original Word file."""

import xml.etree.ElementTree as ET
from zipfile import BadZipFile

import first_reservation as first
import later_word_save as later
import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records as saved
from reorder_during_inspection_records import draft_parent, require, verify_commit, verify_stage


COUNTS = {
    'reorderCases': 12, 'reorderWriterActors': 12, 'reorderInspectionActors': 32,
    'reorderEarlierWriters': 6, 'reorderCurrentWriters': 6,
    'reorderStages': 12, 'reorderCommittedEdits': 12, 'reorderBaselines': 4,
    'reorderWriterFirstRefusals': 4, 'reorderGuardFirstSchemaBlocks': 4, 'reorderAfterRelease': 4,
    'reorderEmptyReads': 16, 'reorderReservedReads': 8, 'reorderUnpublishedRows': 4, 'reorderLockChecks': 28,
}
SELECTOR = 'campaign_materials::draft_order::tests::reorder_actor::reorder_writer_actor'
ORIGINAL = first.ORIGINAL


def sequence(condition):
    observe.require(condition, 'RESERVATION_SEQUENCE')


class ReorderActor(publication.Actor):
    actor_counter = 'reorderWriterActors'

    def __init__(self, run, case, writer, order):
        sequence(writer in ('earlier', 'current') and order in ('baseline', 'writer-first', 'guard-first'))
        super().__init__(run, case, order, (), reorder_writer=writer)
        self.order = order
        self.phase = 'ready'
        self.command = ('--ignored', '--exact', SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty')
        self.test_prefix = f'test {SELECTOR} ... '
        self.activity = self
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_TEST']
        del self.environment['KAREERO_ORDINARY_CV_PUBLICATION_PAUSE']

    def accept(self, token):
        sequence(token == 'REORDER READY')

    def send(self, message):
        self.attest()
        sequence(type(message) is bytes and 0 < len(message) <= 4096 and message.count(b'\n') == 1
                 and message.endswith(b'\n'))
        self.process.stdin.write(message)
        self.process.stdin.flush()

    def marker(self, token):
        sequence(self.nonempty() == 'REORDER ' + token)

    def stage(self, context, draft):
        sequence(self.phase == 'ready' and observe.canonical_uuid(draft))
        self.send(records.canonical({'context': context, 'draftId': draft}) + b'\n')
        self.marker('STAGED')
        self.attest()
        self.phase = 'staged'

    def begin(self, *, blocked=False):
        sequence(self.phase in ('staged', 'blocked') and (not blocked or self.phase == 'staged'
                 and self.order == 'guard-first'))
        self.send(b'save\n')
        self.marker('SCHEMA BEGIN')
        self.marker('SCHEMA BUSY' if blocked else 'EDIT HELD')
        self.attest()
        self.phase = 'blocked' if blocked else 'held'

    def commit(self):
        sequence(self.phase == 'held')
        self.send(b'continue\n')
        self.marker('SAVED')
        self.attest()
        self.phase = 'saved'

    def finish(self):
        sequence(self.phase == 'saved')
        self.send(b'finish\n')
        self.marker('COMPLETE')
        observe.require(self.completed_process(), 'RESERVATION_ACTOR')
        self.phase = 'complete'


class ReservationActor(first.ReservationActor):
    actor_counter = 'reorderInspectionActors'


def materials_writes(route):
    return {ORIGINAL: first.WRITES, ORIGINAL + '-journal': first.SIDECAR,
            **first.writer_source_closes(route, 'whole')}


def materials_closes(route):
    return {ORIGINAL: first.CLOSE, **first.writer_source_closes(route, 'whole')}


def assert_original(case, final, documents, bindings, draft, route):
    require(later.documents_on_disk(case) == documents)
    materials = first.materials_rows(case)
    scope, _ = draft_parent(materials, draft, route)
    revisions = [observe.closed_json(row[3]) for row in sorted(materials['cv_draft_revisions'], key=lambda row: row[2])]
    require(tuple(saved.saved_lineage(scope, draft, revisions, index, doc, route)
                  for index, doc in enumerate(documents[0][:3])) == bindings)
    case.unchanged(final)
    return materials


def writer_hold(run, case, writer, inventory, pending):
    case.unchanged(inventory)
    first.require_actor_inode(writer, case, ORIGINAL, inventory[ORIGINAL])
    require(first.materials_rows(case) == pending)
    run.report['reorderLockChecks'] += 1


def guard_hold(run, case, guard, inventory):
    later.require_parent_holds(guard, case, inventory, 'READ')
    first.require_actor_inode(guard, case, ORIGINAL, inventory[ORIGINAL])
    first.require_actor_inode(guard, case, first.LOCK, inventory[first.LOCK], flock=True)
    run.report['reorderLockChecks'] += 1


def refuse_guard(run, case, movement, writer, staged, pending, generation, documents):
    with ReservationActor(run, case, 'refuse') as guard:
        guard.reply()
        guard.materials('REFUSED')
        guard.paused('reservation-refused')
        refused = case.snapshot()
        first.unchanged_files(staged, refused, added=(first.LOCK,))
        writer_hold(run, case, writer, refused, pending)
        require(first.ledger(case, refused, generation) is None and later.documents_on_disk(case) == documents)
        guard.finish()
        case.unchanged(refused)
    first.observe_events(movement, case, {ORIGINAL: first.CLOSE, first.LOCK: first.LOCK_CREATION})
    run.report['reorderWriterFirstRefusals'] += 1
    return refused


def reserve_against_writer(run, case, movement, writer, route, staged, pending, generation, chosen, documents):
    binding_digest = observe.digest(records.canonical(chosen))
    with ReservationActor(run, case, 'reserve') as guard:
        guard.reply()
        guard.materials('HELD')
        proof = guard.payload('reservation-before-commit', binding_digest)
        held = case.snapshot()
        first.unchanged_files(staged, held, added=(first.LOCK, first.JOURNAL))
        guard_hold(run, case, guard, held)
        first.require_actor_inode(guard, case, first.LEDGER, held[first.LEDGER])
        require(first.ledger(case, held, generation) is None and first.materials_rows(case) == pending
                and later.documents_on_disk(case) == documents)
        first.observe_events(movement, case, {ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE,
                                              first.JOURNAL: first.SIDECAR, first.LOCK: first.LOCK_CREATION})
        writer.begin(blocked=True)
        case.unchanged(held)
        guard_hold(run, case, guard, held)
        first.require_actor_inode(guard, case, first.LEDGER, held[first.LEDGER])
        require(first.ledger(case, held, generation) is None and first.materials_rows(case) == pending
                and later.documents_on_disk(case) == documents)
        first.observe_events(movement, case, materials_closes(route))
        run.report['reorderGuardFirstSchemaBlocks'] += 1

        guard.reply()
        guard.payload('reservation-after-commit', binding_digest, proof)
        committed = case.snapshot()
        first.unchanged_files(staged, committed, changed=(first.LEDGER,), added=(first.LOCK,))
        require(committed[first.LOCK] == held[first.LOCK] and committed[first.LEDGER] != staged[first.LEDGER])
        guard_hold(run, case, guard, committed)
        require(first.reserved_owner(case.root / first.LEDGER, committed[first.LEDGER]) is None)
        reservation = first.ledger(case, committed, generation, chosen, proof)
        require(first.materials_rows(case) == pending and later.documents_on_disk(case) == documents)
        first.observe_events(movement, case, {first.LEDGER: first.WRITES, first.JOURNAL: first.SIDECAR})
        guard.reply()
        guard.materials('HELD')
        guard.paused('reservation-confirmed', binding_digest)
        require(first.reserved_owner(case.root / ORIGINAL, committed[ORIGINAL]) is None)
        case.unchanged(committed)
        require(first.ledger(case, committed, generation, chosen, proof) == reservation)
        guard.finish()
        case.unchanged(committed)
        first.observe_events(movement, case, {ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE,
                                              first.LOCK: first.CLOSE, first.JOURNAL: first.SIDECAR})
        run.report['reorderUnpublishedRows'] += 1
    return committed, proof, reservation


def cold_custody(run, case, final, materials, documents, bindings, draft, route, generation, proof, reservation):
    chosen = bindings[0] if reservation is not None else None
    mode = 'cold' if chosen is not None else 'empty'
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement, ReservationActor(run, case, mode) as reader:
            movement.watch_passive(case.root, final)
            reader.reply()
            if chosen is None:
                reader.paused('reservation-empty')
            else:
                reader.payload('reservation-cold', observe.digest(records.canonical(chosen)), proof)
            movement.quiet()
            case.unchanged(final)
            reader.finish()
            movement.quiet()
        run.no_actors()
        require(first.ledger(case, final, generation, chosen, proof) == reservation)
        require(assert_original(case, final, documents, bindings, draft, route) == materials)
        run.report['reorderEmptyReads' if chosen is None else 'reorderReservedReads'] += 1


def qualify(run, case, route, writer, order, journey):
    try:
        _qualify(run, case, route, writer, order, journey)
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, ET.ParseError, BadZipFile,
            observe.sqlite3.Error):
        raise observe.Refusal('RESERVATION_RECORDS') from None


def _qualify(run, case, route, writer, order, journey):
    sequence(route in ('campaign', 'panta') and writer in ('earlier', 'current')
             and order in ('baseline', 'writer-first', 'guard-first'))
    run.no_actors()
    run.principal()
    initial, before, chosen, generation = first.prepared_original(run, case, route, journey)
    bindings = tuple(publication.inspection_bindings(case, initial, journey, route))
    documents = later.documents_on_disk(case)
    scope, prior = draft_parent(before, journey.draft, route)
    require(bindings[0] == chosen and prior['operation']['operationId'] != chosen['review']['operationId']
            and scope['context']['selection']['goalId'] == journey.goal)
    proof = reservation = None
    with publication.Movement(case.root / publication.DATA) as movement, ReorderActor(run, case, writer, order) as editor:
        movement.watch_passive(case.root, initial)
        editor.stage(scope['context'], journey.draft)
        staged = case.snapshot()
        first.unchanged_files(initial, staged, changed=(ORIGINAL,))
        require(staged[ORIGINAL] != initial[ORIGINAL] and first.reserved_owner(case.root / ORIGINAL, staged[ORIGINAL]) is None
                and first.ledger(case, staged, generation) is None and later.documents_on_disk(case) == documents)
        first.observe_events(movement, case, materials_writes(route))
        pending = first.materials_rows(case)
        stage = verify_stage(before, pending, journey.draft, route)
        run.report['reorderStages'] += 1

        if order == 'guard-first':
            staged, proof, reservation = reserve_against_writer(run, case, movement, editor, route, staged,
                                                                pending, generation, chosen, documents)
        editor.begin()
        writer_hold(run, case, editor, staged, pending)
        first.observe_events(movement, case, materials_closes(route))
        if order == 'writer-first':
            staged = refuse_guard(run, case, movement, editor, staged, pending, generation, documents)

        editor.commit()
        final = case.snapshot()
        first.unchanged_files(staged, final, changed=(ORIGINAL,))
        require(final[ORIGINAL] != staged[ORIGINAL] and first.reserved_owner(case.root / ORIGINAL, final[ORIGINAL]) is None)
        first.observe_events(movement, case, materials_writes(route))
        materials = assert_original(case, final, documents, bindings, journey.draft, route)
        verify_commit(before, materials, stage, journey.draft, route)
        require(first.ledger(case, final, generation, chosen if reservation is not None else None, proof) == reservation)
        editor.finish()
        movement.quiet()
        case.unchanged(final)
    run.no_actors()
    run.report['reorderCommittedEdits'] += 1
    run.report['reorderEarlierWriters' if writer == 'earlier' else 'reorderCurrentWriters'] += 1
    if order != 'writer-first':
        run.report['reorderBaselines' if order == 'baseline' else 'reorderAfterRelease'] += 1
    cold_custody(run, case, final, materials, documents, bindings, journey.draft, route, generation, proof, reservation)
    run.principal()
    case.last = final
    run.retained[case.root.name] = final
    run.report['reorderCases'] += 1
