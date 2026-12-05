"""Project the live verifier's closed result without publishing surrounding logs."""

import re
from pathlib import Path
import sys

import evidence as ev
from admission import read_lines
from live import RUNTIME_ARCHIVE_SHA, RUNTIME_ELF_SHA


SCHEMA = "linux-guided-webdriver-turn-v1"
DIGESTS = {
    "appSha256", "fixtureGoalSha256", "interfaceSha256", "modelSha256", "runtimeElfSha256",
    "runtimeArchiveSha256", "requestSha256", "responseSha256", "resultSha256", "replySha256",
    "webkitLibrarySha256", "driverSha256", "nativeSha256", "seedSha256",
}
PHASES = {
    "ISOLATION", "INSTALL_IDENTITY", "INTERFACE_ADMISSION", "NEW_PROFILE", "LOCAL_WORKER", "DRIVER_START",
    "WEBDRIVER_SESSION", "OWNED_WINDOW", "WEBKIT_BINDING", "TODAY_VISIBLE", "SAVED_GOAL_VISIBLE",
    "SAVED_GOAL_OPEN", "AGENT_OPEN", "REQUEST_REVIEW", "ASK", "TURN", "VISIBLE_RESULT", "FIRST_CLOSE",
    "WORKER_CLOSE", "COLD_RESULT", "COLD_CLOSE", "CHECKER", "COMPLETE",
}
FLAGS = {"coldRead", "normalClose", "workerClosed", "loopbackOnly", "reviewVisible"}
IDENTITY = {"schema": SCHEMA, "revision": ev.REVISION, "tree": ev.TREE,
            "architecture": "x86_64", "transport": "REAL_LOCAL_MODEL"}
ENUMS = {
    "savedDom": {"GOAL_PRESENT", "OTHER_GOAL", "SECTION_ABSENT", "STORE_UNAVAILABLE",
                 "STORE_LOADING", "NO_SAVED_GOALS", "UNKNOWN"},
    "turnStatus": {"COMPLETE", "DISCONNECTED", "MODEL_UNAVAILABLE", "MODEL_OUTPUT_INVALID",
                   "BUDGET_REACHED", "STOPPED", "RUNNING"},
    "nativeTool": {"PASS", "INCOMPLETE"},
    "replyCold": {"PASS", "INCOMPLETE"},
}


def project(log, status, archive, oracle, interface):
    assert re.fullmatch(r"[a-f0-9]{64}", archive) and re.fullmatch(r"[a-f0-9]{64}", oracle)
    outer = {**IDENTITY, "archiveSha256": archive, "nativeOracleSha256": oracle}
    lines = read_lines(log)
    marker = f'"schema":"{SCHEMA}"'.encode()
    records = [(index, line) for index, line in enumerate(lines) if line.startswith(b'{"') and marker in line]
    if not records:
        return {**outer, "outcome": "INCOMPLETE", "phase": "SCOPE_RECEIPT", "scopeExit": "UNKNOWN"}
    [(index, raw)] = records
    receipt = ev.json_bytes(raw)
    assert ev.canonical(receipt) == raw and all(receipt[key] == value for key, value in IDENTITY.items())
    phase, outcome = receipt["phase"], receipt["outcome"]
    assert phase in PHASES and outcome in {"PASS", "INCOMPLETE"}
    projected = {**outer, "phase": phase, "outcome": outcome, "scopeExit": "ZERO" if not status else "NONZERO"}
    for key in DIGESTS & receipt.keys():
        assert re.fullmatch(r"[a-f0-9]{64}", receipt[key])
        projected[key] = receipt[key]
    for key in FLAGS & receipt.keys():
        assert receipt[key] is True
        projected[key] = True
    for key, values in ENUMS.items():
        if key in receipt:
            assert receipt[key] in values
            projected[key] = receipt[key]
    if "modelPosts" in receipt:
        assert type(receipt["modelPosts"]) is int and receipt["modelPosts"] == 1
        projected["modelPosts"] = 1
    if outcome == "PASS":
        assert phase == "COMPLETE"
        assert FLAGS | DIGESTS <= projected.keys()
        assert projected["nativeTool"] == projected["replyCold"] == "PASS"
        assert projected["modelPosts"] == 1 and projected["turnStatus"] == "COMPLETE"
        assert projected["modelSha256"] == ev.MODEL_SHA and projected["runtimeArchiveSha256"] == RUNTIME_ARCHIVE_SHA
        assert projected["runtimeElfSha256"] == RUNTIME_ELF_SHA
        artifacts = ("appSha256", "driverSha256", "webkitLibrarySha256", "nativeSha256", "seedSha256")
        assert all(projected[key] == interface[key] for key in artifacts)
        assert projected["interfaceSha256"] == ev.digest(interface)
        assert projected["fixtureGoalSha256"] != interface["fixtureGoalSha256"]
        if status or lines.count(b"WEBDRIVER_DISPLAY_CLOSED") != 1 or b"WEBDRIVER_DISPLAY_CLOSED" not in lines[index + 1:]:
            projected.update(outcome="INCOMPLETE", phase="SCOPE_EXIT")
    return projected


if __name__ == "__main__":
    try:
        interface = ev.json_bytes(Path(sys.argv[5]).read_bytes())
        result = project(Path(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4], interface)
        print(ev.canonical(result).decode())
    except (AssertionError, KeyError, OSError, TypeError, ValueError):
        raise SystemExit("WEBDRIVER_TURN_RECEIPT_UNAVAILABLE") from None
    raise SystemExit(result["outcome"] != "PASS")
