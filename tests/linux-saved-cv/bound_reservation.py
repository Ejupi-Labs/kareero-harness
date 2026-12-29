"""Independent proofs for the original Word file's first bound reservation."""

import argparse
from contextlib import contextmanager, nullcontext
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import sys
import time

import observe
from ordinary_publication_records import canonical


def require(condition):
    observe.require(condition, "BOUND_RESERVATION")


def decode(raw, limit):
    require(type(raw) is str and 0 < len(raw.encode("utf-8")) <= limit)
    try:
        value = observe.closed_json(raw)
    except (ValueError, UnicodeError, observe.Refusal):
        raise observe.Refusal("BOUND_RESERVATION") from None
    require(type(value) is dict)
    return value


def digest(value):
    return observe.digest(canonical(value))


def valid_digest(value):
    return isinstance(value, str) and observe.DIGEST.fullmatch(value) is not None


def verify_passages(head, rows, generation, binding, claims, lock, positions, *, prior=(), ordered_original=False):
    require(observe.canonical_uuid(generation) and len(rows) == 3 and len(claims) == 2
            and len(prior) <= len(rows) and tuple(rows[:len(prior)]) == tuple(prior))
    original, sibling = claims
    require(original["fileVersionId"] == binding["fileVersionId"]
            and sibling["fileVersionId"] != original["fileVersionId"]
            and original["ownerDigest"] == sibling["ownerDigest"]
            and original["bindingDigest"] == digest(["required-passages-binding-v1", binding]))
    require(set(positions) == {"name", "contact", "essential"})
    for choices in ([positions["name"]], positions["contact"], positions["essential"]):
        require(type(choices) is list and bool(choices)
                and all(type(position) is int and 2 <= position <= 64 for position in choices)
                and choices == sorted(set(choices)))
    previous = None
    seen = []
    originals = []
    for ordinal, (row, claim, revision) in enumerate(zip(rows, (sibling, original, original), (1, 1, 2)), 1):
        require(len(row) == 5)
        index, operation, version, raw, hash_value = row
        require(type(index) is int and index == ordinal and observe.canonical_uuid(operation)
                and operation not in seen and version == claim["fileVersionId"])
        value = decode(raw, 4096)
        confirmation = value.get("confirmation")
        require(type(confirmation) is dict)
        milliseconds = confirmation.get("confirmedAtMs")
        require(type(milliseconds) is int and 0 < milliseconds <= 253402300799999)
        expected = {"generation": generation, "ordinal": ordinal, "previousDigest": previous,
                    "lock": lock, "claim": claim, "confirmation": {"operation": operation,
                        "predecessor": seen[1] if revision == 2 else None,
                        "revision": revision, "positions": positions, "confirmedAtMs": milliseconds}}
        require(canonical(expected).decode("utf-8") == raw and observe.digest(raw.encode()) == hash_value)
        previous = hash_value
        seen.append(operation)
        if ordinal != 1:
            originals.append((operation, revision, milliseconds))
    require(len(head) == 1 and len(head[0]) == 4 and type(head[0][0]) is int and type(head[0][2]) is int
            and tuple(head[0]) == (1, generation, 3, previous))

    def commitment(operation, revision, milliseconds):
        instant = datetime(1970, 1, 1, tzinfo=timezone.utc) + timedelta(milliseconds=milliseconds)
        refined_time = instant.isoformat(timespec="seconds").removesuffix("+00:00")
        fraction = f"{milliseconds % 1000:03d}".rstrip("0")
        native_time = refined_time + ("." + fraction if fraction else "") + "Z"
        roles = [("ApprovedName", positions["name"])]
        roles.extend(("ApprovedContact", ordinal) for ordinal in positions["contact"])
        roles.extend(({"EssentialSection": f"saved-passage-{ordinal}"}, ordinal) for ordinal in positions["essential"])
        evidence = {"claim": original, "page_binding_digest": digest(binding), "generation": generation,
                    "operation": operation, "revision": revision, "confirmed_at_ms": milliseconds,
                    "roles": {"review": binding["review"], "authority": {"ExplicitConfirmation": {
                        "name": original["ownerDigest"], "time": native_time}},
                        "roles": [{"role": role, "span": {"Occurrences": {"start": ordinal - 1, "end": ordinal}}}
                                  for role, ordinal in roles]}}
        return {"operation": operation, "revision": revision,
                "evidence_digest": digest(["inspection-passage-commitment-v1", evidence])}

    if ordered_original:
        return tuple(commitment(*record) for record in originals)
    return commitment(*originals[-1])


def verify_winner(head, rows, *, generation, binding, lock, operation, attempt, configuration,
                  commitment, proofs):
    require(len(head) == 1 and len(head[0]) == 4 and type(head[0][0]) is int and type(head[0][2]) is int
            and tuple(head[0]) == (1, generation, 1, operation) and len(rows) == 1)
    row, = rows
    require(len(row) == 7 and type(row[0]) is int and type(row[6]) is int
            and tuple(row[:4]) == (1, operation, binding["fileVersionId"], attempt) and row[6] == 0)
    payload = decode(row[4], 8192)
    require(set(payload) == {"generation", "reservation", "legacy"} and payload["legacy"] is None
            and payload["generation"] == generation and observe.canonical_uuid(generation))
    reservation = payload["reservation"]
    require(type(reservation) is dict)
    store = reservation.get("store_witness")
    require(observe.canonical_uuid(store) and store not in (lock["nonce"], generation, commitment["operation"])
            and valid_digest(configuration))
    expected = {"request": {"operationId": operation, "binding": binding, "intent": {"action": "start"}},
                "attempt_id": attempt, "requested_configuration": configuration, "store_witness": store,
                "first_snapshot": True, "lock": lock, "passage_commitment": commitment}
    wanted = {"generation": generation, "reservation": expected, "legacy": None}
    require(row[4] == canonical(wanted).decode("utf-8") and row[5] == digest(wanted)
            and tuple(proofs) == (digest(expected),) * 3)
    return expected


def process_identity(value):
    return type(value) is tuple and len(value) == 2 and all(type(part) is int and part > 0 for part in value)


def current_request_digest(route, side, configuration, binding):
    require(route in ("campaign", "panta") and side in ("confirmed", "other") and valid_digest(configuration))
    return digest(["bound-current-request-v1", f"{route}-{side}-first", f"{route}-{side}-attempt",
                   configuration, binding])


def verify_contention(order, actors, events, *, route, binding, configuration, lock_nonce, deadline_ns):
    require(order in ("writer-first", "inspection-first") and observe.canonical_uuid(lock_nonce))
    roles = {"producer", "writer"} if order == "writer-first" else {"producer", "contender", "writer"}
    require(set(actors) == roles and all(process_identity(value) for value in actors.values())
            and len({value[0] for value in actors.values()}) == len(roles))
    producer, writer = actors["producer"], actors["writer"]
    current = {"step": "current", "process": producer,
               "requestDigest": current_request_digest(route, "confirmed", configuration, binding)}
    if order == "writer-first":
        expected = (
            current,
            {"step": "writer-held", "process": writer, "materials": writer},
            {"step": "materials-begin", "process": producer},
            {"step": "materials-refused", "process": producer, "materials": writer, "reservations": 0},
            {"step": "writer-appended", "process": writer, "additions": 1},
        )
    else:
        contender = actors["contender"]
        held = {"parents": (producer, producer), "child": producer, "materials": producer,
                "custody": producer, "nonce": lock_nonce, "journal": True}
        expected = (
            current,
            {"step": "current", "process": contender,
             "requestDigest": current_request_digest(route, "other", configuration, binding)},
            {"step": "before-commit", "process": producer, **held},
            {"step": "competing-refused", "process": contender},
            {"step": "writer-blocked", "process": writer, "holder": producer},
            {"step": "after-commit", "process": producer, **held, "custody": None, "journal": False},
            {"step": "before-reply", "process": producer, "child": None, "materials": None,
             "custody": None, "journal": False},
            {"step": "writer-appended", "process": writer, "additions": 1},
        )
    require(len(events) == len(expected))
    previous = -1
    for event, exact in zip(events, expected):
        observed = event.get("observed_ns")
        require(type(observed) is int and previous < observed < deadline_ns
                and canonical({key: value for key, value in event.items() if key != "observed_ns"}) == canonical(exact))
        previous = observed


def verify_producer_exit(route, producer, pause, outcome):
    binding = pause.get("bindingDigest")
    require(route in ("campaign", "panta") and process_identity(producer) and valid_digest(binding)
            and canonical(pause) == canonical({"step": "before-reply", "process": producer,
                                              "released": True, "bindingDigest": binding}))
    campaign = route == "campaign"
    answer = {"step": "answered", "process": producer, "bindingDigest": binding} if campaign else None
    expected = {"process": producer, "group": producer[0], "status": 0 if campaign else -9,
                "retired": True, "answer": answer, "producerRecovery": campaign}
    require(canonical(outcome) == canonical(expected))


def ledger(case, inventory, generation, binding, claims, positions, *, prior=(), ordered_original=False):
    """Open only the attested rollback-mode ledger and decode its committed view."""
    import first_reservation as first
    import ordinary_publication as publication

    publication.verify_inspection_provision(case, inventory, generation)
    child, lock_file = inventory[publication.INSPECTION_CHILD], inventory[first.LOCK]
    lock = {"file": [[child.device, child.inode], [lock_file.device, lock_file.inode]],
            "nonce": first.require_valid_nonce(case)}
    require(0 < inventory[first.LEDGER].size <= publication.INSPECTION_LEDGER_LIMIT)
    with observe.reader(case.root / first.LEDGER, 0x4b434943) as db:
        publication.verify_inspection_schema(db)
        passages = tuple(observe.rows(db, "SELECT * FROM inspection_passages ORDER BY ordinal", 3))
        head = observe.rows(db, "SELECT * FROM inspection_passage_head", 1)
        commitment = verify_passages(head, passages, generation, binding, claims, lock, positions,
                                     prior=prior, ordered_original=ordered_original)
        singleton = observe.rows(db, "SELECT singleton,generation,reservations,first_operation FROM inspection_profile", 1)
        reservations = tuple(observe.rows(db, "SELECT * FROM inspection_reservations ORDER BY ordinal", 1))
    require(publication.native_identity(case.root / first.LEDGER) ==
            (inventory[first.LEDGER].device, inventory[first.LEDGER].inode, *inventory[first.LEDGER].handle))
    return singleton, reservations, passages, lock, commitment


def unused(snapshot, generation):
    require(snapshot[0] == [(1, generation, 0, None)] and snapshot[1] == ())


def inspected_head(case, inventory, generation, binding, claims, positions, prior, route, proofs):
    head, rows, passages, lock, commitment = ledger(
        case, inventory, generation, binding, claims, positions, prior=prior,
    )
    winner = verify_winner(
        head, rows, generation=generation, binding=binding, lock=lock,
        operation=route + "-confirmed-first", attempt=route + "-confirmed-attempt",
        configuration=observe.digest(b"confirmed passages reservation configuration"),
        commitment=commitment, proofs=proofs,
    )
    return winner, passages


def only_processes(*actors):
    for actor in actors:
        actor.attest()
    require({int(entry.name) for entry in Path("/proc").iterdir() if entry.name.isdecimal()}
            == {os.getpid(), *(actor.process.pid for actor in actors)})


def actor_identity(actor):
    return actor.identity[0], int(actor.identity[1])


def original_parents():
    import ordinary_publication as publication

    # resolve_locations appends the bundle name only to the XDG configuration base.
    return publication.CONFIG, publication.DATA


def require_parent_locks(case, inventory, actor):
    import first_reservation as first

    for leaf in original_parents():
        first.require_actor_inode(actor, case, leaf, inventory[leaf], flock=True, access="READ")


def require_parent_release(case, inventory, producer):
    import ordinary_publication as publication

    producer.attest()
    process = Path("/proc") / str(producer.process.pid)
    originals = set()
    for leaf in original_parents():
        before = inventory[leaf]
        require(publication.native_identity(case.root / leaf) == (before.device, before.inode, *before.handle))
        originals.add((before.device, before.inode))
    for descriptor in (process / "fd").iterdir():
        metadata = descriptor.stat()
        if (metadata.st_dev, metadata.st_ino) in originals:
            require(not any(line.startswith("lock:") for line in
                            (process / "fdinfo" / descriptor.name).read_text().splitlines()))

class BoundActorDeadline(observe.Refusal):
    def __init__(self, role, *, route=None, phase=None, cutoff=None, actor=None):
        self.role = role
        self.route = route
        self.phase = phase
        self.cutoff = cutoff
        self.actor = actor
        super().__init__("BOUND_ACTOR_DEADLINE")

    def refusal(self, steps):
        from bound_receipt import deadline_refusal

        return deadline_refusal(self.role, steps, route=self.route, phase=self.phase, cutoff=self.cutoff)


class InspectionFirstFailure:
    def __init__(self, route):
        require(route in ("campaign", "panta"))
        self.route = route
        self.category = None
        self.actor_cutoff = None
        self.failed = False
        self.checkpoint = None

    def stage(self, stage, *, protocol=False):
        from bound_receipt import INSPECTION_FIRST_STAGES
        require(stage in INSPECTION_FIRST_STAGES)
        self.checkpoint = stage, protocol

    def capture(self, error):
        if self.failed or self.checkpoint is None or error is None:
            return
        self.failed = True
        if isinstance(error, BoundActorDeadline):
            self.actor_cutoff = error
            return
        if not isinstance(error, observe.Refusal):
            return
        stage, protocol = self.checkpoint
        if error.args == ("RESERVATION_SEQUENCE",) or (protocol and error.args in (
                ("BOUND_PROTOCOL_EOF",), ("BOUND_PROTOCOL_HARNESS",), ("RESERVATION_ACTOR",),
        )):
            kind = "protocol"
        elif error.args in (
                ("BOUND_RESERVATION",), ("ORDINARY_MOVE",), ("RESERVATION_RECORDS",),
                ("RESERVATION_LOCK",), ("ORDINARY_RETIREMENT",), ("INSPECTION_RECORDS",),
                ("ORDINARY_INSPECTION",), ("ORDINARY_ACTOR",), ("ORDINARY_STATE",), ("DISK",), ("COUNTS",),
        ):
            kind = "check"
        else:
            return
        from bound_receipt import INSPECTION_FIRST_STAGES
        if kind in INSPECTION_FIRST_STAGES[stage]:
            self.category = f"inspection-first-{self.route}-{stage}-{kind}"

    def refusal(self, steps):
        from bound_receipt import eligible_refusals

        if self.actor_cutoff is not None:
            return self.actor_cutoff.refusal(steps)
        if self.category in eligible_refusals(steps):
            return self.category
        return None

    @contextmanager
    def at(self, stage, *, protocol=False):
        previous = self.checkpoint
        self.stage(stage, protocol=protocol)
        try:
            yield
        except Exception as error:
            self.capture(error)
            raise
        finally:
            self.checkpoint = previous


class RecordedFailure:
    """Retain the first typed refusal at an active publication checkpoint."""

    CHECKS = frozenset((
        "BOUND_RESERVATION", "BOUND_RECORDED", "DISK", "COUNTS", "IMAGE", "ORDINARY_STATE",
        "ORDINARY_MOVE", "ORDINARY_ACTOR", "ORDINARY_RETIREMENT", "ORDINARY_INSPECTION",
        "ORDINARY_COUNTS", "ORDINARY_GATE", "RESERVATION_RECORDS", "RESERVATION_LOCK", "INSPECTION_RECORDS", "PUBLISHED_SAVE_RECORDS",
    ))
    PROTOCOL = frozenset(("RESERVATION_SEQUENCE", "BOUND_PROTOCOL_EOF", "BOUND_PROTOCOL_HARNESS",
                          "RESERVATION_ACTOR"))

    def __init__(self, route):
        self.route = route
        self.checkpoint = None
        self.failed = False
        self.category = None

    def actor_role(self, actor):
        if not self.failed and self.checkpoint is not None and self.checkpoint[2] is actor:
            return self.checkpoint[3]
        return None

    def capture(self, error):
        if self.failed or self.checkpoint is None or error is None:
            return
        self.failed = True
        phase, protocol, actor, role = self.checkpoint
        base = f"recorded-{self.route}-{phase}" if self.route is not None else f"recorded-{phase}"
        if isinstance(error, BoundActorDeadline):
            from bound_receipt import RECORDED_ACTORS

            allowed_role, cutoffs = RECORDED_ACTORS.get(phase, (None, ()))
            if actor is not None and error.actor is actor and error.role == role == allowed_role and error.cutoff in cutoffs:
                self.category = f"{base}-{role}-deadline-{error.cutoff}"
        elif isinstance(error, observe.Refusal) and len(error.args) == 1 and type(error.args[0]) is str:
            if protocol and error.args[0] in self.PROTOCOL:
                self.category = f"{base}-protocol"
            elif error.args[0] in self.CHECKS:
                self.category = f"{base}-check"

    def refusal(self, steps):
        from bound_receipt import recorded_refusals

        return self.category if self.category in recorded_refusals(tuple(steps)) else None

    @contextmanager
    def at(self, phase, *, protocol=False, actor=None, role=None):
        previous = self.checkpoint
        self.checkpoint = phase, protocol, actor, role
        try:
            yield
        except Exception as error:
            self.capture(error)
            raise
        finally:
            self.checkpoint = previous


class BoundReadDeadline:
    deadline_route = None
    deadline_phase = "readiness"

    def cleanup(self):
        # Even Actor.__enter__ cleans up before propagating a failed launch.
        failure = getattr(self.run.args, "inspection_failure", None)
        if failure is not None:
            failure.capture(sys.exception())
        recording = getattr(self.run.args, "recorded_failure", None)
        if recording is not None:
            recording.capture(sys.exception())
        super().cleanup()

    def __exit__(self, exc_type, error, traceback):
        failure = getattr(self.run.args, "inspection_failure", None)
        if failure is not None:
            failure.capture(error)
        super().__exit__(exc_type, error, traceback)

    def _process_refusal(self, failure):
        recording = getattr(self.run.args, "recorded_failure", None)
        if (failure in ("EOF", "HARNESS")
                and ((self.bound_role is not None and getattr(self.run.args, "inspection_failure", None) is not None)
                     or (recording is not None and recording.actor_role(self) is not None))):
            return "BOUND_PROTOCOL_" + failure
        return super()._process_refusal(failure)

    def _bound_time_left(self, cutoff, *, phase=None, now=None):
        remaining = self.deadline - (time.monotonic() if now is None else now)
        if remaining <= 0:
            recording = getattr(self.run.args, "recorded_failure", None)
            role = recording.actor_role(self) if recording is not None else None
            if role is not None:
                raise BoundActorDeadline(role, cutoff=cutoff, actor=self)
            if self.bound_role is None:
                raise observe.Refusal(self._process_refusal("DEADLINE"))
            route = self.deadline_route
            raise BoundActorDeadline(self.bound_role, route=route, cutoff=cutoff,
                                     phase=(phase or self.deadline_phase) if route is not None else None)
        return remaining

    def read_more(self):
        observe.require(not self.eof, self._process_refusal("EOF"))
        self._bound_time_left("read")
        with selectors.DefaultSelector() as selector:
            selector.register(self.process.stdout, selectors.EVENT_READ)
            ready = selector.select(timeout=self._bound_time_left("read"))
            self._bound_time_left("read")
            observe.require(ready, self._process_refusal("DEADLINE"))
        self._bound_time_left("read")
        raw = os.read(self.process.stdout.fileno(), 4096)
        self._bound_time_left("read")
        if not raw:
            self.eof = True
            return
        self.total += len(raw)
        observe.require(self.total <= 32 * 1024, self._process_refusal("OUTPUT"))
        self.buffer.extend(raw)

    def line(self):
        self._bound_time_left("read")
        line = super().line()
        self._bound_time_left("read")
        return line

    def attest(self, fresh=False, *, sample=None):
        super().attest(fresh=fresh)
        self._bound_time_left("verify", now=sample() if sample is not None else None)

    def reply(self, answer="continue", *, phase=None):
        observe.require(answer in ("continue", "withdraw"), "ORDINARY_ACTOR")
        self._bound_time_left("command", phase=phase)
        process = self.process
        observe.require(process.poll() is None, self._process_refusal("IDENTITY"))
        command = (answer + "\n").encode("ascii")
        self._bound_time_left("command", phase=phase)
        observe.require(process.stdin.write(command) == len(command), self._process_refusal("IDENTITY"))
        self._bound_time_left("command", phase=phase)
        process.stdin.flush()
        if phase is not None:
            self.deadline_phase = phase
        self._bound_time_left("command", phase=phase)

    def retire(self, *, expected=0):
        self.deadline_phase = "retirement"
        ordinary_limit = super()._retirement_timeout()
        try:
            status = self.process.wait(timeout=min(ordinary_limit, self._bound_time_left("wait")))
        except subprocess.TimeoutExpired:
            self._bound_time_left("wait")
            raise
        observe.require(status in (0, -signal.SIGKILL), "ORDINARY_RETIREMENT")
        refusal = self._process_refusal("HARNESS") if expected == 0 else "ORDINARY_RETIREMENT"
        observe.require(status == expected, refusal)
        self._bound_time_left("wait")
        observe.require(observe.exited(self.process.pid), "ORDINARY_RETIREMENT")
        self._bound_time_left("verify")
        return True

    def completed_process(self):
        retired = super().completed_process()
        self._bound_time_left("verify")
        return retired


def writer_actor_type():
    import first_reservation as first

    class BoundWriter(BoundReadDeadline, first.WriterActor):
        bound_role = "writer"

    return BoundWriter


def actor_type():
    import first_reservation as first
    import ordinary_publication as publication

    class BoundActor(BoundReadDeadline, first.ReservationActor):
        actor_counter = "boundActors"

        def __init__(self, run, case, route, mode):
            require(route in ("campaign", "panta") and mode in (
                "bound-writer-first", "bound-inspection-first", "bound-contender",
                "bound-cold-empty", "bound-cold-reserved",
                "bound-publication", "bound-publication-contender", "bound-cold-recorded",
                "launch-winner", "launch-contender", "launch-cold", "launch-cold-unresolved",
            ))
            self.claim_route = None
            if mode.startswith("launch-"):
                require(getattr(run.args, "recorded_launch", False)
                        and (mode == "launch-winner" or (route, mode) in (
                            ("campaign", "launch-contender"), ("campaign", "launch-cold"),
                            ("panta", "launch-cold-unresolved"),
                        )))
                self.claim_route = route
                self.actor_counter = "claimActors"
            publication.Actor.__init__(self, run, case, mode, ())
            self.mode = mode
            self.inspection_failure = getattr(run.args, "inspection_failure", None)
            if mode == "bound-inspection-first":
                self.deadline_route = route
            self.bound_role = {
                "bound-writer-first": "producer", "bound-inspection-first": "producer",
                "bound-contender": "competitor", "bound-cold-empty": "cold-reader",
                "bound-cold-reserved": "cold-reader",
            }.get(mode)
            self.point = None
            self.activity = self
            self.command = ("--ignored", "--exact", first.RESERVATION_SELECTOR,
                            "--nocapture", "--test-threads=1", "--format", "pretty")
            self.test_prefix = f"test {first.RESERVATION_SELECTOR} ... "
            del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_TEST"]
            del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_PAUSE"]
            self.environment["KAREERO_INSPECTION_RESERVATION_CASE"] = mode
            self.environment["KAREERO_BOUND_JOURNEY"] = route

        def finish(self):
            self.reply(phase="completion")
            self.marker("FIRST RESERVATION COMPLETE")
            observe.require(self.completed_process(), "RESERVATION_ACTOR")

        def interrupt(self):
            self.deadline_phase = "interruption"
            self.attest()
            self._bound_time_left("command")
            os.killpg(self.process.pid, signal.SIGKILL)
            retired = self.retire(expected=-signal.SIGKILL)
            observe.require(self.process.returncode == -signal.SIGKILL, "ORDINARY_RETIREMENT")
            while (line := self.line()) is not None:
                observe.require(line == "", "ORDINARY_ACTOR")
            self.activity.finish_interrupted(retired)
            self._bound_time_left("verify")

        def finish_interrupted(self, retired):
            require(retired and ((self.mode, self.point) in (
                ("bound-inspection-first", "before-reply"), ("bound-publication", "publication-before-reply"),
            ) or (self.claim_route, self.mode, self.point) ==
                ("panta", "launch-winner", "launch-witness-synchronized")))
            self.point = None

    return BoundActor


def confirmations_ready(producer):
    """Stop after the three real saves, before either refusal or any contender."""
    producer.reply(phase="confirmations")
    for _ in range(3):
        producer.materials("HELD")
    producer.paused("confirmations-ready")


def prior_choices_refused(producer, latest, unchanged, *, inside=None):
    """The two early refusals cannot start another Materials transaction."""
    failure = getattr(producer, "inspection_failure", None)
    if not isinstance(failure, InspectionFirstFailure):
        failure = None
    for stage, phase in (("stale-refused", "stale-choice"), ("sibling-refused", "sibling-choice")):
        with failure.at("confirmed-readings", protocol=True) if failure is not None else nullcontext():
            producer.reply(phase=phase)
            producer.paused(stage, None)
        unchanged()
    if inside is not None:
        inside()
    with failure.at("confirmed-readings", protocol=True) if failure is not None else nullcontext():
        producer.reply(phase="current-request")
        producer.paused("current", latest)
    unchanged()


def verify_parent_and_file_locks(case, inventory, actor):
    import first_reservation as first

    require_parent_locks(case, inventory, actor)
    first.require_actor_inode(actor, case, first.LOCK, inventory[first.LOCK], flock=True)
    first.require_actor_inode(actor, case, first.ORIGINAL, inventory[first.ORIGINAL])


def require_no_stale_journal(inventory):
    import first_reservation as first

    require(first.JOURNAL not in inventory and first.ORIGINAL + "-journal" not in inventory)


def verify_stale_hold(case, producer, inventory):
    import first_reservation as first

    require_no_stale_journal(inventory)
    case.unchanged(inventory)
    verify_parent_and_file_locks(case, inventory, producer)
    first.require_actor_inode(producer, case, first.LEDGER, inventory[first.LEDGER])


def require_stale_released_descriptors(case, inventory, producer):
    import first_reservation as first

    producer.attest()
    originals = {(inventory[leaf].device, inventory[leaf].inode)
                 for leaf in (first.ORIGINAL, first.LEDGER, first.LOCK)}
    for descriptor in (Path("/proc") / str(producer.process.pid) / "fd").iterdir():
        metadata = descriptor.stat()
        require((metadata.st_dev, metadata.st_ino) not in originals)


def verify_stale_release(case, producer, inventory):
    import interrupted_reservation as interrupted

    require_no_stale_journal(inventory)
    case.unchanged(inventory)
    interrupted.verify_released(case, inventory)
    require_parent_release(case, inventory, producer)
    require_stale_released_descriptors(case, inventory, producer)


def observe_stale_refusal(producer, binding_digest, request, lock, earlier, latest, *, verify_held, verify_released):
    require(earlier != latest)
    expected = digest(["bound-stale-comparison-v1", request, lock, earlier, latest])
    producer.reply()
    producer.materials("HELD")
    producer.marker(f"RESERVATION STALE {expected}")
    producer.paused("stale-comparison-held", binding_digest)
    verify_held()
    producer.reply()
    producer.paused("stale-comparison-released", binding_digest)
    verify_released()


class InspectionProducerAllowances:
    routes = ("campaign", "panta")

    def __init__(self, sample):
        self.sample = sample
        self.grants = {}

    def confirm(self, route, producer, latest, unchanged, *, inside=None):
        require(len(self.grants) < len(self.routes) and route == self.routes[len(self.grants)]
                and isinstance(producer, BoundReadDeadline) and producer.bound_role == "producer"
                and producer.mode == "bound-inspection-first" and producer.deadline_route == route
                and producer.point == "confirmations-ready" and valid_digest(latest)
                and producer.deadline == producer.launched_at + 120)
        identity = actor_identity(producer)
        require(identity not in self.grants.values())
        prior_choices_refused(producer, latest, unchanged, inside=inside)
        require(producer.point == "current" and producer.deadline_phase == "current-request")
        # Sample the active visit after attestation and use that same instant
        # for the original actor cutoff before changing its launch allowance.
        producer.attest(sample=self.sample)
        producer.deadline = producer.launched_at + 180
        self.grants[route] = identity

    def require_case(self, route):
        require(route in self.grants)

    def complete(self):
        require(tuple(self.grants) == self.routes)


def interrupt_producer(producer, writer):
    producer.deadline_phase = "interruption"
    only_processes(producer, writer)
    producer.interrupt()


def run_case(run, case, route, order, journey, deadline, allowances):
    from contextlib import ExitStack

    import first_reservation as first
    import interrupted_reservation as interrupted
    import ordinary_publication as publication

    Actor = actor_type()
    failure = getattr(run.args, "inspection_failure", None)

    def stage(name, *, protocol=False):
        if failure is not None:
            failure.stage(name, protocol=protocol)

    stage("prepare-original")
    initial, material, binding, generation = first.prepared_original(run, case, route, journey)
    stage("confirmed-readings")
    bindings = publication.inspection_bindings(case, initial, journey, route)
    sibling = bindings[2]
    binding_digest = digest(binding)
    configuration = observe.digest(b"confirmed passages reservation configuration")
    producer_current = current_request_digest(route, "confirmed", configuration, binding)
    contender_current = current_request_digest(route, "other", configuration, binding)
    claims = tuple(first.expected_passages(case, initial, candidate, generation, material)[0]
                   for candidate in (binding, sibling))
    positions = first.expected_passages(case, initial, binding, generation, material)[1][0]
    require(positions == first.expected_passages(case, initial, sibling, generation, material)[1][0])
    events = []
    observed = run.report

    def event(step, actor, **proof):
        events.append({"step": step, "process": actor_identity(actor), **proof,
                       "observed_ns": time.monotonic_ns()})

    def snapshot(inventory, prior=()):
        return ledger(case, inventory, generation, binding, claims, positions, prior=prior)

    def verify_held(inventory, actor):
        require(first.JOURNAL in inventory and inventory[first.JOURNAL].size > 0)
        first.require_actor_inode(actor, case, first.LEDGER, inventory[first.LEDGER])
        verify_parent_and_file_locks(case, inventory, actor)

    if order == "writer-first":
        with publication.Movement(case.root / publication.DATA) as movement:
            movement.watch_passive(case.root, initial)
            with writer_actor_type()(run, case, "baseline") as writer:
                writer.prepared()
                case.unchanged(initial)
                movement.quiet()
                writer.begin("WRITER HELD store-begin")
                writer.finish()
            initial, material = first.verify_writer_result(case, initial, material)
            first.observe_events(movement, case, {
                first.ORIGINAL: first.WRITES, first.ORIGINAL + "-journal": first.SIDECAR,
                **first.writer_source_closes(route, "whole"),
            })
        require(first.ledger(case, initial, generation) is None)
        run.no_actors()

    with publication.Movement(case.root / publication.DATA) as movement, ExitStack() as stack:
        movement.watch_passive(case.root, initial)
        peer = None
        if order == "inspection-first" and route == "panta":
            stage("competitor-ready", protocol=True)
            peer = stack.enter_context(Actor(run, case, route, "bound-contender"))
        stage("producer-ready", protocol=True)
        producer = stack.enter_context(Actor(run, case, route, "bound-" + order))
        stage("producer-ready", protocol=True)
        confirmations_ready(producer)
        stage("confirmed-readings")
        confirmed = case.snapshot()
        first.unchanged_files(initial, confirmed, changed=(first.LEDGER,), added=(first.LOCK,))
        require(first.materials_rows(case) == material)
        before = snapshot(confirmed)
        unused(before, generation)
        passages = before[2]
        nonce = before[3]["nonce"]
        observed["confirmations"] += len(passages)
        first.observe_events(movement, case, {
            first.ORIGINAL: first.CLOSE, first.LEDGER: first.WRITES, first.JOURNAL: first.SIDECAR,
            first.LOCK: first.LOCK_CREATION,
        })

        def unchanged_confirmations():
            case.unchanged(confirmed)
            require(snapshot(confirmed, passages) == before and first.materials_rows(case) == material)
            first.observe_events(movement, case, {first.ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE})

        def stale_comparison():
            producer.deadline_phase = "inside-stale-comparison"
            ordered = ledger(case, confirmed, generation, binding, claims, positions,
                             prior=passages, ordered_original=True)
            unused(ordered, generation)
            earlier, latest = ordered[4]
            require(ordered[:4] == before[:4] and latest == before[4])
            request = digest(["bound-current-request-v1", f"{route}-stale-first",
                              f"{route}-stale-attempt", configuration, binding])

            def held():
                verify_stale_hold(case, producer, confirmed)
                unchanged_confirmations()

            def released():
                verify_stale_release(case, producer, confirmed)
                unchanged_confirmations()

            with failure.at("confirmed-readings", protocol=True) if failure is not None else nullcontext():
                observe_stale_refusal(producer, binding_digest, request, before[3], earlier, latest,
                                      verify_held=held, verify_released=released)

        stage("confirmed-readings")
        if order == "inspection-first":
            require(producer.case is case and producer.run is run and (peer is not None) == (route == "panta"))
            allowances.confirm(route, producer, producer_current, unchanged_confirmations,
                               inside=stale_comparison)
            observed["insideStaleRefusals"] += 1
        else:
            prior_choices_refused(producer, producer_current, unchanged_confirmations)
        event("current", producer, requestDigest=producer_current)
        if order == "inspection-first":
            stage("competitor-ready", protocol=True)
            if route == "campaign":
                require(peer is None)
                peer = stack.enter_context(Actor(run, case, route, "bound-contender"))
            require(peer is not None and peer.case is case and peer.run is run and peer.mode == "bound-contender")
            peer.reply()
            peer.paused("current", contender_current)
            event("current", peer, requestDigest=contender_current)
            case.unchanged(confirmed)
            require(snapshot(confirmed, passages) == before)
            movement.quiet()

        stage("writer-ready", protocol=True)
        writer = stack.enter_context(writer_actor_type()(run, case, "writer-first" if peer is None else "guard-first"))
        writer.prepared()
        case.unchanged(confirmed)
        movement.quiet()
        participants = {"producer": actor_identity(producer), "writer": actor_identity(writer)}
        if peer is not None:
            participants["contender"] = actor_identity(peer)
            only_processes(producer, peer, writer)
        else:
            only_processes(producer, writer)

        if peer is None:
            writer.begin("WRITER HELD store-begin")
            first.require_actor_inode(writer, case, first.ORIGINAL, confirmed[first.ORIGINAL])
            case.unchanged(confirmed)
            first.observe_events(movement, case, first.writer_source_closes(route, "before-held"))
            event("writer-held", writer, materials=actor_identity(writer))
            producer.reply()
            producer.marker("RESERVATION MATERIALS BEGIN")
            producer.paused("materials-begin")
            first.require_actor_inode(writer, case, first.ORIGINAL, confirmed[first.ORIGINAL])
            event("materials-begin", producer)
            producer.reply()
            producer.marker("RESERVATION MATERIALS REFUSED")
            producer.paused("materials-refused")
            first.require_actor_inode(writer, case, first.ORIGINAL, confirmed[first.ORIGINAL])
            case.unchanged(confirmed)
            require(snapshot(confirmed, passages) == before and first.materials_rows(case) == material)
            event("materials-refused", producer, materials=actor_identity(writer), reservations=0)
            producer.finish()
            first.observe_events(movement, case, {first.ORIGINAL: first.CLOSE})
            observed["busyRefusals"] += 1
            committed = confirmed
            proof = None
            writer.reply()
        else:
            stage("materials-hold", protocol=True)
            producer.reply(phase="materials-hold")
            producer.materials("HELD")
            producer.deadline_phase = "proposal"
            stage("proposal-payload", protocol=True)
            proof = producer.payload("before-commit", binding_digest)
            stage("held-inventory")
            held = case.snapshot()
            first.unchanged_files(confirmed, held, added=(first.JOURNAL,))
            stage("held-locks")
            verify_held(held, producer)
            stage("held-comparison")
            require(snapshot(held, passages) == before and first.materials_rows(case) == material)
            owner = actor_identity(producer)
            event("before-commit", producer, parents=(owner, owner), child=owner, materials=owner,
                  custody=owner, nonce=nonce, journal=True)
            stage("held-events")
            first.observe_events(movement, case, {
                first.ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE, first.JOURNAL: first.SIDECAR,
            })
            stage("competitor-refusal", protocol=True)
            peer.reply()
            peer.paused("competing-refused")
            verify_held(held, producer)
            case.unchanged(held)
            event("competing-refused", peer)
            peer.finish()
            movement.quiet()
            observed["competingRefusals"] += 1
            stage("writer-blocked", protocol=True)
            writer.begin("WRITER BLOCKED")
            case.unchanged(held)
            verify_held(held, producer)
            require(snapshot(held, passages) == before and first.materials_rows(case) == material)
            event("writer-blocked", writer, holder=owner)
            first.observe_events(movement, case, {
                first.ORIGINAL: first.CLOSE, **first.writer_source_closes(route, "whole"),
            })
            stage("commit", protocol=True)
            producer.reply(phase="commit")
            after_proof = producer.payload("after-commit", binding_digest, proof)
            committed = case.snapshot()
            first.unchanged_files(confirmed, committed, changed=(first.LEDGER,))
            require(committed[first.LEDGER] != confirmed[first.LEDGER])
            verify_parent_and_file_locks(case, committed, producer)
            require(first.reserved_owner(case.root / first.LEDGER, committed[first.LEDGER]) is None)
            after = snapshot(committed, passages)
            require(len(after[1]) == 1 and after[1][0][6] == 0 and first.materials_rows(case) == material)
            event("after-commit", producer, parents=(owner, owner), child=owner, materials=owner,
                  custody=None, nonce=nonce, journal=False)
            first.observe_events(movement, case, {first.LEDGER: first.WRITES, first.JOURNAL: first.SIDECAR})
            stage("release", protocol=True)
            producer.reply(phase="release")
            release_proof = producer.payload("before-reply", binding_digest, proof)
            interrupted.verify_released(case, committed)
            require_parent_release(case, committed, producer)
            publication.require_retired_descriptors(producer, case, "before-reply")
            case.unchanged(committed)
            require(snapshot(committed, passages) == after)
            inspected_head(case, committed, generation, binding, claims, positions, passages, route,
                           (proof, after_proof, release_proof))
            event("before-reply", producer, child=None, materials=None, custody=None, journal=False)
            observed["durableWinners"] += 1
            stage("response", protocol=True)
            pause = {"step": "before-reply", "process": owner, "released": True, "bindingDigest": binding_digest}
            answer = None
            group = os.getpgid(producer.process.pid)
            require(group == producer.process.pid)
            if route == "panta":
                interrupt_producer(producer, writer)
                observed["plannedInterruptions"] += 1
            else:
                producer.reply(phase="answer")
                producer.paused("answered", binding_digest)
                answer = {"step": "answered", "process": actor_identity(producer), "bindingDigest": binding_digest}
                producer.finish()
            verify_producer_exit(route, owner, pause, {
                "process": owner, "group": group, "status": producer.process.returncode,
                "retired": observe.exited(owner[0]), "answer": answer, "producerRecovery": answer is not None,
            })
            producer._bound_time_left("verify")
            only_processes(writer)
            first.observe_events(movement, case, {first.ORIGINAL: first.CLOSE, first.LEDGER: first.CLOSE})
            stage("writer-resumed", protocol=True)
            writer.begin("WRITER HELD store-begin")

        stage("writer-resumed", protocol=True)
        writer.finish()
        final, final_material = first.verify_writer_result(case, committed, material)
        event("writer-appended", writer, additions=1)
        first.observe_events(movement, case, {
            first.ORIGINAL: first.WRITES, first.ORIGINAL + "-journal": first.SIDECAR,
            **first.writer_source_closes(route, "after-held" if peer is None else "whole"),
        })
        verify_contention(order, participants, events, route=route, binding=binding,
                          configuration=configuration, lock_nonce=nonce, deadline_ns=deadline)
        if peer is not None:
            observed["blockedWritersCompleted"] += 1

    run.no_actors()
    for cold_stage in ("cold-first", "cold-second"):
        stage(cold_stage, protocol=True)
        interrupted.verify_released(case, final)
        with publication.Movement(case.root / publication.DATA) as movement:
            movement.watch_passive(case.root, final)
            mode = "bound-cold-empty" if proof is None else "bound-cold-reserved"
            with Actor(run, case, route, mode) as reader:
                reader.reply()
                if proof is None:
                    reader.paused("cold-uninspected", binding_digest)
                else:
                    reader.payload("cold-reserved", binding_digest, proof)
                only_processes(reader)
                case.unchanged(final)
                movement.quiet()
                reader.finish()
                movement.quiet()
        run.no_actors()
        case.unchanged(final)
        require(first.materials_rows(case) == final_material)
        if proof is None:
            unused(snapshot(final, passages), generation)
            observed["uninspectedReads"] += 1
        else:
            require(snapshot(final, passages) == after)
            observed["reservedReads"] += 1
    case.last = final
    run.retained[case.root.name] = final
    if proof is not None:
        return (binding, tuple(bindings), generation, claims, positions, passages, proof, final_material)
    return None


def publication_events(movement, case, *, ledger_changed=False, witness=False, snapshot=False):
    import bound_recorded_snapshot as recorded
    import first_reservation as first
    import ordinary_publication as publication

    child = case.root / publication.INSPECTION_CHILD
    child_watch = movement.add(child, publication.WATCH_MASK | publication.IN_MODIFY | publication.IN_CLOSE_WRITE)
    allowed = {first.ORIGINAL: first.CLOSE, first.LEDGER: first.WRITES if ledger_changed else first.CLOSE}
    if ledger_changed:
        allowed[first.JOURNAL] = first.SIDECAR
    other = {}
    for leaf, masks in allowed.items():
        parent, name = leaf.rsplit("/", 1)
        watch = movement.add(case.root / parent, publication.WATCH_MASK | publication.IN_MODIFY |
                             publication.IN_CLOSE_WRITE)
        other[watch, os.fsencode(name)] = masks
    leaves = {item.encode() for item in (recorded.WITNESS, recorded.TEMPORARY, recorded.SNAPSHOT)}
    effects = []
    for watch, mask, cookie, leaf in movement.drain():
        if watch == child_watch and leaf in leaves:
            effects.append((mask, cookie, leaf))
        else:
            require(cookie == 0 and mask in other.get((watch, leaf), ()))
    if not (witness or snapshot):
        require(not effects)
        return
    leaf = (recorded.WITNESS if witness else recorded.TEMPORARY).encode()
    file_effects = effects if witness else effects[:-2]
    require(len(file_effects) >= 3 and file_effects[0] == (publication.IN_CREATE, 0, leaf)
            and file_effects[-1] == (publication.IN_CLOSE_WRITE, 0, leaf)
            and all(item == (publication.IN_MODIFY, 0, leaf) for item in file_effects[1:-1]))
    if snapshot:
        source, target = effects[-2:]
        require(source[0] == publication.IN_MOVED_FROM and source[1] > 0 and source[2] == leaf
                and target == (publication.IN_MOVED_TO, source[1], recorded.SNAPSHOT.encode()))


def require_publication_ledger(actor, case, inventory, stage):
    """Match the live writer before the fence and require release at each commit."""
    import first_reservation as first

    require(first.JOURNAL not in inventory)
    entry = inventory[first.LEDGER]
    if stage in ("publication-held", "publication-refused"):
        first.require_actor_inode(actor, case, first.LEDGER, entry)
    else:
        require(stage in ("publication-fenced", "publication-witnessed",
                          "publication-claimed", "publication-completed"))
        require(first.reserved_owner(case.root / first.LEDGER, entry) is None)


def run_recorded_case(run, case, route, journey, candidate, deadline):
    from contextlib import ExitStack

    import bound_recorded_snapshot as recorded
    import first_reservation as first
    import interrupted_reservation as interrupted
    import ordinary_publication as publication
    import ordinary_publication_records as records
    import published_save_records as saved

    failure = run.args.recorded_failure
    Actor = actor_type()
    with failure.at("winner"):
        binding, bindings, generation, claims, positions, passages, proof, original_material = candidate
        original = case.last
        child = publication.INSPECTION_CHILD + "/"
        witness_leaf, snapshot_leaf = child + recorded.WITNESS, child + recorded.SNAPSHOT
        binding_digest = digest(binding)
        initial = ledger(case, original, generation, binding, claims, positions, prior=passages)
        reservation = verify_winner(
            initial[0], initial[1], generation=generation, binding=binding, lock=initial[3],
            operation=route + "-confirmed-first", attempt=route + "-confirmed-attempt",
            configuration=observe.digest(b"confirmed passages reservation configuration"),
            commitment=initial[4], proofs=(proof,) * 3,
        )
    with failure.at("original-readback"):
        require(digest(reservation) == proof and first.materials_rows(case) == original_material)
        documents = observe.documents_on_disk(case.root, original)
    events = []

    def boundary(step, actor, **state):
        events.append({"step": step, "process": actor_identity(actor), "bindingDigest": binding_digest,
                       "reservationDigest": proof, "observed_ns": time.monotonic_ns(), **state})

    def retained(inventory):
        head, rows, current_passages, lock, commitment = ledger(
            case, inventory, generation, binding, claims, positions, prior=passages,
        )
        require((current_passages, lock, commitment) == initial[2:])
        return head, rows

    def phase(inventory, number):
        head, rows = retained(inventory)
        recorded.verify_publication_row(head, rows, generation=generation, reservation=reservation, phase=number)
        require(first.materials_rows(case) == original_material)
        return rows

    def still_held(actor, inventory, stage):
        verify_parent_and_file_locks(case, inventory, actor)
        require_publication_ledger(actor, case, inventory, stage)

    def complete(inventory):
        head, rows = retained(inventory)
        objects = {}
        for name, leaf in ((recorded.WITNESS, witness_leaf), (recorded.SNAPSHOT, snapshot_leaf)):
            entry = inventory[leaf]
            require(publication.native_identity(case.root / leaf) == (entry.device, entry.inode, *entry.handle))
            objects[name] = records.witness(entry)
        require(first.JOURNAL not in inventory and child + recorded.TEMPORARY not in inventory)
        return recorded.verify_recorded_snapshot(
            head, rows, case.read(snapshot_leaf, 64 * 1024), case.read(witness_leaf, 16), objects,
            generation=generation, reservation=reservation,
        )

    with publication.Movement(case.root / publication.DATA) as movement, ExitStack() as stack:
        with failure.at("publication-startup"):
            movement.watch_passive(case.root, original)
            publisher = Actor(run, case, route, "bound-publication")
        with failure.at("publisher-startup", protocol=True, actor=publisher, role="publisher"):
            stack.enter_context(publisher)
        with failure.at("publication-startup"):
            contender = Actor(run, case, route, "bound-publication-contender")
        with failure.at("contender-startup", protocol=True, actor=contender, role="contender"):
            stack.enter_context(contender)
        with failure.at("current"):
            actors = {"publisher": actor_identity(publisher), "contender": actor_identity(contender)}
        for role, actor in (("publisher", publisher), ("contender", contender)):
            with failure.at(role + "-current", protocol=True, actor=actor, role=role):
                actor.reply()
                actor.payload("publication-current", binding_digest, proof)
                boundary("publication-current", actor)
            with failure.at("current"):
                case.unchanged(original)
                movement.quiet()
        with failure.at("current"):
            only_processes(publisher, contender)
        with failure.at("held", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.materials("HELD")
            publisher.payload("publication-held", binding_digest, proof)
        with failure.at("held"):
            case.unchanged(original)
            still_held(publisher, original, "publication-held")
            phase(original, 0)
            boundary("publication-held", publisher, held=True, phase=0)
            publication_events(movement, case)
        with failure.at("competing-request", actor=contender, role="contender"):
            contender.reply()
        with failure.at("competing-refusal", protocol=True, actor=contender, role="contender"):
            contender.paused("publication-refused")
        with failure.at("competing-refusal"):
            still_held(publisher, original, "publication-refused")
            case.unchanged(original)
            phase(original, 0)
            events.append({"step": "publication-refused", "process": actor_identity(contender),
                           "ledgerUnchanged": True, "observed_ns": time.monotonic_ns()})
        with failure.at("competing-refusal", protocol=True, actor=contender, role="contender"):
            contender.finish()
        with failure.at("competing-refusal"):
            publication_events(movement, case)
            only_processes(publisher)
            run.report["publicationRefusals"] += 1

        with failure.at("fenced", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.payload("publication-fenced", binding_digest, proof)
        with failure.at("fenced"):
            fenced = case.snapshot()
            first.unchanged_files(original, fenced, changed=(first.LEDGER,))
            still_held(publisher, fenced, "publication-fenced")
            phase(fenced, 1)
            publication_events(movement, case, ledger_changed=True)
            boundary("publication-fenced", publisher, held=True, phase=1)

        with failure.at("witnessed", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.payload("publication-witnessed", binding_digest, proof)
        with failure.at("witnessed"):
            witnessed = case.snapshot()
            first.unchanged_files(fenced, witnessed, added=(witness_leaf,))
            still_held(publisher, witnessed, "publication-witnessed")
            phase(witnessed, 1)
            require(case.read(witness_leaf, 16) == bytes.fromhex(reservation["store_witness"].replace("-", "")))
            publication_events(movement, case, witness=True)
            boundary("publication-witnessed", publisher, held=True, phase=1, witness=True)

        with failure.at("claimed", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.payload("publication-claimed", binding_digest, proof)
        with failure.at("claimed"):
            claimed = case.snapshot()
            first.unchanged_files(witnessed, claimed, changed=(first.LEDGER,))
            still_held(publisher, claimed, "publication-claimed")
            phase(claimed, 2)
            publication_events(movement, case, ledger_changed=True)
            boundary("publication-claimed", publisher, held=True, phase=2, witness=True)

        with failure.at("completed", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.payload("publication-completed", binding_digest, proof)
        with failure.at("completed"):
            published = case.snapshot()
            first.unchanged_files(claimed, published, changed=(first.LEDGER,), added=(snapshot_leaf,))
            still_held(publisher, published, "publication-completed")
            snapshot_digest = complete(published)
            publication_events(movement, case, ledger_changed=True, snapshot=True)
            boundary("publication-completed", publisher, held=True, phase=2, witness=True, snapshot=True,
                     pairedRename=True, completion=True)

        with failure.at("release", protocol=True, actor=publisher, role="publisher"):
            publisher.reply()
            publisher.payload("publication-before-reply", binding_digest, proof)
        with failure.at("release"):
            interrupted.verify_released(case, published)
            require_parent_release(case, published, publisher)
            publication.require_retired_descriptors(publisher, case, "before-reply")
            case.unchanged(published)
            require(complete(published) == snapshot_digest and first.materials_rows(case) == original_material)
            boundary("publication-before-reply", publisher, released=True, completion=True)
            original_publisher = actor_identity(publisher)
            group = os.getpgid(publisher.process.pid)
            require(group == publisher.process.pid)
            answer = None
        if route == "panta":
            with failure.at("interruption", actor=publisher, role="publisher"):
                only_processes(publisher)
                publisher.interrupt()
                run.report["plannedInterruptions"] += 1
        else:
            with failure.at("answer", protocol=True, actor=publisher, role="publisher"):
                publisher.reply()
                publisher.payload("publication-answered", binding_digest, proof)
                answer = {"step": "publication-answered", "process": actor_identity(publisher),
                          "bindingDigest": binding_digest, "reservationDigest": proof}
                publisher.finish()
        with failure.at("publication-proof"):
            recorded.verify_publication_trace(
                route, actors, events, {"process": original_publisher, "group": group,
                                        "status": publisher.process.returncode,
                                        "retired": observe.exited(original_publisher[0]), "answer": answer},
                binding_digest=binding_digest, reservation_digest=proof, deadline_ns=deadline,
            )
            publication_events(movement, case)

    with failure.at("publication-proof"):
        run.no_actors()

    def cold(inventory, material, stage):
        with failure.at(stage):
            case.unchanged(inventory)
            interrupted.verify_released(case, inventory)
            require(complete(inventory) == snapshot_digest and first.materials_rows(case) == material)
        with publication.Movement(case.root / publication.DATA) as movement:
            with failure.at(stage):
                movement.watch_passive(case.root, inventory)
                reader = Actor(run, case, route, "bound-cold-recorded")
            with ExitStack() as actors:
                with failure.at(stage, protocol=True, actor=reader, role="cold-reader"):
                    actors.enter_context(reader)
                    reader.reply()
                    reader.payload("cold-recorded", binding_digest, proof)
                    only_processes(reader)
                    case.unchanged(inventory)
                    movement.quiet()
                    reader.finish()
                    movement.quiet()
            with failure.at(stage):
                run.no_actors()
        with failure.at(stage):
            case.unchanged(inventory)
            require(complete(inventory) == snapshot_digest and first.materials_rows(case) == material)
            # The authenticated cold marker follows both exact native entry checks.
            response = {"state": "recorded", "binding": binding}
            return {"process": actor_identity(reader), "retired": observe.exited(reader.process.pid),
                    "unchanged": True, "draft": material["cv_drafts"][0][-1],
                    "entries": (("history", response), ("receipt", response)), "reservationDigest": proof}

    cold_first = cold(published, original_material, "cold-first")
    drafts = []
    inventory, material = published, original_material
    for stage in ("draft-first", "draft-second"):
        with publication.Movement(case.root / publication.DATA) as movement:
            with failure.at(stage):
                movement.watch_passive(case.root, inventory)
                writer = writer_actor_type()(run, case, "baseline")
                writer.environment["KAREERO_INSPECTION_WRITER_CASE"] = "draft-save"
            with ExitStack() as actors:
                with failure.at(stage, protocol=True, actor=writer, role="writer"):
                    actors.enter_context(writer)
                    writer.prepared()
                    staged_inventory = case.snapshot()
                    first.unchanged_files(inventory, staged_inventory, changed=(first.ORIGINAL,))
                    staged = first.materials_rows(case)
                    recorded.verify_draft_stage(material, staged, route)
                    require(complete(staged_inventory) == snapshot_digest)
                    first.observe_events(movement, case, {
                        first.ORIGINAL: first.WRITES, first.ORIGINAL + "-journal": first.SIDECAR,
                        **first.writer_source_closes(route, "whole"),
                    })
                    writer.begin("WRITER HELD store-begin")
                    writer.finish()
            with failure.at(stage):
                run.no_actors()
                current = case.snapshot()
                first.unchanged_files(staged_inventory, current, changed=(first.ORIGINAL,))
                changed = first.materials_rows(case)
                recorded.verify_draft_commit(material, staged, changed, route)
                require(complete(current) == snapshot_digest and observe.documents_on_disk(case.root, current) == documents)
                first.observe_events(movement, case, {
                    first.ORIGINAL: first.WRITES, first.ORIGINAL + "-journal": first.SIDECAR,
                    **first.writer_source_closes(route, "whole"),
                })
        drafts.append((staged, changed))
        inventory, material = current, changed

    with failure.at("lineage"):
        _, current_draft = recorded.verify_draft_updates(original_material, drafts, binding["contentDigest"], route)
        scope = observe.closed_json(material["cv_drafts"][0][3])
        revisions = [observe.closed_json(row[3]) for row in sorted(material["cv_draft_revisions"], key=lambda item: item[2])]
        retained_bindings = tuple(saved.saved_lineage(scope, journey.draft, revisions, index, document, route)
                                  for index, document in enumerate(documents[0][:len(bindings)]))
        require(retained_bindings == bindings)
    cold_last = cold(inventory, material, "cold-last")
    with failure.at("lineage"):
        run.report["recordedReads"] += recorded.verify_recorded_reads(
            (cold_first, cold_last), binding=binding, reservation_digest=proof,
            draft_before=original_material["cv_drafts"][0][-1], draft_after=current_draft,
        )
        run.report["recordedOriginals"] += 1
        run.report["draftUpdates"] += len(drafts)
        case.last = inventory
        run.retained[case.root.name] = inventory

    if getattr(run.args, "recorded_launch", False):
        from bound_launch_claim import Baseline

        return Baseline(generation, binding, reservation, passages, initial[3], initial[4],
                        claims, positions, material, documents, inventory)
    return None


def verify_midpoint(native, args, image, journeys, completed):
    import ordinary_publication as publication

    require(len(completed) == 2 and tuple(journeys) == tuple(journey for _, journey, _ in completed))
    observe.distinct_journeys(journeys)
    originals = {case.root.name: inventory for case, _, inventory in completed}
    require(len(originals) == 2 and native.retained == originals)
    require(native.specimen_identities == {publication.identity(inventory[""]) for inventory in originals.values()})
    for family in (publication.PUBLISHED_SAVE_COUNTS, publication.INSPECTION_COUNTS):
        require(all(native.report[key] == count // 2 for key, count in family.items()))
    counts = dict(boundActors=6, reservationWriterActors=4, confirmations=6, busyRefusals=2,
                  uninspectedReads=4, competingRefusals=0, blockedWritersCompleted=0,
                  plannedInterruptions=0, durableWinners=0, reservedReads=0, insideStaleRefusals=0,
                  recordedOriginals=0, publicationRefusals=0, draftUpdates=0, recordedReads=0)
    require(len(native.identities) == 22 and all(native.report[key] == count for key, count in counts.items()))

    native.principal()
    native.no_actors()
    observe.verify_retained(args.home, args.uid, {}, set(originals), specimen_count=2)
    generations = set()
    for case, journey, inventory in completed:
        require(case.root == args.home / case.root.name)
        for path, identity in ((observe.WORKSPACE, journey.workspace), (observe.MATERIALS, journey.materials)):
            entry = inventory[path]
            require((entry.device, entry.inode) == identity)
        raw = case.read(publication.INSPECTION_PROVISION, 8192)
        require(observe.digest(raw) == inventory[publication.INSPECTION_PROVISION].sha256)
        generation = observe.closed_json(raw)["generation"]
        require(observe.canonical_uuid(generation))
        generations.add(generation)
        observe.unchanged(inventory, observe.snapshot(case.root, args.uid, physical=True))
    require(len(generations) == 2 and native.inspection_generations == generations)
    require(observe.installed_image(args.executable, args.digest) == image)


def run(args, observed, mark, deadline, renew, sample):
    from types import SimpleNamespace

    import bound_receipt
    import ordinary_publication as publication

    namespaces = observe.isolation(args.executable, args.home, args.gate, args.uid, args.gid)
    image = observe.installed_image(args.executable, args.digest)
    native = publication.Run(args, image, namespaces, observed, SimpleNamespace(later_started=True))
    native.inspection_generations = set()
    journeys = []
    completed = []
    allowances = InspectionProducerAllowances(sample)
    cases = (("campaign", "writer-first"), ("panta", "writer-first"),
             ("campaign", "inspection-first"), ("panta", "inspection-first"))

    def verify_retained_roots():
        native.principal()
        native.no_actors()
        observe.verify_retained(args.home, args.uid, {}, set(native.retained), specimen_count=4)
        for name, inventory in native.retained.items():
            observe.unchanged(inventory, observe.snapshot(args.home / name, args.uid, physical=True))
        require(observe.installed_image(args.executable, args.digest) == image)

    def verify_retained_counts():
        for counts in (publication.PUBLISHED_SAVE_COUNTS, publication.INSPECTION_COUNTS):
            require(all(observed[key] == count for key, count in counts.items()))
        observed["actors"] = len(native.identities)
        require(observed["actors"] == observed["publishedSaveActors"] + observed["inspectionActors"]
                + observed["boundActors"] + observed["reservationWriterActors"])
        observed["normalExits"] = observed["actors"] - observed["plannedInterruptions"]

    mark("account-ready")
    recorded_cases = []
    for route, order in cases:
        if (route, order) == ("campaign", "inspection-first"):
            verify_midpoint(native, args, image, journeys, completed)
            deadline = renew()
        failure = InspectionFirstFailure(route) if order == "inspection-first" else None
        args.inspection_failure = failure
        try:
            preparation = failure.at("prepare-original") if failure is not None else nullcontext()
            with preparation:
                case, journey = native.prepare_inspection(route, journeys)
            candidate = run_case(native, case, route, order, journey, deadline, allowances)
            if order == "inspection-first":
                allowances.require_case(route)
                require(candidate is not None)
                recorded_cases.append((case, route, journey, candidate))
            else:
                require(candidate is None)
        except observe.Refusal as error:
            if failure is not None:
                failure.capture(error)
            raise
        args.inspection_failure = None
        if order == "writer-first":
            completed.append((case, journey, case.last.copy()))
        mark(route + "-" + order)
    args.recorded_failure = RecordedFailure(None)
    with args.recorded_failure.at("retained-counts"):
        allowances.complete()
    with args.recorded_failure.at("retained-roots"):
        verify_retained_roots()
    with args.recorded_failure.at("retained-counts"):
        verify_retained_counts()
        require((observed["publishedSaveActors"] + observed["inspectionActors"],
                 observed["boundActors"], observed["reservationWriterActors"]) == (24, 14, 6))
        require(all(observed[key] == count for key, count in bound_receipt.RESERVATION_COUNTS.items()))
        require([route for _, route, _, _ in recorded_cases] == ["campaign", "panta"])
    launch_cases = []
    for case, route, journey, candidate in recorded_cases:
        sample()
        args.recorded_failure = RecordedFailure(route)
        baseline = run_recorded_case(native, case, route, journey, candidate, deadline)
        if getattr(args, "recorded_launch", False):
            launch_cases.append((case, route, baseline))
        args.recorded_failure = None
        mark(route + "-recorded")
    verify_retained_roots()
    verify_retained_counts()
    require((observed["publishedSaveActors"] + observed["inspectionActors"],
             observed["boundActors"], observed["reservationWriterActors"]) == (24, 22, 10))
    require(all(observed[key] == count for key, count in bound_receipt.COUNTS.items()))
    mark("final-verification")
    if getattr(args, "recorded_launch", False):
        return native, launch_cases, verify_retained_roots
    return None


def main():
    import bound_receipt
    from visit_progress import ORIGINAL_SECONDS, VisitProgress, VisitTimeout

    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("executable", "home", "gate"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--uid", type=int, required=True)
    parser.add_argument("--gid", type=int, required=True)
    parser.add_argument("--digest", required=True)
    parser.add_argument("--recorded-launch", action="store_true")
    args = parser.parse_args()
    require(valid_digest(args.digest))
    with Path(__file__).with_name("bound-source").open("rb") as source:
        identity = re.fullmatch(rb"revision ([0-9a-f]{40})\ntree ([0-9a-f]{40})\n", source.read(97))
    require(identity is not None)
    revision, tree = (field.decode("ascii") for field in identity.groups())
    observed = dict.fromkeys((*observe.PUBLICATION_COUNTS, *bound_receipt.COUNTS, "boundActors"), 0)
    midpoint_steps = bound_receipt.STEPS[:3]
    steps = []
    timer = VisitProgress(args.digest, sys.stderr)
    renewed = False
    receipt = {"schema": bound_receipt.SCHEMA, "revision": revision, "tree": tree,
               "executableSha256": args.digest, "outcome": "INCOMPLETE", "lastStep": "none", "cleanup": False}

    def mark(step):
        timer._time()
        require(len(steps) < len(bound_receipt.STEPS) and step == bound_receipt.STEPS[len(steps)])
        require(len(steps) < len(midpoint_steps) or renewed)
        sys.stderr.write(f"{bound_receipt.TRACE} {args.digest} {step}\n")
        sys.stderr.flush()
        steps.append(step)
        receipt["lastStep"] = step

    def renew():
        nonlocal renewed
        require(not renewed and tuple(steps) == midpoint_steps)
        now = timer._time()
        timer.deadline = now + ORIGINAL_SECONDS
        timer._arm()
        renewed = True
        return int(timer.deadline * 1_000_000_000)

    status = 1
    refusal = None
    claim_receipt = None
    claim_started = False
    claim_steps = []
    try:
        with timer:
            try:
                result = run(args, observed, mark, int(timer.deadline * 1_000_000_000), renew, timer._time)
            except BoundActorDeadline as error:
                recording = getattr(args, "recorded_failure", None)
                failure = getattr(args, "inspection_failure", None)
                if recording is not None:
                    refusal = recording.refusal(steps)
                elif failure is not None and failure.failed:
                    refusal = failure.refusal(steps)
                else:
                    refusal = error.refusal(steps)
            else:
                require(renewed and tuple(steps) == bound_receipt.STEPS)
                receipt.update(outcome="PASS", cleanup=True,
                               counts={key: observed[key] for key in bound_receipt.COUNTS})
                if args.recorded_launch:
                    claim_started = True
                    from bound_launch_claim import CLAIM_SCHEMA, CLAIM_STEPS, CLAIM_TRACE, run_claims

                    def claim_mark(step):
                        timer._time()
                        require(len(claim_steps) < len(CLAIM_STEPS) and step == CLAIM_STEPS[len(claim_steps)])
                        sys.stderr.write(f"{CLAIM_TRACE} {args.digest} {step}\n")
                        sys.stderr.flush()
                        claim_steps.append(step)

                    native, cases, verify_retained = result
                    counts = run_claims(native, cases, verify_retained, claim_mark, timer._time)
                    require(tuple(claim_steps) == CLAIM_STEPS)
                    claim_receipt = {**receipt, "schema": CLAIM_SCHEMA, "counts": counts,
                                     "lastStep": claim_steps[-1], "confirmedPassages": receipt.copy()}
                status = 0
            finally:
                # The visit clock remains active through a failed actor unwind.
                timer._time()
    except VisitTimeout:
        status = 124
    except Exception:
        # Only a checkpoint already observed can survive a failed unwind.
        status = 1
        failure = getattr(args, "recorded_failure", None) or getattr(args, "inspection_failure", None)
        if failure is not None:
            refusal = failure.refusal(steps)
    if timer.timed_out:
        status = 124
        refusal = bound_receipt.VISIT_DEADLINE
    elif status != 1:
        refusal = None
    if status != 0:
        receipt.update(outcome="INCOMPLETE", cleanup=False)
        receipt.pop("counts", None)
    if refusal is not None and not claim_started:
        receipt["refusal"] = refusal
        sys.stderr.write(bound_receipt.deadline_trace(args.digest, refusal).decode("ascii"))
        sys.stderr.flush()
    if claim_started:
        from bound_launch_claim import CLAIM_SCHEMA

        receipt = claim_receipt if status == 0 else {
            **{name: receipt[name] for name in ("revision", "tree", "executableSha256")},
            "schema": CLAIM_SCHEMA, "outcome": "INCOMPLETE", "cleanup": False,
            "lastStep": claim_steps[-1] if claim_steps else "none",
        }
    print(json.dumps(receipt, sort_keys=True, separators=(",", ":")), flush=True)
    return status


if __name__ == "__main__":
    raise SystemExit(main())
