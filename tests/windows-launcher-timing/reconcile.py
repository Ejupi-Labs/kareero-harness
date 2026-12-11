"""Reconcile the fixed fixture matrix from one retained GitHub job log, offline."""

import argparse
import hashlib
import json
from pathlib import Path
import re

CASES = {
    "nonzero_exit": (8_000_000, {"failed": "scheduler_exit"}),
    "delayed_owned_reply": (30_000_000, "owned"),
    "short_timeout": (50_000, {"failed": "scheduler_timeout"}),
    "lookup_stall": (8_000_000, {"failed": "scheduler_lookup_timeout"}),
}
EVENT_FIELDS = {
    "start": {"run", "attempt", "revision", "job"},
    "runner": {"image", "version", "arch", "case_count"},
    "native_input": {"spawn_requested", "spawn_returned_us", "input", "image"},
    "child_phases": {"phases", "invalid", "early_lookup_us"},
    "native_timeout": {"decision", "reply", "reply_seen_us"},
    "native_exit": {"exit", "reply", "kill_requested", "kill", "reap"},
    "terminal": {"actual", "expected", "disposition"},
}
EVENTS = tuple(EVENT_FIELDS)
MIN_CHILD_DELAY_US = 8_200_000
CLOCK_ROUNDING_US = 2
FIXTURE_NATURAL_EXIT_US = {"short_timeout": 10_000_000, "lookup_stall": 60_000_000}
# These exit codes belong to the scripted fallback and the native fixture stop.
SCRIPTED_EXIT_CODE = 29
WINDOWS_KILL_EXIT_CODE = 1
NATIVE_STOP = "terminate_process"
LEGACY_STOP_WRAPPER = "child_kill_wrapper"
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
TIMESTAMP = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z ")
STAGES = {
    "scheduler_launch", "scheduler_input", "scheduler_exit", "scheduler_wait", "scheduler_reply",
    "scheduler_timeout", "scheduler_lookup_timeout", "scheduler_ownership_timeout",
    "scheduler_request", "scheduler_unavailable", "scheduler_access_denied", "scheduler_input_timeout",
    "scheduler_account_timeout", "scheduler_connect_timeout",
}


def clock(value):
    return type(value) is int and value >= 0


def ordered(*values):
    return all(map(clock, values)) and all(a <= b for a, b in zip(values, values[1:]))


def before(stamp, cutoff):
    return ordered(stamp, cutoff) and stamp < cutoff


def fields(value, length):
    return value if isinstance(value, list) and len(value) == length else [None] * length


def phase(value, spawned, cutoff, natural_exit_at):
    observed, elapsed = fields(value, 2)
    if not (ordered(spawned, observed) and before(observed, cutoff) and clock(elapsed)):
        return None
    upper = min(observed, natural_exit_at) if clock(natural_exit_at) else observed
    if ordered(spawned, upper) and elapsed <= upper - spawned + CLOCK_ROUNDING_US:
        return observed, elapsed
    return None


def null_fields(record, *names):
    return all(name in record and record[name] is None for name in names)


def cleanup_observation(record, classified, minimum_natural_exit):
    requested = record.get("kill_requested")
    stop = record.get("kill")
    if isinstance(stop, list) and len(stop) == 2:
        stop = [*stop, LEGACY_STOP_WRAPPER]
    returned, stopped, source = fields(stop, 3)
    source = source if source in (NATIVE_STOP, LEGACY_STOP_WRAPPER) else None
    native_acceptance = stopped if source == NATIVE_STOP and type(stopped) is bool else None
    reap = record.get("reap")
    # The older capture still describes the wait result, without an exit code.
    if isinstance(reap, list) and len(reap) == 2:
        reap = [*reap, None]
    reaped, waited, code = fields(reap, 3)
    stop_and_reap_ordered = (type(stopped) is bool and waited is True
                             and ordered(classified, requested, returned, reaped))
    reason = "unavailable"
    if source is not None and stop_and_reap_ordered and type(code) is int:
        if native_acceptance is True and code == WINDOWS_KILL_EXIT_CODE and reaped < minimum_natural_exit:
            reason = "forced_cutoff_stop"
        elif native_acceptance is not True and code == SCRIPTED_EXIT_CODE and reaped >= minimum_natural_exit:
            reason = "scripted_natural_exit"
    return {
        "stop_requested_us": requested if clock(requested) else None,
        "stop_returned_us": returned if clock(returned) else None,
        "stop_source": source,
        "stop_succeeded": stopped if type(stopped) is bool else None,
        "native_stop_accepted": native_acceptance,
        "reaped_us": reaped if clock(reaped) else None,
        "reap_observed": waited if type(waited) is bool else None,
        "reaped_exit_code": code if type(code) is int else None,
        "ordered_stop_and_reap": stop_and_reap_ordered,
        "termination": reason,
    }


def outcome(value):
    if value in ("owned", "other_reply"):
        return value
    if isinstance(value, dict) and set(value) == {"failed"} and isinstance(value["failed"], str) and value["failed"] in STAGES:
        return value
    return None


def assess_case(case, records, identity, runner, checkout):
    get = lambda event: records[event][0][1] if len(records[event]) == 1 else {}
    start = get("start") == identity
    terminal = get("terminal")
    missing = [event for event in EVENTS if len(records[event]) == 0]
    conflicts = [event for event in EVENTS if len(records[event]) > 1]
    conflicts.extend(
        f"{event}_fields" for event, exact_fields in EVENT_FIELDS.items()
        if len(records[event]) == 1 and set(get(event)) != exact_fields
    )
    if records["start"] and not start:
        conflicts.append("start_identity")
    positions = [records[event][0][0] for event in EVENTS if len(records[event]) == 1]
    if not ordered(*positions):
        conflicts.append("publisher_order")
    runner_row = get("runner")
    case_count = runner_row.get("case_count")
    if not checkout or not runner or not (
        type(case_count) is int and case_count == len(CASES) and runner_row.get("arch") == "aarch64"
        and runner_row.get("version") == runner[1]
        and runner_row.get("image") in (runner[0], runner[0].replace("windows-11-", "win11-", 1))
    ):
        missing.append("checkout_or_runner_identity")

    budget, declared = CASES[case]
    native = get("native_input")
    wrote, origin, cutoff = fields(native.get("input"), 3)
    spawned = native.get("spawn_returned_us")
    if not (native.get("spawn_requested") is True and wrote is True and ordered(spawned, origin, cutoff) and cutoff - origin == budget):
        missing.append("post_input_deadline")
    image_before, image_after, matched = fields(native.get("image"), 3)
    if not (matched is True and ordered(spawned, image_before, image_after) and before(image_after, cutoff)):
        missing.append("live_child_image")

    observed_exit = get("native_exit")
    exit_at, code = fields(observed_exit.get("exit"), 2)
    natural_exit = case in ("nonzero_exit", "delayed_owned_reply")
    natural_exit_at = exit_at if natural_exit else None
    child = get("child_phases")
    phase_rows = fields(child.get("phases"), 4)
    phases = [phase(row, spawned, cutoff, natural_exit_at) for row in phase_rows]
    if any(row is not None and observed is None for row, observed in zip(phase_rows, phases)):
        conflicts.append("child_phase_chronology")
    phase_count = 4 if case == "delayed_owned_reply" else 0 if case == "short_timeout" else 1
    if any(row is not None for row in phase_rows[phase_count:]):
        conflicts.append("unsupported_child_phase")
    if case != "lookup_stall" and not null_fields(child, "early_lookup_us"):
        conflicts.append("unsupported_lookup_observation")
    if not (isinstance(child.get("phases"), list) and len(child["phases"]) == 4
            and child.get("invalid") is False):
        missing.append("child_phase_envelope")
    if phase_count and not phases[0]:
        missing.append("after_read_readiness")
    timeout = get("native_timeout")
    cleanup = None
    if natural_exit:
        if not (null_fields(timeout, "decision", "reply_seen_us") and timeout.get("reply") == "unavailable"
                and null_fields(observed_exit, "kill_requested", "kill", "reap")):
            conflicts.append("exclusive_terminal_branch")
        if not (ordered(origin, exit_at) and before(exit_at, cutoff) and type(code) is int
                and code == (7 if case == "nonzero_exit" else 0)):
            missing.append("terminal_exit")
        if not ordered(image_after, exit_at):
            missing.append("live_image_before_terminal")
        if case == "nonzero_exit" and not null_fields(observed_exit, "reply"):
            conflicts.append("nonzero_exit_reply")
        if case == "delayed_owned_reply":
            if not (all(phases) and ordered(*(row[0] for row in phases)) and ordered(*(row[1] for row in phases))):
                missing.append("delay_and_emission")
            else:
                child_delay = phases[2][1] - phases[1][1]
                # The child starts its clock only after reading validated input.
                # The parent can supply that input only after spawn returns.
                if not (ordered(spawned, exit_at) and MIN_CHILD_DELAY_US <= child_delay
                        <= min(exit_at, phases[2][0]) - spawned + CLOCK_ROUNDING_US):
                    missing.append("delay_within_process_lifetime")
            decoded, captured, valid = fields(observed_exit.get("reply"), 3)
            if not (captured is True and valid is True and ordered(exit_at, decoded) and before(decoded, cutoff)):
                missing.append("production_reply_decode")
    else:
        if not null_fields(observed_exit, "exit", "reply"):
            conflicts.append("exclusive_timeout_branch")
        pending, threshold, classified, consumed = fields(timeout.get("decision"), 4)
        if not (ordered(origin, pending, threshold, classified) and ordered(cutoff, threshold)):
            missing.append("separate_pending_threshold_and_classifier_completion")
        expected_input = ["disabled", None] if case == "short_timeout" else ["complete", "scheduler_lookup_timeout"]
        if consumed != expected_input:
            missing.append("consumed_classifier_input")
        if timeout.get("reply") != "absent" or "reply_seen_us" not in timeout or timeout["reply_seen_us"] is not None:
            missing.append("reply_absence")
        early_lookup = child.get("early_lookup_us")
        if case == "lookup_stall" and not (ordered(spawned, early_lookup) and before(early_lookup, cutoff)):
            missing.append("early_lookup")
        cleanup = cleanup_observation(observed_exit, classified, FIXTURE_NATURAL_EXIT_US[case])
        if not cleanup["ordered_stop_and_reap"]:
            missing.append("ordered_stop_and_reap")
        if cleanup["termination"] != "forced_cutoff_stop":
            missing.append("forced_cutoff_stop")

    actual = outcome(terminal.get("actual"))
    if not terminal or actual is None:
        missing.append("runtime_outcome")
    disposition = "unqualified"
    if start and not missing and not conflicts:
        expected_disposition = "verified" if actual == declared else "discrepancy"
        if terminal.get("expected") == declared and terminal.get("disposition") == expected_disposition:
            disposition = expected_disposition
        else:
            conflicts.append("terminal_comparison")
    inventory = "terminal" if disposition != "unqualified" else "terminal_with_missing_or_conflicting_evidence"
    if not start:
        inventory = "no_attributable_start"
    elif not terminal:
        inventory = "started_without_unique_terminal"
    return {
        "inventory": inventory, "classification": disposition, "actual": actual,
        "missing": missing, "conflicts": conflicts, "cleanup": cleanup,
        "lines": {event: [line for line, _ in rows] for event, rows in records.items()},
    }


def unique_fields(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate timing field")
    return obj


def reconcile(capture, identity):
    scope = f"{identity['run']}.{identity['attempt']}"
    cases = {case: {event: [] for event in EVENTS} for case in CASES}
    ignored, malformed = [], []
    runner_image = runner_version = None
    checkouts = []
    previous_checkout = False
    for number, line in enumerate(capture.splitlines(), 1):
        text = TIMESTAMP.sub("", ANSI.sub("", line.decode("utf-8", errors="replace")), count=1)
        if re.fullmatch(r"Image: windows-[0-9]+-[A-Za-z0-9-]+", text):
            runner_image = text.removeprefix("Image: ")
        if re.fullmatch(r"Version: \d{8}\.\d+\.\d+", text):
            runner_version = text.removeprefix("Version: ")
        if previous_checkout and re.fullmatch(r"[0-9a-f]{40}", text):
            checkouts.append(text)
        previous_checkout = text.startswith("[command]") and text.endswith(" log -1 --format=%H")
        if not text.startswith("{") or '"launcher_timing"' not in text:
            continue
        if len(text.encode()) >= 256:
            malformed.append(number)
            continue
        try:
            row = json.loads(text, object_pairs_hook=unique_fields)
        except (ValueError, RecursionError):
            malformed.append(number)
            continue
        if not isinstance(row, dict) or set(row) != {"launcher_timing", "scope", "case", "evidence"}:
            malformed.append(number)
            continue
        case, event = row["case"], row["launcher_timing"]
        if row["scope"] != scope or not isinstance(case, str) or case not in CASES:
            ignored.append(number)
            continue
        if not isinstance(event, str) or event not in EVENTS or not isinstance(row["evidence"], dict):
            malformed.append(number)
            continue
        cases[case][event].append((number, row["evidence"]))
    runner = (runner_image, runner_version) if runner_image and runner_version else None
    checkout = checkouts == [identity["revision"]]
    matrix = {case: assess_case(case, records, identity, runner, checkout) for case, records in cases.items()}
    return {
        "capture_sha256": hashlib.sha256(capture).hexdigest(), "identity": identity,
        "checkout_observed": checkout, "runner": runner, "cases": matrix,
        "unattributed_lines": ignored, "malformed_lines": malformed,
        "all_cases_verified": not malformed and all(row["classification"] == "verified" for row in matrix.values()),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", nargs="?", type=Path, help="original plain-text job log; omit if unavailable")
    parser.add_argument("--run", required=True)
    parser.add_argument("--attempt", required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--job", default="windows-arm64")
    args = parser.parse_args()
    identity = {field: getattr(args, field) for field in ("run", "attempt", "revision", "job")}
    if not all(re.fullmatch(pattern, identity[field]) for field, pattern in (
        ("run", r"[0-9]{1,16}"), ("attempt", r"[0-9]{1,8}"), ("revision", r"[0-9a-f]{40}"), ("job", r"[A-Za-z0-9_.-]{1,24}"),
    )):
        parser.error("expected an exact run, attempt, checked revision and job name")
    report = reconcile(args.capture.read_bytes() if args.capture else b"", identity)
    print(json.dumps(report, indent=2))
    return 0 if report["all_cases_verified"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
