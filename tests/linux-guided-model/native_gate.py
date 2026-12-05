"""Bind the desktop admission to the selected, successful native-model receipt."""

import argparse
from datetime import datetime, timedelta
import os
from pathlib import Path
import re
import subprocess

import evidence as ev
from run import RUNTIME_SHA


REPOSITORY = "Ejupi-Labs/kareero-harness"
RUN_ID = 47252025297
JOB_ID = 144769930067
HEAD = "fa9d37464fab2994df1fedc13e336078c2adb5e7"
BRANCH = "verify/linux-arm64-qwen-native"
WORKFLOW = ".github/workflows/linux-native-model.yml"
STEP = "Observe one native guided search and cold read"
IDENTITY = {"run": RUN_ID, "job": JOB_ID, "attempt": 1, "head": HEAD}


def require_receipt(receipt):
    expected = {"schema": "linux-native-model-v1", "revision": ev.REVISION, "tree": ev.TREE,
                "modelSha256": ev.MODEL_SHA, "runtimeArchiveSha256": RUNTIME_SHA,
                "outcome": "PASS", "phase": "COMPLETE", "nativeTool": "PASS", "reply": "PASS",
                "coldRead": "PASS", "scopeExit": "ZERO", "turnStatus": "COMPLETE"}
    assert all(receipt.get(key) == value for key, value in expected.items())
    assert receipt["loopbackOnly"] is receipt["workerClosed"] is True
    for key in ("requestSha256", "resultSha256", "replySha256", "responseSha256", "probeElfSha256",
                "runtimeElfSha256", "probeSourceSha256"):
        assert re.fullmatch(r"[a-f0-9]{64}", receipt[key])


def find_receipt(log, started, completed):
    receipts = []
    for line in log.splitlines():
        fields = line.split("\t", 2)
        if len(fields) != 3 or fields[0] != "native-model" or fields[1] not in (STEP, "UNKNOWN STEP"):
            continue
        stamp, _, line_body = fields[2].partition(" ")
        if not line_body.startswith("{"):
            continue
        observed = datetime.fromisoformat(stamp)
        if not started <= observed < completed + timedelta(seconds=1):
            continue
        item = ev.json_bytes(line_body)
        if item.get("schema") == "linux-native-model-v1":
            receipts.append(item)
    [receipt] = receipts
    require_receipt(receipt)
    return receipt


def gh(*arguments):
    return subprocess.run(["gh", *arguments], capture_output=True, timeout=60, check=True).stdout


def fetch():
    assert os.environ.get("GITHUB_REPOSITORY") == REPOSITORY
    endpoint = f"repos/{REPOSITORY}/actions/runs/{RUN_ID}/attempts/1"
    metadata = ev.json_bytes(gh("api", endpoint))
    expected = {"id": RUN_ID, "run_attempt": 1, "head_branch": BRANCH, "head_sha": HEAD,
                "path": WORKFLOW, "event": "push", "status": "completed", "conclusion": "success"}
    assert all(metadata.get(key) == value for key, value in expected.items())
    [job] = ev.json_bytes(gh("api", endpoint + "/jobs"))["jobs"]
    assert (job["id"], job["name"], job["status"], job["conclusion"]) == (
        JOB_ID, "native-model", "completed", "success",
    )
    [step] = [step for step in job["steps"] if step["name"] == STEP]
    assert step["status"] == "completed" and step["conclusion"] == "success"
    started, completed = (datetime.fromisoformat(step[key]) for key in ("started_at", "completed_at"))
    assert started <= completed
    logs = gh("run", "view", "--repo", REPOSITORY, "--job", str(JOB_ID), "--log")
    receipt = find_receipt(logs.decode(), started, completed)
    return {**IDENTITY, "receipt": receipt}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    args = parser.add_mutually_exclusive_group(required=True)
    args.add_argument("--record", type=Path)
    args.add_argument("--check", type=Path)
    options = parser.parse_args()
    if options.record:
        result = fetch()
    else:
        result = ev.json_bytes(options.check.read_bytes())
        assert set(result) == {*IDENTITY, "receipt"}
        assert all(result[key] == value for key, value in IDENTITY.items())
        require_receipt(result["receipt"])
    digest = ev.digest(result)
    assert digest == "c374858d83640930438214554555427640f07d12f5a0bf5c858376616d6a787d"
    if options.record:
        with options.record.open("xb") as output:
            output.write(ev.canonical(result) + b"\n")
    print(digest, flush=True)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        raise SystemExit("NATIVE_ORACLE_NOT_READY") from None
