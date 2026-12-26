"""Closed result for the separate confirmed-passages qualification."""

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


def require(condition):
    observe.require(condition, "BOUND_RECEIPT")


def verify_receipt(raw, *, revision, tree, executable, observed_steps, cleanup):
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
    require(payload == expected)
    return payload
