"""Closed result for the separate confirmed-passages qualification."""

import json
import re

import observe


STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first", "campaign-inspection-first",
         "panta-inspection-first", "final-verification")
COUNTS = {
    "actors": 44, "normalExits": 43, "plannedInterruptions": 1, "confirmations": 12,
    "busyRefusals": 2, "competingRefusals": 2, "blockedWritersCompleted": 2, "durableWinners": 2,
    "uninspectedReads": 4, "reservedReads": 4,
}
CLEANUP = {"actorsRetired", "mountsReleased", "rootsDisposed", "imageUnchanged"}


def require(condition):
    observe.require(condition, "BOUND_RECEIPT")


DEADLINE_ROLES = ("producer", "competitor", "writer", "cold-reader")
DEADLINE_PREFIX = "bound-actor-deadline-"


def deadline_refusal(role, observed_steps):
    steps = tuple(observed_steps)
    if (role in DEADLINE_ROLES and steps == STEPS[:len(steps)] and 1 <= len(steps) <= 4
            and (role != "competitor" or len(steps) >= 3)):
        return DEADLINE_PREFIX + role
    return None


def deadline_trace(executable, refusal):
    return f"BOUND-VISIT-1 {executable} refusal {refusal}\n".encode("ascii")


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
    expected = {"schema": "linux-confirmed-passages-v1", "revision": revision, "tree": tree,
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
                and any(deadline_refusal(role, steps) == refusal for role in DEADLINE_ROLES))
        expected["refusal"] = refusal
        require(raw == (json.dumps(expected, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii"))
    require(payload == expected)
    return payload
