"""Closed result for the separate confirmed-passages qualification."""

import json
import re

import observe


SCHEMA = "linux-confirmed-passages-v2"
TRACE = "BOUND-VISIT-2"
STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first", "campaign-inspection-first",
         "panta-inspection-first", "campaign-recorded", "panta-recorded", "final-verification")
RESERVATION_COUNTS = {
    "actors": 44, "normalExits": 43, "plannedInterruptions": 1, "confirmations": 12,
    "busyRefusals": 2, "competingRefusals": 2, "blockedWritersCompleted": 2, "durableWinners": 2,
    "uninspectedReads": 4, "reservedReads": 4, "insideStaleRefusals": 2,
}
COUNTS = {
    **RESERVATION_COUNTS,
    "actors": 56, "normalExits": 54, "plannedInterruptions": 2,
    "recordedOriginals": 2, "publicationRefusals": 2, "draftUpdates": 4, "recordedReads": 8,
}
CLEANUP = {"actorsRetired", "mountsReleased", "rootsDisposed", "imageUnchanged"}
VISIT_DEADLINE = "bound-visit-deadline"


def require(condition):
    observe.require(condition, "BOUND_RECEIPT")


DEADLINE_ROLES = ("producer", "competitor", "writer", "cold-reader")
DEADLINE_PREFIX = "bound-actor-deadline-"


PRODUCER_CUTOFFS = {
    "readiness": ("read", "verify"),
    "confirmations": ("command", "read", "verify"),
    "stale-choice": ("command", "read", "verify"),
    "sibling-choice": ("command", "read", "verify"),
    "current-request": ("command", "read", "verify"),
    "materials-hold": ("command", "read"),
    "proposal": ("read", "verify"),
    "commit": ("command", "read", "verify"),
    "release": ("command", "read", "verify"),
}
ROUTE_CUTOFFS = {
    "campaign": {
        "answer": ("command", "read", "verify"),
        "completion": ("command", "read"),
        "retirement": ("wait", "verify"),
    },
    "panta": {
        "interruption": ("command", "verify"),
        "retirement": ("read", "wait", "verify"),
    },
}


def deadline_refusal(role, observed_steps, *, route=None, phase=None, cutoff=None):
    steps = tuple(observed_steps)
    if (role not in DEADLINE_ROLES or not 1 <= len(steps) <= 4 or steps != STEPS[:len(steps)]
            or (role == "competitor" and len(steps) < 3)):
        return None
    if role == "producer" and len(steps) >= 3:
        if route != ("campaign", "panta")[len(steps) - 3]:
            return None
        phases = {**PRODUCER_CUTOFFS, **ROUTE_CUTOFFS[route]}
        if cutoff in phases.get(phase, ()):
            return f"{DEADLINE_PREFIX}producer-{route}-{phase}-{cutoff}"
        return None
    if (route, phase) == (None, None) and cutoff in (None, "read"):
        return DEADLINE_PREFIX + role
    return None


INSPECTION_FIRST_STAGES = {
    "prepare-original": ("check",),
    "confirmed-readings": ("protocol", "check"),
    "producer-ready": ("protocol", "check"),
    "competitor-ready": ("protocol", "check"),
    "writer-ready": ("protocol", "check"),
    "materials-hold": ("protocol", "check"),
    "proposal-payload": ("protocol", "check"),
    "held-inventory": ("check",),
    "held-locks": ("check",),
    "held-comparison": ("check",),
    "held-events": ("check",),
    "competitor-refusal": ("protocol", "check"),
    "writer-blocked": ("protocol", "check"),
    "commit": ("protocol", "check"),
    "release": ("protocol", "check"),
    "response": ("protocol", "check"),
    "writer-resumed": ("protocol", "check"),
    "cold-first": ("protocol", "check"),
    "cold-second": ("protocol", "check"),
}


# A phase maps only the actor operations that can reach its launch timer.
RECORDED_CHECKS = ("winner", "original-readback", "publication-startup", "publisher-startup", "contender-startup",
                   "current", "publisher-current", "contender-current", "held", "competing-request", "competing-refusal", "fenced",
                   "witnessed", "claimed", "completed", "release", "publication-proof", "lineage", "cold-first", "cold-last",
                   "draft-first", "draft-second")
RECORDED_ACTORS = {
    "publisher-startup": ("publisher", ("read", "verify")),
    "contender-startup": ("contender", ("read", "verify")),
    "publisher-current": ("publisher", ("command", "read", "verify")),
    "contender-current": ("contender", ("command", "read", "verify")),
    "held": ("publisher", ("command", "read", "verify")),
    "competing-request": ("contender", ("command",)),
    "competing-refusal": ("contender", ("command", "read", "verify", "wait")),
    **{phase: ("publisher", ("command", "read", "verify"))
       for phase in ("fenced", "witnessed", "claimed", "completed", "release")},
    "answer": ("publisher", ("command", "read", "verify", "wait")),
    "interruption": ("publisher", ("command", "read", "verify", "wait")),
    **{phase: ("cold-reader", ("command", "read", "verify", "wait"))
       for phase in ("cold-first", "cold-last")},
    **{phase: ("writer", ("command", "read", "verify", "wait"))
       for phase in ("draft-first", "draft-second")},
}


def recorded_refusals(steps):
    if len(steps) not in (5, 6) or steps != STEPS[:len(steps)]:
        return ()
    route = "campaign" if len(steps) == 5 else "panta"
    terminal = "answer" if route == "campaign" else "interruption"
    checks = tuple(f"recorded-{route}-{phase}-check" for phase in (*RECORDED_CHECKS, terminal))
    protocol = tuple(f"recorded-{route}-{phase}-protocol" for phase in RECORDED_ACTORS
                     if phase not in ("competing-request", "interruption")
                     and (phase != "answer" or route == "campaign"))
    timers = tuple(f"recorded-{route}-{phase}-{role}-deadline-{cutoff}"
                   for phase, (role, cutoffs) in RECORDED_ACTORS.items()
                   if phase not in ("answer", "interruption") or phase == terminal for cutoff in cutoffs)
    roots = ("recorded-retained-roots-check", "recorded-retained-counts-check") if len(steps) == 5 else ()
    return roots + checks + protocol + timers


def eligible_refusals(observed_steps):
    steps = tuple(observed_steps)
    deadlines = tuple(category for role in DEADLINE_ROLES
                      if (category := deadline_refusal(role, steps)) is not None)
    if len(steps) not in (3, 4) or steps != STEPS[:len(steps)]:
        return deadlines + recorded_refusals(steps)
    route = ("campaign", "panta")[len(steps) - 3]
    phases = {**PRODUCER_CUTOFFS, **ROUTE_CUTOFFS[route]}
    producer = tuple(f"{DEADLINE_PREFIX}producer-{route}-{phase}-{cutoff}"
                     for phase, cutoffs in phases.items() for cutoff in cutoffs)
    return deadlines + producer + tuple(f"inspection-first-{route}-{stage}-{kind}"
                             for stage, kinds in INSPECTION_FIRST_STAGES.items()
                             for kind in kinds)


def deadline_trace(executable, refusal):
    return f"{TRACE} {executable} refusal {refusal}\n".encode("ascii")


def verify_receipt(raw, *, revision, tree, executable, observed_steps, cleanup, refusal=None):
    require(type(raw) is bytes and 0 < len(raw) <= 2048
            and all(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value) for value in (revision, tree))
            and isinstance(executable, str) and observe.DIGEST.fullmatch(executable))
    try:
        payload = observe.closed_json(raw)
    except (ValueError, UnicodeError, observe.Refusal):
        raise observe.Refusal("BOUND_RECEIPT") from None
    require(type(payload) is dict and set(cleanup) == CLEANUP and all(type(value) is bool for value in cleanup.values()))
    steps = tuple(observed_steps)
    require(steps == STEPS[:len(steps)] and payload.get("cleanup") is all(cleanup.values()))
    expected = {"schema": SCHEMA, "revision": revision, "tree": tree,
                "executableSha256": executable, "outcome": payload.get("outcome"),
                "lastStep": steps[-1] if steps else "none", "cleanup": all(cleanup.values())}
    if payload.get("outcome") == "PASS":
        counts = payload.get("counts")
        require(steps == STEPS and all(cleanup.values()) and type(counts) is dict and counts == COUNTS
                and all(type(value) is int for value in counts.values()))
        expected["counts"] = COUNTS
    else:
        require(payload.get("outcome") == "INCOMPLETE")
    if refusal is not None:
        require(payload.get("outcome") == "INCOMPLETE" and not any(cleanup.values())
                and (refusal == VISIT_DEADLINE or refusal in eligible_refusals(steps)))
        expected["refusal"] = refusal
        require(raw == (json.dumps(expected, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii"))
    require(payload == expected)
    return payload
