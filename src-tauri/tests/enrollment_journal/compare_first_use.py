"""Measure non-authorizing preparation in one brand-new controlled Linux workspace."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import uuid

from compare_transactions import DATABASE, JOURNAL, inventory


def sync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def record_fixture_evidence(path, text):
    # The independent test controller owns this store. The app workspace starts empty.
    descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY | os.O_CLOEXEC, 0o600)
    with os.fdopen(descriptor, "w") as stream:
        stream.write(text + "\n")
        stream.flush()
        os.fsync(stream.fileno())
    sync_directory(path.parent)


def compare(executable, root):
    root.mkdir(mode=0o700)
    workspace = root / "workspace"
    workspace.mkdir(mode=0o700)
    control = root / "control"
    control.mkdir(mode=0o700)
    sync_directory(root)
    parent = workspace.stat()
    original_parent = (parent.st_dev, parent.st_ino)

    def invoke(action):
        completed = subprocess.run(
            [executable, action, workspace], cwd=root,
            capture_output=True, text=True, timeout=30
        )
        (root / f"{action}.log").write_text(completed.stdout + completed.stderr)
        assert completed.returncode == 0, (action, completed.returncode, completed.stderr)
        actual = workspace.stat()
        assert (actual.st_dev, actual.st_ino) == original_parent
        return completed.stdout.splitlines()

    assert inventory(workspace) == {} and inventory(control) == {}
    assert invoke("first-use-review") == ["review-only"]
    assert invoke("first-use-check-empty") == ["held-no-enrollment-proof"]
    assert inventory(workspace) == {} and inventory(control) == {}

    # This deliberate action is a controlled substitute for the native confirmation.
    # Preserve the independently issued reservation before the first workspace write.
    request = uuid.uuid4().hex
    applicant = uuid.uuid4().hex
    intent = hashlib.sha256(json.dumps({
        "action": "prepare distinctly new synthetic applicant",
        "applicant": applicant,
        "request": request,
        "controlParent": list(original_parent),
        "databaseLeaf": DATABASE,
        "journalLeaf": JOURNAL,
        "inheritPriorData": False,
    }, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    reservation = f"confirm-empty-pair {os.geteuid()} {parent.st_dev} {parent.st_ino} {request} {applicant} {intent}"
    record_fixture_evidence(control / "reservation", reservation)
    reserved = inventory(control)
    assert inventory(workspace) == {}
    messages = invoke("first-use-deliberate-confirm")
    prepared = inventory(workspace)
    assert set(prepared) == {DATABASE, JOURNAL} and prepared[JOURNAL]["header"] == "00" * 28
    assert prepared[DATABASE]["bytes"] > 0 and prepared[JOURNAL]["bytes"] >= 28
    identities = " ".join(
        str(prepared[name][key]) for name in (DATABASE, JOURNAL) for key in ("device", "inode")
    )
    assert messages == [
        f"prepared-objects {identities}",
        "existing-only-baseline rows=0 active-bindings=0 receipts=0",
    ]
    assert inventory(control) == reserved
    record_fixture_evidence(control / "created-pair", f"prepared-empty-pair {request} {applicant} {intent} {identities}")
    frozen_control = inventory(control)
    assert invoke("first-use-cold-check") == messages
    assert inventory(workspace) == prepared and inventory(control) == frozen_control
    result = {
        "emptyWorkspaceAfterReviewAndCheck": True,
        "newDatabaseAndJournal": prepared,
        "existingOnlyColdRead": "one empty fixture table",
        "workspaceUnchangedAfterColdRead": True,
        "unchangedControlEvidenceAfterColdRead": True,
        "applicationEnrollmentOrSelectionIssued": False,
    }
    (root / "first-use-result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("new_results", type=Path)
    inputs = parser.parse_args()
    compare(inputs.fixture.resolve(strict=True), inputs.new_results.absolute())
