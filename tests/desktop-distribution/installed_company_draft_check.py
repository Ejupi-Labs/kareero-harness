"""Bind the real installed windows to one disposable employer fixture."""

import hashlib
import json
import os
import re
import stat
import subprocess
import tempfile
from uuid import UUID

from installed_applicant_check import (HISTORY_ROUTE, PRIORITY_ROUTE, CheckFailure, exact_hex, protected, read_json,
                                       require, sha, snapshot_digest)


ROUTE = "company-draft"
MODULE = ("applicant_enrollment_review::owner::consent::tests::settlement::company_shelf::writer::"
          "source_check::installed_draft::")
SEED = "seed_installed_open_application_companies"
READ = "verify_installed_open_application_drafts"
PRIORITY_READ = "verify_installed_company_priorities"
BIND = "bind_installed_open_application_drafts"
HISTORY_READ = "verify_installed_open_application_history"
BINDING = "KAREERO_COMPANY_ORIGINAL_DRAFTS "
HISTORY_CONFIRMED = "KAREERO_COMPANY_HISTORY_CONFIRMED"
PREFIX = "KAREERO_COMPANY_FIXTURE "
CONFIRMED = "KAREERO_COMPANY_DRAFTS_CONFIRMED"
READBACKS = {READ: CONFIRMED, PRIORITY_READ: "KAREERO_COMPANY_PRIORITIES_CONFIRMED"}
PREPARATION = "KAREERO_COMPANY_PREPARATION "
SEED_STAGES = (
    "invocation", "account", "owner", "unused", "goal",
    "original-writer", "original-proof", "original-save", "original-confirmation", "original-follow",
    "peer-writer", "peer-proof", "peer-save", "peer-confirmation", "peer-follow",
    "documents", "originals", "empty-histories", "handoff",
)
SEED_GRAMMAR = "fixture-seed-result"
SEED_EXIT = "fixture-seed-exit"
CV_DIGESTS = tuple(sha(b"%PDF-1.7\nSynthetic CV for " + purpose + b"\n%%EOF\n")
                   for purpose in (b"shipment tracking", b"warehouse coordination"))
ACTOR_REASONS = {"fixture-identity", "fixture-seed", "fixture-input", "fixture-verify",
                 "fixture-timeout", "originals-changed", SEED_GRAMMAR, SEED_EXIT,
                 *("fixture-seed-" + stage for stage in (*SEED_STAGES, "test"))}


def handoff(raw, owner):
    """Validate the test actor's private message. Only the original bytes go to the reader."""
    try:
        require(0 < len(raw) <= 4096)
        value = read_json(raw)
        require(type(value) is dict and list(value) ==
                ["goal", "applicant", "companies", "documents", "originalDigest"])
        require(json.dumps(value, separators=(",", ":")).encode() == raw and exact_hex(value["originalDigest"], 64))
        principal = ("applicantId", "enrollmentGeneration", "selectionGeneration")
        require(len(owner) == 4 and value["applicant"] ==
                {key: str(UUID(bytes=pin)) for key, pin in zip(principal, owner[1:])})
        ids = [value["goal"], *value["applicant"].values()]
        for rows in (value["companies"], value["documents"]):
            require(type(rows) is list and len(rows) == 2)
        for row in value["companies"]:
            require(type(row) is dict and set(row) == {"company", "request", "association", "observation"})
            ids.extend(row.values())
        for row, digest in zip(value["documents"], CV_DIGESTS):
            require(type(row) is dict and set(row) == {"filename", "fileVersionId", "contentDigest"}
                    and row["filename"] == "CV.pdf" and row["contentDigest"] == digest)
            ids.append(row["fileVersionId"])
        require(all(type(item) is str and str(UUID(item)) == item and UUID(item).version == 4 for item in ids)
                and len(set(ids)) == len(ids))
        return value["documents"]
    except Exception:
        raise CheckFailure("fixture-input") from None


def seed_result(raw, returncode):
    """Report only a known preparation boundary from the exact selected role."""
    require(0 < len(raw) <= 32768, SEED_GRAMMAR)
    try:
        transcript = raw.decode("utf-8")
    except UnicodeDecodeError:
        raise CheckFailure(SEED_GRAMMAR) from None
    selector = re.escape(MODULE + SEED)
    for passed, status, section, counts in (
        (True, "ok", "successes", "1 passed; 0 failed"),
        (False, "FAILED", "failures", "0 passed; 1 failed"),
    ):
        # With --show-output a failed test can have two empty success sections.
        empty_sections = "" if passed else r"(?:successes:\n+successes:\n+)?"
        report = re.fullmatch(
            rf"\n*running 1 test\ntest {selector} \.\.\. {status}\n+{empty_sections}{section}:\n+"
            rf"---- {selector} stdout ----\n(?P<body>[\s\S]*?)\n+{section}:\n    {selector}\n+"
            rf"test result: {status}\. {counts}; 0 ignored; 0 measured; "
            r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s\n*",
            transcript,
        )
        if report:
            break
    require(report is not None, SEED_GRAMMAR)
    lines = report["body"].split("\n")
    expected = [PREPARATION + stage for stage in SEED_STAGES]
    if passed:
        require(lines[:-1] == expected and lines[-1].startswith(PREFIX), SEED_GRAMMAR)
        require(returncode == 0, SEED_EXIT)
        return lines[-1][len(PREFIX):].encode()

    markers = [line for line in lines if "KAREERO_" in line]
    # The assertion diagnostic starts on a new paragraph after the observations.
    require(markers == expected[:len(markers)] and lines[:len(markers) + 1] == [*markers, ""], SEED_GRAMMAR)
    require(not any(line.startswith(("test ", "---- ")) or line in
                    ("running 1 test", "failures:", "successes:") for line in lines), SEED_GRAMMAR)
    require(returncode != 0, SEED_EXIT)
    next_stage = (*SEED_STAGES, "test")[len(markers)]
    raise CheckFailure("fixture-seed-" + next_stage)


def result(raw, role, returncode=0):
    """Keep the original complete cold verifier separate from preparation."""
    if role == SEED:
        return seed_result(raw, returncode)
    reason = "fixture-verify"
    if role in (BIND, HISTORY_READ):
        require(returncode == 0 and 0 < len(raw) <= 32768, reason)
        selector = re.escape(MODULE + role)
        line = re.escape(BINDING) + r"([a-f0-9]{64})" if role == BIND else HISTORY_CONFIRMED
        # A marker from another selector, a prefix or an interrupted assertion is never a readback.
        report = re.fullmatch(
            rf"\n*running 1 test\ntest {selector} \.\.\. ok\n+successes:\n+"
            rf"---- {selector} stdout ----\n{line}\n+successes:\n    {selector}\n+"
            r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
            r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s\n*",
            raw.decode("utf-8", errors="replace"),
        )
        require(report is not None, reason)
        return report[1].encode() if role == BIND else None
    require(role in READBACKS and returncode == 0 and 0 < len(raw) <= 32768, reason)
    lines = raw.decode("utf-8", errors="replace").splitlines()
    tests = [line for line in lines if line.startswith("test ")]
    require(len(tests) == 2 and tests[0] == f"test {MODULE}{role} ... ok"
            and re.fullmatch(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                             r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s", tests[1])
            and lines.count("running 1 test") == 1, reason)
    require([line for line in lines if line.startswith("KAREERO_")] == [READBACKS[role]], reason)


def actor(home, pins, role, original=b""):
    """Invoke only the separate root-owned test image while the installed window is closed."""
    binary = home.parent / "company-fixture"
    require(role in (SEED, BIND, HISTORY_READ, *READBACKS) and (role == SEED) == (original == b""), "fixture-input")
    if role == HISTORY_READ:
        require(re.fullmatch(rb"[^\r\n]{1,4096}\n[0-9a-f]{64}", original) is not None, "fixture-input")
    if role == BIND:
        require(re.fullmatch(rb"[^\r\n]{1,4096}", original) is not None, "fixture-input")
    try:
        with os.fdopen(os.open(binary, os.O_RDONLY | os.O_NOFOLLOW), "rb") as source:
            info = os.fstat(source.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_gid == os.getegid()
                    and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o550
                    and hashlib.file_digest(source, "sha256").hexdigest() == pins["fixtureSha256"],
                    "fixture-identity")
    except OSError:
        raise CheckFailure("fixture-identity") from None
    command = [binary, MODULE + role, "--exact", "--ignored", "--show-output", "--test-threads=1"]
    # No graphical session, network service, token or inherited browser endpoint.
    environment = {name: os.environ[name] for name in
                   ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME",
                    "XDG_RUNTIME_DIR", "PATH", "LANG")}
    try:
        with tempfile.TemporaryFile() as output:
            try:
                completed = subprocess.run(command, input=original, cwd=home, env=environment,
                                           stdout=output, stderr=subprocess.DEVNULL, timeout=180, check=False)
            except OSError:
                if role == SEED:
                    raise CheckFailure("fixture-seed-invocation") from None
                raise
            output.seek(0)
            return result(output.read(32769), role, completed.returncode)
    except subprocess.TimeoutExpired:
        raise CheckFailure("fixture-timeout") from None


def only_company_changed(before, after):
    """Allow a write to the original company store and its journal, keeping every owner."""
    if before.keys() != after.keys():
        return False
    mains = [key for key in before if re.fullmatch(
        r"registry/applicant-writing-[0-9a-f]{32}/followed-companies-[0-9a-f]{32}/followed-companies\.sqlite3", key
    )]
    if len(mains) != 1:
        return False
    main = mains[0]
    pair = {main, main + "-journal"}
    return (pair <= before.keys()
            and all(len(before[key]) == len(after[key]) == 5 and before[key][:4] == after[key][:4]
                    for key in pair)
            and before[main][4] != after[main][4]
            and all(before[key] == after[key] for key in before.keys() - pair))


def visit(desktop, home, pins, receipt, owner, control, registry):
    from installed_company_draft_window import read_drafts, write_drafts

    require(receipt["route"] in (ROUTE, PRIORITY_ROUTE, HISTORY_ROUTE), "fixture-input")
    compare = receipt["route"] == PRIORITY_ROUTE
    readback = PRIORITY_READ if compare else READ
    if compare:
        from installed_company_priorities_window import read_priorities, write_priorities
    observe = receipt["observations"].append
    evidence = receipt["evidence"]
    raw = actor(home, pins, SEED)
    documents = handoff(raw, owner)
    evidence["originals"] = sha(raw)
    observe("companies-and-files-verified")
    history = receipt["route"] == HISTORY_ROUTE
    if history:
        from installed_application_history_window import read_history, write_history

    def closed_read(role, message):
        records = protected(control, registry)
        before = snapshot_digest(records)
        answer = actor(home, pins, role, message)
        require(snapshot_digest(protected(control, registry)) == before, "originals-changed")
        return records, before, answer

    if history:
        windows = (("writing", write_drafts, "drafts"), ("history", write_history, "saved"),
                   ("reader", read_drafts, "afterRead"))
    else:
        windows = (("writing", write_drafts, "saved"), ("reader", read_drafts, "afterRead"))
    message = raw
    original_records = None
    for role, journey, label in windows:
        with desktop.launch() as app:
            require(app.viewport == {"width": 960, "height": 700}, "window-identity")
            receipt["viewports"].append(app.viewport)
            observe(role + "-window")
            if history and role == "reader":
                journey(app, documents, observe, verify_history=read_history)
            else:
                journey(app, documents, observe)
            if compare:
                continuation = write_priorities if role == "writing" else read_priorities
                continuation(app, documents, observe)
            app.close()
            observe("writer-closed" if role == "writing" else role + "-closed")
        if label == "drafts":
            original_records, before, binding = closed_read(BIND, raw)
            require(type(binding) is bytes and re.fullmatch(rb"[0-9a-f]{64}", binding), "fixture-verify")
            message = raw + b"\n" + binding
            evidence[label] = before
            observe("original-drafts-bound")
            continue
        records, before, _ = closed_read(HISTORY_READ if history else readback, message)
        if history and label == "saved":
            require(original_records is not None and only_company_changed(original_records, records)
                    and evidence["drafts"] != before, "originals-changed")
        if history and label == "afterRead":
            require(evidence["saved"] == before, "originals-changed")
        evidence[label] = before
        if not history and label == "afterRead":
            require(evidence["saved"] == before, "originals-changed")
        observe("save-verified" if label == "saved" else "unchanged-after-read")
    receipt.update(outcome="PASS", reason="complete")
