#!/usr/bin/env python3
"""Exercise the installed Linux applicant and its original direction in ordinary accounts."""

import argparse
from contextlib import closing, contextmanager
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import shutil
import socket
import sqlite3
import stat
import subprocess
import sys
import tempfile
from uuid import UUID

from linux_installed import unpack
from linux_package_smoke import MEMBERS, identity, inspect_install, read_json


APPLICATION = "com.ejupilabs.kareero"
APPLICANT = "Synthetic writing applicant"
FACT = "I checked a synthetic shipment."
FACT_SOURCE = "Practice exercise"
DIRECTION = "Use short sentences and include one concrete example."
ROUTES = ("first-launch", "existing-fact")
DRAFT_ROUTE = "company-draft"
PRIORITY_ROUTE = "company-priorities"
HISTORY_ROUTE = "company-application-history"
COMPANY_ROUTES = (DRAFT_ROUTE, PRIORITY_ROUTE, HISTORY_ROUTE)
START = ("ordinary-account", "installed-package", "prelaunch-absent", "first-window")
FIRST_USE_HELD = START + ("setup-held", "first-window-closed", "absence-verified")
ENROLLMENT = ("setup-ready", "review-no-effects", "enrollment-confirmed", "first-window-closed", "genesis-verified")
WRITER = ("writing-window", "empty-visible", "direction-reviewed", "direction-saved", "writer-closed", "save-verified")
READER = ("reader-window", "current-discovered", "source-read", "source-focus-returned", "check-confirmed", "reader-closed", "unchanged-after-read")
WRITING_FORM_REFUSALS = {
    "writing-add", "writing-text", "writing-italian", "writing-review", "writing-save-confirmation",
    "writing-italian-binding", "writing-italian-focus", "writing-italian-visibility", "writing-italian-readback",
}
WINDOW_CLOSE_REFUSALS = {
    "window-close-already-closed", "window-close-timeout", "window-close-exit", "window-close-group",
    "window-close-descendants", "window-close-image", "window-close-unclosed",
}
RETIREMENT_READY = "window-retirement-ready"
RETIREMENT_CLOSE_REFUSALS = {
    "window-close-preclose", "window-close-adoption", "window-close-adopted-owner",
    "window-close-adopted-unknown", "window-close-wait", "window-close-expiry",
    "window-close-wait-identity", "window-close-wait-failed", "window-close-wait-status",
    "window-close-wait-present", "window-close-wait-pending",
}
WINDOW_CLOSE_REFUSALS |= RETIREMENT_CLOSE_REFUSALS | {RETIREMENT_READY}
REASONS = {"complete", "first-use-unavailable", "account-preflight", "package-verification", "occupied-workspace",
           "session-start", "window-start", "window-identity", "accessibility-unavailable", "control-unavailable",
           "review-association", "setup-unavailable", "enrollment-unavailable", "writing-unavailable",
           "native-state", "window-close", "scope-retirement", "unexpected-failure", "carrier-incomplete"}
REASONS |= WINDOW_CLOSE_REFUSALS
PIN_LENGTHS = {"sourceRevision": 40, "tree": 40, "archiveSha256": 64, "desktopSha256": 64}
MAX_OUTPUT = 16384
RESULT_NAME = "installed-applicant-result.json"
HISTORY_FRAME_BYTES = 146
VISIBLE_TEXT_ROLES = {"paragraph", "label", "heading", "text", "static", "status bar", "alert", "button",
                      "push button", "entry", "check box", "list item", "description term", "description value",
                      "section-text"}


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason="native-state"):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf"[a-f0-9]{{{length}}}", value) is not None


def visible_text(tree, viewport):
    left, top, width, height = viewport
    observed = []
    for node in tree:
        rect = node.get("rect")
        if (node["role"] not in VISIBLE_TEXT_ROLES or not {"VISIBLE", "SHOWING"} <= node["states"]
                or not rect or rect[2] <= 0 or rect[3] <= 0):
            continue
        x, y, w, h = rect
        if left - 1 <= x and top - 1 <= y and x + w <= left + width + 1 and y + h <= top + height + 1:
            observed.append(node["name"])
            if node["name"] != node["text"]:
                observed.append(node["text"])
    return " ".join(" ".join(observed).split())


def confirmation_time(text, expected=None):
    found = set(re.findall(r"Confirmed (\d{4}-\d{2}-\d{2} at \d{2}:\d{2}:\d{2} UTC)", text))
    require(len(found) == 1, "writing-unavailable")
    try:
        observed = int(datetime.strptime(found.pop(), "%Y-%m-%d at %H:%M:%S UTC").replace(tzinfo=timezone.utc).timestamp())
    except (ValueError, OverflowError, OSError):
        raise CheckFailure("writing-unavailable") from None
    require(observed > 0 and (expected is None or type(expected) is int and observed == expected), "writing-unavailable")
    return observed


def required_observations(route):
    if route in COMPANY_ROUTES:
        from installed_company_draft_window import READ_STEPS, WRITE_STEPS

        if route == HISTORY_ROUTE:
            import installed_application_history_window as history

            return (START + ENROLLMENT + ("companies-and-files-verified", "writing-window") + WRITE_STEPS
                    + ("writer-closed", "original-drafts-bound", "history-window") + history.WRITE_STEPS
                    + ("history-closed", "save-verified", "reader-window", READ_STEPS[0]) + history.READ_STEPS
                    + READ_STEPS[1:] + ("reader-closed", "unchanged-after-read"))
        write, read = WRITE_STEPS, READ_STEPS
        if route == PRIORITY_ROUTE:
            import installed_company_priorities_window as comparison
            write += comparison.WRITE_STEPS
            read += comparison.READ_STEPS
        return (START + ENROLLMENT + ("companies-and-files-verified", "writing-window") + write
                + ("writer-closed", "save-verified", "reader-window") + read
                + ("reader-closed", "unchanged-after-read"))
    return START + (("fact-created",) if route == "existing-fact" else ()) + ENROLLMENT + WRITER + READER


def required_evidence(route):
    if route == HISTORY_ROUTE:
        return ("enrollment", "genesis", "originals", "drafts", "saved", "afterRead")
    if route in COMPANY_ROUTES:
        return ("enrollment", "genesis", "originals", "saved", "afterRead")
    return ("enrollment", "genesis", "saved", "afterRead") + (("fact",) if route == "existing-fact" else ())


def reasons(route):
    if route in COMPANY_ROUTES:
        from installed_company_draft_check import ACTOR_REASONS
        from installed_company_draft_window import REASONS as WINDOW_REASONS, EDIT_REFUSALS, NOTE_REFUSALS, TREE_REFUSALS, DRAFT_SAVE_REFUSALS

        allowed = REASONS | ACTOR_REASONS | WINDOW_REASONS | EDIT_REFUSALS | NOTE_REFUSALS | TREE_REFUSALS.keys() | DRAFT_SAVE_REFUSALS
        if route == HISTORY_ROUTE:
            from installed_application_history_window import REASONS as HISTORY_REFUSALS
            return allowed | HISTORY_REFUSALS
        if route == PRIORITY_ROUTE:
            from installed_company_priorities_window import REASONS as PRIORITY_REFUSALS
            return allowed | PRIORITY_REFUSALS
        return allowed
    return REASONS | WRITING_FORM_REFUSALS


def new_receipt(route, pins):
    schema = {DRAFT_ROUTE: "installed-company-draft-v1",
              HISTORY_ROUTE: "installed-company-application-history-v1",
              PRIORITY_ROUTE: "installed-company-priorities-v1"}.get(route, "installed-applicant-route-v1")
    return {"schema": schema, "route": route, "platform": "linux-x86_64",
            **pins, "outcome": "INCOMPLETE", "reason": "unexpected-failure", "observations": [],
            "viewports": [], "evidence": {}}


def valid_receipt(receipt, route, pins, returncode):
    if returncode or not isinstance(receipt, dict) or set(receipt) != set(new_receipt(route, pins)):
        return None
    lengths = PIN_LENGTHS | ({"fixtureSha256": 64} if route in COMPANY_ROUTES else {})
    if (set(pins) != set(lengths) or receipt["schema"] != new_receipt(route, pins)["schema"]
            or receipt["route"] != route
            or receipt["platform"] != "linux-x86_64"
            or any(not exact_hex(receipt[key], size) or receipt[key] != pins[key] for key, size in lengths.items())):
        return None
    events, evidence, viewports = receipt["observations"], receipt["evidence"], receipt["viewports"]
    if not isinstance(events, list) or not isinstance(evidence, dict) or not isinstance(viewports, list):
        return None
    launches = sum(name in ("first-window", "writing-window", "history-window", "reader-window") for name in events)
    if len(viewports) != launches or not all(isinstance(item, dict) and set(item) == {"width", "height"}
            and type(item["width"]) is int and type(item["height"]) is int
            and 600 <= item["width"] <= 1280 and 480 <= item["height"] <= 800 for item in viewports):
        return None
    if route in COMPANY_ROUTES and any(view != {"width": 960, "height": 700} for view in viewports):
        return None
    expected = required_observations(route)
    allowed = set(required_evidence(route))
    if route == "first-launch":
        allowed.add("absence")
    if not all(key in allowed and exact_hex(value, 64) for key, value in evidence.items()):
        return None
    reason, outcome = receipt["reason"], receipt["outcome"]
    if not isinstance(reason, str) or reason not in reasons(route):
        return None
    if reason in WINDOW_CLOSE_REFUSALS and outcome != "FAIL":
        return None
    if reason == RETIREMENT_READY or reason in RETIREMENT_CLOSE_REFUSALS:
        boundaries = ({"first-window", "writing-window", "reader-window"} if reason == RETIREMENT_READY else
                      {"first-window-closed", "writer-closed", "reader-closed"})
        if route == HISTORY_ROUTE:
            boundaries.add("history-window" if reason == RETIREMENT_READY else "history-closed")
        prefixes = (expected, FIRST_USE_HELD) if route == "first-launch" else (expected,)
        if not any(len(events) < len(prefix) and tuple(events) == prefix[:len(events)]
                   and prefix[len(events)] in boundaries for prefix in prefixes):
            return None
    if reason in WRITING_FORM_REFUSALS:
        at_review = expected[:expected.index("empty-visible") + 1]
        originals = set(required_evidence(route)) - {"saved", "afterRead"}
        if outcome != "FAIL" or tuple(events) != at_review or set(evidence) != originals:
            return None
    if route == HISTORY_ROUTE:
        boundaries = (("genesis-verified", "enrollment"), ("genesis-verified", "genesis"),
                      ("companies-and-files-verified", "originals"), ("original-drafts-bound", "drafts"),
                      ("save-verified", "saved"), ("unchanged-after-read", "afterRead"))
        if set(evidence) != {key for step, key in boundaries if step in events}:
            return None
        if "saved" in evidence and evidence["saved"] == evidence.get("drafts"):
            return None
        if "afterRead" in evidence and evidence["afterRead"] != evidence.get("saved"):
            return None
        if reason.startswith("application-history-"):
            from installed_application_history_window import (
                COMPANY_OPEN_REFUSALS, ORIGINAL_EMPTY, ORIGINAL_OPEN_REFUSALS, REPORT_COMPANY,
            )

            step = (REPORT_COMPANY if reason in COMPANY_OPEN_REFUSALS else
                    ORIGINAL_EMPTY if reason in ORIGINAL_OPEN_REFUSALS else reason.removeprefix("application-history-"))
            if outcome != "FAIL" or tuple(events) != expected[:expected.index(step)]:
                return None
    if route == PRIORITY_ROUTE and reason.startswith("company-priorities-"):
        from installed_company_priorities_window import FIRST_COMPARISON_REFUSALS, FIRST_CRITERIA_REFUSALS, READ_STEPS, WRITE_STEPS

        step = (WRITE_STEPS[0] if reason in FIRST_COMPARISON_REFUSALS else
                WRITE_STEPS[1] if reason in FIRST_CRITERIA_REFUSALS else reason.removeprefix("company-priorities-"))
        prior = {"enrollment", "genesis", "originals"}
        if step in READ_STEPS:
            prior.add("saved")
        if (step not in WRITE_STEPS + READ_STEPS or outcome != "FAIL" or set(evidence) != prior
                or tuple(events) != expected[:expected.index(step)]):
            return None
    if route in COMPANY_ROUTES:
        from installed_company_draft_window import (
            EDIT_REFUSALS, NOTE_REFUSALS, TREE_REFUSALS, DRAFT_SAVE_REFUSALS, PEER_REFUSALS,
        )

        prior_reader = {"enrollment", "genesis", "originals", "saved"}
        if route == HISTORY_ROUTE:
            prior_reader.add("drafts")
        if reason in PEER_REFUSALS and (
            outcome != "FAIL" or tuple(events) != expected[:expected.index("namesake-empty")]
            or set(evidence) != prior_reader
        ):
            return None

        if reason in EDIT_REFUSALS and (outcome != "FAIL"
                or tuple(events) != expected[:expected.index("private-note-saved") + 1]
                or set(evidence) != {"enrollment", "genesis", "originals"}):
            return None

        if reason in NOTE_REFUSALS and (outcome != "FAIL"
                or tuple(events) != expected[:expected.index("company-identified") + 1]
                or set(evidence) != {"enrollment", "genesis", "originals"}):
            return None

        if reason in DRAFT_SAVE_REFUSALS and (
            outcome != "FAIL" or tuple(events) not in (
                expected[:expected.index("first-draft-saved")],
                expected[:expected.index("second-draft-saved")],
            ) or set(evidence) != {"enrollment", "genesis", "originals"}
        ):
            return None

        launch = TREE_REFUSALS.get(reason)
        if launch:
            original_evidence = {"enrollment", "genesis", "originals"}
            if launch == "reader-window":
                original_evidence = prior_reader
            if (outcome != "FAIL" or tuple(events) != expected[:expected.index(launch) + 1]
                    or set(evidence) != original_evidence):
                return None
    if outcome == "PASS":
        if (reason != "complete" or tuple(events) != expected or set(evidence) != set(required_evidence(route))
                or evidence["afterRead"] != evidence["saved"]):
            return None
    elif outcome == "HELD":
        if (route != "first-launch" or reason != "first-use-unavailable"
                or tuple(events) != FIRST_USE_HELD or set(evidence) != {"absence"}):
            return None
    elif outcome in ("FAIL", "INCOMPLETE"):
        if reason == "complete" or (tuple(events) != expected[:len(events)]
                and (route != "first-launch" or tuple(events) != FIRST_USE_HELD[:len(events)])):
            return None
    else:
        return None
    return receipt


def summarize_routes(pins, routes):
    observed = {}
    for route in ROUTES:
        receipt = valid_receipt(routes.get(route), route, pins, 0)
        if receipt is None:
            receipt = new_receipt(route, pins)
            receipt["reason"] = "carrier-incomplete"
        observed[route] = receipt
    outcomes = {value["outcome"] for value in observed.values()}
    outcome = next(name for name in ("FAIL", "INCOMPLETE", "HELD", "PASS") if name in outcomes)
    return {"schema": "installed-applicant-check-v1", "platform": "linux-x86_64", **pins,
            "outcome": outcome, "routes": observed,
            "separateQualification": ["painted-visual-review", "speech", "letter-return", "other-platforms"]}


def writing_status(summary, blank_status, fact_status, independent):
    """Use a distinct nonzero status only for a fully retired, pre-Save stop."""
    if blank_status != 0 or fact_status != 0:
        return 1
    if summary["outcome"] == "PASS":
        return 0
    if independent and summary["outcome"] == "FAIL":
        for route in ROUTES:
            # summarize_routes already validated each observation, package pin
            # and evidence set. Missing or unusable carrier data is INCOMPLETE.
            checked = summary["routes"][route]
            if checked["outcome"] != "PASS" and not (
                    checked["outcome"] == "FAIL" and checked["reason"] in WRITING_FORM_REFUSALS):
                return 1
        return 42
    return 1


def sha(data):
    return hashlib.sha256(data).hexdigest()


def snapshot_digest(snapshot):
    return sha(json.dumps(snapshot, sort_keys=True, separators=(",", ":")).encode())


def private_object(path, directory):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600))
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 32 * 1024 * 1024)
    return info


def protected_snapshot(root):
    """Inventory only the disposable account's known protected subtree."""
    observed = {}

    def visit(path):
        require(len(observed) < 128)
        directory = stat.S_ISDIR(path.lstat().st_mode)
        info = private_object(path, directory)
        record = [info.st_dev, info.st_ino, stat.S_IMODE(info.st_mode), info.st_nlink]
        if not directory:
            data = path.read_bytes()
            after = path.lstat()
            require(len(data) == info.st_size and (after.st_ino, after.st_mtime_ns, after.st_size) ==
                    (info.st_ino, info.st_mtime_ns, info.st_size))
            record.append(sha(data))
        observed[path.relative_to(root).as_posix()] = record
        if directory:
            for entry in sorted(path.iterdir()):
                visit(entry)

    visit(root)
    return observed


def read_private(path):
    private_object(path, False)
    return path.read_bytes()


@contextmanager
def copied_database(path):
    """Inspect an independent copy of the complete SQLite pair, never the original."""
    with tempfile.TemporaryDirectory(dir=os.environ.get("HOME")) as temporary:
        copied = Path(temporary) / path.name
        copied.write_bytes(read_private(path))
        for suffix in ("-journal", "-wal", "-shm"):
            original = path.with_name(path.name + suffix)
            if os.path.lexists(original):
                copied.with_name(copied.name + suffix).write_bytes(read_private(original))
        with closing(sqlite3.connect(copied.as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("PRAGMA query_only=ON")
            require(db.execute("PRAGMA quick_check").fetchall() == [("ok",)])
            yield db


def only(db, query):
    rows = db.execute(query).fetchall()
    require(len(rows) == 1)
    return rows[0]


def absent_enrollment(config, workspace):
    require(not os.path.lexists(config / "applicant-enrollment"))
    if workspace.exists():
        require(not any(item.name.startswith("applicant-") or item.name == "writing-preferences"
                        for item in workspace.iterdir()))
    return snapshot_digest({"controlAbsent": True, "registryAbsent": True, "writingAbsent": True})


def fact_evidence(workspace):
    path = workspace / "career-profile.sqlite3"
    with copied_database(path) as db:
        fact_id, revision, contribution, source = only(db, "SELECT id, revision, contribution, source FROM profile_facts")
        receipt_id, receipt_revision = only(db, "SELECT fact_id, result_revision FROM profile_receipts")
        require(UUID(fact_id).int and UUID(revision).int and (receipt_id, receipt_revision) == (fact_id, revision))
        require((contribution, source) == (FACT, FACT_SOURCE))
    records = {}
    for suffix in ("", "-journal", "-wal", "-shm"):
        name = path.with_name(path.name + suffix)
        if os.path.lexists(name):
            info = private_object(name, False)
            records[suffix] = [info.st_dev, info.st_ino, info.st_size, sha(read_private(name))]
    return snapshot_digest(records)


def original_registry(control, workspace):
    original = read_private(control / "original.json")
    child = bytes(read_json(original)["child_reservation"])
    require(len(child) == 16 and any(child))
    registry = workspace / ("applicant-registry-" + child.hex())
    private_object(registry, True)
    data = read_private(control / "applicant-settlement")
    header = b"kareero-applicant-settlement-v1\n"
    trailer = b"kareero-settlement-complete-v1\n"
    require(data.startswith(header) and len(data) <= 8192)
    offset = len(header) + 4
    length = int.from_bytes(data[len(header):offset], "little")
    end = offset + length
    require(data[end:] == trailer + hashlib.sha256(data[:-32]).digest())
    body = read_json(data[offset:end])
    require(body["version"] == 1 and body["kind"] == "enrollment" and body["outcome"] == "selected")
    require(bytes(body["original_control_digest"]) == hashlib.sha256(original).digest())
    enrollment = body["enrollment"]
    receipt = enrollment["receipt"]
    pins = tuple(UUID(receipt[name]).bytes for name in ("operationId", "applicantId", "enrollmentGeneration", "selectionGeneration"))
    require(all(any(pin) for pin in pins))
    operation, applicant, generation, selection = pins
    with copied_database(registry / "applicant-registry.sqlite3") as db:
        require(only(db, "SELECT signature, version FROM applicant_registry") == ("kareero-applicant-registry", 1))
        binding = only(db, "SELECT applicant, enrollment, display_name, local_cue FROM applicant_bindings")
        require(binding[:3] == (applicant, generation, APPLICANT) and bool(binding[3]))
        require(only(db, "SELECT applicant, enrollment, generation FROM applicant_selection") == (applicant, generation, selection))
        require(only(db, "SELECT operation, applicant, enrollment, selection, kind, outcome FROM applicant_receipts") ==
                (*pins, "enrollment", "selected"))
        require(only(db, "SELECT count(*) FROM applicant_namespace_intents") == (1,))
    root = registry / ("applicant-writing-" + UUID(enrollment["writing_child"]).hex)
    require(UUID(enrollment["writing_child"]).int and private_object(root, True))
    return registry, pins, sha(binding[3].encode()), root


def valid_direction_record(revision, operation, operation_id):
    try:
        source, intent = revision["source"], operation["intent"]
        content = {"wording": DIRECTION, "languages": ["it"]}
        return (source["operation"] == intent["operation"] == operation_id
                and UUID(source["direction"]).int != 0 and UUID(operation_id).int != 0
                and source["revision"] == 1 and source["predecessor"] == intent["expected_base"] == 0
                and source["state"] == "Confirmed" and source["actor"] == "Applicant"
                and type(source["confirmed_at"]) is int and source["confirmed_at"] > 0
                and source["content"] == content and intent["action"] == {"Save": content}
                and operation["outcome"] == {"Settled": 1})
    except (TypeError, KeyError, ValueError, AttributeError):
        return False


def bound_digest(domain, scope, data=b""):
    return hashlib.sha256(domain + scope + data).digest()


def compact_json(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def owner_scope(data, pins, principal):
    lines = data.splitlines(keepends=True)
    require(0 < len(data) <= MAX_OUTPUT and len(lines) == 2 and all(line.endswith(b"\n") for line in lines))
    reserved, complete = (read_json(line) for line in lines)
    require(all(compact_json(record) + b"\n" == line for record, line in zip((reserved, complete), lines)))
    common = {"version", "state", "principal", "receipt", "record", "control_parent", "workspace",
              "writing_directory", "settlement"}
    added = {"namespace", "main", "journal", "history", "reservation_digest"}
    require(set(reserved) == common and set(complete) == common | added)
    require(reserved["version"] == 2 and reserved["principal"] == principal and reserved["state"] == "reserved"
            and complete["state"] == "complete" and all(reserved[key] == complete[key] for key in common - {"state"}))
    expected = {key: str(UUID(bytes=value)) for key, value in zip(
        ("operationId", "applicantId", "enrollmentGeneration", "selectionGeneration"), pins)}
    require(reserved["receipt"] == expected and bytes(complete["reservation_digest"]) == hashlib.sha256(lines[0]).digest())
    return hashlib.sha256(lines[1]).digest(), complete


def owner_objects(record, paths):
    for key, path in paths.items():
        witness = record[key]
        info = private_object(path, key in {"control_parent", "workspace", "writing_directory", "namespace"})
        require(set(witness) == {"device", "inode", "handle_type", "handle"} and
                (witness["device"], witness["inode"]) == (info.st_dev, info.st_ino)
                and type(witness["handle_type"]) is int and 0 < len(bytes(witness["handle"])) <= 128)


def ledger_fingerprint(scope, revision_count, revision_digest, operation=None, operation_digest=None):
    data = revision_count.to_bytes(8, "big") + revision_digest + int(operation is not None).to_bytes(8, "big")
    if operation is not None:
        data += operation + operation_digest
    return bound_digest(b"kareero-writing-ledger-v1", scope, data)


def valid_history(data, scope, genesis, operation=None, intent=None, pending=None, settled=None):
    states = (genesis,) if operation is None else (genesis, genesis, pending, pending, settled)
    frames = []
    for phase, ledger in enumerate(states):
        predecessor = hashlib.sha256(frames[-1]).digest() if frames else bytes(32)
        action = operation + intent if phase else bytes(48)
        frames.append(bytes((1, phase)) + scope + predecessor + ledger + action)
    return len(data) == HISTORY_FRAME_BYTES * len(states) and data == b"".join(frames)


def direction_state(registry, control, pins, writing_root, head):
    path = registry / "writing-preferences" / "direction.sqlite3"
    owner_path = control / "writing-preferences.owner.json"
    history_path = control / "writing-preferences.history"
    owner_data, history = read_private(owner_path), read_private(history_path)
    expected_scope, complete = owner_scope(owner_data, pins, os.geteuid())
    owner_objects(complete, {"record": owner_path, "control_parent": control, "workspace": registry,
                            "writing_directory": writing_root, "settlement": control / "applicant-settlement",
                            "namespace": path.parent, "main": path, "journal": path.with_name(path.name + "-journal"),
                            "history": history_path})
    with copied_database(path) as db:
        version, signature, principal, scope, operation, applicant, enrollment, selection = only(db,
            "SELECT version, signature, principal, scope, operation, applicant, enrollment, selection FROM writing_preference_store")
        require((version, signature, principal) == (1, "kareero-writing-preferences", os.geteuid()))
        require((operation, applicant, enrollment, selection) == pins and scope == expected_scope)
        require(only(db, "SELECT slot, revision FROM writing_direction_head") == (1, head))
        predecessor = bound_digest(b"kareero-writing-genesis-v1", scope)
        genesis_ledger = ledger_fingerprint(scope, 0, predecessor)
        if head == 0:
            require(only(db, "SELECT count(*) FROM writing_direction_revisions") == (0,)
                    and only(db, "SELECT count(*) FROM writing_direction_operations") == (0,))
            require(valid_history(history, scope, genesis_ledger))
            return owner_data, history, None
        number, raw_revision, revision_digest = only(db, "SELECT revision, record, digest FROM writing_direction_revisions")
        operation_id, raw_operation, operation_digest = only(db, "SELECT operation, record, digest FROM writing_direction_operations")
        require(number == 1 and len(operation_id) == 16)
        require(bound_digest(b"kareero-writing-revision-v1", scope, raw_revision) == revision_digest)
        require(bound_digest(b"kareero-writing-operation-v1", scope, raw_operation) == operation_digest)
        revision, record = read_json(raw_revision), read_json(raw_operation)
        require(valid_direction_record(revision, record, str(UUID(bytes=operation_id))))
        require(compact_json(revision) == raw_revision and compact_json(record) == raw_operation)
        intent = bound_digest(b"kareero-writing-intent-v1", scope, compact_json(record["intent"]))
        require(bytes(revision["intent_digest"]) == intent and bytes(revision["previous_digest"]) == predecessor)
        pending_digest = bound_digest(b"kareero-writing-operation-v1", scope,
                                      compact_json({"intent": record["intent"], "outcome": "Pending"}))
        pending_ledger = ledger_fingerprint(scope, 0, predecessor, operation_id, pending_digest)
        settled_ledger = ledger_fingerprint(scope, 1, revision_digest, operation_id, operation_digest)
        require(valid_history(history, scope, genesis_ledger, operation_id, intent, pending_ledger, settled_ledger))
        return owner_data, history, revision["source"]["confirmed_at"]


def registered_home(route):
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    expected = {ROUTES[0]: "kareero-writing-blank", ROUTES[1]: "kareero-writing-fact",
                DRAFT_ROUTE: "kareero-company-draft", PRIORITY_ROUTE: "kareero-company-draft",
                HISTORY_ROUTE: "kareero-company-draft"}[route]
    prefix = "kareero-draft" if route in COMPANY_ROUTES else "kareero-writing"
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid and account.pw_name == expected
            and account.pw_shell == "/usr/sbin/nologin" and str(home) == os.environ.get("HOME"), "account-preflight")
    require(home.name == "home" and home.parent.parent == Path("/var/lib")
            and re.fullmatch(prefix + r"\.[a-zA-Z0-9]{10}", home.parent.name), "account-preflight")
    require(home.resolve() == home and private_object(home, True), "account-preflight")
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), "account-preflight")
    return home


def account_preflight(route):
    home = registered_home(route)
    require(socket.if_nameindex() == [(1, "lo")] and not any(key.startswith("WEBKIT_DISABLE_") for key in os.environ), "account-preflight")
    paths = {"XDG_DATA_HOME": home / ".local/share", "XDG_CONFIG_HOME": home / "config",
             "XDG_CACHE_HOME": home / "cache", "XDG_STATE_HOME": home / "state", "XDG_RUNTIME_DIR": home / "runtime"}
    for key, path in paths.items():
        require(os.environ.get(key) == str(path) and path.resolve() == path, "account-preflight")
        private_object(path, True)
    return home


def command(args):
    return subprocess.run(args, capture_output=True, check=True, timeout=30).stdout


def install_package(args, home, pins):
    package = args.archive
    receipt = read_json(args.package_receipt.read_bytes())
    require(receipt["schema"] == "current-linux-package-v1" and receipt["outcome"] == "PASS"
            and receipt["sourceRevision"] == pins["sourceRevision"] and receipt["tree"] == pins["tree"]
            and receipt["platform"] == "linux-x86_64" and receipt["variant"] == "default", "package-verification")
    require(identity(package.read_bytes()) == receipt["archive"] and receipt["archive"]["sha256"] == pins["archiveSha256"], "package-verification")
    extracted = home / "extracted"
    require(unpack(package, extracted) == pins["sourceRevision"], "package-verification")
    raw = {name: (extracted / name).read_bytes() for name in MEMBERS}
    require(read_json(raw["SOURCE.json"])["tree"] == pins["tree"], "package-verification")
    require(all(identity(raw[name]) == {key: receipt["members"][name][key] for key in ("bytes", "sha256")}
                for name in MEMBERS) and sha(raw["kareero"]) == pins["desktopSha256"], "package-verification")
    status = read_json(command([extracted / "linux_install.py", "install"]))
    observed = inspect_install(status, home, pins["sourceRevision"], raw)
    shutil.rmtree(extracted)
    manager = home / ".local/bin/kareero-distribution"
    launcher = home / ".local/bin/kareero"
    require(read_json(command([manager, "status"])) == status and
            inspect_install(status, home, pins["sourceRevision"], raw) == observed, "package-verification")
    require(command([launcher, "--check-linux-package"]).decode().strip() == pins["sourceRevision"] + " default", "package-verification")
    return launcher


def unchanged_except_direction(before, after):
    allowed = {"control/writing-preferences.history",
               "registry/writing-preferences/direction.sqlite3", "registry/writing-preferences/direction.sqlite3-journal"}
    return (before.keys() == after.keys() and all(before[key] == after[key] for key in before.keys() - allowed)
            and all(before[key][:4] == after[key][:4] for key in before.keys() & allowed))


def protected(control, registry):
    return {base + "/" + name: item for base, path in (("control", control), ("registry", registry))
            for name, item in protected_snapshot(path).items()}


def prove_route(args, pins, receipt):
    from installed_applicant_window import Desktop

    route = args.route
    observe = receipt["observations"].append
    evidence = receipt["evidence"]
    home = account_preflight(route)
    observe("ordinary-account")
    try:
        launcher = install_package(args, home, pins)
    except Exception:
        raise CheckFailure("package-verification") from None
    observe("installed-package")
    config = Path(os.environ["XDG_CONFIG_HOME"]) / APPLICATION
    workspace = Path(os.environ["XDG_DATA_HOME"]) / APPLICATION
    require(not os.path.lexists(config) and not os.path.lexists(workspace), "occupied-workspace")
    observe("prelaunch-absent")
    control = config / "applicant-enrollment"
    with Desktop(launcher, pins["desktopSha256"]) as desktop:
        with desktop.launch() as app:
            receipt["viewports"].append(app.viewport)
            observe("first-window")
            app.open_profile()
            if route == "existing-fact":
                app.create_fact(FACT, FACT_SOURCE)
                evidence["fact"] = fact_evidence(workspace)
                observe("fact-created")
            absent_enrollment(config, workspace)
            if not app.open_setup():
                require(route == "first-launch", "setup-unavailable")
                observe("setup-held")
                app.close()
                observe("first-window-closed")
                evidence["absence"] = absent_enrollment(config, workspace)
                observe("absence-verified")
                receipt.update(outcome="HELD", reason="first-use-unavailable")
                return
            observe("setup-ready")
            cue = app.review_applicant(APPLICANT)
            absent_enrollment(config, workspace)
            observe("review-no-effects")
            app.confirm_applicant()
            observe("enrollment-confirmed")
            app.close()
            observe("first-window-closed")
        registry, original, cue_digest, writing_root = original_registry(control, workspace)
        require(cue == cue_digest)
        genesis_owner, genesis_history, _ = direction_state(registry, control, original, writing_root, 0)
        genesis = protected(control, registry)
        evidence["enrollment"] = snapshot_digest({key: value for key, value in genesis.items()
                                                  if "writing-preferences" not in key})
        evidence["genesis"] = snapshot_digest(genesis)
        if route == "existing-fact":
            require(fact_evidence(workspace) == evidence["fact"])
        observe("genesis-verified")
        if route in COMPANY_ROUTES:
            from installed_company_draft_check import visit

            visit(desktop, home, pins, receipt, original, control, registry)
            return
        with desktop.launch() as app:
            receipt["viewports"].append(app.viewport)
            observe("writing-window")
            app.open_preferences(APPLICANT, "No saved preferences")
            observe("empty-visible")
            app.review_direction(DIRECTION)
            observe("direction-reviewed")
            writer_time = app.save_direction(DIRECTION)
            observe("direction-saved")
            app.close()
            observe("writer-closed")
        new_registry, new_original, _, new_root = original_registry(control, workspace)
        require(new_registry == registry and new_original == original and new_root == writing_root)
        saved_owner, saved_history, confirmed_at = direction_state(registry, control, original, writing_root, 1)
        require(saved_owner == genesis_owner and saved_history[:HISTORY_FRAME_BYTES] == genesis_history
                and writer_time == confirmed_at)
        saved = protected(control, registry)
        require(unchanged_except_direction(genesis, saved))
        evidence["saved"] = snapshot_digest(saved)
        if route == "existing-fact":
            require(fact_evidence(workspace) == evidence["fact"])
        observe("save-verified")
        with desktop.launch() as app:
            receipt["viewports"].append(app.viewport)
            observe("reader-window")
            app.open_preferences(APPLICANT, "Current")
            app.read_direction(DIRECTION, confirmed_at)
            observe("current-discovered")
            app.view_source(DIRECTION, confirmed_at)
            observe("source-read")
            app.return_source()
            observe("source-focus-returned")
            app.check_last_change(DIRECTION, confirmed_at)
            observe("check-confirmed")
            app.close()
            observe("reader-closed")
        cold_registry, cold_original, _, cold_root = original_registry(control, workspace)
        require((cold_registry, cold_original, cold_root) == (registry, original, writing_root))
        require(direction_state(registry, control, original, writing_root, 1) == (saved_owner, saved_history, confirmed_at))
        evidence["afterRead"] = snapshot_digest(protected(control, registry))
        require(evidence["saved"] == evidence["afterRead"])
        if route == "existing-fact":
            require(fact_evidence(workspace) == evidence["fact"])
        observe("unchanged-after-read")
    receipt.update(outcome="PASS", reason="complete")


def read_route(file, status, route, pins):
    try:
        if file.stat().st_size <= MAX_OUTPUT:
            data = read_json(file.read_bytes())
            if status:
                receipt = valid_receipt(data, route, pins, 0)
                if receipt is not None:
                    reason = "scope-retirement" if status == 97 else "carrier-incomplete"
                    receipt.update(outcome="INCOMPLETE", reason=reason)
                    return receipt
            return valid_receipt(data, route, pins, status)
    except (OSError, ValueError, TypeError, KeyError, RuntimeError):
        pass
    return None


@contextmanager
def result_directory(home):
    fd = os.open(home, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, "account-preflight")
        yield fd
    finally:
        os.close(fd)


def write_private_result(home, receipt):
    data = json.dumps(receipt, sort_keys=True).encode("utf-8") + b"\n"
    require(len(data) <= MAX_OUTPUT)
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory)
        with os.fdopen(fd, "wb") as file:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        os.fsync(directory)


def read_private_result(home):
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(fd, "rb") as file:
            before = os.fstat(file.fileno())
            require(stat.S_ISREG(before.st_mode) and before.st_uid == os.geteuid()
                    and stat.S_IMODE(before.st_mode) == 0o600 and before.st_nlink == 1
                    and 0 < before.st_size <= MAX_OUTPUT)
            data = file.read(MAX_OUTPUT + 1)
            after = os.fstat(file.fileno())
            require(len(data) == before.st_size == after.st_size
                    and before.st_mtime_ns == after.st_mtime_ns and before.st_ctime_ns == after.st_ctime_ns)
        return read_json(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--fixtureSha256")
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("run")
    run.add_argument("route", choices=(*ROUTES, *COMPANY_ROUTES))
    run.add_argument("archive", type=Path)
    run.add_argument("package_receipt", type=Path)
    transfer = sub.add_parser("recover")
    transfer.add_argument("route", choices=(*ROUTES, *COMPANY_ROUTES))
    company_reports = {"summarize-drafts": DRAFT_ROUTE, "summarize-priorities": PRIORITY_ROUTE,
                       "summarize-application-history": HISTORY_ROUTE}
    for action in company_reports:
        draft = sub.add_parser(action)
        draft.add_argument("result", type=Path)
        draft.add_argument("status", type=int)
    report = sub.add_parser("summarize")
    report.add_argument("blank", type=Path)
    report.add_argument("blank_status", type=int)
    report.add_argument("fact", type=Path)
    report.add_argument("fact_status", type=int)
    report.add_argument("--independent-company", action="store_true")
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    is_draft = args.action in company_reports or getattr(args, "route", None) in COMPANY_ROUTES
    if is_draft != (args.fixtureSha256 is not None) or is_draft and not exact_hex(args.fixtureSha256, 64):
        return 2
    if is_draft:
        pins["fixtureSha256"] = args.fixtureSha256
    if args.action in company_reports:
        route = company_reports[args.action]
        result = read_route(args.result, args.status, route, pins)
        if result is None:
            result = new_receipt(route, pins)
            result["reason"] = "scope-retirement" if args.status == 97 else "carrier-incomplete"
        print(json.dumps(result, sort_keys=True))
        return 0 if not args.status and result["outcome"] == "PASS" else 1
    if args.action == "summarize":
        result = summarize_routes(pins, {"first-launch": read_route(args.blank, args.blank_status, "first-launch", pins),
                                         "existing-fact": read_route(args.fact, args.fact_status, "existing-fact", pins)})
        print(json.dumps(result, sort_keys=True))
        return writing_status(result, args.blank_status, args.fact_status, args.independent_company)
    if args.action == "recover":
        try:
            data = read_private_result(registered_home(args.route))
            receipt = valid_receipt(data, args.route, pins, 0)
            require(receipt is not None)
            print(json.dumps(receipt, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(args.route, pins)
    try:
        prove_route(args, pins, receipt)
    except CheckFailure as failed:
        reason = failed.reason if failed.reason in reasons(args.route) else "unexpected-failure"
        receipt.update(outcome="FAIL", reason=reason)
    except Exception:
        receipt.update(outcome="INCOMPLETE", reason="unexpected-failure")
    try:
        write_private_result(registered_home(args.route), receipt)
    except Exception:
        return 2
    return 0


if __name__ == "__main__":
    # The window driver shares the checked exception and predicates even when this file is executed directly.
    sys.modules["installed_applicant_check"] = sys.modules[__name__]
    sys.exit(main())
