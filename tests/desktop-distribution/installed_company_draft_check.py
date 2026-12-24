"""Bind two real installed windows to a single disposable employer fixture."""

import hashlib
import json
import os
import re
import stat
import subprocess
import tempfile
from uuid import UUID

from installed_applicant_check import (CheckFailure, exact_hex, protected, read_json, require, sha,
                                       snapshot_digest)


ROUTE = "company-draft"
MODULE = ("applicant_enrollment_review::owner::consent::tests::settlement::company_shelf::writer::"
          "source_check::installed_draft::")
SEED = "seed_installed_open_application_companies"
READ = "verify_installed_open_application_drafts"
PREFIX = "KAREERO_COMPANY_FIXTURE "
CONFIRMED = "KAREERO_COMPANY_DRAFTS_CONFIRMED"
CV_DIGESTS = tuple(sha(b"%PDF-1.7\nSynthetic CV for " + purpose + b"\n%%EOF\n")
                   for purpose in (b"shipment tracking", b"warehouse coordination"))
ACTOR_REASONS = {"fixture-identity", "fixture-seed", "fixture-input", "fixture-verify",
                 "fixture-timeout", "originals-changed"}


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


def result(raw, role):
    """Require one exact successful libtest role. Never print diagnostic output."""
    reason = "fixture-seed" if role == SEED else "fixture-verify"
    require(role in (SEED, READ) and 0 < len(raw) <= 32768, reason)
    lines = raw.decode("utf-8", errors="replace").splitlines()
    tests = [line for line in lines if line.startswith("test ")]
    require(len(tests) == 2 and tests[0] == f"test {MODULE}{role} ... ok"
            and re.fullmatch(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                             r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s", tests[1])
            and lines.count("running 1 test") == 1, reason)
    markers = [line for line in lines if line.startswith("KAREERO_")]
    require(len(markers) == 1, reason)
    if role == READ:
        require(markers[0] == CONFIRMED, reason)
        return None
    require(markers[0].startswith(PREFIX), reason)
    return markers[0][len(PREFIX):].encode()


def actor(home, pins, role, original=b""):
    """Invoke only the separate root-owned test image while the installed window is closed."""
    binary = home.parent / "company-fixture"
    require(role in (SEED, READ) and (role == SEED) == (original == b""), "fixture-input")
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
            completed = subprocess.run(command, input=original, cwd=home, env=environment,
                                       stdout=output, stderr=subprocess.DEVNULL, timeout=180, check=False)
            require(completed.returncode == 0, "fixture-seed" if role == SEED else "fixture-verify")
            output.seek(0)
            return result(output.read(32769), role)
    except subprocess.TimeoutExpired:
        raise CheckFailure("fixture-timeout") from None


def visit(desktop, home, pins, receipt, owner, control, registry):
    from installed_company_draft_window import read_drafts, write_drafts

    observe = receipt["observations"].append
    evidence = receipt["evidence"]
    raw = actor(home, pins, SEED)
    documents = handoff(raw, owner)
    evidence["originals"] = sha(raw)
    observe("companies-and-files-verified")
    for role, journey, label in (("writing", write_drafts, "saved"), ("reader", read_drafts, "afterRead")):
        with desktop.launch() as app:
            require(app.viewport == {"width": 960, "height": 700}, "window-identity")
            receipt["viewports"].append(app.viewport)
            observe(role + "-window")
            journey(app, documents, observe)
            app.close()
            observe("writer-closed" if role == "writing" else "reader-closed")
        before = snapshot_digest(protected(control, registry))
        actor(home, pins, READ, raw)
        require(snapshot_digest(protected(control, registry)) == before, "originals-changed")
        evidence[label] = before
        if label == "afterRead":
            require(evidence["saved"] == before, "originals-changed")
        observe("save-verified" if label == "saved" else "unchanged-after-read")
    receipt.update(outcome="PASS", reason="complete")
