"""Exercise the saved-goal entry on the installed desktop with a synthetic backend."""

import argparse
from contextlib import contextmanager, suppress
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import subprocess
from threading import Thread

import evidence as ev
import run


CONTROL_REPLY = "Synthetic transport control."


def open_saved_goal(window, heading, button, phase):
    phase("SAVED_GOAL_VISIBLE")
    window.see(ev.GOAL, (heading,))
    phase("SAVED_GOAL_OPEN")
    window.click("Open goal")
    phase("GOAL_DETAIL_VISIBLE")
    window.see(ev.GOAL, (heading,))
    window.see("Open agent session", (button,))
    phase("AGENT_OPEN")
    window.click("Open agent session")
    phase("AGENT_VISIBLE")
    window.see("Agent session", (heading,))


def seed_profile(probe, profile):
    profile.mkdir(mode=0o700, exist_ok=True)
    assert not profile.is_symlink() and not any(profile.iterdir())
    fixture = {"title": ev.GOAL, "listing": ev.FIXTURE, "origin": ev.ORIGIN,
               "port": ev.PORT, "model": ev.ALIAS,
               "project": {"contribution": ev.FACT, "source": ev.FACT_SOURCE}}
    seeded = subprocess.run([probe, "seed", profile], input=ev.canonical(fixture),
                            capture_output=True, timeout=30, check=True).stdout
    assert len(seeded) <= run.LIMIT
    seed = ev.json_bytes(seeded)
    assert set(seed) == {"goal", "listing", "connection", "generation", "fact"}
    listing = tuple(seed["listing"])
    goal, fact_digest = ev.saved_context(profile, listing)
    assert goal == seed["goal"]
    assert ev.connection_identity(profile) == (seed["connection"], seed["generation"])
    with ev.reader(profile / "career-profile.sqlite3") as db:
        assert db.execute("SELECT id, revision FROM profile_facts").fetchall() == [tuple(seed["fact"])]
    assert not (profile / "goal-agent.sqlite3").exists()
    return goal, listing, fact_digest


@contextmanager
def synthetic_backend(listing):
    requests = []
    entered = 0

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, _format, *_args):
            pass

        def setup(self):
            super().setup()
            self.connection.settimeout(4)

        def send_json(self, value):
            body = ev.canonical(value)
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path not in run.GET_PATHS:
                self.send_error(404)
                return
            self.send_json({"data": [{"id": ev.ALIAS, "name": ev.ALIAS}]})

        def do_POST(self):
            nonlocal entered
            entered += 1
            try:
                [length] = self.headers.get_all("Content-Length", [])
                length = int(length)
                assert 0 < length <= run.LIMIT
                raw = self.rfile.read(length)
                assert len(raw) == length
                if self.path != run.POST_PATH or entered != 1:
                    self.send_error(409)
                    return
                ev.request_result(raw, listing)
            except (AssertionError, KeyError, OSError, TypeError, ValueError):
                self.send_error(400)
                return
            requests.append(ev.sha(raw))
            self.send_json({"model": ev.ALIAS, "choices": [{"finish_reason": "stop", "message": {
                "role": "assistant", "content": ev.canonical({"reply": CONTROL_REPLY}).decode(),
            }}]})

    with HTTPServer(("127.0.0.1", ev.BACKEND_PORT), Handler) as server:
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            yield requests
        finally:
            server.shutdown()
            thread.join(timeout=4)
            assert not thread.is_alive()


def observe(args, report):
    from desktop import AX, Desktop, GuidedScene

    def phase(value):
        report["phase"] = value

    run.check_network(args.outer)
    assert not run.listeners()
    report["loopbackOnly"] = True
    home = Path(os.environ["HOME"])
    data = Path(os.environ["XDG_DATA_HOME"])
    profile = data / "com.ejupilabs.kareero"
    assert not profile.exists()
    phase("INSTALL")
    launcher, executable, elf_sha, _ = run.install_desktop(args.package, home, data)
    report["elfSha256"] = elf_sha

    phase("SEED")
    report["seedElfSha256"] = run.native_elf(args.probe)
    goal, listing, fact_digest = seed_profile(args.probe, profile)
    report["seededContext"] = True
    observed = run.Observation(profile, goal, listing)
    phase("DISPLAY")
    with run.display(args.scope):
        phase("WINDOW_BIND")
        window = Desktop(launcher, executable, elf_sha)
        try:
            window.bind()
            open_saved_goal(window, AX.Role.HEADING, AX.Role.PUSH_BUTTON, phase)
            scene = GuidedScene(window, phase)
            report["goalAndAgentOpened"] = True
            report["availableKiBWithDesktop"] = run.available_kib()
            phase("CONTROL_TRANSPORT")
            upstream = None
            try:
                with synthetic_backend(listing) as upstream, run.relay(observed):
                    scene.submit()
                    phase("FIRST_POST")
                    first = run.terminal(profile, goal, listing, 25)
                    assert first["status"] == "complete" and first["reply"] == observed.reply == CONTROL_REPLY
                    assert observed.attempts == observed.forwarded == 1 and upstream == [observed.request]
                    assert first["resultDigest"] == observed.result
                    assert ev.saved_context(profile, listing) == (goal, fact_digest)
                    phase("VISIBLE_RESULT")
                    scene.observe(first["reply"])
                    phase("NORMAL_CLOSE")
                    window.close()
                    report["normalClose"] = True
            finally:
                if upstream is not None:
                    report.update(relayAttempts=observed.attempts, forwardedPosts=observed.forwarded,
                                  postCount=len(upstream))
                    if observed.request and upstream == [observed.request]:
                        report.update(requestSha256=observed.request, resultSha256=observed.result)
            assert observed.attempts == observed.forwarded == 1 and upstream == [observed.request]
        finally:
            if window.child.poll() is None and window.xid is not None:
                with suppress(Exception):
                    window.close()
            window.reclaim()
        phase("DISPLAY_CLOSE")
    assert not run.listeners()
    report.update(phase="COMPLETE", outcome="PASS", listenersClosed=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", type=Path, required=True)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--probe", type=Path, required=True)
    parser.add_argument("--outer", type=int, required=True)
    args = parser.parse_args()
    report = {"schema": "linux-guided-seeded-preflight-v1", "revision": ev.REVISION, "tree": ev.TREE,
              "phase": "ISOLATION", "outcome": "INCOMPLETE", "syntheticTransport": True}
    try:
        observe(args, report)
    finally:
        (args.scope / "result.json").write_bytes(ev.canonical(report) + b"\n")


if __name__ == "__main__":
    try:
        main()
    except Exception:
        raise SystemExit(1) from None
