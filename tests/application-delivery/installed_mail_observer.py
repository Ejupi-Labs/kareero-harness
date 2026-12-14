"""Ordinary Linux custody and nonblocking collection for native mail handoffs.

The installed driver plans every request-capable producer before launch, passes one
channel through the normal launcher, and binds the live installed image before
qualifying any evidence. It drains during execution and confirms family closure
independently before using the per-process or warm/cold totals.
"""

import dataclasses
import errno
import hashlib
import os
import pathlib
import re
import secrets
import select
import socket
import struct
import sys
import time
from collections import Counter

if sys.platform == "linux":
    import fcntl


ACTIVATION = "KAREERO_MAIL_OBSERVATION"
WATERMARK = struct.Struct("=QQQQ")
CREDENTIALS = struct.Struct("=iii")
MAX_PACKET = 192
MAX_RECORDS = 4096
MAX_NUMBER = (1 << 64) - 1
LIFECYCLE = {"start", "terminal"}
SCOPE_CONTROLS = {"calibration_sealed"}
PREFLIGHT = {"preflight_entered", "preflight_token", "preflight_identity",
             "preflight_passed", "preflight_refused"}
CLAIMED = {"claim_committed", "dispatch_entered", "dispatch_token", "dispatch_identity",
           "final_expiry_refused", "dispatch_timed_out", "send", "accepted", "not_sent", "uncertain"}
REQUESTS = {"preflight_token", "preflight_identity", "dispatch_token", "dispatch_identity", "send"}


@dataclasses.dataclass(frozen=True)
class Occurrence:
    scope: str
    seq: int
    monotonic_ns: int
    operation: int
    kind: str
    attempt: str


def decode(packet):
    if not packet or len(packet) > MAX_PACKET:
        raise ValueError("record size")
    version, scope, seq, timestamp, operation, kind, attempt = packet.decode("ascii").split(" ")
    if version != "1" or not re.fullmatch(r"[a-f0-9]{32}", scope):
        raise ValueError("record identity")
    numbers = (seq, timestamp, operation)
    if not all(re.fullmatch(r"0|[1-9][0-9]{0,19}", number) for number in numbers):
        raise ValueError("record number")
    seq, timestamp, operation = map(int, numbers)
    if not 0 < seq <= MAX_NUMBER or not 0 < timestamp <= MAX_NUMBER or operation > MAX_NUMBER:
        raise ValueError("record number")
    if kind in LIFECYCLE | SCOPE_CONTROLS and operation == 0 and attempt == "-":
        return Occurrence(scope, seq, timestamp, operation, kind, attempt)
    if operation and (kind in PREFLIGHT and attempt == "-" or
                      kind in CLAIMED and re.fullmatch(r"[a-f0-9]{64}", attempt)):
        return Occurrence(scope, seq, timestamp, operation, kind, attempt)
    raise ValueError("record category")


@dataclasses.dataclass(frozen=True)
class Process:
    pid: int
    uid: int
    start_ticks: int
    image: str
    first_tick: int
    clock_namespace: tuple[int, int] | None = None


def monotonic_ns():
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC)


def clock_namespace(pid="self"):
    identity = os.stat(f"/proc/{pid}/ns/time")
    return identity.st_dev, identity.st_ino


def clock_evidence(namespace):
    if namespace is None:
        return None
    device, inode = namespace
    return {"clock": "CLOCK_MONOTONIC", "namespaceDevice": device, "namespaceInode": inode}


def start_ticks(pid):
    fields = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return int(fields[19])


def hold_image(pid, expected_image):
    """Bind the observable live process to an actual file and kernel lifetime handle."""
    first_tick = monotonic_ns()
    handle = os.pidfd_open(pid)
    try:
        start = start_ticks(pid)
        status = pathlib.Path(f"/proc/{pid}/status").read_text().splitlines()
        users = next(line for line in status if line.startswith("Uid:")).split()[1:]
        if users != [str(os.getuid())] * 4 or os.getuid() == 0:
            raise ValueError("ordinary user unavailable")
        namespace = clock_namespace(pid)
        if namespace != clock_namespace():
            raise ValueError("monotonic clock domain differs")
        with open(f"/proc/{pid}/exe", "rb") as image, open(expected_image, "rb") as expected:
            if not os.path.samestat(os.fstat(image.fileno()), os.fstat(expected.fileno())):
                raise ValueError("installed image mismatch")
            digest = hashlib.file_digest(image, "sha256").hexdigest()
        if start_ticks(pid) != start or exited(handle):
            raise ValueError("process changed while binding")
        return Process(pid, os.getuid(), start, digest, first_tick, namespace), handle
    except BaseException:
        os.close(handle)
        raise


def exited(handle):
    return bool(select.select([handle], [], [], 0)[0])


def ordered_operations(records):
    """Sequence closes inventory. Causal phase order is checked only within one operation."""
    operations = {}
    for event in records:
        if event.operation:
            operations.setdefault(event.operation, []).append(event)
    allowed = {
        "preflight_entered": 0, "preflight_token": 1, "preflight_identity": 2,
        "preflight_passed": 3, "preflight_refused": 3, "claim_committed": 4,
        "dispatch_entered": 5, "dispatch_token": 6, "dispatch_identity": 7,
        "send": 8, "final_expiry_refused": 8, "dispatch_timed_out": 9,
        "accepted": 10, "not_sent": 10, "uncertain": 10,
    }
    for operation in operations.values():
        kinds = [event.kind for event in operation]
        ranks = [allowed[kind] for kind in kinds]
        times = [event.monotonic_ns for event in operation]
        if ranks != sorted(set(ranks)) or times != sorted(times):
            return False
        states = set(kinds)
        prerequisites = {
            "preflight_token": {"preflight_entered"},
            "preflight_identity": {"preflight_token"},
            "preflight_passed": {"preflight_identity"},
            "preflight_refused": {"preflight_entered"},
            "dispatch_entered": {"claim_committed"},
            "dispatch_token": {"dispatch_entered"},
            "dispatch_identity": {"dispatch_token"},
            "send": {"dispatch_identity"},
            "final_expiry_refused": {"dispatch_identity", "not_sent"},
            "dispatch_timed_out": {"claim_committed", "uncertain"},
            "accepted": {"send"},
            "not_sent": {"claim_committed"},
            "uncertain": {"claim_committed"},
        }
        if any(not prerequisites.get(kind, set()) <= states for kind in states):
            return False
        if "preflight_refused" in states and "claim_committed" in states:
            return False
        if "send" in states and "not_sent" in states:
            return False
        attempt_tags = {event.attempt for event in operation if event.attempt != "-"}
        if len(attempt_tags) > 1:
            return False
        if "preflight_entered" in states and not states & {"preflight_passed", "preflight_refused"}:
            return False
        if "dispatch_entered" in states and not states & {"accepted", "not_sent", "uncertain"}:
            return False
    return True


def operation_evidence(records):
    """Keep ordered categorical boundaries and opaque attempt joins, without payload fields."""
    operations = {}
    for event in records:
        if not event.operation:
            continue
        state = operations.setdefault(event.operation, {"operation": event.operation, "attemptTag": None, "events": []})
        state["events"].append({"kind": event.kind, "sequence": event.seq, "monotonicNs": event.monotonic_ns})
        if event.attempt != "-":
            state["attemptTag"] = event.attempt
    return list(operations.values())


def matching_records(expected, records, foreign=()):
    process, scope = expected
    rejected = False
    accepted = []
    for event, credentials in records:
        pid, uid, _gid = credentials
        if (event.scope, pid, uid) in foreign:
            continue
        if (event.scope, pid, uid) != (scope, process.pid, process.uid):
            rejected = True
            continue
        accepted.append(event)
    accepted.sort(key=lambda event: event.seq)
    return accepted, rejected


def unique_observed_records(records, armed_ns, end_ns):
    sequences = Counter(event.seq for event in records)
    return [event for event in records if sequences[event.seq] == 1 and armed_ns <= event.monotonic_ns <= end_ns]


def reconcile(expected, records, watermark, *, armed_ns, end_ns, exit_observed, family_closed,
              foreign=(), input_failed=False):
    """Qualify one expected instance. Receiver and durable state keep separate receipts."""
    process, scope = expected
    owner, attempted, lost, terminal = watermark
    accepted, rejected = matching_records(expected, records, foreign)
    observed = unique_observed_records(accepted, armed_ns, end_ns)
    counts = dict(Counter(event.kind for event in observed if event.kind in REQUESTS))
    reasons = []
    if input_failed or rejected:
        reasons.append("unbound_or_invalid_record")
    if not exit_observed or not family_closed:
        reasons.append("process_or_family_unclosed")
    if owner != process.pid or not accepted or accepted[0].kind != "start":
        reasons.append("missing_producer_start")
    if (lost or not 0 < attempted <= MAX_RECORDS or len(accepted) != attempted or
            any(event.seq != index for index, event in enumerate(accepted, 1))):
        reasons.append("incomplete_sequence")
    if not accepted or accepted[-1].kind != "terminal" or terminal != attempted:
        reasons.append("missing_producer_terminal")
    if (len([event for event in accepted if event.kind in LIFECYCLE]) != 2 or
            accepted and (accepted[0].monotonic_ns < armed_ns or
                          any(not accepted[0].monotonic_ns <= event.monotonic_ns <= accepted[-1].monotonic_ns <= end_ns
                              for event in accepted)) or not ordered_operations(accepted)):
        reasons.append("invalid_operation_order")
    seals = [event.seq for event in accepted if event.kind == "calibration_sealed"]
    if seals and seals != [2]:
        reasons.append("invalid_scope_control")
    producer = dataclasses.asdict(process)
    namespace = producer.pop("clock_namespace")
    return {
        "producer": producer,
        "scope": scope,
        "clockBasis": clock_evidence(namespace),
        "armedNs": armed_ns,
        "observedStartNs": accepted[0].monotonic_ns if accepted and accepted[0].kind == "start" else None,
        "observedTerminalNs": accepted[-1].monotonic_ns if accepted and accepted[-1].kind == "terminal" else None,
        "observedEndNs": end_ns,
        "coverage": "incomplete" if reasons else "complete",
        "reasons": reasons,
        "knownOccurrences": counts,
        "requestCounts": None if reasons else {kind: counts.get(kind, 0) for kind in sorted(REQUESTS)},
        "operationEvidence": None if reasons else operation_evidence(accepted),
        "calibrationSealed": not reasons and seals == [2],
    }


@dataclasses.dataclass(frozen=True)
class PlannedProducer:
    scope: str
    phase: str
    role: str
    image: str


def reconcile_inventory(plan, receipts, *, family_covered):
    """Reconcile declared warm/cold producers against an independent family inventory."""
    expected = {producer.scope: producer for producer in plan}
    reasons = []
    if not family_covered:
        reasons.append("process_family_unproved")
    if (not expected or len(expected) != len(plan) or
            {producer.phase for producer in plan} != {"warm", "cold"} or
            any(producer.role not in {"desktop", "worker"} for producer in plan) or
            any(sum(producer.phase == phase and producer.role == "desktop" for producer in plan) != 1
                for phase in ("warm", "cold"))):
        reasons.append("invalid_expected_inventory")
    by_scope = {item.get("scope"): item for item in receipts}
    if set(expected) != set(by_scope) or len(by_scope) != len(receipts):
        reasons.append("producer_inventory_mismatch")
    lifetimes, closing_times, cold_starts = set(), [], []
    for scope, slot in expected.items():
        item = by_scope.get(scope, {})
        producer = item.get("producer", {})
        identity = (producer.get("pid"), producer.get("start_ticks"))
        start, end = item.get("observedStartNs"), item.get("observedEndNs")
        counts = item.get("requestCounts")
        if (item.get("coverage") != "complete" or producer.get("image") != slot.image or
                type(start) is not int or type(end) is not int or start >= end or
                not isinstance(counts, dict) or set(counts) != REQUESTS or
                any(type(count) is not int or count < 0 for count in counts.values()) or
                not all(type(value) is int and value > 0 for value in identity) or identity in lifetimes):
            reasons.append("unqualified_producer")
            continue
        lifetimes.add(identity)
        if slot.phase == "warm":
            closing_times.append(end)
        elif slot.phase == "cold":
            cold_starts.append(start)
    if not closing_times or not cold_starts or max(closing_times) >= min(cold_starts):
        reasons.append("cold_process_not_proven_fresh")
    phase_counts = None
    if not reasons:
        phase_counts = {phase: dict.fromkeys(sorted(REQUESTS), 0) for phase in ("warm", "cold")}
        for scope, slot in expected.items():
            for kind, count in by_scope[scope]["requestCounts"].items():
                phase_counts[slot.phase][kind] += count
    return {
        "coverage": "incomplete" if reasons else "complete",
        "reasons": sorted(set(reasons)),
        "requestCountsByPhase": phase_counts,
    }


class ObservationChannel:
    """One bounded private channel per expected process lifetime, armed before its launcher."""

    def __init__(self):
        if sys.platform != "linux":
            raise RuntimeError("installed mail observation needs the ordinary Linux collector")
        self.armed_ns = monotonic_ns()
        self.scope = secrets.token_hex(16)
        self.reader, self.writer = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        self.control = None
        self.handle = None
        self.process = None
        self.records = []
        self.input_failed = False
        try:
            self.reader.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
            self.reader.setblocking(False)
            self.control = os.memfd_create("kareero-mail-observation", os.MFD_CLOEXEC | os.MFD_ALLOW_SEALING)
            os.ftruncate(self.control, WATERMARK.size)
            fcntl.fcntl(self.control, fcntl.F_ADD_SEALS,
                        fcntl.F_SEAL_SHRINK | fcntl.F_SEAL_GROW | fcntl.F_SEAL_SEAL)
        except BaseException:
            self.close()
            raise

    def activation(self):
        """Return the sole scoped environment addition and fds to pass through the normal launcher."""
        writer = self.writer.fileno()
        return {ACTIVATION: f"{writer}:{self.control}:{self.scope}"}, (writer, self.control)

    def launched(self):
        self.writer.close()

    def bind(self, pid, actual_image, manifest_digest):
        if self.process is not None:
            raise ValueError("producer already bound")
        process, handle = hold_image(pid, actual_image)
        if process.image != manifest_digest:
            os.close(handle)
            raise ValueError("installed manifest mismatch")
        self.process, self.handle = process, handle

    def drain(self):
        """Drain a bounded batch. Call throughout the measured lifecycle."""
        for _ in range(MAX_RECORDS):
            try:
                packet, ancillary, flags, _ = self.reader.recvmsg(MAX_PACKET, socket.CMSG_SPACE(CREDENTIALS.size))
            except BlockingIOError:
                return "drained_to_empty"
            except OSError as error:
                if error.errno != errno.EINTR:
                    self.input_failed = True
                    return "read_unavailable"
                continue
            creds = [value for level, kind, value in ancillary
                     if level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS]
            if flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC) or len(creds) != 1:
                self.input_failed = True
                continue
            if len(self.records) >= MAX_RECORDS:
                self.input_failed = True
                return "bound_reached"
            try:
                self.records.append((decode(packet), CREDENTIALS.unpack(creds[0])))
            except (ValueError, struct.error):
                self.input_failed = True
        return "bound_reached"

    def finish(self, *, waited_exit_code, family_closed, foreign=()):
        normal_exit = (self.handle is not None and exited(self.handle)
                       and type(waited_exit_code) is int and waited_exit_code == 0)
        self.drain()
        if self.process is None:
            return {
                "scope": self.scope,
                "coverage": "incomplete", "reasons": ["missing_process_binding"],
                "knownOccurrences": {}, "requestCounts": None,
            }
        if normal_exit:
            watermark = WATERMARK.unpack(os.pread(self.control, WATERMARK.size, 0))
        else:
            watermark = (0, 0, 1, 0)
        return reconcile((self.process, self.scope), self.records, watermark,
                         armed_ns=self.armed_ns, end_ns=monotonic_ns(),
                         exit_observed=normal_exit, family_closed=family_closed,
                         foreign=foreign, input_failed=self.input_failed)

    def partial_snapshot(self, *, end_ns=None):
        """Freeze attributable decoded records without claiming a completed observation interval."""
        if self.process is None or self.handle is None:
            return None
        if end_ns is None:
            end_ns = monotonic_ns()
        accepted, rejected = matching_records((self.process, self.scope), self.records)
        observed = unique_observed_records(accepted, self.armed_ns, end_ns)
        producer = dataclasses.asdict(self.process)
        namespace = producer.pop("clock_namespace")
        return {
            "source": "decoded_native_observer", "scope": self.scope, "producer": producer,
            "clockBasis": clock_evidence(namespace), "armedNs": self.armed_ns, "observedEndNs": end_ns,
            "coverage": "incomplete", "inputFailureObserved": self.input_failed or rejected,
            "unattributedInputObserved": rejected,
            "ambiguousSequenceOrTime": len(accepted) != len(observed),
            "knownOccurrences": dict(Counter(event.kind for event in observed if event.kind in REQUESTS)),
            "requestCounts": None,
            "observedRecords": [
                {"kind": event.kind, "sequence": event.seq, "monotonicNs": event.monotonic_ns,
                 "operation": event.operation, "attemptTag": None if event.attempt == "-" else event.attempt}
                for event in observed
            ],
        }

    def snapshot_after_nonzero(self, child_pid, authorization, observed_exit_ns):
        """Read one available nonblocking batch from the original held producer channel."""
        observation = {"exitObservedNs": observed_exit_ns, "readOutcome": "original_binding_unproved",
                       "heldExitSignaled": None, "decodedRecordsAdded": None}
        process = self.process
        if (process is None or self.handle is None or process.pid != child_pid
                or authorization.get("scope") != self.scope or authorization.get("boundProducer") != {
                    "pid": process.pid, "startTicks": process.start_ticks, "imageSha256": process.image,
                    "pidfdHeld": True,
                }):
            return None, observation
        try:
            observation["heldExitSignaled"] = exited(self.handle)
        except (OSError, ValueError):
            observation["readOutcome"] = "held_exit_unavailable"
        if observation["heldExitSignaled"] is False:
            observation["readOutcome"] = "held_exit_unsignaled"
        if observation["heldExitSignaled"] is True:
            before = len(self.records)
            observation.update(readOutcome=self.drain(), decodedRecordsAdded=len(self.records) - before)
        return self.partial_snapshot(end_ns=observed_exit_ns), observation

    def close(self):
        self.reader.close()
        self.writer.close()
        for name in ("control", "handle"):
            descriptor = getattr(self, name)
            if descriptor is not None:
                os.close(descriptor)
                setattr(self, name, None)
