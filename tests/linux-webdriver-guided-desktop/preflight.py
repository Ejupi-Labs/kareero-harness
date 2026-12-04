"""Observe an installed seeded goal through the native WebDriver session."""

import argparse
import ast
from contextlib import contextmanager, suppress
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import re
import socket
import subprocess as sp
from threading import Condition, Thread
import time
from urllib.parse import urlsplit

import evidence as ev
import run
from seeded_preflight import seed_profile


ELEMENT = "element-6066-11e4-a52e-4f735466cecf"
ELF_MACHINE = {"aarch64": 183, "x86_64": 62}
SELECT_VISIBLE = """
const [selector, label] = arguments;
const hits = [...document.querySelectorAll(selector)].filter(element => {
  const box = element.getBoundingClientRect();
  const style = getComputedStyle(element);
  return (label === null || element.textContent.trim() === label) &&
    box.width > 0 && box.height > 0 &&
    style.visibility === 'visible' && !element.closest('[inert]');
});
return hits;
"""
SAVED_STATE = """
const area = document.querySelector('.saved-section');
if (!area) return 'SECTION_ABSENT';
const cards = [...area.querySelectorAll('article.saved-goal h3')];
if (cards.some(card => card.textContent.trim() === arguments[0])) return 'GOAL_PRESENT';
if (cards.length) return 'OTHER_GOAL';
if (area.querySelector('[data-action="retry-today"]')) return 'STORE_UNAVAILABLE';
if (area.textContent.includes('Checking saved goals…')) return 'STORE_LOADING';
if (area.textContent.includes('No saved goals yet.')) return 'NO_SAVED_GOALS';
return 'UNKNOWN';
"""


def wait_for(probe, seconds=18):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = probe()
        if value:
            return value
        time.sleep(0.15)
    raise RuntimeError("observation expired")


def request(port, method, route, body=None, timeout=5):
    conn = HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        conn.request(method, route, None if body is None else ev.canonical(body),
                     {"Content-Type": "application/json"})
        response = conn.getresponse()
        raw = response.read(run.LIMIT + 1)
        assert len(raw) <= run.LIMIT
        value = ev.json_bytes(raw)
        assert set(value) == {"value"}
        if not 200 <= response.status < 300:
            error = value["value"].get("error") if isinstance(value["value"], dict) else None
            if error in {"invalid session id", "no such window"}:
                raise SessionClosed()
            known = {"invalid argument", "session not created", "stale element reference",
                     "element not interactable", "javascript error", "timeout"}
            code = error if isinstance(error, str) and error in known else "unknown"
            raise RuntimeError(f"WebDriver refused command: {code}")
        return value["value"]
    finally:
        conn.close()


class SessionClosed(Exception):
    pass


def profile_environment(pid, keys):
    rows = (Path("/proc") / str(pid) / "environ").read_bytes().split(b"\0")
    return {key: [row.split(b"=", 1)[1] for row in rows if row.startswith(key + b"=")]
            for key in keys}


def process(pid):
    row = (Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()
    return int(row[1]), int(row[19])


def descends(pid, root):
    for _ in range(12):
        if pid == root:
            return True
        if pid <= 1:
            break
        pid, _ = process(pid)
    return False


def command(*args):
    return run.command(*args).decode()


def elf_digest(path):
    with path.open("rb") as binary:
        header = binary.read(20)
    assert header[:6] == b"\x7fELF\x02\x01"
    assert int.from_bytes(header[18:20], "little") == ELF_MACHINE[os.uname().machine]
    return ev.file_sha(path)


class Window:
    def __init__(self, port, session, driver, executable, data, digest):
        assert re.fullmatch(r"[a-zA-Z0-9._-]{1,128}", session)
        self.port = port
        self.route = "/session/" + session
        self.driver = driver
        self.executable = executable
        self.data = data
        self.pid, self.xid = wait_for(self.find)
        assert ev.file_sha(Path(f"/proc/{self.pid}/exe")) == digest
        _, self.start = process(self.pid)
        self.target = self.call("GET", "/window")
        assert isinstance(self.target, str) and self.target
        self.prove()

    def webkit(self):
        mapped = (Path(f"/proc/{self.pid}") / "maps").read_text().splitlines()
        paths = {Path(line.split(maxsplit=5)[5]) for line in mapped
                 if re.search(r" /usr/lib/[^ ]+/libwebkit2gtk-4\.1\.so\.[0-9.]+$", line)}
        [library] = paths
        return elf_digest(library)

    def find(self):
        hits = []
        for xid in re.findall(r"0x[0-9a-fA-F]+", command("xprop", "-root", "_NET_CLIENT_LIST")):
            with suppress(FileNotFoundError, ProcessLookupError, sp.CalledProcessError):
                pid = int(command("xdotool", "getwindowpid", xid))
                if Path(f"/proc/{pid}/exe").resolve(strict=True) == self.executable:
                    hits.append((pid, str(int(xid, 16))))
        assert len(hits) <= 1
        return hits[0] if hits else None

    def call(self, method, route, body=None):
        return request(self.port, method, self.route + route, body)

    def dom(self, script, args=()):
        return self.call("POST", "/execute/sync", {"script": script, "args": args})

    def prove(self):
        path = Path(f"/proc/{self.pid}")
        assert path.stat().st_uid == os.getuid()
        assert (path / "exe").resolve(strict=True) == self.executable
        assert process(self.pid)[1] == self.start and descends(self.pid, self.driver.pid)
        assert os.stat(path / "ns/net").st_ino == run.namespace()
        keys = (b"DISPLAY", b"XAUTHORITY", b"DBUS_SESSION_BUS_ADDRESS", b"XDG_DATA_HOME")
        wanted = {key: [os.environb[key]] for key in keys}
        assert wanted[b"XDG_DATA_HOME"] == [os.fsencode(self.data)]
        assert profile_environment(self.pid, keys) == wanted
        assert command("xdotool", "getactivewindow") == self.xid
        assert command("xdotool", "getwindowpid", self.xid) == str(self.pid)
        assert "Map State: IsViewable" in command("xwininfo", "-id", self.xid)
        assert self.call("GET", "/window") == self.target
        app = urlsplit(self.call("GET", "/url"))
        assert ((app.scheme, app.netloc) in {
            ("tauri", "localhost"), ("http", "tauri.localhost"), ("https", "tauri.localhost")
        } and app.path in {"", "/", "/index.html"} and not app.query and not app.fragment)

    def element(self, selector, label=None):
        def sample():
            self.prove()
            hits = self.dom(SELECT_VISIBLE, (selector, label))
            assert isinstance(hits, list) and len(hits) <= 1
            if hits:
                [hit] = hits
                assert set(hit) == {ELEMENT} and re.fullmatch(r"[a-zA-Z0-9._-]{1,128}", hit[ELEMENT])
                return hit[ELEMENT]

        return wait_for(sample)

    def click(self, selector, label=None):
        element = self.element(selector, label)
        assert self.call("GET", f"/element/{element}/enabled") is True
        self.prove()
        self.call("POST", f"/element/{element}/click", {})

    def type_text(self, selector, content):
        element = self.element(selector)
        path = f"/element/{element}"
        assert self.call("GET", path + "/property/value") == ""
        self.prove()
        self.call("POST", path + "/value", {"text": content})
        assert self.call("GET", path + "/property/value") == content

    def choose_model(self, label):
        select = "#agent-model"
        script = """const control = document.querySelector('#agent-model');
return {labels: [...control.options].map(item => item.textContent), selected: control.selectedIndex};"""

        def choices():
            self.prove()
            value = self.dom(script)
            return value if len(value["labels"]) > 1 else None

        choice = wait_for(choices)
        assert len(choice["labels"]) == 2 and choice["labels"][1] == label and choice["selected"] == 0
        path = f"/element/{self.element(select)}"
        self.prove()
        self.call("POST", path + "/value", {"text": "\ue010"})
        assert self.dom(script) == {**choice, "selected": 1}

    def show(self, selector, label):
        element = self.element(selector, label)
        reference = {ELEMENT: element}
        script = """const [node, label] = arguments;
if (!node.isConnected || node.textContent.trim() !== label) return 'CHANGED';
const box = node.getBoundingClientRect();
if (box.top < 0) return 'ABOVE';
if (box.bottom > innerHeight) return 'BELOW';
if (box.width <= 0 || box.height <= 0 || box.left < 0 || box.right > innerWidth) return 'WITHHELD';
const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
return (top === node || node.contains(top)) ? 'VISIBLE' : 'WITHHELD';"""
        for _ in range(9):
            self.prove()
            position = self.dom(script, (reference, label))
            if position == "VISIBLE":
                return
            assert position in {"ABOVE", "BELOW"}
            key = "\ue00e" if position == "ABOVE" else "\ue00f"
            self.prove()
            self.call("POST", "/actions", {"actions": [{"type": "key", "id": "scroll",
                "actions": [{"type": "keyDown", "value": key}, {"type": "keyUp", "value": key}]}]})
            time.sleep(0.2)
        raise RuntimeError("visible result unavailable")

    def close(self):
        self.prove()
        command("xdotool", "key", "--clearmodifiers", "Alt+F4")
        wait_for(lambda: not Path(f"/proc/{self.pid}").exists())
        assert not self.find()


def prove_display():
    assert os.environ["DISPLAY"] and Path(os.environ["XAUTHORITY"]).is_file()
    command("xwininfo", "-root")
    assert "window id" in command("xprop", "-root", "_NET_SUPPORTING_WM_CHECK")


class RefusalHandler(BaseHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass

    def do_POST(self):
        with self.server.drained:
            self.server.posts += 1
        self.send_response(503)
        self.end_headers()


class RefusalServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, port):
        super().__init__(("127.0.0.1", port), RefusalHandler)
        self.socket.settimeout(0.25)
        self.drained = Condition()
        self.pending = set()
        self.posts = 0

    def get_request(self):
        request, address = super().get_request()
        request.settimeout(2)
        with self.drained:
            self.pending.add(request)
        return request, address

    def shutdown_request(self, request):
        try:
            super().shutdown_request(request)
        finally:
            with self.drained:
                self.pending.remove(request)
                self.drained.notify_all()

    def drain(self, timeout):
        with self.drained:
            if self.drained.wait_for(lambda: not self.pending, timeout):
                return
            for request in self.pending:
                with suppress(OSError):
                    request.shutdown(socket.SHUT_RDWR)
            self.drained.wait_for(lambda: not self.pending, 1)
        raise RuntimeError("model refusal handlers did not settle")


@contextmanager
def refuse_model_requests(port=ev.PORT, drain_timeout=3):
    with RefusalServer(port) as server:
        thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05})
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            server.server_close()
            thread.join(3)
            assert not thread.is_alive()
            server.drain(drain_timeout)


@contextmanager
def session(args, report, data, other_listeners=()):
    other_listeners = set(other_listeners)
    native = args.native.resolve(strict=True)
    env = dict(os.environ, TAURI_AUTOMATION="true", TAURI_WEBVIEW_AUTOMATION="true")
    if args.driver:
        args.driver = args.driver.resolve(strict=True)
        argv = [args.driver, "--port", "4444", "--native-port", "4445", "--native-host",
                "127.0.0.1", "--native-driver", native]
        capabilities = {"browserName": "wry", "tauri:options": {"application": str(args.app), "args": []}}
    else:
        argv = [native, "--host=127.0.0.1", "--port=4444"]
        capabilities = {"webkitgtk:browserOptions": {"binary": str(args.app), "args": []}}
    report["phase"] = "DRIVER_START"
    diagnostic_output = None if os.environ.get("KAREERO_PRIVATE_DIAGNOSTICS") == "1" else sp.DEVNULL
    child = sp.Popen(argv, env=env, stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=diagnostic_output)

    def ready():
        assert child.poll() is None
        # The intermediary can bind before its native driver accepts connections.
        with suppress(OSError):
            if args.driver:
                status = request(4445, "GET", "/status", timeout=0.6)
                if not isinstance(status, dict) or status.get("ready") is not True:
                    return False
            status = request(4444, "GET", "/status", timeout=0.6)
            return isinstance(status, dict) and status.get("ready") is True

    try:
        wait_for(ready, 10)
        values = run.listeners()
        expected = other_listeners | {"127.0.0.1:4444"}
        if args.driver:
            expected.add("127.0.0.1:4445")
        assert values == expected
        report["phase"] = "WEBDRIVER_SESSION"
        created = request(4444, "POST", "/session", {"capabilities": {"alwaysMatch": capabilities}}, 35)
        report["phase"] = "OWNED_WINDOW"
        assert isinstance(created, dict) and isinstance(created["sessionId"], str)
        window = Window(4444, created["sessionId"], child, args.app, data, report["appSha256"])
        try:
            yield window
        finally:
            window.close()
            with suppress(SessionClosed):
                window.call("DELETE", "")
    finally:
        assert run.stop(child)
        # The intermediary can exit while the native driver is still releasing its socket.
        wait_for(lambda: run.listeners() == other_listeners, 3)


def accessibility(world):
    """Report separate passive samples for the owned window and seeded heading."""
    from desktop import AX, GLib, ChangingTree, census, children, label

    try:
        address = ast.literal_eval(command("gdbus", "call", "--session", "--dest", "org.a11y.Bus",
            "--object-path", "/org/a11y/bus", "--method", "org.a11y.Bus.GetAddress"))[0]
        command("gdbus", "call", "--address", address, "--dest", "org.a11y.atspi.Registry", "--object-path",
                "/org/a11y/atspi/registry", "--method", "org.freedesktop.DBus.Peer.Ping")
        assert AX.init() in (0, 1)
        AX.set_timeout(700, 1200)
    except (AssertionError, OSError, sp.SubprocessError, ValueError):
        return "REGISTRY_UNAVAILABLE"

    def sample():
        apps = [node for node in children(AX.get_desktop(0)) if node.get_process_id() == world.pid]
        if len(apps) != 1:
            return "APP_ABSENT"
        headings = [node for node in census(apps[0]) if node.get_role() == AX.Role.HEADING and label(node, ev.GOAL)]
        if len(headings) != 1:
            return "HEADING_UNAVAILABLE"
        [heading] = headings
        state = heading.get_state_set()
        bounds = heading.get_component_iface().get_extents(AX.CoordType.SCREEN)
        if not (state.contains(AX.StateType.VISIBLE) and state.contains(AX.StateType.SHOWING) and
                bounds.width > 0 and bounds.height > 0):
            return "HEADING_NOT_SHOWING"
        return "HEADING_SHOWING"

    try:
        return sample()
    except (AssertionError, AttributeError, ChangingTree, GLib.Error, OSError):
        return "CENSUS_UNAVAILABLE"


def prove_store(profile, identity):
    goal, listing, fact = identity
    assert ev.saved_context(profile, listing) == (goal, fact)
    agent = profile / "goal-agent.sqlite3"
    if agent.exists():
        with ev.reader(agent) as db:
            counts = [db.execute(f"SELECT count(*) FROM {table}").fetchone()[0]
                      for table in ("sessions", "requests", "delivery_claims")]
            assert counts == [0, 0, 0]


def bind_artifacts(args, report):
    report["phase"] = "INSTALL_IDENTITY"
    args.app = args.app.resolve(strict=True)
    report["appSha256"] = elf_digest(args.app)
    assert report["appSha256"] == args.app_sha
    assert elf_digest(args.native) == args.native_sha and elf_digest(args.seed) == args.seed_sha
    report.update(nativeSha256=args.native_sha, seedSha256=args.seed_sha)
    if args.driver:
        assert elf_digest(args.driver) == args.driver_sha
        report["driverSha256"] = args.driver_sha


def open_goal(window, report, sample_ax=False):
    report["phase"] = "TODAY_VISIBLE"
    window.element("h1", "Today")
    report["phase"] = "SAVED_GOAL_VISIBLE"
    try:
        window.element("article.saved-goal h3", ev.GOAL)
    except RuntimeError:
        report["savedDom"] = window.dom(SAVED_STATE, (ev.GOAL,))
        raise
    report["savedDom"] = "GOAL_PRESENT"
    if sample_ax:
        report["ax"] = accessibility(window)
    report["phase"] = "SAVED_GOAL_OPEN"
    window.click("article.saved-goal button", "Open goal")
    window.element("h1", ev.GOAL)
    report["phase"] = "AGENT_OPEN"
    window.click("button", "Open agent session")
    window.element(".agent-session h1", "Agent session")
    window.element(".agent-session p.intro", ev.GOAL)


def prove_webkit(window, report, expected):
    report["phase"] = "WEBKIT_BINDING"
    library = window.webkit()
    if expected:
        assert library == expected
    report["webkitLibrarySha256"] = library


def guided_control(window):
    window.element("label.agent-check", "Search saved vacancies before asking the model")
    window.click("input[data-agent-focus=agent-search-first]")
    window.element("#agent-model-search-terms")
    window.element("button", "Review model request")


def observe(args, report):
    run.check_network(args.outer)
    assert not run.listeners()
    report["loopbackOnly"] = True
    data = Path(os.environ["XDG_DATA_HOME"]).resolve(strict=True)
    profile = data / "com.ejupilabs.kareero"
    bind_artifacts(args, report)
    report["phase"] = "NATIVE_SEED"
    identity = seed_profile(args.seed, profile)
    report["fixtureGoalSha256"] = ev.digest(identity[0])
    storage = profile / "goals.sqlite3"
    key = storage.stat().st_dev, storage.stat().st_ino
    prove_display()
    with refuse_model_requests() as refusal:
        with session(args, report, data, {f"127.0.0.1:{ev.PORT}"}) as window:
            prove_webkit(window, report, args.webkit_sha)
            open_goal(window, report, args.accessibility)
            report["phase"] = "GUIDED_CONTROL"
            guided_control(window)
            report["guidedControl"] = True
            report["phase"] = "FIRST_CLOSE"
        prove_store(profile, identity)
        assert (storage.stat().st_dev, storage.stat().st_ino) == key
        report["normalClose"] = True
        with session(args, report, data, {f"127.0.0.1:{ev.PORT}"}) as window:
            assert window.webkit() == report["webkitLibrarySha256"]
            report["phase"] = "COLD_GOAL_VISIBLE"
            window.element("h1", "Today")
            window.element("article.saved-goal h3", ev.GOAL)
            report["phase"] = "COLD_CLOSE"
        prove_store(profile, identity)
        assert (storage.stat().st_dev, storage.stat().st_ino) == key
        report["coldRead"] = True
        report["phase"] = "MODEL_LISTENER_DRAIN"
    assert not run.listeners()
    report["modelListenerClosed"] = True
    report["modelPosts"] = refusal.posts
    assert refusal.posts == 0


def artifact_arguments(parser):
    parser.add_argument("--outer", type=int, required=True)
    for artifact in ("app", "seed", "native", "driver"):
        parser.add_argument("--" + artifact, type=Path, required=artifact != "driver")
        parser.add_argument("--" + artifact + "-sha", required=artifact != "driver")
    parser.add_argument("--webkit-sha")


def validate_arguments(parser, args):
    if args.driver and not (args.driver_sha and args.webkit_sha):
        parser.error("tauri-driver requires its executable and WebKit library digests")
    for digest in (args.app_sha, args.seed_sha, args.native_sha, args.driver_sha, args.webkit_sha):
        if digest is not None and not re.fullmatch(r"[a-f0-9]{64}", digest):
            parser.error("invalid SHA-256")


def main():
    parser = argparse.ArgumentParser()
    artifact_arguments(parser)
    parser.add_argument("--accessibility", action="store_true")
    args = parser.parse_args()
    validate_arguments(parser, args)
    report = {"schema": "linux-guided-webdriver-preflight-v1", "phase": "ISOLATION",
              "outcome": "INCOMPLETE", "architecture": os.uname().machine,
              "transport": "TAURI_DRIVER" if args.driver else "NATIVE_CONTROL",
              "nativeSha256": args.native_sha, "seedSha256": args.seed_sha,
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
