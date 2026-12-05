"""Observe an installed native service probe once, with a second closed-provider read."""

import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess as sp
import sys
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "linux-guided-model"))

import evidence as ev
import run


def invoke(executable, command, root, value=None, goal=None):
    args = [executable, command, root]
    if goal is not None:
        args.append(goal)
    process = sp.run(args, input=ev.canonical(value) if value is not None else b"",
                     capture_output=True, timeout=100, check=True)
    assert len(process.stdout) <= run.LIMIT
    return ev.json_bytes(process.stdout)


def observe(probe, scope, backend, report):
    profile = scope / "profile"
    profile.mkdir(mode=0o700)
    assert not run.listeners()
    report["phase"] = "SEED"
    seed = invoke(probe, "seed", profile, {"title": ev.GOAL, "listing": ev.FIXTURE,
                                          "origin": ev.ORIGIN, "port": ev.PORT, "model": ev.ALIAS})
    goal = seed["goal"]
    listing = tuple(seed["listing"])
    assert ev.listing_identity(profile, goal) == listing
    assert ev.connection_identity(profile) == (seed["connection"], seed["generation"])
    with ev.reader(profile / "goals.sqlite3") as db:
        assert db.execute("SELECT id, title, aim FROM goals").fetchall() == [(goal, ev.GOAL, None)]
    report["fixtureSha256"] = listing[2]

    observation = run.Observation(profile, goal, listing)
    turn_input = {"goalId": goal, "requestId": str(uuid.uuid4()), "expectedRevision": 0,
                  "modelId": seed["connection"], "connectionGeneration": seed["generation"],
                  "instruction": ev.INSTRUCTION, "contextScope": {"includeSelectedVacancy": False,
                  "includeSessionNote": False}, "savedVacancySearch": {"terms": ev.TERMS}}
    report["phase"] = "WORKER"
    with backend(), run.relay(observation):
        report["phase"] = "NATIVE_TURN"
        returned = invoke(probe, "run", profile, turn_input)
        first = ev.saved_turn(profile, goal, listing)
        assert observation.attempts == 1 and observation.result == first["resultDigest"]
        assert first["status"] in ("complete", "disconnected", "model_unavailable", "model_output_invalid")
        assert ev.digest(returned) == first["state"]
        report.update(requestSha256=observation.request, resultSha256=observation.result,
                      turnStatus=first["status"].upper(), nativeTool="PASS")
        if first["reply"]:
            assert first["status"] == "complete" and observation.reply == first["reply"]
            report.update(responseSha256=observation.response, replySha256=ev.sha(first["reply"].encode()))
        report["reply"] = "PASS" if ev.matches_reply(first["reply"]) else "INCOMPLETE"

    report["phase"] = "WORKER_CLOSE"
    assert not run.listeners()
    report["workerClosed"] = True
    report["phase"] = "COLD_READ"
    cold = invoke(probe, "read", profile, goal=goal)
    final = ev.saved_turn(profile, goal, listing)
    assert first == final and ev.digest(cold) == final["state"]
    assert ev.listing_identity(profile, goal) == listing
    assert observation.attempts == 1 and not run.listeners()
    report["coldRead"] = "PASS"
    report["phase"] = "COMPLETE"
    report["outcome"] = "PASS" if report["reply"] == "PASS" else "INCOMPLETE"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--scope", type=Path, required=True)
    parser.add_argument("--server", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--outer", type=int, required=True)
    args = parser.parse_args()
    report = {"schema": "linux-native-model-v1", "revision": ev.REVISION, "tree": ev.TREE,
              "modelSha256": ev.MODEL_SHA, "runtimeArchiveSha256": run.RUNTIME_SHA,
              "outcome": "INCOMPLETE", "phase": "ISOLATION",
              "nativeTool": "UNMEASURED", "reply": "UNMEASURED", "coldRead": "UNMEASURED"}
    try:
        run.check_network(args.outer)
        report["loopbackOnly"] = True
        report["phase"] = "EXECUTABLE"
        report["probeElfSha256"] = run.native_elf(args.probe)
        report["runtimeElfSha256"] = run.native_elf(args.server)

        @contextmanager
        def backend():
            with run.worker(args.server, args.model):
                yield

        observe(args.probe, args.scope, backend, report)
    finally:
        (args.scope / "result.json").write_bytes(ev.canonical(report) + b"\n")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception:
        raise SystemExit(1) from None
