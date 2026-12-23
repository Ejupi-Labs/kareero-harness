#!/usr/bin/env python3
"""Exercise the installed Linux applicant and its original direction in ordinary accounts."""

import argparse
from contextlib import closing, contextmanager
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
START = ("ordinary-account", "installed-package", "prelaunch-absent", "first-window")
FIRST_USE_HELD = START + ("setup-held", "first-window-closed", "absence-verified")
ENROLLMENT = ("setup-ready", "review-no-effects", "enrollment-confirmed", "first-window-closed", "genesis-verified")
WRITER = ("writing-window", "empty-visible", "direction-reviewed", "direction-saved", "writer-closed", "save-verified")
READER = ("reader-window", "current-discovered", "source-read", "source-focus-returned", "check-confirmed", "reader-closed", "unchanged-after-read")
REASONS = {"complete", "first-use-unavailable", "account-preflight", "package-verification", "occupied-workspace",
           "session-start", "window-start", "window-identity", "accessibility-unavailable", "control-unavailable",
           "review-association", "setup-unavailable", "enrollment-unavailable", "writing-unavailable",
           "native-state", "window-close", "scope-retirement", "unexpected-failure", "carrier-incomplete"}
PIN_LENGTHS = {"sourceRevision": 40, "tree": 40, "archiveSha256": 64, "desktopSha256": 64}
MAX_OUTPUT = 16384


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason="native-state"):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf"[a-f0-9]{{{length}}}", value) is not None


def required_observations(route):
    return START + (("fact-created",) if route == "existing-fact" else ()) + ENROLLMENT + WRITER + READER


def required_evidence(route):
    return ("enrollment", "genesis", "saved", "afterRead") + (("fact",) if route == "existing-fact" else ())


def new_receipt(route, pins):
    return {"schema": "installed-applicant-route-v1", "route": route, "platform": "linux-x86_64",
            **pins, "outcome": "INCOMPLETE", "reason": "unexpected-failure", "observations": [],
            "viewports": [], "evidence": {}}


def valid_receipt(receipt, route, pins, returncode):
    if returncode or not isinstance(receipt, dict) or set(receipt) != set(new_receipt(route, pins)):
        return None
    if (receipt["schema"] != "installed-applicant-route-v1" or receipt["route"] != route
            or receipt["platform"] != "linux-x86_64"
            or any(not exact_hex(receipt[key], size) or receipt[key] != pins[key] for key, size in PIN_LENGTHS.items())):
        return None
    events, evidence, viewports = receipt["observations"], receipt["evidence"], receipt["viewports"]
    if not isinstance(events, list) or not isinstance(evidence, dict) or not isinstance(viewports, list):
        return None
    launches = sum(name in ("first-window", "writing-window", "reader-window") for name in events)
    if len(viewports) != launches or not all(isinstance(item, dict) and set(item) == {"width", "height"}
            and type(item["width"]) is int and type(item["height"]) is int
            and 600 <= item["width"] <= 1280 and 480 <= item["height"] <= 800 for item in viewports):
        return None
    expected = required_observations(route)
    allowed = set(required_evidence(route)) | {"absence"}
    if not all(key in allowed and exact_hex(value, 64) for key, value in evidence.items()):
        return None
    reason, outcome = receipt["reason"], receipt["outcome"]
    if not isinstance(reason, str) or reason not in REASONS:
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
    return registry, pins, sha(binding[3].encode())


def valid_direction_record(revision, operation, operation_id):
    try:
        source, intent = revision["source"], operation["intent"]
        content = {"wording": DIRECTION, "languages": ["it"]}
        return (source["operation"] == intent["operation"] == operation_id
                and UUID(source["direction"]).int != 0 and UUID(operation_id).int != 0
                and source["revision"] == 1 and source["predecessor"] == intent["expected_base"] == 0
                and source["state"] == "Confirmed" and source["actor"] == "Applicant" and source["confirmed_at"] > 0
                and source["content"] == content and intent["action"] == {"Save": content}
                and operation["outcome"] == {"Settled": 1})
    except (TypeError, KeyError, ValueError, AttributeError):
        return False


def direction_state(registry, control, pins, head):
    path = registry / "writing-preferences" / "direction.sqlite3"
    private_object(control / "writing-preferences.owner.json", False)
    private_object(control / "writing-preferences.history", False)
    with copied_database(path) as db:
        version, signature, principal, scope, operation, applicant, enrollment, selection = only(db,
            "SELECT version, signature, principal, scope, operation, applicant, enrollment, selection FROM writing_preference_store")
        require((version, signature, principal) == (1, "kareero-writing-preferences", os.geteuid()))
        require((operation, applicant, enrollment, selection) == pins and len(scope) == 32)
        require(only(db, "SELECT slot, revision FROM writing_direction_head") == (1, head))
        if head == 0:
            require(only(db, "SELECT count(*) FROM writing_direction_revisions") == (0,)
                    and only(db, "SELECT count(*) FROM writing_direction_operations") == (0,))
            return
        number, raw_revision, revision_digest = only(db, "SELECT revision, record, digest FROM writing_direction_revisions")
        operation_id, raw_operation, operation_digest = only(db, "SELECT operation, record, digest FROM writing_direction_operations")
        require(number == 1 and len(operation_id) == 16)
        require(hashlib.sha256(b"kareero-writing-revision-v1" + scope + raw_revision).digest() == revision_digest)
        require(hashlib.sha256(b"kareero-writing-operation-v1" + scope + raw_operation).digest() == operation_digest)
        revision, record = read_json(raw_revision), read_json(raw_operation)
        require(valid_direction_record(revision, record, str(UUID(bytes=operation_id))))
        intent = json.dumps(record["intent"], ensure_ascii=False, separators=(",", ":")).encode()
        require(bytes(revision["intent_digest"]) == hashlib.sha256(b"kareero-writing-intent-v1" + scope + intent).digest())


def account_preflight(route):
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    expected = "kareero-writing-" + ("blank" if route == "first-launch" else "fact")
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid and account.pw_name == expected
            and account.pw_shell == "/usr/sbin/nologin" and str(home) == os.environ.get("HOME"), "account-preflight")
    require(home.name == "home" and home.parent.parent == Path("/var/lib")
            and re.fullmatch(r"kareero-writing\.[a-zA-Z0-9]{10}", home.parent.name), "account-preflight")
    require(home.resolve() == home and private_object(home, True), "account-preflight")
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), "account-preflight")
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
    allowed = {"control/writing-preferences.owner.json", "control/writing-preferences.history",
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
        registry, original, cue_digest = original_registry(control, workspace)
        require(cue == cue_digest)
        direction_state(registry, control, original, 0)
        genesis = protected(control, registry)
        evidence["enrollment"] = snapshot_digest({key: value for key, value in genesis.items()
                                                  if "writing-preferences" not in key})
        evidence["genesis"] = snapshot_digest(genesis)
        if route == "existing-fact":
            require(fact_evidence(workspace) == evidence["fact"])
        observe("genesis-verified")
        with desktop.launch() as app:
            receipt["viewports"].append(app.viewport)
            observe("writing-window")
            app.open_preferences(APPLICANT, "No saved preferences")
            observe("empty-visible")
            app.review_direction(DIRECTION)
            observe("direction-reviewed")
            app.save_direction(DIRECTION)
            observe("direction-saved")
            app.close()
            observe("writer-closed")
        new_registry, new_original, _ = original_registry(control, workspace)
        require(new_registry == registry and new_original == original)
        direction_state(registry, control, original, 1)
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
            app.read_direction(DIRECTION)
            observe("current-discovered")
            app.view_source(DIRECTION)
            observe("source-read")
            app.return_source()
            observe("source-focus-returned")
            app.check_last_change(DIRECTION)
            observe("check-confirmed")
            app.close()
            observe("reader-closed")
        require(original_registry(control, workspace)[:2] == (registry, original))
        direction_state(registry, control, original, 1)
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
            if status == 97:
                receipt = valid_receipt(data, route, pins, 0)
                if receipt is not None:
                    receipt.update(outcome="INCOMPLETE", reason="scope-retirement")
                    return receipt
            return valid_receipt(data, route, pins, status)
    except (OSError, ValueError, TypeError, KeyError):
        pass
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument("--" + name, required=True)
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("run")
    run.add_argument("route", choices=ROUTES)
    run.add_argument("archive", type=Path)
    run.add_argument("package_receipt", type=Path)
    report = sub.add_parser("summarize")
    report.add_argument("blank", type=Path)
    report.add_argument("blank_status", type=int)
    report.add_argument("fact", type=Path)
    report.add_argument("fact_status", type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    if args.action == "summarize":
        result = summarize_routes(pins, {"first-launch": read_route(args.blank, args.blank_status, "first-launch", pins),
                                         "existing-fact": read_route(args.fact, args.fact_status, "existing-fact", pins)})
        print(json.dumps(result, sort_keys=True))
        return 0 if result["outcome"] == "PASS" else 1
    receipt = new_receipt(args.route, pins)
    try:
        prove_route(args, pins, receipt)
    except CheckFailure as failed:
        reason = failed.reason if failed.reason in REASONS else "unexpected-failure"
        receipt.update(outcome="FAIL", reason=reason)
    except Exception:
        receipt.update(outcome="INCOMPLETE", reason="unexpected-failure")
    print(json.dumps(receipt, sort_keys=True), flush=True)
    return 0


if __name__ == "__main__":
    # The window driver shares the checked exception and predicates even when this file is executed directly.
    sys.modules["installed_applicant_check"] = sys.modules[__name__]
    sys.exit(main())
