"""Supervise the extra native claim exercise after both recorded reads."""

from contextlib import ExitStack
from dataclasses import dataclass
import signal

import bound_recorded_snapshot as recorded
import first_reservation as first
import interrupted_reservation as interrupted
import observe
import ordinary_publication as publication
import ordinary_publication_records as records


CLAIM_SCHEMA = "linux-recorded-word-launch-v1"
CLAIM_TRACE = "WORD-LAUNCH-1"
CLAIM_STEPS = ("campaign-claim", "panta-interruption", "launch-final")
CLAIM_COUNTS = dict(actors=5, normalExits=4, plannedInterruptions=1, permitsConsumed=1, conversions=0)
WITNESS = "saved-cv-inspection-launch"
LEAF = publication.INSPECTION_CHILD + "/" + WITNESS


def require(condition):
    observe.require(condition, "WORD_LAUNCH")


@dataclass(frozen=True)
class Baseline:
    generation: str
    binding: dict
    reservation: dict
    passage_rows: tuple
    held_lock: dict
    commitment: dict
    claims: tuple
    positions: dict
    materials: dict
    documents: tuple
    inventory: dict


def witness_fields(raw, completed_digest, configuration):
    require(type(raw) is bytes and len(raw) == 167)
    try:
        identifier, digest, actual, end = raw.decode("ascii").split("\n")
    except (ValueError, UnicodeError):
        raise observe.Refusal("WORD_LAUNCH") from None
    require(observe.canonical_uuid(identifier) and not end and digest == completed_digest
            and actual == configuration and recorded.valid_digest(digest) and recorded.valid_digest(actual))
    return identifier


def verify_row(before, rows, raw, witness, reservation, *, committed):
    require(len(before) == len(rows) == 1)
    original, = before
    ordinal, operation, version, attempt, payload, old_digest, phase = original
    require(ordinal == 1 and phase == 2 and recorded.valid_digest(old_digest)
            and observe.digest(payload.encode("utf-8")) == old_digest
            and type(committed) is bool and recorded.witness_shape(witness))
    value = observe.closed_json(payload)
    require(tuple(value) == ("generation", "reservation", "legacy", "publicationCompletion")
            and records.canonical(value) == payload.encode("utf-8")
            and recorded.exact(value["reservation"], reservation) and value["legacy"] is None)
    identifier = witness_fields(raw, old_digest, reservation["requested_configuration"])
    require(identifier not in (value["generation"], reservation["store_witness"], reservation["lock"]["nonce"]))
    completed = value["publicationCompletion"]
    for leaf in ("snapshot", "witness"):
        require((witness["device"], witness["inode"]) !=
                (completed[leaf]["device"], completed[leaf]["inode"]))
    if committed:
        value["launchClaim"] = {"id": identifier, "completionDigest": old_digest,
                                "configuration": reservation["requested_configuration"], "witness": witness}
        raw_payload = records.canonical(value)
        require(len(raw_payload) <= 8192)
        expected = (ordinal, operation, version, attempt, raw_payload.decode("utf-8"),
                    observe.digest(raw_payload), phase)
    else:
        expected = original
    require(recorded.exact(tuple(rows), (expected,)))
    return identifier


class Effects:
    """The independent queue admits only the one witness and one SQLite journal cycle."""

    def __init__(self, movement, case, inventory):
        self.movement = movement
        movement.watch_passive(case.root, inventory)
        self.names = {}
        self.journal = False
        self.journal_created = False
        self.ledger_modified = False
        for leaf in (LEAF, first.JOURNAL, first.LEDGER, first.ORIGINAL):
            parent, name = leaf.rsplit("/", 1)
            watch = movement.add(case.root / parent, publication.WATCH_MASK | publication.IN_MODIFY |
                                 publication.IN_CLOSE_WRITE)
            self.names[(watch, name.encode())] = leaf

    def check(self, inventory, *, witness=False, transaction=False):
        written = []
        for watch, mask, cookie, name in self.movement.drain():
            leaf = self.names.get((watch, name))
            require(cookie == 0 and leaf is not None)
            if leaf == LEAF:
                written.append(mask)
            elif leaf == first.JOURNAL:
                require(transaction)
                if mask == publication.IN_CREATE and not self.journal and not self.journal_created:
                    self.journal = True
                    self.journal_created = True
                elif mask == publication.IN_DELETE and self.journal:
                    self.journal = False
                else:
                    require(self.journal and mask in first.SIDECAR - {publication.IN_CREATE, publication.IN_DELETE})
            elif leaf == first.LEDGER and transaction:
                require(mask in first.WRITES)
                self.ledger_modified |= mask == publication.IN_MODIFY
            else:
                require(mask in first.CLOSE)
        require(written == ([publication.IN_CREATE, publication.IN_MODIFY, publication.IN_CLOSE_WRITE] if witness else []))
        require(self.journal == (first.JOURNAL in inventory))


def read_baseline(case, baseline):
    import bound_reservation as bound

    head, rows, passages, lock, commitment = bound.ledger(
        case, baseline.inventory, baseline.generation, baseline.binding, baseline.claims,
        baseline.positions, prior=baseline.passage_rows,
    )
    require((passages, lock, commitment) == (baseline.passage_rows, baseline.held_lock, baseline.commitment))
    child = publication.INSPECTION_CHILD
    objects = {leaf: records.witness(baseline.inventory[child + "/" + leaf])
               for leaf in (recorded.WITNESS, recorded.SNAPSHOT)}
    recorded.verify_recorded_snapshot(
        head, rows, case.read(child + "/" + recorded.SNAPSHOT, 64 * 1024),
        case.read(child + "/" + recorded.WITNESS, 16), objects,
        generation=baseline.generation, reservation=baseline.reservation,
    )
    return head, rows


def verify_claim(case, baseline, prior, inventory, *, committed, witness_identity=None):
    import bound_reservation as bound

    first.unchanged_files(baseline.inventory, inventory, changed=(first.LEDGER,) if committed else (), added=(LEAF,))
    entry = inventory[LEAF]
    require(not entry.directory and entry.mode == 0o600
            and publication.native_identity(case.root / LEAF) == (entry.device, entry.inode, *entry.handle))
    require(witness_identity is None or entry == witness_identity)
    head, rows, passages, lock, commitment = bound.ledger(
        case, inventory, baseline.generation, baseline.binding, baseline.claims, baseline.positions,
        prior=baseline.passage_rows,
    )
    require(recorded.exact(head, prior[0])
            and (passages, lock, commitment) == (baseline.passage_rows, baseline.held_lock, baseline.commitment))
    identifier = verify_row(prior[1], rows, case.read(LEAF, 167), records.witness(entry), baseline.reservation,
                            committed=committed)
    require(first.materials_rows(case) == baseline.materials)
    require(observe.documents_on_disk(case.root, inventory) == baseline.documents)
    case.unchanged(inventory)
    return entry, identifier


def held(case, actor, inventory):
    import bound_reservation as bound

    bound.verify_parent_and_file_locks(case, inventory, actor)
    first.require_actor_inode(actor, case, first.LEDGER, inventory[first.LEDGER])


def released(case, actor, inventory):
    import bound_reservation as bound

    interrupted.verify_released(case, inventory)
    bound.require_parent_release(case, inventory, actor)
    bound.require_stale_released_descriptors(case, inventory, actor)
    publication.require_retired_descriptors(actor, case, "after-release")


def expect_claim_hold(actor, binding, proof, sample):
    sample()
    actor.reply()
    actor.materials("HELD")
    actor.payload("launch-before-witness", binding, proof)
    sample()


def visit_claim(run, case, route, baseline, sample):
    import bound_reservation as bound

    Actor = bound.actor_type()
    original = baseline.inventory
    case.unchanged(original)
    prior = read_baseline(case, baseline)
    require(first.materials_rows(case) == baseline.materials
            and observe.documents_on_disk(case.root, original) == baseline.documents)
    binding = bound.digest(baseline.binding)
    proof = bound.digest(baseline.reservation)

    def advance(actor, point):
        sample()
        actor.reply()
        actor.payload(point, binding, proof)
        sample()

    campaign = route == "campaign"
    require(campaign or route == "panta")
    normal, stopped, permits = 0, 0, 0
    with publication.Movement(case.root / publication.DATA) as movement, ExitStack() as actors:
        effects = Effects(movement, case, original)
        winner = actors.enter_context(Actor(run, case, route, "launch-winner"))
        advance(winner, "launch-current")
        if campaign:
            contender = actors.enter_context(Actor(run, case, route, "launch-contender"))
            advance(contender, "launch-current")
            bound.only_processes(winner, contender)
        else:
            bound.only_processes(winner)
        case.unchanged(original)
        movement.quiet()

        expect_claim_hold(winner, binding, proof, sample)
        held(case, winner, original)
        case.unchanged(original)
        effects.check(original)
        if campaign:
            advance(contender, "launch-contender-refused")
            held(case, winner, original)
            bound.require_stale_released_descriptors(case, original, contender)
            case.unchanged(original)
            effects.check(original)
            contender.finish()
            normal += 1
            effects.check(original)
            bound.only_processes(winner)

        advance(winner, "launch-witness-synchronized")
        witnessed = case.snapshot()
        held(case, winner, witnessed)
        effects.check(witnessed, witness=True)
        witness_identity, claim_id = verify_claim(case, baseline, prior, witnessed, committed=False)
        if not campaign:
            winner.interrupt()
            require(winner.process.returncode == -signal.SIGKILL and observe.exited(winner.process.pid))
            stopped += 1
            end = witnessed
            interrupted.verify_released(case, end)
            effects.check(end)
        else:
            advance(winner, "launch-before-ledger-commit")
            during = case.snapshot()
            held(case, winner, during)
            added = (LEAF, first.JOURNAL) if first.JOURNAL in during else (LEAF,)
            first.unchanged_files(original, during, changed=(first.LEDGER,), added=added)
            require(during[LEAF] == witness_identity)
            effects.check(during, transaction=True)

            advance(winner, "launch-ledger-committed")
            end = case.snapshot()
            bound.verify_parent_and_file_locks(case, end, winner)
            require(first.reserved_owner(case.root / first.LEDGER, end[first.LEDGER]) is None)
            effects.check(end, transaction=True)
            require(effects.journal_created and effects.ledger_modified)
            verify_claim(case, baseline, prior, end, committed=True, witness_identity=witness_identity)

            advance(winner, "launch-released-before-reply")
            released(case, winner, end)
            case.unchanged(end)
            effects.check(end)
            advance(winner, "launch-permit-counted-without-a-process")
            released(case, winner, end)
            case.unchanged(end)
            effects.check(end)
            winner.finish()
            normal += 1
            permits += 1
        effects.check(end)
        run.no_actors()
        verify_claim(case, baseline, prior, end, committed=campaign, witness_identity=witness_identity)

    with publication.Movement(case.root / publication.DATA) as movement:
        movement.watch_passive(case.root, end)
        mode = "launch-cold" if campaign else "launch-cold-unresolved"
        with Actor(run, case, route, mode) as reader:
            if campaign:
                advance(reader, "launch-current")
                advance(reader, "launch-cold-claimed")
            else:
                reader.reply()
                reader.paused("launch-unresolved")
            bound.only_processes(reader)
            released(case, reader, end)
            case.unchanged(end)
            movement.quiet()
            reader.finish()
            normal += 1
        run.no_actors()
        movement.quiet()
    verify_claim(case, baseline, prior, end, committed=campaign, witness_identity=witness_identity)
    case.last = end
    run.retained[case.root.name] = end
    return (normal, stopped, permits), claim_id


def run_claims(run, cases, verify_retained, mark, sample):
    require(tuple(route for _, route, _ in cases) == ("campaign", "panta"))
    require(len(run.identities) == 56 and "claimActors" not in run.report)
    require(all(baseline is not None for _, _, baseline in cases))
    run.report["claimActors"] = 0
    verify_retained()
    counts = []
    claims = set()
    for (case, route, baseline), step in zip(cases, CLAIM_STEPS[:2]):
        sample()
        count, identifier = visit_claim(run, case, route, baseline, sample)
        require(identifier not in claims)
        claims.add(identifier)
        counts.append(count)
        mark(step)
    normal, interrupted_count, permits = (sum(pair) for pair in zip(*counts))
    result = dict(actors=run.report["claimActors"], normalExits=normal, plannedInterruptions=interrupted_count,
                  permitsConsumed=permits, conversions=0)
    require(result == CLAIM_COUNTS and len(run.identities) == 56 + result["actors"])
    verify_retained()
    mark(CLAIM_STEPS[-1])
    return result
