"""Verify the dropped-account result only after the outer namespace has retired."""

import json
from pathlib import Path
import re
import sys

from bound_receipt import (
    CLEANUP, SCHEMA, STEPS, TRACE, VISIT_DEADLINE, deadline_trace, eligible_refusals, verify_receipt,
)
import observe


def identity(value, width):
    if type(value) is str and re.fullmatch(r"[a-f0-9]{%d}" % width, value):
        return value
    return None


def evaluate(*, revision, tree, executable, trace, raw, status, cleanup):
    result = {"schema": SCHEMA, "outcome": "INCOMPLETE",
              "revision": identity(revision, 40), "tree": identity(tree, 40),
              "executableSha256": identity(executable, 64), "lastStep": "none", "cleanup": False}
    if (None in result.values() or type(trace) is not bytes or len(trace) > 32768
            or type(raw) is not bytes):
        return result
    offset = 0
    observed = []
    for step in STEPS:
        expected = f"{TRACE} {executable} {step}\n".encode("ascii")
        if not trace.startswith(expected, offset):
            break
        offset += len(expected)
        observed.append(step)
        result["lastStep"] = step
    if type(status) is not int or cleanup != "confirmed":
        return result
    if status in (1, 124):
        refusals = eligible_refusals(observed) if status == 1 else (VISIT_DEADLINE,)
        for refusal in refusals:
            if trace[offset:] == deadline_trace(executable, refusal):
                try:
                    return verify_receipt(raw, revision=revision, tree=tree, executable=executable,
                                          observed_steps=observed, cleanup=dict.fromkeys(CLEANUP, False),
                                          refusal=refusal)
                except (observe.Refusal, ValueError, TypeError, RecursionError):
                    return result
        return result
    if offset != len(trace) or status != 0 or len(observed) != len(STEPS):
        return result
    # The observer's isolated account, actor, file and image checks are
    # provisional until the caller independently confirms host cleanup.
    try:
        checked = verify_receipt(raw, revision=revision, tree=tree, executable=executable,
                                 observed_steps=observed, cleanup=dict.fromkeys(CLEANUP, True))
    except (observe.Refusal, ValueError, TypeError, RecursionError):
        return result
    return checked if checked["outcome"] == "PASS" else result


def evaluate_claim(*, revision, tree, executable, trace, raw, status, cleanup):
    from bound_launch_claim import CLAIM_COUNTS, CLAIM_SCHEMA, CLAIM_STEPS, CLAIM_TRACE

    failure = {"schema": CLAIM_SCHEMA, "outcome": "INCOMPLETE",
               "revision": identity(revision, 40), "tree": identity(tree, 40),
               "executableSha256": identity(executable, 64), "lastStep": "none", "cleanup": False}
    if (None in failure.values() or type(trace) is not bytes or len(trace) > 32768
            or type(raw) is not bytes or len(raw) > 2048):
        return failure
    prefix = b"".join(f"{TRACE} {executable} {step}\n".encode("ascii") for step in STEPS)
    try:
        submitted = observe.closed_json(raw)
    except (observe.Refusal, ValueError, TypeError, RecursionError):
        submitted = None
    if type(submitted) is dict and submitted.get("schema") == SCHEMA and submitted.get("outcome") == "INCOMPLETE":
        return evaluate(revision=revision, tree=tree, executable=executable, trace=trace, raw=raw,
                        status=status, cleanup=cleanup)
    if not trace.startswith(prefix):
        if not raw and trace.startswith(f"{TRACE} {executable} {STEPS[0]}\n".encode("ascii")):
            return evaluate(revision=revision, tree=tree, executable=executable, trace=trace, raw=raw,
                            status=status, cleanup=cleanup)
        return failure
    tail = trace[len(prefix):]
    for step in CLAIM_STEPS:
        line = f"{CLAIM_TRACE} {executable} {step}\n".encode("ascii")
        if not tail.startswith(line):
            return failure
        failure["lastStep"] = step
        tail = tail[len(line):]
    if tail or type(status) is not int or status != 0 or cleanup != "confirmed":
        return failure
    try:
        if type(submitted) is not dict or submitted.get("cleanup") is not True:
            return failure
        original = submitted.get("confirmedPassages")
        independent = evaluate(revision=revision, tree=tree, executable=executable, trace=prefix,
                               raw=json.dumps(original, sort_keys=True, separators=(",", ":")).encode("ascii"),
                               status=status, cleanup=cleanup)
        counts = submitted.get("counts")
        if (independent["outcome"] != "PASS" or type(counts) is not dict
                or counts != CLAIM_COUNTS or any(type(value) is not int for value in counts.values())):
            return failure
        expected = {**failure, "outcome": "PASS", "cleanup": True,
                    "counts": CLAIM_COUNTS, "confirmedPassages": independent}
        return expected if submitted == expected else failure
    except (observe.Refusal, ValueError, TypeError, RecursionError):
        return failure


def read_limited(path, limit):
    try:
        with path.open("rb") as stream:
            return stream.read(limit + 1)
    except OSError:
        return b""


def main():
    directory, revision, tree, executable, status, cleanup, *selector = sys.argv[1:]
    if selector not in ([], ["--recorded-launch"]):
        return 2
    logs = Path(directory)
    finish = evaluate_claim if selector else evaluate
    result = finish(revision=revision, tree=tree, executable=executable,
                      trace=read_limited(logs / "scope.log", 32768),
                      raw=read_limited(logs / "observer.json", 2048),
                      status=int(status) if re.fullmatch(r"0|[1-9][0-9]{0,2}", status) else None,
                      cleanup=cleanup)
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return 0 if result["outcome"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
