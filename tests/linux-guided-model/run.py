"""One owned desktop, guided request and backend-off reopen."""

import argparse
import ast
from contextlib import contextmanager, suppress
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import socket
import sqlite3
import subprocess as sp
from threading import Event, Lock, Thread
import time

from evidence import (ALIAS, BACKEND_PORT, MODEL_SHA, PORT, REVISION, TREE, canonical, check_fragment,
                      file_sha, json_bytes, request_result, response_reply, saved_context, saved_turn,
                      seed_listing, sha)

RUNTIME_SHA = "cc646b1a1a03787ffa881695f78bdaea8c4031567042f37654e2fa8d7213ec65"
LIMIT = 512 * 1024
GET_PATHS = ("/v1/models", "/v1/models?autoload=false", "/props?autoload=false")
POST_PATH = "/v1/chat/completions"


def command(*args):
    return sp.check_output(args, timeout=5, stderr=sp.DEVNULL).strip()


def namespace():
    return os.stat("/proc/self/ns/net").st_ino


def check_network(outer):
    assert os.getuid() != 0 and namespace() != outer
    status = Path("/proc/self/status").read_text().splitlines()
    for name in ("CapEff", "CapBnd", "CapAmb"):
        [value] = [row.split()[1] for row in status if row.startswith(name + ":")]
        assert int(value, 16) == 0
    assert "NoNewPrivs:\t1" in status
    [loopback] = json_bytes(command("ip", "-j", "address", "show"))
    assert loopback["ifname"] == "lo" and "UP" in loopback["flags"]
    assert {(row["family"], row["local"]) for row in loopback["addr_info"]} == {("inet", "127.0.0.1")}
    for family in ("-4", "-6"):
        assert not json_bytes(command("ip", "-j", family, "route", "show"))
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.settimeout(1)
        assert probe.connect_ex(("192.0.2.1", BACKEND_PORT)) != 0


def listeners():
    rows = command("ss", "-H", "-ltn").decode().splitlines()
    return {row.split()[3] for row in rows}


def available_kib():
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1])
    raise RuntimeError("memory observation unavailable")


def stop(child):
    if child.poll() is None:
        child.terminate()
        try:
            child.wait(timeout=10)
        except sp.TimeoutExpired:
            child.kill()
            child.wait(timeout=4)
            return False
    return True


@contextmanager
def worker(server, model, *, library_path=None):
    for _ in range(5):
        assert available_kib() >= 4.65 * 1024 * 1024
        time.sleep(0.35)
    args = [server, "--model", model, "--host", "127.0.0.1", "--port", str(BACKEND_PORT),
            "--alias", ALIAS, "--offline", "--no-webui", "--no-webui-mcp-proxy", "--no-agent",
            "--no-models-autoload", "--sleep-idle-seconds", "-1", "--no-warmup", "--parallel", "1",
            "--threads", "4", "--threads-batch", "4", "--ctx-size", "2048", "--n-gpu-layers", "0",
            "--cache-type-k", "f16", "--cache-type-v", "f16", "--no-cache-prompt", "--no-slots",
            "--timeout", "55", "--metrics", "--log-verbosity", "2", "--no-repack", "--batch-size",
            "256", "--ubatch-size", "128", "--chat-template-kwargs", '{"enable_thinking":false}',
            "--reasoning-budget", "0"]
    env = None if library_path is None else dict(os.environ, LD_LIBRARY_PATH=os.fspath(library_path))
    child = sp.Popen(args, env=env, stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.DEVNULL)
    done = Event()
    pressure = Event()

    def watch_memory():
        while not done.wait(0.5):
            if child.poll() is None and available_kib() < 1.15 * 1024 * 1024:
                pressure.set()
                child.terminate()
                return

    watchdog = Thread(target=watch_memory, daemon=True)
    watchdog.start()
    try:
        assert os.stat(f"/proc/{child.pid}/ns/net").st_ino == namespace()
        exe = Path(f"/proc/{child.pid}/exe")
        assert exe.resolve(strict=True) == server and file_sha(exe) == file_sha(server)
        deadline = time.monotonic() + 100
        while time.monotonic() < deadline:
            assert child.poll() is None and not pressure.is_set()
            try:
                status, raw = forward("GET", "/v1/models", None, timeout=2)
                if status == 200 and [row["id"] for row in json_bytes(raw)["data"]] == [ALIAS]:
                    break
            except (OSError, ValueError, KeyError):
                pass
            time.sleep(0.25)
        else:
            raise RuntimeError("worker unavailable")
        assert listeners() == {f"127.0.0.1:{BACKEND_PORT}"}
        yield
    finally:
        done.set()
        watchdog.join(timeout=3)
        closed = stop(child)
        assert closed and child.poll() is not None and not pressure.is_set()


def forward(method, path, body, timeout=56):
    conn = HTTPConnection("127.0.0.1", BACKEND_PORT, timeout=timeout)
    try:
        conn.request(method, path, body=body, headers={"Content-Type": "application/json"} if body else {})
        reply = conn.getresponse()
        raw = reply.read(LIMIT + 1)
        assert len(raw) <= LIMIT
        return reply.status, raw
    finally:
        conn.close()


class Observation:
    def __init__(self, profile, goal, listing):
        self.profile = profile
        self.goal = goal
        self.listing = listing
        self.attempts = 0
        self.forwarded = 0
        self.post_lock = Lock()
        self.request = None
        self.result = None
        self.reply = None
        self.response = None

    def enter_post(self):
        with self.post_lock:
            self.attempts += 1
            return self.attempts == 1

    def admit(self, raw):
        result = request_result(raw, self.listing)
        pre = saved_turn(self.profile, self.goal, self.listing)
        assert pre["status"] == "running" and not pre["reply"] and pre["resultDigest"] == result
        self.request, self.result = sha(raw), result

    def record(self, status, raw):
        self.response = sha(raw)
        if status == 200:
            # Relay even invalid output exactly as received. The native app decides its outcome.
            with suppress(ValueError, AssertionError, KeyError, TypeError):
                self.reply = response_reply(raw)


@contextmanager
def relay(observation):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, _format, *_args):
            pass

        def handle_request(self):
            is_post = self.command == "POST"
            first = observation.enter_post() if is_post else False
            try:
                assert self.client_address[0] == "127.0.0.1"
                if is_post:
                    assert not self.headers.get("Transfer-Encoding")
                    [length] = self.headers.get_all("Content-Length", [])
                    length = int(length)
                    assert 0 < length <= LIMIT
                    body = self.rfile.read(length)
                    assert len(body) == length
                    assert first and self.path == POST_PATH and not self.headers.get("Authorization")
                    assert self.headers.get_content_type() == "application/json"
                    observation.admit(body)
                    observation.forwarded += 1
                else:
                    assert self.path in GET_PATHS
                    body = None
                status, raw = forward(self.command, self.path, body)
                if is_post:
                    observation.record(status, raw)
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)
            except (AssertionError, KeyError, OSError, TypeError, ValueError, sqlite3.Error):
                with suppress(OSError):
                    self.send_error(502)

        do_GET = handle_request
        do_POST = handle_request

        def setup(self):
            super().setup()
            self.connection.settimeout(4)

    with ThreadingHTTPServer(("127.0.0.1", PORT), Handler) as server:
        server.daemon_threads = False
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            assert listeners() == {f"127.0.0.1:{PORT}", f"127.0.0.1:{BACKEND_PORT}"}
            yield
        finally:
            server.shutdown()
            thread.join(timeout=4)
            assert not thread.is_alive()


def terminal(profile, goal, listing, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        with suppress(AssertionError, FileNotFoundError, sqlite3.OperationalError):
            state = saved_turn(profile, goal, listing)
            if state["status"] != "running":
                return state
        time.sleep(0.25)
    raise RuntimeError("turn did not settle")


@contextmanager
def display(scope):
    auth = scope / "auth"
    auth.touch(mode=0o600, exist_ok=False)
    display_id = ":79"
    command("xauth", "-f", auth, "add", display_id, ".", os.urandom(16).hex())
    os.environ.update(DISPLAY=display_id, XAUTHORITY=str(auth), GTK_MODULES="gail:atk-bridge",
                      NO_AT_BRIDGE="0", ACCESSIBILITY_ENABLED="1", GDK_BACKEND="x11")
    children = []
    try:
        children.append(sp.Popen(["Xvfb", display_id, "-screen", "0", "1280x900x24", "-auth", auth,
                                  "-nolisten", "tcp"], stdout=sp.DEVNULL, stderr=sp.DEVNULL))
        from desktop import until
        until(lambda: command("xwininfo", "-root"), 12)
        children.append(sp.Popen(["openbox", "--sm-disable"], stdout=sp.DEVNULL, stderr=sp.DEVNULL))
        until(lambda: b"window id" in command("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"), 12)
        address = ast.literal_eval(command("gdbus", "call", "--session", "--dest", "org.a11y.Bus",
                                          "--object-path", "/org/a11y/bus", "--method", "org.a11y.Bus.GetAddress").decode())[0]
        command("gdbus", "call", "--address", address, "--dest", "org.a11y.atspi.Registry", "--object-path",
                "/org/a11y/atspi/registry", "--method", "org.freedesktop.DBus.Peer.Ping")
        from desktop import AX
        assert AX.init() in (0, 1)
        AX.set_timeout(700, 1200)
        yield
    finally:
        exits = [stop(child) and child.returncode == 0 for child in reversed(children)]
        assert all(exits)


def native_elf(path):
    with path.open("rb") as stream:
        header = stream.read(20)
    assert header[:6] == b"\x7fELF\x02\x01" and int.from_bytes(header[18:20], "little") == 183
    assert os.access(path, os.X_OK)
    return file_sha(path)


def install_desktop(package, home, data):
    manifest = json_bytes((package / "release.json").read_bytes())
    assert manifest["revision"] == REVISION and manifest["architecture"] == "aarch64"
    sp.run([package / "linux_install.py", "install"], check=True, capture_output=True, timeout=45)
    executable = data / "kareero-programs" / "releases" / REVISION / "kareero"
    elf_sha = native_elf(executable)
    assert manifest["files"]["kareero"] == {"sha256": elf_sha, "bytes": executable.stat().st_size}
    return home / ".local/bin/kareero", executable, elf_sha, manifest


def observe(args, report):
    from desktop import AX, Desktop, GuidedScene

    def phase(value):
        report["phase"] = value

    phase("ISOLATION")
    check_network(args.outer)
    assert not listeners()
    report["loopbackOnly"] = True
    home, data, config = (Path(os.environ[name]) for name in ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"))
    profile = data / "com.ejupilabs.kareero"
    seeded = args.seed_probe is not None
    if seeded:
        assert not profile.exists()
    phase("INSTALL")
    launcher, executable, elf_sha, manifest = install_desktop(args.package, home, data)
    report["elfSha256"] = elf_sha
    report["runtimeElfSha256"] = native_elf(args.server)
    if seeded:
        from seeded_preflight import open_saved_goal, seed_profile

        phase("SEEDED_PREFLIGHT_BIND")
        preflight = json_bytes(args.seeded_preflight.read_bytes())
        assert preflight["schema"] == "linux-guided-seeded-preflight-v1"
        assert (preflight["revision"], preflight["tree"]) == (REVISION, TREE)
        assert (preflight["outcome"], preflight["scopeExit"], preflight["phase"]) == ("PASS", "ZERO", "COMPLETE")
        assert preflight["syntheticTransport"] is preflight["normalClose"] is preflight["listenersClosed"] is True
        assert preflight["goalAndAgentOpened"] is preflight["seededContext"] is preflight["loopbackOnly"] is True
        for field in ("postCount", "relayAttempts", "forwardedPosts"):
            assert type(preflight[field]) is int and preflight[field] == 1
        assert preflight["elfSha256"] == elf_sha
        assert preflight["seedElfSha256"] == native_elf(args.seed_probe)
        phase("SEED")
        seeded_goal, listing, seeded_fact = seed_profile(args.seed_probe, profile)
    else:
        phase("FIXTURE")
        listing = seed_listing(launcher.parent, profile, config, manifest)
    report["fixtureSha256"] = listing[2]
    phase("DISPLAY")
    with display(args.scope):
        phase("WINDOW_BIND")
        first_window = Desktop(launcher, executable, elf_sha)
        try:
            first_window.bind()
            scene = GuidedScene(first_window, phase)
            if seeded:
                open_saved_goal(first_window, AX.Role.HEADING, AX.Role.PUSH_BUTTON, phase)
            else:
                scene.bind_fixture()
            phase("SAVED_CONTEXT")
            goal, fact = saved_context(profile, listing)
            if seeded:
                assert (goal, fact) == (seeded_goal, seeded_fact)
                report["availableKiBWithDesktop"] = available_kib()
            observed = Observation(profile, goal, listing)
            phase("WORKER")
            with worker(args.server, args.model), relay(observed):
                if not seeded:
                    phase("CONNECTION")
                    scene.configure()
                    phase("SESSION_OPEN")
                    scene.open_session()
                scene.submit()
                phase("TURN")
                first = terminal(profile, goal, listing, 90)
                assert first["status"] in ("complete", "disconnected", "model_unavailable", "model_output_invalid")
                report["turnStatus"] = first["status"].upper()
                assert observed.attempts == observed.forwarded == 1 and observed.result == first["resultDigest"]
                assert listeners() == {f"127.0.0.1:{PORT}", f"127.0.0.1:{BACKEND_PORT}"}
                report.update(requestSha256=observed.request, resultSha256=observed.result)
                if first["reply"]:
                    assert first["status"] == "complete" and observed.reply == first["reply"]
                    report.update(responseSha256=observed.response, replySha256=sha(first["reply"].encode()))
                phase("VISIBLE_RESULT")
                scene.observe(first["reply"])
                phase("FIRST_CLOSE")
                first_window.close()
        finally:
            first_window.reclaim()
        phase("WORKER_CLOSE")
        assert not listeners() and observed.attempts == observed.forwarded == 1
        report["workerClosed"] = True
        phase("COLD_REOPEN")
        cold_window = Desktop(launcher, executable, elf_sha)
        try:
            cold_window.bind()
            cold_scene = GuidedScene(cold_window, phase)
            if seeded:
                open_saved_goal(cold_window, AX.Role.HEADING, AX.Role.PUSH_BUTTON, lambda step: phase(f"COLD_{step}"))
            else:
                cold_scene.open_session()
            final = saved_turn(profile, goal, listing)
            assert first == final and not listeners() and saved_context(profile, listing) == (goal, fact)
            cold_scene.observe(final["reply"])
            phase("COLD_CLOSE")
            cold_window.close()
        finally:
            cold_window.reclaim()
        assert observed.attempts == observed.forwarded == 1 and not listeners()
        phase("DISPLAY_CLOSE")
    report["normalClose"] = True
    phase("CHECKER")
    fragment = check_fragment(args.scope, args.source, executable, elf_sha, goal, fact, first, final)
    report.update(nativeTool=fragment["nonempty-tool"].upper(), replyCold=fragment["local-reply-cold"].upper())
    report["outcome"] = "PASS" if report["replyCold"] == "PASS" else "INCOMPLETE"
    phase("COMPLETE")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scope", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--server", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--outer", type=int, required=True)
    parser.add_argument("--seed-probe", type=Path)
    parser.add_argument("--seeded-preflight", type=Path)
    args = parser.parse_args()
    if (args.seed_probe is None) != (args.seeded_preflight is None):
        parser.error("The seeded observation requires both the seeder and the preflight receipt.")
    report = {"schema": "linux-guided-model-v1", "revision": REVISION, "tree": TREE,
              "modelSha256": MODEL_SHA, "runtimeArchiveSha256": RUNTIME_SHA,
              "outcome": "INCOMPLETE", "phase": "START",
              "nativeTool": "UNMEASURED", "replyCold": "UNMEASURED"}
    try:
        observe(args, report)
    finally:
        (args.scope / "result.json").write_bytes(canonical(report) + b"\n")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception:
        raise SystemExit(1) from None
