#!/usr/bin/env python3
"""Prove a local application and cold Word export with the installed Linux program."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import shutil
import socket
import stat
import subprocess
import sys

from installed_packet_question import CONTRIBUTION_DETAILS
from installed_first_fact import STAGES as FIRST_FACT_VISIT, FAILURES as FIRST_FACT_FAILURES
from installed_form_reader import FIRST_FACT_READER_FAILURES, HISTORY_FAULTS
from linux_installed import unpack
from linux_package_smoke import MEMBERS, identity, inspect_install, read_json


APPLICATION = "com.ejupilabs.kareero"
GOAL = "Laboratory work"
TITLE = "Research assistant"
EMPLOYER = "Linden Lab"
ADDRESS = "https://jobs.example.invalid/roles/sample"
EXCERPT = "This is an internship."
CONTRIBUTION = "I mapped three synthetic river basins."
SOURCE = "Practice notebook"
MOTIVATION = "I want to bring my field measurements to your research team."
PIN_LENGTHS = {"sourceRevision": 40, "tree": 40, "archiveSha256": 64, "desktopSha256": 64}
MAX_OUTPUT = 16384
RESULT_NAME = "installed-packet-result.json"
PREPARE = ("fact-confirmed", "goal-saved", "listing-reviewed", "listing-linked", "manual-listing-opened",
           "assessment-reviewed", "assessment-saved", "assessment-returned", "packet-reviewed",
           "packet-saved", "packet-returned")
REOPEN = ("goal-reopened", "saved-search-complete", "manual-listing-inspected", "original-assessment-reopened",
          "assessment-returned", "original-packet-reopened", "delivery-controls-absent",
          "word-export-confirmed", "packet-returned", "saved-result-returned")
STEPS = (("ordinary-account", "installed-package", "empty-workspace", "first-window") + PREPARE
         + ("first-window-closed", "review-verified", "second-window") + REOPEN
         + ("second-window-closed", "original-records-unchanged", "both-exports-match", "scope-retired"))
FIRST_FACT_PREPARE = (*PREPARE[1:8], *FIRST_FACT_VISIT, *PREPARE[8:])
FIRST_FACT_STEPS = (("ordinary-account", "installed-package", "empty-workspace", "first-window") + FIRST_FACT_PREPARE
                    + ("first-window-closed", "review-verified", "second-window") + REOPEN
                    + ("second-window-closed", "original-records-unchanged", "both-exports-match", "scope-retired"))
FIRST_FACT_SCHEMA = "installed-local-first-fact-packet-v1"

# Ordered from the earliest observable boundary to the strongest binding evidence.
MANUAL_LISTING_BINDING_DETAILS = (
    "ancestry", "action-absent", "action-ambiguous", "owner-missing", "node-state", "owner-flattened",
    "article-missing", "article-alternate", "article-ambiguous", "article-structure", "heading-missing",
    "description-missing", "description-alternate", "article-state", "reference-term", "reference-pair",
    "displayed-text", "identity",
)
MANUAL_REFERENCE_TERM_DETAILS = {
    "disputed", "conflict", "heading-unverified", "list-empty", "caption-unobserved",
    "caption-unobserved-with-value", "caption-empty-with-value", "caption-state", "caption-fragments",
    "value-unobserved", "value-state", "value-carrier", "value-fragments",
} | {
    f"{carrier}-{position}"
    for carrier in ("alternate", "child", "nested", "split", "decorated", "disagreement")
    for position in ("adjacent", "grouped", "outside")
}
MANUAL_LISTING_EVIDENCE_FAILURES = {"listing-evidence-binding"} | {
    f"listing-evidence-binding-{detail}" for detail in MANUAL_LISTING_BINDING_DETAILS
} | {
    f"listing-evidence-binding-reference-term-{detail}" for detail in MANUAL_REFERENCE_TERM_DETAILS
} | {
    f"listing-evidence-{field}{suffix}"
    for field in ("title", "employer", "address", "excerpt", "source-status", "entry-method")
    for suffix in ("", "-role", "-bounds-unavailable", "-clipped", "-outside", "-sampling", "-motion-unobserved")
}
MANUAL_SHELF_FAILURES = MANUAL_LISTING_EVIDENCE_FAILURES | {
    "listing-shelf-focus", "listing-shelf-geometry", "listing-shelf-activation",
    "listing-row-exposure", "listing-assessment-control", "listing-evidence",
}
FAILURES = {
    "account-preflight", "package-verification", "occupied-workspace", "unexpected-failure",
    "session-start", "window-start", "window-identity", "accessibility-unavailable", "control-unavailable",
    "fact-review", "goal-save", "listing-review", "listing-link", "assessment-review", "assessment-save",
    "packet-review", "packet-save", "reopen-assessment", "reopen-packet", "prohibited-control",
    "export-unavailable", "return-focus", "window-close", "scope-retirement",
    "native-state", "record-drift", "delegated-effect", "export-state", "export-content",
    "packet-open-moved", "packet-open-unverified", "packet-open-loading",
    "packet-open-pending", "packet-open-unreadable", "packet-open-reload",
    "packet-open-control", "packet-open-editor", "packet-motivation", "packet-motivation-approval",
    "packet-motivation-question", "packet-motivation-control", "packet-motivation-focus", "packet-motivation-clipped",
    "packet-motivation-entry", "packet-motivation-readback",
    "packet-motivation-role", "packet-motivation-relation",
    "packet-motivation-duplicate", "packet-motivation-name", "packet-motivation-state",
    "packet-fact-selection", "packet-fact-control", "packet-fact-focus", "packet-fact-clipped",
    "packet-fact-key", "packet-fact-readback", "packet-cv-wording", "packet-letter-wording",
    "packet-preview-action", "packet-preview-ready",
    "packet-overview-scan", "packet-overview-heading", "packet-overview-listing",
    "packet-overview-address", "packet-overview-excerpt", "packet-overview-provenance",
    "packet-document-scan", "packet-documents-unseen", "packet-cv-contribution",
    "packet-letter-document", "packet-letter-motivation", "packet-letter-contribution",
    "packet-evidence-disclosure", "packet-evidence-scan", "packet-evidence-contribution",
    "packet-evidence-source", "packet-save-action", "packet-save-ready", "packet-save-timestamp",
    "reopen-packet-control", "reopen-packet-history", "reopen-packet-version", "reopen-packet-open",
    "reopen-packet-history-unverified", "reopen-packet-history-pending",
    "reopen-packet-history-identity", "reopen-packet-history-missing",
    "reopen-packet-ready", "reopen-packet-timestamp", "reopen-packet-receipt-mismatch",
    "packet-export-action", "packet-export-scan", "packet-export-confirmation",
    "packet-export-cv", "packet-export-letter",
}
COLD_HISTORY_READER_FAILURES = frozenset(
    f"reopen-packet-history-reader-{stage}{suffix}"
    for stage in ("discovery", "movement", "final")
    for suffix in ("", *("-" + fault for fault in HISTORY_FAULTS))
)
FAILURES.update({"packet-form-reader-unavailable", "packet-form-reader-retirement"} | COLD_HISTORY_READER_FAILURES)
FAILURES.update("packet-fact-" + detail for detail in CONTRIBUTION_DETAILS)
FAILURES.update(MANUAL_SHELF_FAILURES)
FAILURES.update(prefix + "-" + detail
    for prefix in ('packet-fact', 'packet-motivation', 'packet-motivation-approval', 'packet-cv-wording', 'packet-letter-wording')
    for detail in ("control", "name", "relation", "role", "state", "duplicate", "focus", "clipped",
                   "already-selected", "key", "entry", "readback"))



class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason="native-state"):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf"[a-f0-9]{{{length}}}", value) is not None


def sha(data):
    return hashlib.sha256(data).hexdigest()


def private_object(path, directory):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600))
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 32 * 1024 * 1024)
    return info


def registered_home():
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    expected = "kareero-packet-check"
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid and account.pw_name == expected
            and account.pw_shell == "/usr/sbin/nologin" and str(home) == os.environ.get("HOME"), "account-preflight")
    require(home.name == "home" and home.parent.parent == Path("/var/lib")
            and re.fullmatch(r"kareero-packet\.[a-zA-Z0-9]{10}", home.parent.name), "account-preflight")
    require(home.resolve() == home and private_object(home, True), "account-preflight")
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), "account-preflight")
    return home


def account_preflight():
    home = registered_home()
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


def new_receipt(pins, *, first_fact=False):
    return {"schema": FIRST_FACT_SCHEMA if first_fact else "installed-local-packet-v1", "package": dict(pins),
            "outcome": "FAIL", "reason": "unexpected-failure",
            "observations": [], "viewports": [], "recordsSha256": None}


def manual_shelf_prefix(required):
    return required[:required.index("manual-listing-opened")]


def checked_result(data, pins, status, *, first_fact=False):
    expected = new_receipt(pins, first_fact=first_fact)
    required = FIRST_FACT_STEPS if first_fact else STEPS
    failures = FAILURES | FIRST_FACT_FAILURES if first_fact else FAILURES
    if (type(status) is not int or status != 0 or not isinstance(data, dict) or set(data) != set(expected)
            or set(pins) != set(PIN_LENGTHS) or data["package"] != pins
            or not all(exact_hex(pins[k], length) for k, length in PIN_LENGTHS.items())
            or data["schema"] != expected["schema"]):
        return None
    steps, views, digest = data["observations"], data["viewports"], data["recordsSha256"]
    if not isinstance(steps, list) or steps != list(required[:len(steps)]):
        return None
    if not isinstance(views, list) or len(views) != sum(s in steps for s in ("first-window", "second-window")):
        return None
    if not all(isinstance(v, dict) and set(v) == {"width", "height"}
               and all(type(n) is int for n in v.values())
               and 600 <= v["width"] <= 1280 and 480 <= v["height"] <= 800 for v in views):
        return None
    if first_fact and any(v != {"width": 960, "height": 700} for v in views):
        return None
    if "review-verified" in steps:
        if not exact_hex(digest, 64):
            return None
    elif digest is not None:
        return None
    if data["outcome"] == "PASS":
        return data if steps == list(required) and data["reason"] == "complete" else None
    if (data["outcome"] == "FAIL" and isinstance(data["reason"], str)
            and data["reason"] in failures and len(steps) < len(required)
            and (data["reason"] not in FIRST_FACT_READER_FAILURES or steps[-1:] == ["fact-draft-entered"])):
        if data["reason"] in MANUAL_SHELF_FAILURES and tuple(steps) != manual_shelf_prefix(required):
            return None
        if (data["reason"].startswith("reopen-packet-")
                and len(steps) != required.index("original-packet-reopened")):
            return None
        return data
    return None


def accepted(result):
    return result is not None and result["outcome"] == "PASS"


def summary_exit(result):
    # A validated report requires the service, process tree, account and
    # temporary stage to have retired. Never continue from a carrier error.
    if accepted(result):
        return 0
    if (result is not None and result["outcome"] == "FAIL" and (result["reason"].startswith("packet-") or
                 result["schema"] == FIRST_FACT_SCHEMA and result["reason"] in FIRST_FACT_FAILURES)
            and result["reason"] != "packet-form-reader-retirement"
            and "assessment-returned" in result["observations"]):
        return 42
    return 1


def prove_route(args, pins, receipt):
    from installed_packet_records import snapshot, confirm_export
    from installed_packet_window import Desktop

    observed = receipt["observations"]
    first_fact = getattr(args, "first_fact", False)
    options = {"first_fact": True} if first_fact else {}
    required = FIRST_FACT_PREPARE if first_fact else PREPARE
    home = account_preflight()
    observed.append("ordinary-account")
    try:
        launcher = install_package(args, home, pins)
    except Exception:
        raise CheckFailure("package-verification") from None
    observed.append("installed-package")
    workspace = Path(os.environ["XDG_DATA_HOME"]) / APPLICATION
    config = Path(os.environ["XDG_CONFIG_HOME"]) / APPLICATION
    require(not os.path.lexists(config) and not os.path.lexists(workspace), "occupied-workspace")
    observed.append("empty-workspace")
    with Desktop(launcher, pins["desktopSha256"]) as desktop:
        with desktop.launch() as first:
            receipt["viewports"].append(first.viewport)
            observed.append("first-window")
            try:
                require(first.prepare(**options) == required, "packet-save")
            finally:
                observed.extend(first.observations)
            first.close()
        observed.append("first-window-closed")
        saved = snapshot(workspace, **options)
        require(first.listing_ref == saved.listing_id
                and first.saved_assessment_time == saved.assessment_time
                and first.saved_packet_time == saved.packet_time, "native-state")
        receipt["recordsSha256"] = saved.digest
        observed.append("review-verified")
        with desktop.launch() as second:
            receipt["viewports"].append(second.viewport)
            observed.append("second-window")
            try:
                require(second.reopen_and_export(saved.packet_time, **options) == REOPEN, "export-unavailable")
            finally:
                observed.extend(second.observations)
            require(second.listing_ref == saved.listing_id
                    and second.saved_assessment_time == saved.assessment_time
                    and second.saved_packet_time == saved.packet_time, "record-drift")
            second.close()
        require(len(desktop.past_processes) == 2, "window-identity")
        observed.append("second-window-closed")
        confirm_export(workspace, saved, **options)
        observed.extend(("original-records-unchanged", "both-exports-match"))
    observed.append("scope-retired")
    receipt.update(outcome="PASS", reason="complete")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--first-fact", action="store_true")
    sub = parser.add_subparsers(dest="action", required=True)
    run = sub.add_parser("run")
    run.add_argument("archive", type=Path)
    run.add_argument("package_receipt", type=Path)
    sub.add_parser("recover")
    report = sub.add_parser("summarize")
    report.add_argument("result", type=Path)
    report.add_argument("status", type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    options = {"first_fact": args.first_fact}
    required = FIRST_FACT_STEPS if args.first_fact else STEPS
    failures = FAILURES | FIRST_FACT_FAILURES if args.first_fact else FAILURES
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    if args.action == "summarize":
        result = None
        try:
            if args.result.stat().st_size <= MAX_OUTPUT:
                result = checked_result(read_json(args.result.read_bytes()), pins, args.status, **options)
        except (ValueError, KeyError, TypeError, OSError, AssertionError, RuntimeError):
            pass
        print(json.dumps(result or {"outcome": "INCOMPLETE", "reason": "carrier-incomplete"}, sort_keys=True))
        return summary_exit(result)
    if args.action == "recover":
        try:
            result = checked_result(read_private_result(registered_home()), pins, 0, **options)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(pins, **options)
    try:
        prove_route(args, pins, receipt)
    except CheckFailure as failed:
        receipt["reason"] = failed.reason if failed.reason in failures else "unexpected-failure"
        if failed.reason == "listing-evidence" and tuple(receipt["observations"]) == manual_shelf_prefix(required):
            detail = getattr(failed, "manual_listing_public_reason", None)
            if isinstance(detail, str) and detail in MANUAL_LISTING_EVIDENCE_FAILURES:
                receipt["reason"] = detail
    except Exception:
        receipt["reason"] = "unexpected-failure"
    try:
        require(checked_result(receipt, pins, 0, **options) is not None)
        write_private_result(registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == "__main__":
    sys.modules["installed_packet_check"] = sys.modules[__name__]
    sys.exit(main())
