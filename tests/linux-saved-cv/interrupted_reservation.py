"""Prove the exact first reservation from cold processes after interruption."""

import fcntl
import os

import first_reservation as first
import observe
import ordinary_publication as publication
import ordinary_publication_records as records


BOUNDARIES = ('before-commit', 'after-commit', 'before-reply', 'force-loss')
BOUNDARY_COUNTERS = {
    'before-commit': 'interruptedReservationBeforeCommit',
    'after-commit': 'interruptedReservationAfterCommit',
    'before-reply': 'interruptedReservationBeforeReply',
    'force-loss': 'interruptedReservationForceLoss',
}
COUNTS = {
    'interruptedReservationCases': 8, 'interruptedReservationActors': 24,
    'interruptedReservationColdReads': 16,
    **dict.fromkeys(BOUNDARY_COUNTERS.values(), 2),
    'interruptedReservationUnconfirmed': 4, 'interruptedReservationReserved': 12,
}
ORIGINAL, LEDGER, LOCK, JOURNAL = first.ORIGINAL, first.LEDGER, first.LOCK, first.JOURNAL


class ReservationActor(first.ReservationActor):
    actor_counter = 'interruptedReservationActors'


def verify_before_commit(actor, case, initial):
    held = case.snapshot()
    first.unchanged_files(initial, held, added=(LOCK, JOURNAL))
    first.require(held[JOURNAL].size > 0)
    first.require_valid_nonce(case)
    first.require_actor_inode(actor, case, ORIGINAL, held[ORIGINAL])
    first.require_actor_inode(actor, case, LEDGER, held[LEDGER])
    first.require_actor_inode(actor, case, LOCK, held[LOCK], flock=True)
    return held


def verify_after_commit(actor, case, initial, held):
    committed = case.snapshot()
    first.unchanged_files(initial, committed, changed=(LEDGER,), added=(LOCK,))
    first.require(committed[LOCK] == held[LOCK] and committed[LEDGER] != initial[LEDGER])
    first.require_actor_inode(actor, case, ORIGINAL, committed[ORIGINAL])
    first.require_actor_inode(actor, case, LOCK, committed[LOCK], flock=True)
    first.require(first.reserved_owner(case.root / LEDGER, committed[LEDGER]) is None, 'RESERVATION_LOCK')
    return committed


def verify_released(case, inventory):
    for leaf in (ORIGINAL, LEDGER):
        first.require(first.reserved_owner(case.root / leaf, inventory[leaf]) is None, 'RESERVATION_LOCK')
    entry = inventory[LOCK]
    fd = os.open(case.root / LOCK, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        first.require(observe.native_handle(fd) == (entry.device, entry.inode, *entry.handle), 'RESERVATION_LOCK')
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            raise observe.Refusal('RESERVATION_LOCK') from None
        fcntl.flock(fd, fcntl.LOCK_UN)
    finally:
        os.close(fd)


def cold_reads(run, case, final, materials, chosen, generation, digest, proof, unresolved):
    first.require((JOURNAL in final) == unresolved)
    # An interrupted transaction can leave an outstanding journal even with
    # every process gone. Reading the bare ledger would prove nothing about it.
    expected = None if unresolved else first.ledger(case, final, generation, chosen, proof)
    if not unresolved:
        first.require(expected is not None)
    for _ in range(2):
        with publication.Movement(case.root / publication.DATA) as movement:
            movement.watch_passive(case.root, final)
            with ReservationActor(run, case, 'unresolved' if unresolved else 'cold') as reader:
                reader.reply()
                if unresolved:
                    reader.paused('reservation-unresolved')
                else:
                    reader.payload('reservation-cold', digest, proof)
                case.unchanged(final)
                movement.quiet()
                reader.finish()
                movement.quiet()
        run.no_actors()
        case.unchanged(final)
        verify_released(case, final)
        first.require(first.materials_rows(case) == materials)
        if not unresolved:
            first.require(first.ledger(case, final, generation, chosen, proof) == expected)
        run.report['interruptedReservationColdReads'] += 1
        run.report['interruptedReservationUnconfirmed' if unresolved else 'interruptedReservationReserved'] += 1


def qualify(run, case, route, boundary, journey):
    first.require(route in ('campaign', 'panta') and boundary in BOUNDARIES, 'RESERVATION_SEQUENCE')
    try:
        _qualify(run, case, route, boundary, journey)
    except (OSError, ValueError, TypeError, KeyError, IndexError, AttributeError, observe.sqlite3.Error):
        raise observe.Refusal('RESERVATION_RECORDS') from None


def _qualify(run, case, route, boundary, journey):
    run.no_actors()
    run.principal()
    initial, materials, chosen, generation = first.prepared_original(run, case, route, journey)
    digest = observe.digest(records.canonical(chosen))
    unresolved = boundary == 'before-commit'
    force = boundary == 'force-loss'
    with publication.Movement(case.root / publication.DATA) as movement:
        movement.watch_passive(case.root, initial)
        with ReservationActor(run, case, 'force-loss' if force else 'reserve-withheld') as actor:
            case.unchanged(initial)
            movement.quiet()
            actor.reply()
            actor.materials('HELD')
            proof = actor.payload('reservation-before-commit', digest)
            held = verify_before_commit(actor, case, initial)
            first.observe_events(movement, case, {ORIGINAL: first.CLOSE, LEDGER: first.CLOSE,
                                                  JOURNAL: first.SIDECAR, LOCK: first.LOCK_CREATION})
            final = held
            if not unresolved:
                actor.reply()
                actor.payload('reservation-after-commit', digest, proof)
                final = verify_after_commit(actor, case, initial, held)
                first.observe_events(movement, case, {LEDGER: first.WRITES, JOURNAL: first.SIDECAR})
            if boundary == 'before-reply':
                actor.reply()
                actor.payload('reservation-before-reply', digest, proof)
                verify_released(case, final)
            if force:
                actor.reply()
                actor.paused('reservation-uncertain')
                verify_released(case, final)
                actor.finish()
            else:
                actor.interrupt()
            closed = {ORIGINAL: first.CLOSE, LEDGER: first.CLOSE, LOCK: first.CLOSE}
            if unresolved:
                # SIGKILL closes the writable journal descriptor. Its entry
                # and contents must survive exactly as captured before loss.
                closed[JOURNAL] = first.CLOSE
            first.observe_events(movement, case, closed)
    run.no_actors()
    case.unchanged(final)
    verify_released(case, final)
    first.require(first.materials_rows(case) == materials)
    cold_reads(run, case, final, materials, chosen, generation, digest, proof, unresolved)
    case.unchanged(final)
    case.last = final
    run.retained[case.root.name] = final
    run.report[BOUNDARY_COUNTERS[boundary]] += 1
    run.report['interruptedReservationCases'] += 1
