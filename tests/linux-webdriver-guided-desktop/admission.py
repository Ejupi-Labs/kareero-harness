"""Require the complete interface phase before the live phase can start."""

import argparse
from pathlib import Path
import re

import evidence as ev
from preflight import artifact_arguments, validate_arguments


SCHEMA = "linux-guided-webdriver-preflight-v1"
MARKER = ('"schema":"' + SCHEMA + '"').encode()
AX_OUTCOMES = {"HEADING_SHOWING", "HEADING_NOT_SHOWING", "REGISTRY_UNAVAILABLE",
               "APP_ABSENT", "HEADING_UNAVAILABLE", "CENSUS_UNAVAILABLE"}
PHASES = {"ISOLATION", "INSTALL_IDENTITY", "NATIVE_SEED", "DRIVER_START", "WEBDRIVER_SESSION",
          "OWNED_WINDOW", "WEBKIT_BINDING", "TODAY_VISIBLE", "SAVED_GOAL_VISIBLE",
          "SAVED_GOAL_OPEN", "AGENT_OPEN", "GUIDED_CONTROL", "FIRST_CLOSE", "COLD_GOAL_VISIBLE",
          "COLD_CLOSE", "MODEL_LISTENER_DRAIN", "COMPLETE"}


def read_lines(log):
    with log.open("rb") as stream:
        raw = stream.read(512 * 1024 + 1)
    assert len(raw) <= 512 * 1024
    return raw.splitlines()


def matches(line):
    return line.startswith(b'{"') and MARKER in line


def require_interface(log, args, *, controlled=False):
    assert controlled or args.driver
    lines = read_lines(log)
    markers = [index for index, line in enumerate(lines) if line == b"WEBDRIVER_DISPLAY_CLOSED"]
    [handback] = markers
    receipts = []
    for line in lines[:handback]:
        if not matches(line):
            continue
        receipt = ev.json_bytes(line)
        assert ev.canonical(receipt) == line
        receipts.append(receipt)
    [receipt] = receipts
    assert not any(matches(line) for line in lines[handback + 1:])
    expected = {
        "schema": SCHEMA, "outcome": "PASS", "phase": "COMPLETE",
        "revision": ev.REVISION, "tree": ev.TREE, "savedDom": "GOAL_PRESENT",
        "architecture": "aarch64" if controlled else "x86_64",
        "transport": "TAURI_DRIVER" if args.driver else "NATIVE_CONTROL",
        "appSha256": args.app_sha, "seedSha256": args.seed_sha, "nativeSha256": args.native_sha,
        "webkitLibrarySha256": args.webkit_sha,
    }
    if args.driver:
        expected["driverSha256"] = args.driver_sha
    flags = {"guidedControl", "normalClose", "coldRead", "loopbackOnly", "modelListenerClosed"}
    assert set(receipt) - {"ax"} == set(expected) | flags | {"modelPosts", "fixtureGoalSha256"}
    assert all(receipt[key] == value for key, value in expected.items())
    assert all(receipt[key] is True for key in flags)
    assert type(receipt["modelPosts"]) is int and receipt["modelPosts"] == 0
    assert re.fullmatch(r"[a-f0-9]{64}", receipt["fixtureGoalSha256"])
    if "ax" in receipt:
        assert receipt["ax"] in AX_OUTCOMES
    return receipt


def incomplete(log):
    result = {"schema": SCHEMA, "outcome": "INCOMPLETE", "phase": "SCOPE_RECEIPT",
              "revision": ev.REVISION, "tree": ev.TREE, "architecture": "x86_64"}
    receipts = [ev.json_bytes(line) for line in read_lines(log) if matches(line)]
    if len(receipts) == 1:
        [receipt] = receipts
        if receipt.get("phase") in PHASES and receipt.get("outcome") == "INCOMPLETE":
            result["phase"] = receipt["phase"]
        if receipt.get("savedDom") in {"GOAL_PRESENT", "OTHER_GOAL", "SECTION_ABSENT", "STORE_UNAVAILABLE",
                                      "STORE_LOADING", "NO_SAVED_GOALS", "UNKNOWN"}:
            result["savedDom"] = receipt["savedDom"]
        if receipt.get("ax") in AX_OUTCOMES:
            result["ax"] = receipt["ax"]
        if receipt.get("modelListenerClosed") is True and type(receipt.get("modelPosts")) is int:
            result.update(modelListenerClosed=True, modelPosts=receipt["modelPosts"])
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    artifact_arguments(parser)
    parser.add_argument("--interface", required=True, type=Path)
    parser.add_argument("--diagnose", action="store_true")
    args = parser.parse_args()
    validate_arguments(parser, args)
    assert args.driver and args.driver_sha and args.webkit_sha
    receipt = incomplete(args.interface) if args.diagnose else require_interface(args.interface, args)
    print(ev.canonical(receipt).decode())


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, KeyError, OSError, TypeError, ValueError):
        raise SystemExit("WEBDRIVER_INTERFACE_UNAVAILABLE") from None
