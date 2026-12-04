"""Exercise one guided local turn through WebDriver and read it again cold."""

import argparse
from pathlib import Path
import os
import subprocess as sp

import evidence as ev
import run
from admission import require_interface
from preflight import (SessionClosed, artifact_arguments, bind_artifacts, elf_digest, guided_control,
                       open_goal, prove_display, prove_webkit, session, validate_arguments)
from seeded_preflight import CONTROL_REPLY, seed_profile, synthetic_backend


BACKENDS = {f"127.0.0.1:{port}" for port in (ev.PORT, ev.BACKEND_PORT)}
RUNTIME_ARCHIVE_SHA = "646653127f3638e979b08eb6711b73dd005f253901ce5b2268d05aedc307d8e1"
RUNTIME_ELF_SHA = "4e4217529360c130f694c058d999f3e73ab2800ea922e15e3f98bd935279ed9c"


def prepare_review(window):
    window.type_text("#agent-instruction", ev.INSTRUCTION)
    model = f"{ev.ALIAS} · 127.0.0.1:{ev.PORT}"
    # Select the one model by its displayed name and exact loopback destination.
    window.choose_model(model)
    guided_control(window)
    window.type_text("#agent-model-search-terms", ev.TERMS)
    window.click("button", "Review model request")
    window.element(".agent-review h3", "Review model request")
    window.show(".agent-review p", "This request goes to the local model on this device.")
    for value in (ev.ALIAS, f"127.0.0.1:{ev.PORT}", ev.INSTRUCTION,
                  "Search saved vacancies for this goal", ev.TERMS):
        window.show(".agent-review dd", value)
    window.show(".agent-review p", "The model receives your instruction and the bounded local search result. "
                "Use the saved assessment to compare a vacancy with your confirmed evidence.")
    window.element(".agent-review button", "Ask the agent")


def visible_turn(window, reply):
    window.element(".agent-history h3", "Conversation")
    window.show(".agent-history p", f"Saved vacancies matched: 1. Included in the bounded result: {ev.TITLE}.")
    window.show(".agent-history .agent-verbatim", reply)


def observe(args, report):
    run.check_network(args.outer)
    assert not run.listeners()
    report["loopbackOnly"] = True
    data = Path(os.environ["XDG_DATA_HOME"]).resolve(strict=True)
    profile = data / "com.ejupilabs.kareero"
    bind_artifacts(args, report)
    report["phase"] = "INTERFACE_ADMISSION"
    interface = require_interface(args.interface, args, controlled=args.controlled)
    report["interfaceSha256"] = ev.digest(interface)
    report["phase"] = "NEW_PROFILE"
    goal, listing, fact = seed_profile(args.seed, profile)
    report["fixtureGoalSha256"] = ev.digest(goal)
    assert report["fixtureGoalSha256"] != interface["fixtureGoalSha256"]
    report["phase"] = "LOCAL_WORKER"
    if args.controlled:
        backend = synthetic_backend(listing)
    else:
        assert ev.file_sha(args.model) == ev.MODEL_SHA
        assert elf_digest(args.server) == args.server_sha == RUNTIME_ELF_SHA
        backend = run.worker(args.server, args.model, library_path=args.server.parent)
        report.update(modelSha256=ev.MODEL_SHA, runtimeElfSha256=args.server_sha,
                      runtimeArchiveSha256=RUNTIME_ARCHIVE_SHA)
    prove_display()
    observed = run.Observation(profile, goal, listing)
    with backend as control, run.relay(observed):
        with session(args, report, data, BACKENDS) as window:
            prove_webkit(window, report, interface["webkitLibrarySha256"])
            open_goal(window, report)
            report["phase"] = "REQUEST_REVIEW"
            prepare_review(window)
            report["reviewVisible"] = True
            assert observed.attempts == observed.forwarded == 0
            report["phase"] = "ASK"
            window.click(".agent-review button", "Ask the agent")
            report["phase"] = "TURN"
            first = run.terminal(profile, goal, listing, 90)
            report["turnStatus"] = first["status"].upper()
            assert observed.attempts == observed.forwarded == 1
            assert observed.result == first["resultDigest"]
            assert first["status"] == "complete" and first["reply"] == observed.reply
            if args.controlled:
                assert first["reply"] == CONTROL_REPLY and control == [observed.request]
            report.update(requestSha256=observed.request, responseSha256=observed.response,
                          resultSha256=observed.result, replySha256=ev.sha(first["reply"].encode()),
                          modelPosts=1)
            report["phase"] = "VISIBLE_RESULT"
            visible_turn(window, first["reply"])
            report["phase"] = "FIRST_CLOSE"
    report["phase"] = "WORKER_CLOSE"
    assert not run.listeners()
    report["workerClosed"] = True
    with session(args, report, data) as cold:
        prove_webkit(cold, report, interface["webkitLibrarySha256"])
        open_goal(cold, report)
        report["phase"] = "COLD_RESULT"
        final = ev.saved_turn(profile, goal, listing)
        assert first == final and ev.saved_context(profile, listing) == (goal, fact)
        visible_turn(cold, final["reply"])
        report["phase"] = "COLD_CLOSE"
    assert observed.attempts == observed.forwarded == 1 and not run.listeners()
    report["normalClose"] = report["coldRead"] = True
    if not args.controlled:
        report["phase"] = "CHECKER"
        fragment = ev.check_fragment(args.scope, args.source, args.app, args.app_sha, goal, fact,
                                     first, final, desktop_key="linux-x86-64-desktop")
        report.update(nativeTool=fragment["nonempty-tool"].upper(), replyCold=fragment["local-reply-cold"].upper())
        assert report["replyCold"] == "PASS"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    artifact_arguments(parser)
    parser.add_argument("--interface", required=True, type=Path)
    parser.add_argument("--scope", type=Path)
    parser.add_argument("--source", type=Path)
    parser.add_argument("--server", type=Path)
    parser.add_argument("--server-sha")
    parser.add_argument("--model", type=Path)
    parser.add_argument("--controlled", action="store_true")
    args = parser.parse_args()
    validate_arguments(parser, args)
    if args.controlled:
        assert os.uname().machine == "aarch64" and args.webkit_sha
    else:
        assert os.uname().machine == "x86_64"
        assert all((args.driver, args.scope, args.source, args.server, args.server_sha, args.model))
    report = {"schema": "linux-guided-webdriver-turn-v1", "phase": "ISOLATION", "outcome": "INCOMPLETE",
              "architecture": os.uname().machine, "transport": "CONTROLLED" if args.controlled else "REAL_LOCAL_MODEL",
              "revision": ev.REVISION, "tree": ev.TREE}
    try:
        observe(args, report)
        report.update(outcome="PASS", phase="COMPLETE")
    except (AssertionError, OSError, RuntimeError, SessionClosed, sp.SubprocessError, ValueError) as error:
        report["error"] = type(error).__name__
        if os.environ.get("KAREERO_PRIVATE_DIAGNOSTICS") == "1":
            import traceback
            traceback.print_exc()
    print(ev.canonical(report).decode())
    return report["outcome"] != "PASS"


if __name__ == "__main__":
    raise SystemExit(main())
